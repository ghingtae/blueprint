//! `bcode hook ...` 을 실행 파일로 돌려 종료 코드와 출력을 확인한다. tests/test_hooks.py 의 시나리오마다 대응하는 테스트가 있다(Design/test-mapping.md).

mod common;

use std::fs;
use std::path::Path;
use std::process::Output;

use common::{Check, bcode, committed_clean_repo, copy_fixture, file_event, fixture, hook, hook_with, repo, shell_event, stderr, stdout};

const GUIDE_TO_FIX: &str = "mode 스킬";

/// 링크를 따라가지 않고 그 이름이 있는지 본다. 없다는 답만 없는 것이고 그 밖의 오류는 테스트를 실패시킨다(28차 리뷰 11번).
#[cfg(unix)]
fn is_named(path: &Path) -> std::io::Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn guard(tool: &str, file: &Path) -> std::io::Result<Output> {
    hook("guard", &file_event(tool, file, &fixture("")))
}

fn post_edit(tool: &str, file: &Path) -> std::io::Result<Output> {
    hook("post-edit", &file_event(tool, file, &fixture("")))
}

fn post_bash(repo: &Path) -> std::io::Result<Output> {
    hook("post-bash", &shell_event("Bash", "x", repo))
}

fn blocked_by(output: &Output, rule: &str) {
    let shown = stderr(output);
    assert_eq!(Some(2), output.status.code(), "{shown}");
    assert!(shown.contains(&format!("[{rule}]")), "{rule} 가 없다:\n{shown}");
}

fn silent_pass(output: &Output) {
    assert_eq!(Some(0), output.status.code(), "{}", stderr(output));
    assert_eq!("", stderr(output));
}

#[test]
fn guard_blocks_writing_a_secret_file() -> Check {
    blocked_by(&guard("Write", &fixture("python").join(".env"))?, "A10");
    Ok(())
}

#[test]
fn guard_blocks_reading_a_signing_key() -> Check {
    blocked_by(&guard("Read", &fixture("swift").join("dist.p12"))?, "A10");
    Ok(())
}

#[test]
fn guard_blocks_editing_generated_contract_code() -> Check {
    let generated = fixture("typescript").join("src/ordering/adapter/outbound/generated/types.ts");
    blocked_by(&guard("Edit", &generated)?, "A09");
    Ok(())
}

#[test]
fn guard_blocks_a_generated_edit_when_the_config_is_malformed() -> Check {
    let generated = fixture("config_generated_string").join("src/ordering/adapter/outbound/generated/types.ts");
    blocked_by(&guard("Edit", &generated)?, "A09");
    Ok(())
}

#[test]
fn guard_allows_reading_generated_contract_code() -> Check {
    let generated = fixture("typescript").join("src/ordering/adapter/outbound/generated/types.ts");
    silent_pass(&guard("Read", &generated)?);
    Ok(())
}

#[test]
fn guard_allows_an_ordinary_source_edit() -> Check {
    silent_pass(&guard("Edit", &fixture("python").join("src/ordering/domain/order.py"))?);
    Ok(())
}

#[test]
fn guard_blocks_shell_access_to_secrets() -> Check {
    for command in [
        "cat .env",
        "cat .env.example",
        "cp ios/dist.p12 /tmp/x",
        "grep KEY 'app/keystore.properties'",
        "echo x > .claude/settings.json",
    ] {
        let output = hook("guard", &shell_event("Bash", command, &fixture("")))?;
        blocked_by(&output, "A10");
        assert!(stderr(&output).contains("셸 명령이 보호된 파일을 다룬다"), "{command}");
    }
    Ok(())
}

#[test]
fn guard_allows_ordinary_shell_commands() -> Check {
    for command in ["ls -la", "python3 -m pytest", "git status", "cat env.example"] {
        silent_pass(&hook("guard", &shell_event("Bash", command, &fixture("")))?);
    }
    Ok(())
}

/// Git Bash 가 없는 Windows 에서는 셸 명령이 PowerShell 도구로 온다.
#[test]
fn guard_judges_powershell_commands_too() -> Check {
    for command in [
        "Get-Content .env",
        "gc 'C:\\repo\\app\\keystore.properties'",
        "type .\\ios\\dist.p12",
        // 23차 리뷰 3번. 블록 주석 뒤의 경로는 실행된다.
        "Get-Content <# conf #> .env",
    ] {
        blocked_by(&hook("guard", &shell_event("PowerShell", command, &fixture("")))?, "A10");
    }
    silent_pass(&hook("guard", &shell_event("PowerShell", "Get-ChildItem -Force", &fixture("")))?);
    Ok(())
}

/// Python 판은 낱말 중간의 `#` 뒤를 주석으로 버려 뒤따르는 명령을 보지 못했다.
#[test]
fn guard_reads_past_a_hash_inside_a_word() -> Check {
    blocked_by(&hook("guard", &shell_event("Bash", "echo a#b; cat .env", &fixture("")))?, "A10");
    Ok(())
}

/// 주석 안의 글도 판정한다. 어디가 주석인지를 셸과 다르게 읽으면 그 뒤의 보호 경로를 놓친다(`cat ${x:-;#} .env`).
#[test]
fn guard_judges_the_words_of_a_comment_too() -> Check {
    blocked_by(&hook("guard", &shell_event("Bash", "ls # cat .env", &fixture("")))?, "A10");
    blocked_by(&hook("guard", &shell_event("Bash", "cat ${x:-;#} .env", &fixture("")))?, "A10");
    blocked_by(&hook("guard", &shell_event("PowerShell", "ls # .env", &fixture("")))?, "A10");
    // 24차 리뷰 5번. 주석으로 읽은 글이 실은 실행되는 인자면 따옴표가 섞인 경로도 한 낱말이다.
    for command in [
        "cat ${x:-;#} .e\"nv\"",
        "cat ${x:-;#} .claude/\"settings.json\"",
        "cat ${x:-;#} '.e'n\\v",
    ] {
        blocked_by(&hook("guard", &shell_event("Bash", command, &fixture("")))?, "A10");
    }
    blocked_by(&hook("guard", &shell_event("PowerShell", "gc x;# .e\"nv\"", &fixture("")))?, "A10");
    blocked_by(
        &hook("guard", &shell_event("Bash", "cat ${x:-;#} \"a\nb\" .e\"nv\"", &fixture("")))?,
        "A10",
    );
    silent_pass(&hook("guard", &shell_event("Bash", "ls # list the folder", &fixture("")))?);
    Ok(())
}

#[test]
fn guard_folds_case_so_a_capitalised_name_does_not_slip_through() -> Check {
    blocked_by(&hook("guard", &shell_event("Bash", "cat .ENV", &fixture("")))?, "A10");
    blocked_by(&guard("Read", &fixture("swift").join("Dist.P12"))?, "A10");
    Ok(())
}

#[test]
fn guard_blocks_when_it_cannot_read_the_event() -> Check {
    for broken in ["", "{", "[1]x", r#"{"tool_name":"Read","tool_input":{"file_path":3}}"#] {
        let output = hook_with(bcode(), "guard", broken.as_bytes())?;
        assert_eq!(Some(2), output.status.code(), "{broken:?}");
        assert!(stderr(&output).contains("이 도구 호출을 막는다"), "{broken:?}");
    }
    Ok(())
}

/// 4차 리뷰 6번. JSON 이기는 하지만 훅 이벤트의 꼴이 아닌 입력은 판정하지 못한 것이다. 조용히 통과시키지 않는다.
#[test]
fn hooks_refuse_json_that_is_not_shaped_like_an_event() -> Check {
    let not_objects = ["null", "[]", "\"cat .env\"", "7"];
    let wrong_fields = [
        r#"{"tool_name":"Bash","tool_input":"cat .env"}"#,
        r#"{"tool_name":"Read","tool_input":[".env"]}"#,
        r#"{"tool_name":["Bash"],"tool_input":{"command":"cat .env"}}"#,
    ];
    for name in ["guard", "post-edit", "post-bash", "session-start"] {
        for event in not_objects {
            let output = hook_with(bcode(), name, event.as_bytes())?;
            assert_eq!(Some(2), output.status.code(), "{name} {event}: {}", stderr(&output));
            assert!(
                stderr(&output).contains("훅 이벤트를 읽지 못했다"),
                "{name} {event}: {}",
                stderr(&output)
            );
        }
    }
    for name in ["guard", "post-edit"] {
        for event in wrong_fields {
            let output = hook_with(bcode(), name, event.as_bytes())?;
            assert_eq!(Some(2), output.status.code(), "{name} {event}: {}", stderr(&output));
            assert!(
                stderr(&output).contains("훅 이벤트를 읽지 못했다"),
                "{name} {event}: {}",
                stderr(&output)
            );
        }
    }
    silent_pass(&hook_with(bcode(), "guard", br#"{"tool_name":"Bash","tool_input":null}"#)?);
    Ok(())
}

#[test]
fn guard_passes_a_tool_call_that_names_no_file() -> Check {
    let event = serde_json::json!({ "tool_name": "Grep", "cwd": fixture(""), "tool_input": { "pattern": ".env" } });
    silent_pass(&hook("guard", &event)?);
    Ok(())
}

#[test]
fn guard_resolves_a_relative_path_from_the_event_cwd() -> Check {
    let event = serde_json::json!({ "tool_name": "Read", "cwd": fixture("python"), "tool_input": { "file_path": "config/.env.local" } });
    blocked_by(&hook("guard", &event)?, "A10");
    let notebook = serde_json::json!({ "tool_name": "NotebookEdit", "cwd": fixture("typescript"), "tool_input": { "notebook_path": "src/ordering/adapter/outbound/generated/types.ts" } });
    blocked_by(&hook("guard", &notebook)?, "A09");
    Ok(())
}

#[cfg(unix)]
mod links {
    use std::os::unix::fs::symlink;

    use super::*;

    /// 23차 리뷰 2번. git 은 폴더를 열지 못하면 경고만 남기고 그 안의 파일을 뺀 목록을 0 으로 돌려준다(파일 디스크립터 부족, 권한).
    /// 경고를 남긴 목록은 믿지 않고 레포 전체를 검사한다.
    #[test]
    fn post_bash_checks_the_whole_repo_when_git_warns_about_its_list() -> Check {
        use std::os::unix::fs::PermissionsExt;
        let (_tmp, repo) = committed_clean_repo()?;
        fs::write(repo.join("src/ordering/domain/new.py"), "import pymongo\n")?;
        let bin = tempfile::tempdir()?;
        let fake_git = bin.path().join("git");
        let script = "#!/bin/sh\ncase \"$*\" in\n*ls-files*) echo \"warning: could not open directory 'src/': Too many open files\" >&2 ;;\nesac\nexit 0\n";
        fs::write(&fake_git, script)?;
        fs::set_permissions(&fake_git, fs::Permissions::from_mode(0o755))?;
        let mut command = bcode();
        command.env("PATH", bin.path());
        let output = hook_with(command, "post-bash", shell_event("Bash", "x", &repo).to_string().as_bytes())?;
        blocked_by(&output, "A08");
        Ok(())
    }

    /// 4차 리뷰 7번. stdin 을 읽지 못했다고 알리려던 stderr 도 닫혀 있으면 패닉으로 101 이 나왔다. 훅의 종료 코드는 2 여야 한다.
    #[test]
    fn a_hook_still_exits_two_when_stdin_cannot_be_read_and_stderr_is_closed() -> Check {
        for name in ["guard", "session-start", "post-edit", "post-bash"] {
            let (reader, writer) = std::io::pipe()?;
            drop(reader);
            let status = bcode()
                .args(["hook", name])
                .stdin(fs::File::open(fixture(""))?)
                .stdout(std::process::Stdio::null())
                .stderr(writer)
                .status()?;
            assert_eq!(Some(2), status.code(), "{name}");
        }
        let (reader, writer) = std::io::pipe()?;
        drop(reader);
        let unknown = bcode()
            .args(["hook", "nope"])
            .stdin(std::process::Stdio::null())
            .stderr(writer)
            .status()?;
        assert_eq!(Some(2), unknown.code(), "쓰는 법을 쓰지 못해도 종료 코드는 남는다");
        Ok(())
    }

    #[test]
    fn a_link_to_a_secret_file_is_blocked() -> Check {
        let (_tmp, svc) = copy_fixture("python")?;
        fs::write(svc.join(".env"), "X=1\n")?;
        symlink(".env", svc.join("notes.txt"))?;
        blocked_by(&hook("guard", &file_event("Read", &svc.join("notes.txt"), &svc))?, "A10");
        Ok(())
    }

    /// 대상이 아직 없어도 그 링크에 쓰면 보호 파일이 생긴다.
    #[test]
    fn a_link_to_a_secret_file_that_does_not_exist_yet_is_blocked() -> Check {
        let (_tmp, svc) = copy_fixture("python")?;
        symlink(".env", svc.join("notes.txt"))?;
        blocked_by(&hook("guard", &file_event("Write", &svc.join("notes.txt"), &svc))?, "A10");
        Ok(())
    }

    #[test]
    fn editing_generated_code_through_a_link_is_blocked() -> Check {
        let (_tmp, svc) = copy_fixture("typescript")?;
        let link = svc.join("src/ordering/adapter/outbound/model.ts");
        symlink("generated/types.ts", &link)?;
        blocked_by(&hook("guard", &file_event("Edit", &link, &svc))?, "A09");
        Ok(())
    }

    #[test]
    fn editing_through_a_link_checks_the_file_it_points_to() -> Check {
        let (_tmp, svc) = copy_fixture("python")?;
        let link = svc.join("src/ordering/infrastructure/db.py");
        symlink("../domain/order.py", &link)?;
        blocked_by(&hook("post-edit", &file_event("Edit", &link, &svc))?, "A08");
        Ok(())
    }

    #[test]
    fn a_file_and_a_link_to_it_report_each_violation_once() -> Check {
        let (_tmp, svc) = copy_fixture("python")?;
        let order = svc.join("src/ordering/domain/order.py");
        let link = svc.join("src/ordering/domain/notes.txt");
        symlink("order.py", &link)?;
        let count = |files: &[&Path]| -> std::io::Result<usize> {
            let output = bcode().arg("check").args(files).current_dir(&svc).output()?;
            Ok(stderr(&output).matches("위반 [A").count())
        };
        let alone = count(&[&order])?;
        assert!(alone > 0);
        assert_eq!(alone, count(&[&order, &link])?);
        Ok(())
    }

    #[test]
    fn a_broken_config_can_be_fixed_through_its_real_file() -> Check {
        let (_tmp, svc) = copy_fixture("config_generated_string")?;
        fs::rename(svc.join("archcheck.toml"), svc.join("service.toml"))?;
        symlink("service.toml", svc.join("archcheck.toml"))?;
        silent_pass(&hook("guard", &file_event("Edit", &svc.join("service.toml"), &svc))?);
        silent_pass(&hook("guard", &file_event("Edit", &svc.join("archcheck.toml"), &svc))?);
        blocked_by(&hook("guard", &file_event("Edit", &svc.join("src/a.ts"), &svc))?, "A09");
        Ok(())
    }

    /// 27차 리뷰 2번. 대소문자를 구분하지 않는 볼륨에서 대상 없는 링크 `AUTO.ts` 를 `auto.ts` 로 가리킨다.
    /// Python 판은 요청한 이름 `auto.ts` 로 판정해 막았다. 폴더에 적힌 이름 `AUTO.ts` 만 보면 `[!A]*.ts` 가 풀린다.
    #[test]
    fn a_dangling_link_asked_in_another_case_is_judged_by_the_asked_name_too() -> Check {
        let tmp = tempfile::tempdir()?;
        fs::write(tmp.path().join("archcheck.toml"), "generated = [\"[!A]*.ts\"]\n")?;
        symlink("missing.txt", tmp.path().join("AUTO.ts"))?;
        if !is_named(&tmp.path().join("auto.ts"))? {
            return Ok(()); // 대소문자를 구분하는 파일시스템
        }
        blocked_by(
            &hook("guard", &file_event("Write", &tmp.path().join("auto.ts"), tmp.path()))?,
            "A09",
        );
        Ok(())
    }

    /// 28차 리뷰 1번. Unix 에서 `\` 는 파일 이름의 글자다. 구분자로 바꾸면 `[!/]` 가 풀린다. Python 판은 A09 로 막는다(CPython 3.15.0 에서 확인).
    #[test]
    fn a_backslash_in_a_file_name_is_not_read_as_a_separator() -> Check {
        let tmp = tempfile::tempdir()?;
        fs::write(tmp.path().join("archcheck.toml"), "generated = [\"src/[!/]file.ts\"]\n")?;
        fs::create_dir(tmp.path().join("src"))?;
        let named = tmp.path().join("src/\\file.ts");
        blocked_by(&hook("guard", &file_event("Write", &named, tmp.path()))?, "A09");
        Ok(())
    }

    /// 28차 리뷰 10번. `notes.txt` 가 가리키는 `.env` 가 자신을 가리킨다. Python 3.15 는 대상 표기 `.env` 로 A10 을 낸다.
    #[test]
    fn a_link_to_a_looping_link_is_judged_by_the_looping_name() -> Check {
        let tmp = tempfile::tempdir()?;
        symlink(".env", tmp.path().join(".env"))?;
        symlink(".env", tmp.path().join("notes.txt"))?;
        blocked_by(
            &hook("guard", &file_event("Write", &tmp.path().join("notes.txt"), tmp.path()))?,
            "A10",
        );
        Ok(())
    }

    #[test]
    fn a_shell_made_link_is_checked_where_it_sits_and_a_loop_does_not_stop_the_check() -> Check {
        let (_tmp, repo) = committed_clean_repo()?;
        let infra = repo.join("src/ordering/infrastructure");
        fs::create_dir_all(&infra)?;
        fs::write(infra.join("mongo.py"), "import pymongo\n")?;
        symlink("../infrastructure/mongo.py", repo.join("src/ordering/domain/db.py"))?;
        symlink("loop.py", repo.join("src/ordering/domain/loop.py"))?;
        let output = post_bash(&repo)?;
        blocked_by(&output, "A08");
        assert!(stderr(&output).contains("domain/db.py"), "{}", stderr(&output));
        assert!(
            !stderr(&output).contains("검사하지 못했다"),
            "순환 링크는 건너뛴다:\n{}",
            stderr(&output)
        );
        Ok(())
    }
}

#[test]
fn post_edit_reports_a_violation_back_to_claude() -> Check {
    let output = post_edit("Edit", &fixture("python").join("src/ordering/domain/order.py"))?;
    blocked_by(&output, "A08");
    assert!(stderr(&output).contains(GUIDE_TO_FIX));
    assert!(stdout(&output).is_empty());
    Ok(())
}

#[test]
fn post_edit_reports_a_violation_when_the_path_is_typed_in_another_case() -> Check {
    let upper = repo().join("TESTS/fixtures/python/src/ordering/application/place_order.py");
    if !upper.try_exists()? {
        return Ok(()); // 대소문자를 구분하는 파일시스템
    }
    blocked_by(&post_edit("Edit", &upper)?, "A04");
    Ok(())
}

#[test]
fn post_edit_survives_another_unicode_normalization_of_the_path() -> Check {
    let tmp = tempfile::tempdir()?;
    let (nfc, nfd) = (
        "\u{c0c8}\u{c11c}\u{be44}\u{c2a4}",
        "\u{1109}\u{1162}\u{1109}\u{1165}\u{1107}\u{1175}\u{1109}\u{1173}",
    );
    common::copy_dir(&fixture("python"), &tmp.path().join(nfc))?;
    let other = tmp.path().join(nfd);
    if !other.try_exists()? {
        return Ok(()); // 유니코드 정규화를 구분하는 파일시스템
    }
    let file = other.join("src/ordering/application/place_order.py");
    blocked_by(&hook("post-edit", &file_event("Edit", &file, &other))?, "A04");
    Ok(())
}

/// node 가 없으면 TypeScript 파일의 의존을 검사하지 못한다. 조용히 통과시키지 않고 Claude 에게 알린다.
#[test]
fn post_edit_reports_that_a_typescript_file_went_unchecked_without_node() -> Check {
    let empty = tempfile::tempdir()?;
    let mut command = bcode();
    command.env_clear().env("PATH", empty.path());
    let event = file_event("Edit", &fixture("typescript").join("src/ordering/domain/order.ts"), &fixture(""));
    let output = hook_with(command, "post-edit", event.to_string().as_bytes())?;
    assert_eq!(Some(2), output.status.code());
    assert_eq!(
        "bcode: 일부 파일을 검사하지 못했다. node 를 찾지 못해 TypeScript 파일을 검사할 수 없다. Node.js 를 설치한다. 이 사실을 사용자에게 알린다.\n",
        stderr(&output)
    );
    Ok(())
}

#[test]
fn post_edit_reports_a_typescript_violation_through_the_compiler() -> Check {
    let output = post_edit("Edit", &fixture("typescript").join("src/ordering/domain/order.ts"))?;
    blocked_by(&output, "A08");
    blocked_by(&output, "A03");
    Ok(())
}

#[test]
fn post_edit_passes_a_clean_file_silently() -> Check {
    silent_pass(&post_edit("Write", &fixture("clean").join("src/ordering/domain/order.py"))?);
    Ok(())
}

#[test]
fn post_edit_ignores_a_file_outside_any_service() -> Check {
    let tmp = tempfile::tempdir()?;
    let lone = tmp.path().join("ordering/domain/order.py");
    fs::create_dir_all(tmp.path().join("ordering/domain"))?;
    fs::write(&lone, "import requests\n")?;
    if lone.ancestors().any(|up| up.join("archcheck.toml").is_file()) {
        return Ok(()); // 임시 폴더 위에 archcheck.toml 이 있다
    }
    silent_pass(&hook("post-edit", &file_event("Write", &lone, tmp.path()))?);
    Ok(())
}

#[test]
fn post_edit_ignores_a_file_outside_every_root_of_a_service() -> Check {
    silent_pass(&post_edit("Write", &repo().join("tests/test_hooks.py"))?);
    Ok(())
}

#[test]
fn post_edit_ignores_a_file_that_is_gone() -> Check {
    silent_pass(&post_edit("Edit", &fixture("python").join("src/ordering/domain/gone.py"))?);
    Ok(())
}

#[test]
fn post_edit_reports_an_exception_added_to_the_config() -> Check {
    let output = post_edit("Edit", &fixture("config_exception").join("archcheck.toml"))?;
    blocked_by(&output, "A11");
    Ok(())
}

#[test]
fn post_bash_catches_a_violation_written_through_the_shell() -> Check {
    let (_tmp, repo) = committed_clean_repo()?;
    silent_pass(&post_bash(&repo)?);
    fs::write(repo.join("src/ordering/domain/order.py"), "import pymongo\n")?;
    let output = post_bash(&repo)?;
    blocked_by(&output, "A08");
    assert!(stderr(&output).contains("셸 명령으로 바뀐 파일에서"), "{}", stderr(&output));
    Ok(())
}

/// 바뀐 파일만 본다. 커밋된 위반은 이 훅의 일이 아니다(CI 가 본다).
#[test]
fn post_bash_checks_only_what_changed_and_reads_names_git_would_quote() -> Check {
    let (_tmp, repo) = committed_clean_repo()?;
    fs::write(repo.join("src/ordering/domain/old.py"), "import pymongo\n")?;
    common::git(&repo, &["add", "-A"])?;
    common::git(&repo, &["commit", "-qm", "위반을 커밋한다"])?;
    silent_pass(&post_bash(&repo)?);
    fs::write(repo.join("src/ordering/domain/주문.py"), "import requests\n")?;
    let output = post_bash(&repo)?;
    blocked_by(&output, "A08");
    let shown = stderr(&output);
    assert!(shown.contains("주문.py") && !shown.contains("old.py"), "{shown}");
    Ok(())
}

/// 서비스가 git 레포의 하위 폴더에 있어도 그 안과 밖의 바뀐 파일을 제자리에서 찾는다.
#[test]
fn post_bash_finds_changes_when_the_service_sits_below_the_git_top() -> Check {
    let tmp = tempfile::tempdir()?;
    let service = tmp.path().join("services/api");
    common::copy_dir(&fixture("clean"), &service)?;
    fs::write(tmp.path().join("README.md"), "모노레포\n")?;
    common::git(tmp.path(), &["init", "-q"])?;
    common::git(tmp.path(), &["add", "-A"])?;
    common::git(tmp.path(), &["commit", "-qm", "init"])?;
    fs::write(tmp.path().join("README.md"), "서비스 밖의 변경\n")?;
    silent_pass(&post_bash(&service)?);
    fs::write(service.join("src/ordering/domain/order.py"), "import pymongo\n")?;
    fs::write(service.join("src/ordering/domain/new.py"), "import requests\n")?;
    let output = post_bash(&service.join("src"))?;
    blocked_by(&output, "A08");
    let shown = stderr(&output);
    assert!(
        shown.contains("src/ordering/domain/order.py:1") && shown.contains("src/ordering/domain/new.py:1"),
        "{shown}"
    );
    Ok(())
}

/// 4차 리뷰 8번. git 의 diff.relative 가 켜져 있으면 diff 가 하위 폴더 기준 이름을 준다. 최상위 기준으로 읽어 엉뚱한 경로를 검사했다.
#[test]
fn post_bash_finds_tracked_changes_when_git_is_set_to_print_relative_names() -> Check {
    let tmp = tempfile::tempdir()?;
    let service = tmp.path().join("services/api");
    common::copy_dir(&fixture("clean"), &service)?;
    common::git(tmp.path(), &["init", "-q"])?;
    common::git(tmp.path(), &["config", "diff.relative", "true"])?;
    common::git(tmp.path(), &["add", "-A"])?;
    common::git(tmp.path(), &["commit", "-qm", "init"])?;
    fs::write(service.join("src/ordering/domain/order.py"), "import pymongo\n")?;
    let output = post_bash(&service)?;
    blocked_by(&output, "A08");
    assert!(stderr(&output).contains("src/ordering/domain/order.py:1"), "{}", stderr(&output));
    Ok(())
}

#[test]
fn post_bash_checks_a_new_repo_that_has_no_commit_yet() -> Check {
    let (_tmp, repo) = copy_fixture("clean")?;
    common::git(&repo, &["init", "-q"])?;
    fs::write(repo.join("src/ordering/domain/order.py"), "import pymongo\n")?;
    common::git(&repo, &["add", "-A"])?;
    blocked_by(&post_bash(&repo)?, "A08");
    Ok(())
}

#[test]
fn post_bash_checks_the_whole_repo_when_git_is_missing() -> Check {
    let (_tmp, repo) = committed_clean_repo()?;
    fs::write(repo.join("src/ordering/domain/old.py"), "import pymongo\n")?;
    common::git(&repo, &["add", "-A"])?;
    common::git(&repo, &["commit", "-qm", "위반을 커밋한다"])?;
    let empty = tempfile::tempdir()?;
    let mut command = bcode();
    command.env("PATH", empty.path());
    let output = hook_with(command, "post-bash", shell_event("Bash", "x", &repo).to_string().as_bytes())?;
    blocked_by(&output, "A08");
    Ok(())
}

#[test]
fn post_bash_reports_a_broken_config() -> Check {
    blocked_by(&post_bash(&fixture("config_exception"))?, "A11");
    Ok(())
}

#[test]
fn session_start_gives_guidance_only_inside_a_service() -> Check {
    let inside = hook("session-start", &serde_json::json!({ "cwd": fixture("clean") }))?;
    assert_eq!(Some(0), inside.status.code());
    let shown = stdout(&inside);
    assert!(shown.contains("mode 스킬"), "{shown}");
    // Windows 의 canonicalize 는 `\\?\` 접두사를 붙여 글자로 견줄 수 없다.
    #[cfg(unix)]
    {
        let rules = repo().join("rules/rules.toml").canonicalize()?;
        assert!(shown.trim_end().ends_with(&format!("규칙 원천: {}", rules.display())), "{shown}");
    }
    assert!(shown.trim_end().ends_with("rules.toml"), "{shown}");

    let tmp = tempfile::tempdir()?;
    let top = tmp.path().ancestors().last().unwrap_or(tmp.path());
    let outside = hook("session-start", &serde_json::json!({ "cwd": top }))?;
    assert_eq!(Some(0), outside.status.code());
    assert_eq!("", stdout(&outside));
    Ok(())
}

#[test]
fn every_message_points_at_mode_only_inside_a_service_and_is_never_blocked() -> Check {
    let inside = hook("prompt", &serde_json::json!({ "cwd": fixture("clean") }))?;
    assert_eq!(Some(0), inside.status.code());
    assert!(stdout(&inside).contains("bcode:mode"), "{}", stdout(&inside));

    let tmp = tempfile::tempdir()?;
    let top = tmp.path().ancestors().last().unwrap_or(tmp.path());
    let outside = hook("prompt", &serde_json::json!({ "cwd": top }))?;
    assert_eq!((Some(0), String::new()), (outside.status.code(), stdout(&outside)));

    for broken in ["", "{", "[]"] {
        let output = hook_with(bcode(), "prompt", broken.as_bytes())?;
        assert_eq!(Some(1), output.status.code(), "{broken}: {}", stderr(&output));
    }
    Ok(())
}

#[test]
fn an_unknown_hook_name_is_a_usage_error() -> Check {
    let output = hook_with(bcode(), "pre-commit", b"{}")?;
    assert_eq!(Some(2), output.status.code());
    assert!(stderr(&output).contains("쓰는 법"));
    Ok(())
}

#[test]
fn a_structure_hook_reports_an_event_it_cannot_read() -> Check {
    let output = hook_with(bcode(), "post-edit", b"{")?;
    assert_eq!(Some(2), output.status.code());
    assert!(stderr(&output).contains("훅 이벤트를 읽지 못했다"));
    Ok(())
}

fn asks(output: &Output) -> Check {
    assert_eq!(Some(0), output.status.code(), "{}", stderr(output));
    let answer: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let said = |key: &str| {
        answer
            .pointer(&format!("/hookSpecificOutput/{key}"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
    };
    assert_eq!("ask", said("permissionDecision"));
    assert!(said("permissionDecisionReason").contains("[A13]"));
    Ok(())
}

#[test]
fn guard_asks_a_person_before_the_structure_settings_change() -> Check {
    asks(&guard("Edit", &fixture("clean").join("archcheck.toml"))?)?;
    asks(&guard("Write", &fixture("clean").join(".github/workflows/arch.yml"))?)?;
    asks(&hook("guard", &shell_event("Bash", "echo x > archcheck.toml", &fixture("clean")))?)?;
    let both = hook("guard", &shell_event("Bash", "cat .env > archcheck.toml", &fixture("clean")))?;
    blocked_by(&both, "A10");
    assert!(both.stdout.is_empty(), "막은 호출은 묻지 않는다");
    Ok(())
}

#[test]
fn a_shell_outside_the_repo_is_asked_about_a_file_inside_it() -> Check {
    let lone = tempfile::tempdir()?;
    let command = format!("rm '{}'", fixture("clean").join("archcheck.toml").display());
    asks(&hook("guard", &shell_event("Bash", &command, lone.path()))?)
}

/// 볼 수 없는 자리는 레포 안이 아니라고 본다. 죽거나 묻지 않는다.
#[test]
fn a_path_that_cannot_be_looked_at_does_not_break_the_guard() -> Check {
    let lone = tempfile::tempdir()?;
    for folder in ["a".repeat(300), "a/".repeat(3000), "\0".to_owned()] {
        let output = hook("guard", &shell_event("Bash", &format!("rm {folder}/package.json"), lone.path()))?;
        assert_eq!(
            (Some(0), String::new(), String::new()),
            (output.status.code(), stdout(&output), stderr(&output))
        );
    }
    Ok(())
}

/// 레포 밖의 파일이어도 레포에서 부른 명령이면 묻는다.
#[test]
fn guard_asks_from_a_governed_repo_about_a_file_outside_it() -> Check {
    let lone = tempfile::tempdir()?;
    let command = format!("rm {}/package.json", lone.path().display());
    let output = hook("guard", &shell_event("Bash", &command, &fixture("clean")))?;
    assert!(stdout(&output).contains("\"ask\""), "{}", stdout(&output));
    Ok(())
}

#[test]
fn guard_does_not_ask_when_reading_or_outside_a_governed_repo() -> Check {
    let lone = tempfile::tempdir()?;
    for output in [
        guard("Read", &fixture("clean").join("archcheck.toml"))?,
        hook("guard", &shell_event("Bash", "cat archcheck.toml", &fixture("clean")))?,
        guard("Write", &lone.path().join("package.json"))?,
        guard("Write", &lone.path().join("archcheck.toml"))?,
        hook("guard", &shell_event("Bash", "rm package.json", lone.path()))?,
    ] {
        assert_eq!(Some(0), output.status.code(), "{}", stderr(&output));
        assert!(output.stdout.is_empty(), "{}", stdout(&output));
    }
    Ok(())
}
