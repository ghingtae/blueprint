//! `bcode hook merge-gate` 와 `bcode review-verdict` 를 실행 파일로 돌린다.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{Check, bcode, hook_with, shell_event, stderr, stdout};

/// bcode 를 쓰는 레포, 쓰지 않는 레포, 레포가 아닌 폴더.
struct Folders {
    _tmp: tempfile::TempDir,
    used: PathBuf,
    unused: PathBuf,
    outside: PathBuf,
}

fn folders() -> Result<Folders, std::io::Error> {
    let tmp = tempfile::tempdir()?;
    let [used, unused, outside] = ["내 레포", "남의 레포", "다른 곳"].map(|name| tmp.path().join(name));
    for folder in [&used.join(".git"), &unused.join(".git"), &outside] {
        fs::create_dir_all(folder)?;
    }
    fs::write(used.join("archcheck.toml"), "")?;
    Ok(Folders {
        _tmp: tmp,
        used,
        unused,
        outside,
    })
}

/// 물으면 `true`. 언제나 0 으로 끝나고 stderr 는 비어 있다.
fn answer(stdin: &[u8]) -> Result<bool, Box<dyn std::error::Error>> {
    let output = hook_with(bcode(), "merge-gate", stdin)?;
    assert_eq!((Some(0), String::new()), (output.status.code(), stderr(&output)));
    let said = stdout(&output);
    if said.is_empty() {
        return Ok(false);
    }
    let answer: serde_json::Value = serde_json::from_str(&said)?;
    assert_eq!(
        Some("ask"),
        answer.pointer("/hookSpecificOutput/permissionDecision").and_then(|v| v.as_str())
    );
    Ok(true)
}

fn asked(command: &str, cwd: &Path) -> Result<bool, Box<dyn std::error::Error>> {
    answer(shell_event("Bash", command, cwd).to_string().as_bytes())
}

#[test]
fn a_merge_around_the_records_is_asked() -> Check {
    let folders = folders()?;
    for command in [
        "gh pr merge",
        "gh  pr  merge 7 --squash",
        "git fetch && gh pr merge 7",
        "GH_PAGER= gh pr merge 7",
        "if true; then gh pr merge 7; fi",
        "time gh pr merge 7",
        "timeout 120 gh pr merge 7",
        "! gh pr merge 7",
        "sudo env A=1 gh pr merge 7",
        "eval \"gh pr merge 7\"",
        "gh pr merge 7 --body \"$(cat <<'EOF'\n그대로 합친다\nEOF\n)\"",
        "echo 'gh pr merge 1' | sh",
        "watch -n 5 'gh pr merge 1'",
        "cd -- . && gh pr merge 7",
        "cd .. && gh pr merge 7",
        "git -C . log; gh pr merge 7",
        "gh\tpr\tmerge 7",
        "gh pr \\\n  merge 7",
        "gh 'pr' merge 7",
        "gh -R o/r pr merge 7",
        "gh pr -R o/r merge 7",
        "set -e\ngh pr merge 7",
        "bash -c 'gh pr merge 7'",
        "/opt/homebrew/bin/gh pr merge 7",
        "\\gh pr merge 7",
        "$(which gh) pr merge 7",
        "echo \"$(gh pr merge 7)\"",
        "bash <<'EOF'\ngh pr merge 7\nEOF",
        "cat <<'EOF'\n글\nEOF\ngh pr merge 7",
        "cat <<EOF | sh\ngh pr merge 1\nEOF",
        "sh -s -- a <<EOF\ngh pr merge 1\nEOF",
        "python3 -c \"import os; os.system('gh pr merge 1')\"",
        "sh <<< 'gh pr merge 1'",
        "bash <(echo 'gh pr merge 1')",
        "alias m='gh pr merge'; m 1",
        "gh pr merge>out.txt",
        "gh pr m'erge' 1",
        "gh api -X PUT repos/o/r/pulls/$N/merge",
        "gh api graphql -f query='mutation { mergePullRequest(input: {}) { clientMutationId } }'",
    ] {
        assert!(asked(command, &folders.used)?, "{command:?}");
    }
    Ok(())
}

#[test]
fn a_command_that_may_concern_another_repo_is_asked() -> Check {
    let folders = folders()?;
    let used = folders.used.display();
    for command in [
        format!("cd '{used}' && gh pr merge 7"),
        format!("cd {} && gh pr merge 7", used.to_string().replace(' ', "\\ ")),
        "cd $REPO && gh pr merge 7".to_owned(),
        "cd ~nouser_zz && gh pr merge 1".to_owned(),
        "cd no-such && gh pr merge 1".to_owned(),
        "gh api graphql -f query='mutation { mergePullRequest }'".to_owned(),
        "env -C $BCODE gh pr merge 1".to_owned(),
        "gh pr merge 7 -R o/r".to_owned(),
        "GH_REPO=o/r gh pr merge 7".to_owned(),
        "gh pr merge https://github.com/o/r/pull/7".to_owned(),
    ] {
        assert!(asked(&command, &folders.outside)?, "{command:?}");
    }
    Ok(())
}

#[test]
fn other_commands_and_other_repos_are_left_alone() -> Check {
    let folders = folders()?;
    for command in [
        "ls",
        "sh scripts/evidence.sh saw 'gh pr merge 를 막았다' '물었다'",
        "git merge main",
        "gh pr view 7 --json mergeCommit",
        "gh pr list; git merge x",
        "grep -rn \"gh pr merge\" Docs",
        "git commit -m \"gh pr merge 앞에서 묻는다\"",
        "gh pr create --title \"pr merge gate\" --body x",
        "sh /x/scripts/evidence.sh merge 7 --merge",
        "echo \"a; gh pr merge 7\"",
        "python3 - <<'EOF'\nprint('gh pr merge 를 적은 글')\nEOF",
        "bash tests/run.sh; git commit -m 'gh pr merge 를 막는다'",
        "git commit -m \"$(cat <<'EOF'\n제목\n\ngh pr merge 를 바로 쓰면 묻는다\nEOF\n)\"",
        "cat > Docs/merge.md <<'EOF'\n```bash\ngh pr merge 7 --merge\n```\nEOF",
    ] {
        assert!(!asked(command, &folders.used)?, "{command:?}");
    }
    for command in [
        "gh pr merge 7",
        "gh pr merge 7 --body 'cd 를 고쳤다. -R 도'",
        "cd . && gh pr merge 7",
    ] {
        assert!(!asked(command, &folders.unused)?, "{command:?}");
    }
    Ok(())
}

#[test]
fn an_unreadable_event_is_asked_only_when_it_mentions_gh() -> Check {
    for event in ["gh", "{\"tool_input\": \"gh\"}", "{\"tool_input\": {\"command\": [\"gh\"]}}"] {
        assert!(answer(event.as_bytes())?, "{event}");
    }
    for event in ["", "not json", "{\"tool_input\": {\"command\": \"ls\"}}"] {
        assert!(!answer(event.as_bytes())?, "{event}");
    }
    Ok(())
}

#[test]
fn long_commands_are_judged_within_a_second() -> Check {
    let folders = folders()?;
    let long = |piece: &str| piece.repeat(300_000 / piece.chars().count());
    let commands = [
        format!("echo '<<a ' {}", "<<a ".repeat(5000)),
        format!("gh pr merge\n{}{}", "<<a ".repeat(5000), "\n".repeat(280_000)),
        format!("{}\n{}a", "<<a ".repeat(5000), long("x\n")),
        long("gh -a "),
        long("a/gh -a "),
        long("x/sh -a "),
        long("gh api x "),
        long("\"\\\""),
        long("sh <<< 'gh' "),
        long("cd . ; "),
        long("cd a/.. ; "),
        long("가나다 "),
        format!("gh pr {} merge", long("-a b ")),
    ];
    for command in commands {
        // `gh` 가 없으면 읽지 않고 끝난다. 병합으로 읽히게 끝에 붙여 전부 읽게 한다.
        let command = format!("{command}\ngh pr merge");
        // 다른 빌드가 함께 돌면 한 번은 몇 초씩 밀린다. 느린 코드는 몇 번을 돌려도 느리므로 가장 빠른 것으로 판정한다.
        let mut took = Duration::MAX;
        for _ in 0..3 {
            let started = Instant::now();
            asked(&command, &folders.used)?;
            took = took.min(started.elapsed());
            if took < Duration::from_secs(1) {
                break;
            }
        }
        println!("{took:?} {}", command.chars().take(30).collect::<String>().escape_debug());
        assert!(
            took < Duration::from_secs(1),
            "{took:?}: {}",
            command.chars().take(40).collect::<String>()
        );
    }
    Ok(())
}

fn verdict(report: &[u8]) -> Result<Option<i32>, std::io::Error> {
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("report");
    fs::write(&file, report)?;
    let output = bcode().arg("review-verdict").arg(&file).output()?;
    assert_eq!((String::new(), String::new()), (stdout(&output), stderr(&output)));
    Ok(output.status.code())
}

#[test]
fn only_a_clear_pass_passes() -> Check {
    for report in [
        "머지해도 된다고 보기 어렵다\n고치고 머지\n",
        "결함이 둘 있다\n\n머지해도 된다고 보기 어렵다\n",
        "결론: \"머지해도 된다\" 가 아니라 \"고치고 머지\" 다.\n",
        "\"merge_ready\": true 를 찾는다\n\n고치고 머지\n",
        "{\"merge_ready\": false, \"why\": \"\\\"merge_ready\\\": true\"}",
        "{ \"merge_ready\": true 를 찾는다\n\n고치고 머지\n",
        "{\"merge_ready\": 1}",
        "",
        "\u{feff}머지해도 된다",
        "머지해도\u{a0}된다",
        "머지해도 된다\n\0\n",
        "머지해도 된다\n\u{3000}\n",
        "머지해도 된다!",
        "> 머지해도 된다",
        "고치고\r머지해도 된다",
        "{\"merge_ready\": \"true\"}",
        "{\"merge_ready\": true} x",
        "\u{a0}{\"merge_ready\": true}",
        "\u{c}{\"merge_ready\": true}",
        "\u{feff}{}",
        "{\"merge_ready\": true, \"merge_ready\": false}",
    ] {
        assert_eq!(Some(1), verdict(report.as_bytes())?, "{report:?}");
    }
    for report in [
        "결함이 없다\n\n머지해도 된다\n",
        "**머지해도 된다**\n\n",
        "머지해도 된다.",
        "머지 해도 . * 된다",
        "머지해도 된다\r\n\r\n",
        "{\"merge_ready\": false, \"merge_ready\": true}",
        "머지해도 된다\n\u{b}\u{c}\n",
        " \n\t{\"merge_ready\": true}\n",
        "{\"merge_ready\": true, \"findings\": []}",
    ] {
        assert_eq!(Some(0), verdict(report.as_bytes())?, "{report:?}");
    }
    // 판정은 마지막 줄만 본다. 그 앞에 UTF-8 이 아닌 글이 있어도 된다.
    assert_eq!(Some(0), verdict(&[&b"\xff\n"[..], "머지해도 된다\n".as_bytes()].concat())?);
    // 통과한다는 줄 뒤에 UTF-8 이 아닌 글이 있으면 그 줄이 마지막이 아니다.
    for tail in [&b"\xff\n"[..], b"\xff\n\xeb\xa8\xb8\n"] {
        let report = ["머지해도 된다\n".as_bytes(), tail].concat();
        assert_eq!(Some(1), verdict(&report)?, "{report:?}");
    }
    Ok(())
}

#[test]
fn a_wrong_call_is_2_and_a_missing_report_is_1() -> Check {
    for args in [&[][..], &["a", "b"][..]] {
        assert_eq!(
            Some(2),
            bcode().arg("review-verdict").args(args).output()?.status.code(),
            "{args:?}"
        );
    }
    let missing = bcode().args(["review-verdict", "no-such-report"]).output()?;
    assert_eq!(Some(1), missing.status.code());
    Ok(())
}
