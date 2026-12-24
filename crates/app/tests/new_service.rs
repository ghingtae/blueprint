//! `bcode new-service` 를 실행 파일로 돌려 종료 코드, 출력, 만든 파일을 확인한다.

mod common;

use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::Output;

use common::{Check, bcode, files_under, stderr, stdout};

const ARGS: &[&str] = &[
    "--name",
    "demo",
    "--summary",
    "시험 서비스",
    "--lang",
    "typescript",
    "--root",
    "src",
    "--context",
    "ordering=주문",
    "--alias",
    "@/=",
    "--org",
    "acme",
];

fn new_service(dir: &Path, args: &[&str]) -> std::io::Result<Output> {
    bcode().arg("new-service").arg(dir).args(args).output()
}

/// `ARGS` 에서 `option` 의 값을 바꾼 것.
fn with(option: &str, value: &'static str) -> Vec<&'static str> {
    let mut args = ARGS.to_vec();
    match args.iter().position(|arg| *arg == option) {
        Some(at) => {
            if let Some(slot) = args.get_mut(at + 1) {
                *slot = value;
            }
        }
        None => args.extend([leak(option), value]),
    }
    args
}

fn leak(text: &str) -> &'static str {
    Box::leak(text.to_owned().into_boxed_str())
}

fn is_empty(dir: &Path) -> std::io::Result<bool> {
    Ok(fs::read_dir(dir)?.next().is_none())
}

#[test]
fn a_new_repo_passes_the_structure_check_before_any_code_exists() -> Check {
    let tmp = tempfile::tempdir()?;
    let output = new_service(tmp.path(), ARGS)?;
    assert_eq!(Some(0), output.status.code(), "{}", stderr(&output));
    assert!(stdout(&output).contains("위반 없음"), "{}", stdout(&output));
    assert_eq!(
        vec![".github/workflows/arch.yml", "CLAUDE.md", "archcheck.toml", "src/.gitkeep"],
        files_under(tmp.path())?,
        "권한 파일은 사람이 옵션을 줄 때만 만든다"
    );
    assert!(fs::read_to_string(tmp.path().join(".github/workflows/arch.yml"))?.contains("uses: acme/tool-rust-blueprint-bcode/"));
    let guide = fs::read_to_string(tmp.path().join("CLAUDE.md"))?;
    assert!(guide.contains("`ordering`: 주문"));
    let template = fs::read_to_string(common::repo().join("templates/CLAUDE.md"))?;
    let rule = template
        .split_once("## 폴더 이름\n")
        .and_then(|(_, rest)| rest.split_once("\n\n## "))
        .map(|(rule, _)| format!("\n\n## 폴더 이름\n{rule}\n\n## 명령\n"));
    assert!(rule.is_some_and(|rule| guide.contains(&rule)), "{guide}");
    let shown = stdout(&output);
    let made = format!("만듦 {}", tmp.path().join("archcheck.toml").display());
    assert!(shown.starts_with(&made), "{shown}");
    assert!(
        shown.contains("남은 일: .claude/settings.json 은 보호 파일이라 사람이 만든다."),
        "{shown}"
    );
    Ok(())
}

#[test]
fn writes_claude_settings_only_when_asked() -> Check {
    let tmp = tempfile::tempdir()?;
    let mut args = ARGS.to_vec();
    args.push("--with-claude-settings");
    let output = new_service(tmp.path(), &args)?;
    assert_eq!(Some(0), output.status.code(), "{}", stderr(&output));
    let data: serde_json::Value = serde_json::from_str(&fs::read_to_string(tmp.path().join(".claude/settings.json"))?)?;
    assert_eq!(
        Some("acme/tool-rust-blueprint-bcode"),
        data.pointer("/extraKnownMarketplaces/blueprint/source/repo")
            .and_then(|v| v.as_str())
    );
    assert_eq!(
        Some(true),
        data.pointer("/enabledPlugins/bcode@blueprint").and_then(serde_json::Value::as_bool)
    );
    assert!(!stdout(&output).contains("남은 일"));
    Ok(())
}

#[test]
fn a_rerun_with_claude_settings_adds_only_the_settings_file() -> Check {
    let tmp = tempfile::tempdir()?;
    assert_eq!(Some(0), new_service(tmp.path(), ARGS)?.status.code());
    let mut args = ARGS.to_vec();
    args.push("--with-claude-settings");
    let output = new_service(tmp.path(), &args)?;
    assert_eq!(Some(0), output.status.code(), "{}", stderr(&output));
    assert!(tmp.path().join(".claude/settings.json").is_file());
    assert_eq!(1, stdout(&output).matches("만듦 ").count(), "{}", stdout(&output));
    Ok(())
}

#[test]
fn a_rerun_with_the_same_inputs_creates_nothing_and_still_passes() -> Check {
    let tmp = tempfile::tempdir()?;
    assert_eq!(Some(0), new_service(tmp.path(), ARGS)?.status.code());
    let before = files_under(tmp.path())?;
    let output = new_service(tmp.path(), ARGS)?;
    assert_eq!(Some(0), output.status.code(), "{}", stderr(&output));
    assert!(!stdout(&output).contains("만듦 "));
    assert_eq!(before, files_under(tmp.path())?);
    Ok(())
}

#[test]
fn a_rerun_with_different_inputs_changes_nothing() -> Check {
    let tmp = tempfile::tempdir()?;
    assert_eq!(Some(0), new_service(tmp.path(), ARGS)?.status.code());
    let before = fs::read_to_string(tmp.path().join("CLAUDE.md"))?;
    let mut args = with("--summary", "다른 설명");
    args.push("--with-claude-settings");
    let output = new_service(tmp.path(), &args)?;
    assert_eq!(Some(1), output.status.code());
    assert!(stderr(&output).contains("내용이 다른 파일이 이미 있어 아무것도 만들지 않았다: CLAUDE.md"));
    assert_eq!(before, fs::read_to_string(tmp.path().join("CLAUDE.md"))?);
    assert!(!tmp.path().join(".claude/settings.json").exists());
    Ok(())
}

#[test]
fn unsafe_inputs_are_rejected_without_writing_anything() -> Check {
    for (option, value) in [
        ("--root", "../shared"),
        ("--root", "/abs/src"),
        ("--root", "src\\test"),
        ("--harness-ref", "v1\"x"),
        ("--org", "a/b"),
        ("--generated", "../x/**"),
    ] {
        let tmp = tempfile::tempdir()?;
        let output = new_service(tmp.path(), &with(option, value))?;
        assert_eq!(Some(1), output.status.code(), "{option} {value}: {}", stdout(&output));
        assert!(stderr(&output).starts_with("new_service: "), "{}", stderr(&output));
        assert!(is_empty(tmp.path())?, "{option} {value}");
    }
    Ok(())
}

#[test]
fn text_that_is_not_utf8_leaves_nothing_behind() -> Check {
    #[cfg(unix)]
    let broken: OsString = std::os::unix::ffi::OsStringExt::from_vec(vec![0xff]);
    #[cfg(windows)]
    let broken: OsString = std::os::windows::ffi::OsStringExt::from_wide(&[0xd800]);
    let tmp = tempfile::tempdir()?;
    let mut command = bcode();
    command.arg("new-service").arg(tmp.path());
    for arg in ARGS {
        if *arg == "시험 서비스" {
            command.arg(&broken);
        } else {
            command.arg(arg);
        }
    }
    let output = command.output()?;
    assert_eq!(Some(1), output.status.code(), "{}", stderr(&output));
    assert!(stderr(&output).contains("UTF-8 로 쓸 수 없는 문자가 있어 아무것도 만들지 않았다"));
    assert!(is_empty(tmp.path())?);
    Ok(())
}

/// `.github` 자리에 파일이 있으면 워크플로 폴더를 만들지 못한다. 만들기 전에 알 수 있어 아무것도 만들지 않는다.
#[test]
fn a_file_that_fails_midway_leaves_nothing_behind() -> Check {
    let tmp = tempfile::tempdir()?;
    fs::write(tmp.path().join(".github"), "폴더가 아니다")?;
    let output = new_service(tmp.path(), ARGS)?;
    assert_eq!(Some(1), output.status.code(), "{}", stdout(&output));
    assert!(
        stderr(&output).contains("파일을 만들지 못해 이번에 만든 파일을 지웠다"),
        "{}",
        stderr(&output)
    );
    assert_eq!(vec![".github"], files_under(tmp.path())?);
    assert!(!tmp.path().join("src").exists(), "이번에 만든 폴더도 지운다");
    Ok(())
}

/// 만든 뒤의 구조 검사가 위반을 찾으면 만든 파일을 남긴다. 고칠 것은 기존 소스이고 그것을 보여 주는 것이 방금 만든 설정이다.
#[test]
fn a_failing_structure_check_after_creation_keeps_the_files() -> Check {
    let tmp = tempfile::tempdir()?;
    fs::create_dir_all(tmp.path().join("src/ordering/domain"))?;
    fs::write(
        tmp.path().join("src/ordering/domain/order.ts"),
        "import express from \"express\";\n",
    )?;
    let output = new_service(tmp.path(), ARGS)?;
    assert_eq!(Some(1), output.status.code(), "{}", stdout(&output));
    assert!(
        stderr(&output).contains("위반 [A08]") && stderr(&output).contains("archcheck: 위반 1건"),
        "{}",
        stderr(&output)
    );
    assert_eq!(4, stdout(&output).matches("만듦 ").count());
    for kept in ["archcheck.toml", "CLAUDE.md", ".github/workflows/arch.yml", "src/.gitkeep"] {
        assert!(tmp.path().join(kept).is_file(), "{kept}");
    }
    Ok(())
}

/// Python 판은 `--org` 를 꼭 받았다. Rust 판은 주지 않으면 blueprint 가 공개된 조직을 쓴다.
#[test]
fn the_github_org_defaults_to_the_public_home_of_blueprint() -> Check {
    let tmp = tempfile::tempdir()?;
    let args: Vec<&str> = ARGS.iter().copied().take_while(|arg| *arg != "--org").collect();
    let output = new_service(tmp.path(), &args)?;
    assert_eq!(Some(0), output.status.code(), "{}", stderr(&output));
    let workflow = fs::read_to_string(tmp.path().join(".github/workflows/arch.yml"))?;
    assert!(workflow.contains("uses: ghingtae/tool-rust-blueprint-bcode/"), "{workflow}");
    Ok(())
}

#[test]
fn the_harness_version_defaults_to_the_one_in_the_template() -> Check {
    let template = fs::read_to_string(common::repo().join("templates/arch.yml"))?;
    let tmp = tempfile::tempdir()?;
    assert_eq!(Some(0), new_service(tmp.path(), ARGS)?.status.code());
    let expected = template.replace("<조직>", "acme");
    assert_eq!(expected, fs::read_to_string(tmp.path().join(".github/workflows/arch.yml"))?);
    let pinned = tempfile::tempdir()?;
    assert_eq!(Some(0), new_service(pinned.path(), &with("--harness-ref", "v9.9.9"))?.status.code());
    let workflow = fs::read_to_string(pinned.path().join(".github/workflows/arch.yml"))?;
    assert!(
        workflow.contains("arch.yml@v9.9.9") && workflow.contains("harness_ref: v9.9.9"),
        "{workflow}"
    );
    Ok(())
}

#[test]
fn a_missing_required_option_is_a_usage_error_and_writes_nothing() -> Check {
    for dropped in ["--name", "--summary", "--lang", "--root", "--context"] {
        let tmp = tempfile::tempdir()?;
        let at = ARGS.iter().position(|arg| *arg == dropped).ok_or("없는 옵션")?;
        let args: Vec<&str> = ARGS
            .iter()
            .copied()
            .enumerate()
            .filter(|(i, _)| *i != at && *i != at + 1)
            .map(|(_, a)| a)
            .collect();
        let output = new_service(tmp.path(), &args)?;
        assert_eq!(Some(2), output.status.code(), "{dropped}");
        assert!(stderr(&output).contains("쓰는 법"), "{dropped}");
        assert!(is_empty(tmp.path())?, "{dropped}");
    }
    Ok(())
}

#[test]
fn never_overwrites_an_existing_repo() -> Check {
    let tmp = tempfile::tempdir()?;
    fs::write(tmp.path().join("CLAUDE.md"), "기존 내용")?;
    let output = new_service(tmp.path(), ARGS)?;
    assert_eq!(Some(1), output.status.code());
    assert_eq!("기존 내용", fs::read_to_string(tmp.path().join("CLAUDE.md"))?);
    assert!(!tmp.path().join("archcheck.toml").exists());
    Ok(())
}

#[test]
fn rejects_a_context_name_that_breaks_the_naming_rule() -> Check {
    let tmp = tempfile::tempdir()?;
    let args = [
        "--name",
        "x",
        "--summary",
        "x",
        "--lang",
        "python",
        "--root",
        "src",
        "--context",
        "Ordering",
        "--org",
        "acme",
    ];
    let output = new_service(tmp.path(), &args)?;
    assert_eq!(Some(1), output.status.code());
    assert!(
        stderr(&output).starts_with("new_service: 설정이 규칙에 맞지 않는다: "),
        "{}",
        stderr(&output)
    );
    assert!(!tmp.path().join("archcheck.toml").exists());
    Ok(())
}

#[test]
fn a_python_version_the_checker_does_not_support_is_rejected() -> Check {
    let tmp = tempfile::tempdir()?;
    let args = [
        "--name",
        "x",
        "--summary",
        "x",
        "--lang",
        "python",
        "--root",
        "src",
        "--context",
        "ordering",
        "--python",
        "3.99",
    ];
    let output = new_service(tmp.path(), &args)?;
    assert_eq!(Some(1), output.status.code());
    assert!(is_empty(tmp.path())?);
    Ok(())
}

fn with_root(root: &str) -> [&str; 12] {
    [
        "--name",
        "x",
        "--summary",
        "x",
        "--lang",
        "python",
        "--root",
        root,
        "--context",
        "ordering",
        "--org",
        "acme",
    ]
}

/// 28차 리뷰 6번. 빈 조각이나 `.` 이 든 `--root` 는 받는 입력이다. 한 번에 끝나고 다시 돌려도 같다.
#[test]
fn a_root_written_with_a_trailing_slash_or_a_dot_is_created_in_one_run() -> Check {
    for (root, keep) in [("src/", "src/.gitkeep"), ("app/./src", "app/src/.gitkeep")] {
        let tmp = tempfile::tempdir()?;
        let first = new_service(tmp.path(), &with_root(root))?;
        assert_eq!(Some(0), first.status.code(), "{root}: {}", stderr(&first));
        assert!(tmp.path().join(keep).is_file(), "{root}: 첫 실행에서 만든다");
        let made = files_under(tmp.path())?;
        let again = new_service(tmp.path(), &with_root(root))?;
        assert_eq!(Some(0), again.status.code(), "{root}: {}", stderr(&again));
        assert_eq!(made, files_under(tmp.path())?, "{root}: 다시 돌리면 새로 만드는 파일이 없다");
    }
    Ok(())
}

/// 28차 리뷰 7번. 만들 파일의 자리를 소스 루트로 주면 아무것도 만들지 않고 거절한다.
#[test]
fn a_root_that_sits_on_a_file_to_create_leaves_the_folder_empty() -> Check {
    for root in ["archcheck.toml", "CLAUDE.md"] {
        let tmp = tempfile::tempdir()?;
        let output = new_service(tmp.path(), &with_root(root))?;
        assert_eq!(Some(1), output.status.code(), "{root}");
        assert!(stderr(&output).contains("한 자리를 다툰다"), "{root}: {}", stderr(&output));
        assert!(is_empty(tmp.path())?, "{root}");
    }
    Ok(())
}

/// Next.js 레포는 처음부터 `src/proxy.ts` 를 둘 수 있다. 모르는 프레임워크나 다른 언어에 적은 것은 만들기 전에 막는다.
#[test]
fn a_next_repo_is_told_apart_from_other_webs() -> Check {
    let tmp = tempfile::tempdir()?;
    for (args, code) in [(with("--framework", "vue"), 1), (with("--framework", "next"), 0)] {
        let output = new_service(tmp.path(), &args)?;
        assert_eq!(Some(code), output.status.code(), "{}", stderr(&output));
        assert_eq!(code != 0, is_empty(tmp.path())?);
    }
    fs::write(tmp.path().join("src/proxy.ts"), "export function proxy() {}\n")?;
    let checked = bcode().arg("check").current_dir(tmp.path()).output()?;
    assert_eq!(Some(0), checked.status.code(), "{}", stderr(&checked));

    let mut args = with("--framework", "next");
    args.extend(["--lang", "rust"]);
    let other = tempfile::tempdir()?;
    let output = new_service(other.path(), &args)?;
    assert_eq!(Some(1), output.status.code());
    assert!(stderr(&output).contains("framework 는 TypeScript 루트에만"), "{}", stderr(&output));
    assert!(is_empty(other.path())?);
    Ok(())
}
