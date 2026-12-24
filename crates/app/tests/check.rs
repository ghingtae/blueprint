//! `bcode check` 를 실행 파일로 돌려 종료 코드와 출력을 확인한다.

mod common;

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

/// Swift 앱과 웹이 함께 있는 레포. 웹 폴더는 아직 없다.
fn app_and_web() -> Result<tempfile::TempDir, Box<dyn Error>> {
    let tmp = tempfile::tempdir()?;
    let config = "contexts = [\"ordering\"]\n[[root]]\npath = \"ios\"\nlang = \"swift\"\n[[root]]\npath = \"web\"\nlang = \"typescript\"\n";
    fs::write(tmp.path().join("archcheck.toml"), config)?;
    fs::create_dir_all(tmp.path().join("ios/ordering/domain"))?;
    fs::write(tmp.path().join("ios/ordering/domain/Order.swift"), "import Foundation\n")?;
    Ok(tmp)
}

/// 앱을 빌드하는 곳에는 웹의 소스도 node 도 없을 수 있다.
#[test]
fn one_language_is_checked_without_the_folders_and_tools_of_the_others() -> Check {
    let tmp = app_and_web()?;
    let without_tools = |lang: &str| {
        Command::new(env!("CARGO_BIN_EXE_bcode"))
            .args(["check", "--lang", lang])
            .current_dir(tmp.path())
            .env_clear()
            .output()
    };
    let missing = bcode(tmp.path(), &[])?;
    assert_eq!(Some(1), missing.status.code());
    assert!(stderr(&missing).contains("'web' 폴더가 없다"), "{}", stderr(&missing));
    let output = without_tools("swift")?;
    assert_eq!(Some(0), output.status.code(), "{}", stderr(&output));

    fs::create_dir_all(tmp.path().join("web/ordering/service"))?;
    fs::write(tmp.path().join("web/ordering/service/a.ts"), "export {};\n")?;
    let output = without_tools("swift")?;
    assert_eq!(Some(0), output.status.code(), "{}", stderr(&output));
    let web = without_tools("typescript")?;
    assert_eq!(Some(1), web.status.code());
    assert!(
        stderr(&web).contains("위반 [A01]") && stderr(&web).contains("node 를 찾지 못해"),
        "{}",
        stderr(&web)
    );

    fs::write(tmp.path().join("ios/ordering/domain/Order.swift"), "import UIKit\n")?;
    let output = without_tools("swift")?;
    assert_eq!(Some(1), output.status.code());
    assert!(
        stderr(&output).contains("위반 [A08]") && !stderr(&output).contains("web/"),
        "{}",
        stderr(&output)
    );
    Ok(())
}

/// Gradle 은 Java 와 Kotlin 을 한 번에 검사한다. 레포에 하나만 있어도 된다.
#[test]
fn several_languages_are_checked_together() -> Check {
    let tmp = app_and_web()?;
    fs::write(tmp.path().join("ios/ordering/domain/Order.swift"), "import UIKit\n")?;
    for langs in [
        ["--lang", "swift", "--lang", "java"],
        ["--lang", "java", "--lang", "swift"],
        ["--lang", "swift", "--lang", "swift"],
    ] {
        let output = bcode(tmp.path(), &langs)?;
        assert_eq!(Some(1), output.status.code());
        assert!(stderr(&output).contains("위반 [A08]"), "{langs:?}: {}", stderr(&output));
    }
    let none = bcode(tmp.path(), &["--lang", "kotlin", "--lang", "java"])?;
    assert_eq!(Some(1), none.status.code());
    assert!(
        stderr(&none).contains("lang = \"kotlin\", \"java\" 인 [[root]] 가 없다"),
        "{}",
        stderr(&none)
    );
    Ok(())
}

/// 검사할 것이 없거나 설정이 틀렸으면 통과라고 하지 않는다.
#[test]
fn one_language_does_not_pass_when_there_is_nothing_to_trust() -> Check {
    let tmp = app_and_web()?;
    let none = bcode(tmp.path(), &["--lang", "kotlin"])?;
    assert_eq!(Some(1), none.status.code());
    assert!(stderr(&none).contains("lang = \"kotlin\" 인 [[root]] 가 없다"), "{}", stderr(&none));
    let unknown = bcode(tmp.path(), &["--lang", "cobol"])?;
    assert_eq!(Some(2), unknown.status.code());
    assert!(
        stderr(&unknown).contains("--lang 은 python, typescript, rust, java, kotlin, swift 중 하나다: cobol"),
        "{}",
        stderr(&unknown)
    );
    let missing = bcode(tmp.path(), &["--lang", "typescript"])?;
    assert_eq!(Some(1), missing.status.code());
    assert!(stderr(&missing).contains("'web' 폴더가 없다"), "{}", stderr(&missing));
    let config = tmp.path().join("archcheck.toml");
    let text = fs::read_to_string(&config)?;
    for (broken, said) in [
        (format!("{text}ignore = [\"a\"]\n"), "알 수 없는 키"),
        (text.replace("\"web\"", "\"ios/web\""), "겹친다"),
    ] {
        fs::write(&config, broken)?;
        let output = bcode(tmp.path(), &["--lang", "swift"])?;
        assert_eq!(Some(1), output.status.code());
        assert!(stderr(&output).contains(said), "{}", stderr(&output));
    }
    Ok(())
}

#[test]
fn an_unknown_option_is_a_usage_error() -> Check {
    let output = bcode(&fixture("clean"), &["--ignore", "x"])?;
    assert_eq!(Some(2), output.status.code());
    assert!(stderr(&output).contains("쓰는 법"));
    Ok(())
}

/// TypeScript 는 node 와 typescript 패키지로 읽는다. node 가 없으면 자리만 판정하고, 의존을 검사하지 못했다고 알리며 실패한다.
#[test]
fn without_node_placement_is_still_checked_and_the_gap_is_reported() -> Check {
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
        "위반 [A02] ",
        "위반 1건",
        "archcheck: 일부 파일을 검사하지 못했다. node 를 찾지 못해 TypeScript 파일을 검사할 수 없다. Node.js 를 설치한다\n",
    ] {
        assert!(shown.contains(wanted), "{wanted} 가 없다:\n{shown}");
    }
    assert!(!shown.contains("[A08]"), "{shown}");
    assert_eq!(1, shown.matches("검사하지 못했다").count(), "{shown}");
    assert!(output.stdout.is_empty());
    Ok(())
}

/// typescript 패키지는 bcode 가 놓인 자리, 설정 파일의 폴더, 소스 루트에서 위로 올라가며 찾는다. 어디에도 없으면 실패하고, 서비스에 깔면 읽는다.
#[test]
fn the_typescript_package_is_found_in_the_service_or_reported_missing() -> Check {
    let (tmp, svc) = common::copy_fixture("typescript")?;
    if svc.ancestors().any(|up| up.join("node_modules/typescript").exists()) {
        return Ok(()); // 임시 폴더 위에 typescript 가 깔려 있다
    }
    let elsewhere = tmp.path().join(format!("bcode{}", std::env::consts::EXE_SUFFIX));
    fs::copy(env!("CARGO_BIN_EXE_bcode"), &elsewhere)?;
    let check = || {
        let mut command = Command::new(&elsewhere);
        // HOME 과 NODE_PATH 를 비워 node 가 사용자 폴더의 패키지를 찾지 않게 한다.
        command.arg("check").current_dir(&svc).env_remove("NODE_PATH").env_remove("HOME");
        command.output()
    };
    let output = check()?;
    let shown = stderr(&output);
    assert_eq!(Some(1), output.status.code(), "{shown}");
    assert!(
        shown.contains("archcheck: 일부 파일을 검사하지 못했다. typescript 패키지를 찾지 못해 TypeScript 파일을 검사할 수 없다."),
        "{shown}"
    );
    assert!(shown.contains("위반 1건") && !shown.contains("[A08]"), "{shown}");

    common::copy_dir(&repo().join("node_modules/typescript"), &svc.join("node_modules/typescript"))?;
    let output = check()?;
    let shown = stderr(&output);
    assert!(shown.contains("[A08]") && shown.contains("위반 5건"), "{shown}");
    assert!(!shown.contains("검사하지 못했다"), "{shown}");
    Ok(())
}

/// 파서마다 다르게 읽는 코드도 컴파일러가 읽은 대로 판정한다. `/` 가 정규식인지 나눗셈인지, HTML 주석, JSX 글, 타입 인자, 이스케이프한 이름.
#[test]
fn code_that_parsers_read_differently_is_judged_as_the_compiler_reads_it() -> Check {
    let tmp = service("typescript")?;
    let long = format!("/**\n{} */\nexport const a = 1;\n", " * @param {string} a 설명\n".repeat(1400));
    for (name, text, found) in [
        ("slash.js", "await /require(\"pg\")/g;\n", Some("[A08]")),
        ("html_comment.ts", "const a = 1 <!-- require(\"pg\").a;\n", Some("[A08]")),
        ("let_line_end.js", "if (x) let\ny\n/'/ + require(\"pg\") + /'/g;\n", Some("[A08]")),
        ("jsx_text.tsx", "await 0; await <X> /require(\"pg\")/g // </X>\n", Some("[A08]")),
        ("type_arguments.mts", "require<await[T]>(\"pg\") / 2;\n", Some("[A08]")),
        (
            "empty_catch.js",
            "if (x) let\ny\n/'/ + (() => { try {} catch {} })() + /'/g;\n",
            Some("[L01]"),
        ),
        ("only_tsc_rejects.js", "if (x) let\ny\n/ 2;\n", Some("[A12]")),
        ("new_letter.ts", "export const a\u{1c89} = 1;\n", Some("[A12]")),
        (
            "new_letter_in_jsdoc.js",
            "/** @type {A\u{1c89}} */\nexport const a = 1;\n",
            Some("[A12]"),
        ),
        (
            "surrogate.ts",
            "/** @type {import('pg/\\uD800/x')} */\nexport const a = 1;\n",
            Some("[A12]"),
        ),
        (
            "written_in_text.ts",
            "// const a = require('pg')\n/* import b from 'pg' */\nexport const d = 'try { f() } catch (e) {}';\n",
            None,
        ),
        ("escaped_binding.ts", "export const \\u0061 = 1;\n", None),
        ("long_comment.js", &long, None),
    ] {
        let file = format!("src/ordering/domain/{name}");
        fs::write(tmp.path().join(&file), text)?;
        let output = bcode(tmp.path(), &[&file])?;
        let shown = stderr(&output);
        match found {
            Some(rule) => assert!(
                output.status.code() == Some(1) && shown.matches("위반 [").count() == 1 && shown.contains(rule),
                "{name}: {shown}"
            ),
            None => assert_eq!((Some(0), String::new()), (output.status.code(), shown), "{name}"),
        }
    }
    Ok(())
}

/// 문법 오류와 빈 catch 는 컴파일러가 읽은 그대로다. 오류 문장에는 컴파일러의 버전이 붙는다.
#[test]
fn a_typescript_syntax_error_is_a12_and_an_empty_catch_is_l01() -> Check {
    let tmp = service("typescript")?;
    let domain = tmp.path().join("src/ordering/domain");
    fs::write(domain.join("broken.ts"), "export const a = ;\n")?;
    fs::write(domain.join("swallow.ts"), "export function f() {\n  try { g(); } catch (e) {}\n}\n")?;
    let output = bcode(tmp.path(), &["src/ordering/domain/broken.ts", "src/ordering/domain/swallow.ts"])?;
    let shown = stderr(&output);
    assert_eq!(Some(1), output.status.code(), "{shown}");
    assert!(
        shown.contains("src/ordering/domain/broken.ts:1 구문을 해석하지 못했다: Expression expected. (TypeScript "),
        "{shown}"
    );
    assert!(
        shown.contains("위반 [L01]") && shown.contains("src/ordering/domain/swallow.ts:2 "),
        "{shown}"
    );
    assert!(shown.contains("위반 2건"), "{shown}");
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
    Ok(())
}

/// 컴파일러가 스택을 다 써서 죽는 파일. 그 실행은 실패하고, 파일마다 다시 물어 다른 파일은 판정한다. 통과로 치지 않는다.
#[test]
fn a_file_that_crashes_the_compiler_fails_the_run_and_the_rest_is_still_judged() -> Check {
    let clean = "src/ordering/application/placeOrder.ts";
    let deep = "src/ordering/domain/deep.ts";
    let (_tmp, web) = common::copy_fixture("typescript")?;
    let whole = bcode(&web, &[])?;
    let alone = bcode(&web, &[clean])?;
    let nested = format!("x = {}1{};\n", "(".repeat(200_000), ")".repeat(200_000));
    fs::write(web.join(deep), nested)?;
    let whole_after = bcode(&web, &[])?;
    let alone_after = bcode(&web, &[clean, deep])?;
    // 크래시 파일이 없으면 기존 위반 다섯 건으로 1, 위반 없는 파일만이면 0 이다. 크래시 파일을 더하면 둘 다 1 이다.
    assert_eq!((Some(1), &b""[..]), (whole.status.code(), &whole.stdout[..]), "{}", stderr(&whole));
    // 22차 리뷰 8번. 크래시 전의 출력이 기존 위반 다섯 건(fixture 의 expect.toml)을 정확히 낸다. 비어 있으면 아래 비교가 아무것도 보지 않는다.
    let existing = [
        ("A08", "src/ordering/domain/order.ts:1 "),
        ("A03", "src/ordering/domain/order.ts:2 "),
        ("A05", "src/ordering/adapter/inbound/CheckoutScreen.tsx:4 "),
        ("A07", "src/shared/ui/Button.tsx:1 "),
        ("A02", "src/utils/format.ts "),
    ];
    let before = stderr(&whole);
    let heads: Vec<&str> = before.lines().filter(|l| l.starts_with("위반 [")).collect();
    assert_eq!(existing.len(), heads.len(), "{before}");
    for (rule, place) in existing {
        let found = heads
            .iter()
            .filter(|h| h.starts_with(&format!("위반 [{rule}] ")) && h.contains(&format!(": {place}")))
            .count();
        assert_eq!(1, found, "{rule} {place}\n{before}");
    }
    assert!(before.ends_with("archcheck: 위반 5건\n"), "{before}");
    assert_eq!(
        (Some(0), &b""[..], &b""[..]),
        (alone.status.code(), &alone.stdout[..], &alone.stderr[..])
    );
    let gap = "archcheck: 일부 파일을 검사하지 못했다. TypeScript import 를 읽지 못했다: ".as_bytes();
    for (after, was) in [(&whole_after, &whole.stderr[..]), (&alone_after, &b""[..])] {
        let shown = stderr(after);
        assert_eq!((Some(1), &b""[..]), (after.status.code(), &after.stdout[..]), "{shown}");
        // 전과 같은 stderr 뒤에 안내 한 줄만 붙는다. 그 줄 뒤에는 아무것도 없다.
        let line = after.stderr.strip_prefix(was).unwrap_or_default();
        assert!(line.starts_with(gap), "{shown}");
        let breaks = line.iter().filter(|&&b| b == b'\n').count();
        assert_eq!((1, Some(&b'\n')), (breaks, line.last()), "{shown}");
    }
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
        // APFS 가 그런 이름을 거절할 때 내는 EILSEQ 만 생략한다. 그 밖의 오류는 실패다.
        match fs::write(&file, "import requests\n") {
            Err(e) if cfg!(target_os = "macos") && e.raw_os_error() == Some(92) => return Ok(()),
            written => written?,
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
