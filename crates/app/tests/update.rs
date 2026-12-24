//! `bcode hook update-notice`, `update-refresh` 를 실행 파일로 돌린다.
//! 네트워크 대신 가짜 curl 을 PATH 에 둔다.
#![cfg(unix)]

mod common;

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use common::{Check, files_under, repo, stderr, stdout};

const MINE: &str = "1.2.3";
const REPOSITORY: &str = "https://github.com/ghingtae/tool-rust-blueprint-bcode";
const DISABLE: &str = "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC";

/// 플러그인 폴더(bin/bcode 와 plugin.json), 기록 폴더, 가짜 curl 을 담은 임시 폴더.
struct World {
    dir: tempfile::TempDir,
    env: Vec<(&'static str, &'static str)>,
}

impl World {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        // Linux 에서 실행 파일을 복사하지 않고 하드 링크할 수 있게 target 과 같은 파일시스템에 만든다. 쓰는 중인 파일을 실행하는 경쟁이 없다.
        let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR"))?;
        fs::create_dir_all(dir.path().join("bin"))?;
        std::os::unix::fs::symlink(
            repo().join("crates/app/tests/fake_curl.sh").canonicalize()?,
            dir.path().join("bin/curl"),
        )?;
        let world = Self { dir, env: Vec::new() };
        fs::create_dir_all(world.path("plugin/bin"))?;
        fs::create_dir_all(world.path("plugin/.claude-plugin"))?;
        let (built, placed) = (env!("CARGO_BIN_EXE_bcode"), world.path("plugin/bin/bcode"));
        // macOS 는 새로 빌드한 파일을 여러 하드 링크로 동시에 처음 실행하면 가끔 죽인다(60번에 8번). 복사하면 죽지 않는다.
        if cfg!(target_os = "macos") {
            fs::copy(built, placed)?;
        } else {
            fs::hard_link(built, placed)?;
        }
        world.manifest(&serde_json::json!({ "version": MINE, "repository": REPOSITORY }))?;
        Ok(world)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn manifest(&self, manifest: &serde_json::Value) -> std::io::Result<()> {
        fs::write(self.path("plugin/.claude-plugin/plugin.json"), manifest.to_string())
    }

    /// 훅 하나를 돌려 알림 글을 돌려준다. 어느 훅이든 0 으로 끝나고 stderr 가 비어야 한다.
    fn hook(&self, name: &str) -> Result<String, Box<dyn std::error::Error>> {
        let output = Command::new(self.path("plugin/bin/bcode"))
            .args(["hook", name])
            .env_clear()
            .env("PATH", format!("{}:/usr/bin:/bin", self.path("bin").display()))
            .env("CLAUDE_PLUGIN_DATA", self.path("data"))
            .envs(self.env.iter().copied())
            .stdin(Stdio::null())
            .output()?;
        assert_eq!((Some(0), String::new()), (output.status.code(), stderr(&output)), "{name}");
        if output.stdout.is_empty() {
            return Ok(String::new());
        }
        let answer: serde_json::Value = serde_json::from_slice(&output.stdout)?;
        assert!(stdout(&output).is_ascii());
        Ok(answer
            .get("systemMessage")
            .and_then(serde_json::Value::as_str)
            .ok_or("systemMessage 가 없다")?
            .to_owned())
    }

    /// 뒤에서 새로 받은 다음 세션의 알림. `answer` 는 curl 이 내는 글이고 `None` 이면 curl 이 실패한다.
    fn session(&self, answer: Option<&str>) -> Result<String, Box<dyn std::error::Error>> {
        match answer {
            Some(text) => fs::write(self.path("answer"), text)?,
            None => match fs::remove_file(self.path("answer")) {
                Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            },
        }
        assert_eq!("", self.hook("update-refresh")?);
        self.hook("update-notice")
    }

    fn calls(&self) -> std::io::Result<Vec<String>> {
        match fs::read_to_string(self.path("calls")) {
            Ok(text) => Ok(text.lines().map(str::to_owned).collect()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }

    fn record(&self) -> PathBuf {
        self.path("data/versions/ghingtae@tool-rust-blueprint-bcode")
    }

    fn a_day_passes(&self) -> Check {
        let old = SystemTime::now() - Duration::from_secs(25 * 3600);
        for name in files_under(&self.path("data"))? {
            if name.ends_with("/asked") {
                fs::File::options()
                    .write(true)
                    .open(self.path("data").join(name))?
                    .set_modified(old)?;
            }
        }
        Ok(())
    }
}

#[test]
fn a_newer_version_is_announced_to_the_user() -> Check {
    let said = World::new()?.session(Some(r#"{"version": "99.10.0"}"#))?;
    assert!(said.contains("99.10.0") && said.contains(MINE), "{said}");
    let first = said.find("claude plugin marketplace update blueprint");
    assert!(
        first.is_some() && first < said.find("claude plugin update bcode@blueprint"),
        "{said}"
    );
    Ok(())
}

#[test]
fn the_same_or_an_older_version_says_nothing() -> Check {
    let world = World::new()?;
    for version in [MINE, "0.0.9"] {
        assert_eq!("", world.session(Some(&format!(r#"{{"version": "{version}"}}"#)))?);
        world.a_day_passes()?;
    }
    Ok(())
}

#[test]
fn versions_are_compared_as_numbers() -> Check {
    let world = World::new()?;
    world.manifest(&serde_json::json!({ "version": "0.9.0", "repository": REPOSITORY }))?;
    assert!(world.session(Some(r#"{"version": "0.10.0"}"#))?.contains("0.10.0"));
    Ok(())
}

#[test]
fn an_unreadable_own_version_says_nothing() -> Check {
    for version in [
        serde_json::json!("0.2.4-rc.1"),
        serde_json::Value::Null,
        serde_json::json!("1.0.0\nx"),
    ] {
        let world = World::new()?;
        world.manifest(&serde_json::json!({ "version": version, "repository": REPOSITORY }))?;
        assert_eq!("", world.session(Some(r#"{"version": "99.0.0"}"#))?);
    }
    Ok(())
}

#[test]
fn failures_and_broken_answers_say_nothing() -> Check {
    let world = World::new()?;
    let answers = [
        None,
        Some(""),
        Some("<html>"),
        Some("[]"),
        Some(r#"{"version": 3}"#),
        Some(r#"{"version": "1.0.0\u001b[31m"}"#),
    ];
    for answer in answers {
        assert_eq!("", world.session(answer)?, "{answer:?}");
        assert_eq!(vec!["asked".to_owned()], files_under(&world.record())?, "{answer:?}");
        world.a_day_passes()?;
    }
    Ok(())
}

#[test]
fn the_session_never_waits_for_the_network() -> Check {
    let world = World::new()?;
    assert_eq!("", world.hook("update-notice")?);
    assert!(world.calls()?.is_empty());
    Ok(())
}

#[test]
fn asks_once_a_day_even_when_offline() -> Check {
    let world = World::new()?;
    world.session(None)?;
    world.session(None)?;
    assert_eq!(1, world.calls()?.len());
    world.a_day_passes()?;
    assert!(world.session(Some(r#"{"version": "99.0.0"}"#))?.contains("99.0.0"));
    assert_eq!(2, world.calls()?.len());
    Ok(())
}

#[test]
fn a_later_failure_keeps_the_earlier_answer() -> Check {
    let world = World::new()?;
    world.session(Some(r#"{"version": "99.0.0"}"#))?;
    world.a_day_passes()?;
    assert!(world.session(None)?.contains("99.0.0"));
    Ok(())
}

#[test]
fn other_files_in_the_record_are_ignored() -> Check {
    let world = World::new()?;
    world.session(None)?;
    for name in ["99.0", "v99.0.0", "99.0.0.tmp", ".DS_Store"] {
        fs::write(world.record().join(name), "")?;
    }
    assert_eq!("", world.hook("update-notice")?);
    Ok(())
}

#[test]
fn a_late_older_answer_does_not_replace_a_newer_one() -> Check {
    let world = World::new()?;
    world.session(Some(r#"{"version": "99.1.0"}"#))?;
    world.a_day_passes()?;
    assert!(world.session(Some(r#"{"version": "99.0.0"}"#))?.contains("99.1.0"));
    Ok(())
}

#[test]
fn a_missing_manifest_says_nothing() -> Check {
    let world = World::new()?;
    fs::remove_file(world.path("plugin/.claude-plugin/plugin.json"))?;
    assert_eq!("", world.session(Some(r#"{"version": "99.0.0"}"#))?);
    assert!(world.calls()?.is_empty());
    Ok(())
}

#[test]
fn a_fork_asks_its_own_repository_even_right_after_the_original_failed() -> Check {
    let world = World::new()?;
    world.session(None)?;
    world.manifest(&serde_json::json!({ "version": "0.1.0", "repository": "https://github.com/acme/tool-rust-blueprint-bcode" }))?;
    assert!(world.session(Some(r#"{"version": "0.3.0"}"#))?.contains("0.3.0"));
    let last = world.calls()?.pop().ok_or("curl 을 부르지 않았다")?;
    assert!(last.contains("/acme/tool-rust-blueprint-bcode/stable/"), "{last}");
    Ok(())
}

#[test]
fn asks_with_fixed_arguments_and_without_the_users_curl_settings() -> Check {
    let world = World::new()?;
    world.session(None)?;
    let want = "-q -fsS --proto =https --max-time 10 --max-filesize 65536 \
                https://raw.githubusercontent.com/ghingtae/tool-rust-blueprint-bcode/stable/.claude-plugin/plugin.json";
    assert_eq!(vec![want.to_owned()], world.calls()?);
    Ok(())
}

#[test]
fn respects_the_setting_that_turns_off_extra_traffic() -> Check {
    let mut world = World::new()?;
    world.env = vec![(DISABLE, "1")];
    assert_eq!("", world.session(Some(r#"{"version": "99.0.0"}"#))?);
    assert!(world.calls()?.is_empty());
    Ok(())
}

#[test]
fn a_record_that_cannot_be_written_is_reported_but_does_not_fail_the_session() -> Check {
    let world = World::new()?;
    fs::write(world.path("data"), "")?;
    let output = Command::new(world.path("plugin/bin/bcode"))
        .args(["hook", "update-refresh"])
        .env_clear()
        .env("CLAUDE_PLUGIN_DATA", world.path("data"))
        .output()?;
    assert_eq!(Some(0), output.status.code());
    let said = stderr(&output);
    assert!(
        said.starts_with("bcode: 새 버전을 확인한 결과를 적지 못했다: [Errno 20] Not a directory: '"),
        "{said}"
    );
    Ok(())
}
