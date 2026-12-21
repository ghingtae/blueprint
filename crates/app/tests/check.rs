//! `bcode check` 를 실행 파일로 돌려 종료 코드와 출력을 확인한다.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

type Check = Result<(), Box<dyn Error>>;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(name: &str) -> PathBuf {
    repo().join("tests/fixtures").join(name)
}

fn bcode(cwd: &Path, args: &[&str]) -> std::io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_bcode"))
        .arg("check")
        .args(args)
        .current_dir(cwd)
        .output()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// 컨텍스트 ordering 하나와 Python 루트 src 를 가진 임시 레포.
fn service(lang: &str) -> Result<tempfile::TempDir, Box<dyn Error>> {
    let tmp = tempfile::tempdir()?;
    fs::write(
        tmp.path().join("archcheck.toml"),
        format!("contexts = [\"ordering\"]\n[[root]]\npath = \"src\"\nlang = \"{lang}\"\n"),
    )?;
    fs::create_dir_all(tmp.path().join("src/ordering/domain"))?;
    Ok(tmp)
}

#[test]
fn a_clean_repo_exits_zero_and_says_so_on_stdout() -> Check {
    let output = bcode(&fixture("clean"), &[])?;
    assert_eq!(Some(0), output.status.code(), "{}", stderr(&output));
    assert_eq!("archcheck: 위반 없음\n", String::from_utf8_lossy(&output.stdout));
    assert!(output.stderr.is_empty());
    Ok(())
}

#[test]
fn a_violation_exits_one_and_explains_the_fix() -> Check {
    let output = bcode(&fixture("python"), &[])?;
    let shown = stderr(&output);
    assert_eq!(Some(1), output.status.code());
    assert!(
        shown.contains("위반 [A08]") && shown.contains("고치는 법:") && shown.contains("근거: 1편"),
        "{shown}"
    );
    assert!(shown.ends_with("archcheck: 위반 11건\n"), "{shown}");
    assert!(output.stdout.is_empty());
    Ok(())
}

#[test]
fn an_exception_list_in_the_config_is_rejected() -> Check {
    let output = bcode(&fixture("config_exception"), &[])?;
    assert_eq!(Some(1), output.status.code());
    assert!(stderr(&output).starts_with("위반 [A11]"));
    Ok(())
}

#[test]
fn file_mode_checks_only_the_given_file_and_prints_nothing_when_it_passes() -> Check {
    let output = bcode(&fixture("python"), &["src/ordering/application/place_order.py"])?;
    let shown = stderr(&output);
    assert_eq!(Some(1), output.status.code());
    assert!(shown.contains("[A04]") && !shown.contains("[A08]"), "{shown}");
    let passing = bcode(&fixture("python"), &["src/app/main.py", "src/gone.py", "README.md"])?;
    assert_eq!(Some(0), passing.status.code(), "{}", stderr(&passing));
    assert!(
        passing.stdout.is_empty() && passing.stderr.is_empty(),
        "지워진 파일과 검사 대상이 아닌 파일은 건너뛴다"
    );
    Ok(())
}

#[test]
fn a_config_can_be_named_from_another_folder() -> Check {
    let config = fixture("python").join("archcheck.toml");
    let output = bcode(&repo().join("tests"), &["--config", &config.to_string_lossy()])?;
    assert_eq!(Some(1), output.status.code());
    assert!(stderr(&output).contains("위반 11건"));
    Ok(())
}

#[test]
fn a_missing_config_exits_three() -> Check {
    let tmp = tempfile::tempdir()?;
    let output = bcode(tmp.path(), &[])?;
    assert_eq!(Some(3), output.status.code(), "{}", stderr(&output));
    Ok(())
}

#[test]
fn an_unknown_option_is_a_usage_error() -> Check {
    let output = bcode(&fixture("clean"), &["--ignore", "x"])?;
    assert_eq!(Some(2), output.status.code());
    assert!(stderr(&output).contains("쓰는 법"));
    Ok(())
}

/// Python 판은 Node 가 없으면 TypeScript 의 import 를 검사하지 못했다. Rust 판은 Node 없이 검사한다.
#[test]
fn typescript_imports_are_checked_without_node_on_the_path() -> Check {
    let empty = tempfile::tempdir()?;
    let output = Command::new(env!("CARGO_BIN_EXE_bcode"))
        .arg("check")
        .current_dir(fixture("typescript"))
        .env_clear()
        .env("PATH", empty.path())
        .output()?;
    let shown = stderr(&output);
    assert_eq!(Some(1), output.status.code());
    for wanted in [
        "위반 [A08] ",
        "src/ordering/domain/order.ts:1",
        "src/ordering/domain/order.ts:2",
        "[A05]",
        "[A07]",
        "[A02]",
        "위반 5건",
    ] {
        assert!(shown.contains(wanted), "{wanted} 가 없다:\n{shown}");
    }
    assert!(!shown.contains("검사하지 못했다"), "{shown}");
    Ok(())
}

#[test]
fn bcode_passes_its_own_check() -> Check {
    let output = bcode(&repo(), &[])?;
    assert_eq!(Some(0), output.status.code(), "{}", stderr(&output));
    assert_eq!("archcheck: 위반 없음\n", String::from_utf8_lossy(&output.stdout));
    Ok(())
}

#[test]
fn brackets_two_hundred_thousand_deep_are_refused_as_a12_and_the_run_goes_on() -> Check {
    let tmp = service("python")?;
    let nested = format!("x = {}1{}\n", "(".repeat(200_000), ")".repeat(200_000));
    fs::write(tmp.path().join("src/ordering/domain/deep.py"), &nested)?;
    fs::write(tmp.path().join("src/ordering/domain/other.py"), "import requests\n")?;
    let output = bcode(tmp.path(), &[])?;
    let shown = stderr(&output);
    assert_eq!(Some(1), output.status.code(), "{shown}");
    assert!(
        shown.contains("위반 [A12]") && shown.contains("src/ordering/domain/deep.py:1 구문을 해석하지 못했다: 괄호가 200겹 넘게"),
        "{shown}"
    );
    assert!(
        shown.contains("src/ordering/domain/other.py:1") && shown.contains("위반 2건"),
        "다른 파일의 위반이 남아야 한다:\n{shown}"
    );

    let web = service("typescript")?;
    fs::write(web.path().join("src/ordering/domain/deep.ts"), nested.replace('\n', ";\n"))?;
    let output = bcode(web.path(), &[])?;
    let shown = stderr(&output);
    assert_eq!(Some(1), output.status.code(), "{shown}");
    assert!(
        shown.contains("src/ordering/domain/deep.ts:1 구문을 해석하지 못했다: 괄호가 1000겹 넘게"),
        "{shown}"
    );
    Ok(())
}

#[test]
fn a_chain_a_million_deep_does_not_kill_the_process() -> Check {
    let tmp = service("python")?;
    fs::write(
        tmp.path().join("src/ordering/domain/chain.py"),
        format!("x = {}y\n", "not ".repeat(1_000_000)),
    )?;
    let output = bcode(tmp.path(), &[])?;
    assert_eq!(Some(0), output.status.code(), "{}", stderr(&output));

    let web = service("typescript")?;
    fs::write(
        web.path().join("src/ordering/domain/chain.ts"),
        format!("export const x = {}y;\n", "!".repeat(1_000_000)),
    )?;
    let output = bcode(web.path(), &[])?;
    assert_eq!(Some(0), output.status.code(), "{}", stderr(&output));
    Ok(())
}

#[cfg(unix)]
mod on_unix {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    #[test]
    fn a_file_and_a_link_to_it_report_each_violation_once() -> Check {
        let tmp = service("python")?;
        let real = tmp.path().join("src/ordering/domain/order.py");
        fs::write(&real, "import requests\n")?;
        symlink(&real, tmp.path().join("src/ordering/domain/alias.py"))?;
        let both = bcode(
            tmp.path(),
            &[
                "src/ordering/domain/order.py",
                "src/ordering/domain/order.py",
                "src/ordering/domain/alias.py",
            ],
        )?;
        let shown = stderr(&both);
        assert!(
            shown.contains("order.py:1") && shown.contains("alias.py:1") && shown.contains("위반 2건"),
            "{shown}"
        );
        Ok(())
    }

    /// 3차 리뷰 7번. UTF-8 이 아닌 이름의 파일도 검사한다. 전체 검사와 파일 지정 검사가 둘 다 위반을 낸다.
    /// macOS 의 APFS 는 그런 이름을 만들지 못한다. 그때는 확인할 것이 없다(이름 판정은 structure-application 의 단위 테스트가 본다).
    #[test]
    fn a_file_whose_name_is_not_utf8_is_checked() -> Check {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let tmp = service("python")?;
        let name = OsStr::from_bytes(b"order\xff.py");
        let file = tmp.path().join("src/ordering/domain").join(name);
        if fs::write(&file, "import requests\n").is_err() {
            return Ok(());
        }
        let whole = bcode(tmp.path(), &[])?;
        assert_eq!(Some(1), whole.status.code(), "{}", stderr(&whole));
        assert!(stderr(&whole).contains("위반 [A08]"), "{}", stderr(&whole));
        let one = Command::new(env!("CARGO_BIN_EXE_bcode"))
            .arg("check")
            .arg(&file)
            .current_dir(tmp.path())
            .output()?;
        assert_eq!(Some(1), one.status.code(), "{}", stderr(&one));
        assert!(stderr(&one).contains("위반 [A08]"), "{}", stderr(&one));
        Ok(())
    }

    /// 3차 리뷰 13번(기각). 자기 자신을 가리키는 링크는 없는 파일이다. 파일로 지정해도 전체 검사처럼 건너뛴다.
    #[test]
    fn a_link_loop_named_as_a_file_is_skipped_like_in_a_whole_check() -> Check {
        let tmp = service("python")?;
        let domain = tmp.path().join("src/ordering/domain");
        symlink("loop.py", domain.join("loop.py"))?;
        symlink("b.py", domain.join("a.py"))?;
        symlink("a.py", domain.join("b.py"))?;
        for args in [&["src/ordering/domain/loop.py", "src/ordering/domain/a.py"][..], &[]] {
            let output = bcode(tmp.path(), args)?;
            assert_eq!(Some(0), output.status.code(), "{args:?}: {}", stderr(&output));
            assert!(output.stderr.is_empty(), "{}", stderr(&output));
        }
        Ok(())
    }

    /// 읽지 못한 폴더를 조용히 건너뛰면 검사가 거짓으로 통과한다.
    #[test]
    fn a_folder_that_cannot_be_read_fails_the_run() -> Check {
        let tmp = service("python")?;
        let locked = tmp.path().join("src/ordering/domain/locked");
        fs::create_dir(&locked)?;
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000))?;
        let readable_anyway = fs::read_dir(&locked).is_ok();
        let output = bcode(tmp.path(), &[]);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755))?;
        let output = output?;
        if readable_anyway {
            return Ok(()); // root 로 돌면 권한 검사가 없다
        }
        assert_eq!(Some(1), output.status.code());
        assert!(
            stderr(&output).contains("archcheck: 일부 파일을 검사하지 못했다."),
            "{}",
            stderr(&output)
        );
        assert!(output.stdout.is_empty());
        Ok(())
    }
}
