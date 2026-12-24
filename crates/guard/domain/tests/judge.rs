//! 보호 판정. 값만 넣는다.

use core_types::{LOCKED_PATHS, PROTECTED_PATHS, RuleId};
use guard_domain::{Access, Dialect, Generated, Spelling, Target, ToolCall, judge, locked_files, locked_words};

fn file(access: Access, rel: &str, generated: Generated) -> ToolCall {
    ToolCall::File {
        access,
        targets: vec![Target {
            spellings: vec![spelled(rel, generated)],
        }],
    }
}

fn spelled(rel: &str, generated: Generated) -> Spelling {
    Spelling {
        rel: rel.to_owned(),
        full: format!("/repo/{rel}"),
        generated,
    }
}

fn rules(call: &ToolCall) -> Vec<RuleId> {
    judge(call, PROTECTED_PATHS).into_iter().map(|v| v.rule).collect()
}

fn shell(dialect: Dialect, command: &str) -> Vec<String> {
    let call = ToolCall::Shell {
        dialect,
        command: command.to_owned(),
    };
    judge(&call, PROTECTED_PATHS).into_iter().map(|v| v.file.to_string()).collect()
}

#[test]
fn a_protected_file_is_blocked_for_reading_and_editing() {
    for rel in [
        ".env",
        "ios/dist.p12",
        "app/.env.local",
        ".claude/settings.json",
        "keystore.properties",
    ] {
        for access in [Access::Read, Access::Edit] {
            assert_eq!(vec![RuleId::A10], rules(&file(access, rel, Generated::NoConfig)), "{rel}");
        }
    }
    assert!(rules(&file(Access::Edit, "src/env.example", Generated::NoConfig)).is_empty());
}

#[test]
fn the_full_path_is_matched_when_the_relative_one_hides_the_folder() {
    let call = ToolCall::File {
        access: Access::Read,
        targets: vec![Target {
            spellings: vec![Spelling {
                rel: "settings.json".to_owned(),
                full: "/home/me/.claude/settings.json".to_owned(),
                generated: Generated::NoConfig,
            }],
        }],
    };
    assert_eq!(vec![RuleId::A10], rules(&call));
}

#[test]
fn generated_code_is_blocked_for_editing_only() {
    let generated = || Generated::Known(vec!["src/*/adapter/outbound/generated/**".to_owned()]);
    let rel = "src/ordering/adapter/outbound/generated/types.ts";
    assert_eq!(vec![RuleId::A09], rules(&file(Access::Edit, rel, generated())));
    assert!(rules(&file(Access::Read, rel, generated())).is_empty());
    assert!(rules(&file(Access::Edit, "src/ordering/domain/order.ts", generated())).is_empty());
}

#[test]
fn an_unreadable_config_blocks_every_edit_but_its_own() {
    let unreadable = |target_is_the_config| Generated::Unreadable { target_is_the_config };
    assert_eq!(vec![RuleId::A09], rules(&file(Access::Edit, "src/a.ts", unreadable(false))));
    assert!(rules(&file(Access::Edit, "archcheck.toml", unreadable(true))).is_empty());
    assert!(rules(&file(Access::Read, "src/a.ts", unreadable(false))).is_empty());
}

#[test]
fn either_end_of_a_link_blocks() {
    let end = |rel: &str| Target {
        spellings: vec![spelled(rel, Generated::NoConfig)],
    };
    let call = ToolCall::File {
        access: Access::Read,
        targets: vec![end("notes.txt"), end(".env")],
    };
    let found = judge(&call, PROTECTED_PATHS);
    assert_eq!(1, found.len());
    assert_eq!(Some(".env"), found.first().map(|v| v.file.as_str()));
}

/// 26차 리뷰 3번, 27차 리뷰 1, 2번. 한 자리를 가리키는 표기가 여럿이면 하나라도 걸릴 때 막는다. 보고는 처음 걸린 표기로 한 번이다.
/// Linux 의 VFAT 에서 `certificate.pemdata` 를 8.3 짧은 이름 `CERTIF~1.pem` 으로 읽으면 Python 판은 요청한 글자의 `.pem` 으로 막았다.
#[test]
fn a_file_is_blocked_when_any_of_its_spellings_is() {
    let spelled_as = |rels: &[&str], generated: &Generated| ToolCall::File {
        access: Access::Edit,
        targets: vec![Target {
            spellings: rels.iter().map(|rel| spelled(rel, generated.clone())).collect(),
        }],
    };
    let found = judge(
        &spelled_as(&["certificate.pemdata", "CERTIF~1.pem"], &Generated::NoConfig),
        PROTECTED_PATHS,
    );
    assert_eq!(
        vec![(RuleId::A10, "CERTIF~1.pem")],
        found.iter().map(|v| (v.rule, v.file.as_str())).collect::<Vec<_>>()
    );
    let both = judge(
        &spelled_as(&["keystore.properties", "keystore.properties."], &Generated::NoConfig),
        PROTECTED_PATHS,
    );
    assert_eq!(
        vec!["keystore.properties"],
        both.iter().map(|v| v.file.as_str()).collect::<Vec<_>>(),
        "한 번만 보고한다"
    );
    let generated = Generated::Known(vec!["src/gen/*.ts".to_owned()]);
    assert_eq!(
        vec![RuleId::A09],
        rules(&spelled_as(&["src/gen/types.tsx", "src/gen/TYPES~1.ts"], &generated))
    );
    assert!(rules(&spelled_as(&["src/notes.txt", "src/NOTES~1.TXT"], &generated)).is_empty());
    // 27차 리뷰 1번. 폴더는 긴 이름으로 풀리고 파일은 짧은 이름으로 남은 표기가 Python 판이 판정하던 것이다.
    let short_file = Generated::Known(vec!["generated/*.tom".to_owned()]);
    let spellings = ["generated/CONFIG~1.TOM", "GENERA~1/CONFIG~1.TOM", "generated/configuration.toml"];
    assert_eq!(
        vec!["generated/CONFIG~1.TOM"],
        judge(&spelled_as(&spellings, &short_file), PROTECTED_PATHS)
            .iter()
            .map(|v| v.file.as_str())
            .collect::<Vec<_>>()
    );
}

/// 표기마다 위에서 찾은 설정이 다를 수 있다. 한 표기의 설정이 깨져 있으면 그 표기로 막는다.
#[test]
fn each_spelling_is_judged_against_its_own_config() {
    let call = ToolCall::File {
        access: Access::Edit,
        targets: vec![Target {
            spellings: vec![
                spelled("src/a.ts", Generated::Known(Vec::new())),
                spelled(
                    "link/a.ts",
                    Generated::Unreadable {
                        target_is_the_config: false,
                    },
                ),
            ],
        }],
    };
    assert_eq!(
        vec![(RuleId::A09, "link/a.ts")],
        judge(&call, PROTECTED_PATHS)
            .iter()
            .map(|v| (v.rule, v.file.as_str()))
            .collect::<Vec<_>>()
    );
}

#[test]
fn shell_words_that_name_a_protected_file_block_the_command() {
    assert_eq!(vec![".env"], shell(Dialect::Posix, "cat .env"));
    assert_eq!(vec![".env.example"], shell(Dialect::Posix, "cat .env.example"));
    assert_eq!(vec!["ios/dist.p12"], shell(Dialect::Posix, "cp ios/dist.p12 /tmp/x"));
    assert_eq!(
        vec!["app/keystore.properties"],
        shell(Dialect::Posix, "grep KEY 'app/keystore.properties'")
    );
    assert_eq!(
        vec![".claude/settings.json"],
        shell(Dialect::Posix, "echo x > .claude/settings.json")
    );
    assert_eq!(vec![".env", ".env"], shell(Dialect::Posix, "cat .env; rm .env"));
    assert_eq!(vec![".env", "./.env"], shell(Dialect::Posix, "cat .env; rm ./.env"));
    for secret in [
        "cat 'x .env",
        "docker run --env-file=.env app",
        "git commit -m \"fix .env loading\"",
    ] {
        assert_eq!(1, shell(Dialect::Posix, secret).len(), "{secret}");
    }
    for ordinary in [
        "ls -la",
        "python3 -m pytest",
        "git status",
        "cat env.example",
        "git commit -m \"fix: env loading, see a#b\"",
    ] {
        assert!(shell(Dialect::Posix, ordinary).is_empty(), "{ordinary}");
    }
}

#[test]
fn case_does_not_hide_a_protected_file() {
    assert_eq!(vec![".ENV"], shell(Dialect::Posix, "cat .ENV"));
    assert_eq!(vec![RuleId::A10], rules(&file(Access::Read, "ios/Dist.P12", Generated::NoConfig)));
}

#[test]
fn powershell_commands_and_backslash_paths_are_judged_too() {
    assert_eq!(vec![".env"], shell(Dialect::PowerShell, "Get-Content .env"));
    assert_eq!(vec!["C:\\repo\\.env"], shell(Dialect::PowerShell, "gc \"C:\\repo\\.env\""));
    assert_eq!(
        vec![".\\app\\keystore.properties"],
        shell(Dialect::PowerShell, "type '.\\app\\keystore.properties'")
    );
    assert_eq!(vec!["ios\\dist.p12"], shell(Dialect::Posix, "cat 'ios\\dist.p12'"));
    assert!(shell(Dialect::PowerShell, "Get-ChildItem -Force").is_empty());
}

/// 4차 리뷰 1번. 연산자 바로 뒤의 `#` 는 주석이다. 주석이 보호 파일 낱말에 붙어 차단이 사라졌다.
#[test]
fn a_comment_right_after_an_operator_does_not_hide_the_protected_word() {
    assert_eq!(vec![".env"], shell(Dialect::Posix, "cat .env;#note"));
    assert_eq!(vec![".env"], shell(Dialect::Posix, "cat .env|#note\ncat"));
    assert_eq!(vec![".env", ".env"], shell(Dialect::Posix, "cat a;cat .env&&rm .env"));
    assert_eq!(
        vec![".claude/settings.json"],
        shell(Dialect::Posix, "true;cat<.claude/settings.json")
    );
    assert_eq!(vec!["a/.env", "b/.env"], shell(Dialect::Posix, "cat a/.env;cat b/.env"));
}

/// Python 판(shlex)은 낱말 중간의 `#` 뒤를 버리고 앞부분으로 판정했다. 셸의 낱말로 걸리지 않으면 그 앞부분으로도 본다.
#[test]
fn what_the_python_guard_blocked_through_a_hash_inside_a_word_is_still_blocked() {
    assert_eq!(vec![".env"], shell(Dialect::Posix, "cat .env#x"));
    assert_eq!(vec![".env"], shell(Dialect::Posix, "echo a#b; cat .env"));
    assert!(shell(Dialect::Posix, "echo a#b").is_empty());
}

/// 4차 리뷰 5번. 같은 파일을 가리키는 다른 표기(`//`, `/./`, `/x/../`)가 패턴을 비껴갔다.
#[test]
fn a_path_spelled_with_extra_separators_or_dots_is_the_same_file() {
    for command in [
        "cat .claude/./settings.json",
        "cat .claude//settings.json",
        "cat ./.claude/hooks/../settings.json",
        "cat /repo//.claude/./settings.json",
    ] {
        assert_eq!(1, shell(Dialect::Posix, command).len(), "{command}");
    }
    assert_eq!(
        vec![".claude\\.\\settings.json"],
        shell(Dialect::PowerShell, "Get-Content .claude\\.\\settings.json")
    );
    assert_eq!(
        vec!["app//.env"],
        shell(Dialect::Posix, "cat app//.env"),
        "보고에는 명령에 적힌 낱말을 쓴다"
    );
    assert!(shell(Dialect::Posix, "cat .claude/settings.json/../notes.md").is_empty());
}

/// 4차 리뷰 2번. 패턴을 통째로 소문자로 바꾸면 `[!A]`, `[A-z]` 의 뜻이 바뀌어 맞던 경로가 맞지 않는다.
#[test]
fn folding_case_never_drops_a_match_the_pattern_had_as_written() {
    let edit = |pattern: &str, rel: &str| rules(&file(Access::Edit, rel, Generated::Known(vec![pattern.to_owned()])));
    assert_eq!(vec![RuleId::A09], edit("src/[!A].ts", "src/a.ts"));
    assert_eq!(vec![RuleId::A09], edit("src/[A-z].ts", "src/_.ts"));
    assert_eq!(vec![RuleId::A09], edit("src/?.ts", "src/\u{130}.ts"));
    assert_eq!(
        vec![RuleId::A09],
        edit("src/Gen/*.ts", "src/gen/A.ts"),
        "대소문자를 접은 일치도 그대로 남는다"
    );
    assert!(edit("src/[!a].ts", "src/a.ts").is_empty());
}

/// 4차 리뷰 3번. Windows 에서 `\` 로 적은 generated 패턴은 Python 판에서 `/` 경로와 맞았다.
#[test]
fn a_generated_pattern_written_with_backslashes_still_protects() {
    let generated = Generated::Known(vec!["src\\generated\\*.ts".to_owned()]);
    assert_eq!(
        vec![RuleId::A09],
        rules(&file(Access::Edit, "src/generated/a.ts", generated.clone()))
    );
    assert!(rules(&file(Access::Edit, "src/other/a.ts", generated)).is_empty());
}

/// 5차 리뷰 1번. 빈 따옴표도 낱말을 시작한다. 그 뒤의 `#` 는 주석이 아니라 낱말의 글자다.
#[test]
fn a_hash_right_after_empty_quotes_is_part_of_the_word_not_a_comment() {
    assert_eq!(vec![".env"], shell(Dialect::Posix, "echo \"\"#x; cat .env"));
    assert_eq!(vec![".env"], shell(Dialect::Posix, "echo ''#x; cat .env"));
    assert_eq!(vec![".env"], shell(Dialect::Posix, "echo;\"\"#x; cat .env"));
    assert_eq!(
        vec![".env"],
        shell(Dialect::Posix, "echo \"\" #x; cat .env"),
        "낱말 사이의 # 는 주석이지만 주석 안의 글도 판정한다"
    );
}

/// 5차 리뷰 2번. 따옴표가 닫히지 않은 명령은 Python 판이 `str.split()` 으로 갈랐다. U+001C~U+001F 도 그 공백이다.
#[test]
fn the_whitespace_fallback_splits_where_python_str_split_does() {
    for separator in ['\u{1c}', '\u{1d}', '\u{1e}', '\u{1f}', '\u{85}', '\u{a0}', '\u{3000}'] {
        let command = format!("cat <<EOF\n' .env{separator}test\nEOF\n");
        assert_eq!(vec![".env"], shell(Dialect::Posix, &command), "{separator:?}");
    }
}

/// 5차 리뷰 3번. Windows 의 `fnmatch` 는 패턴과 경로의 `/` 를 `\` 로 바꿔 견준다. `[0-_]` 는 `\` 를 품고 `/` 는 품지 않는다.
#[test]
fn a_generated_pattern_that_matches_only_with_backslash_separators_still_protects() {
    let generated = || Generated::Known(vec!["src[0-_]generated/*.ts".to_owned()]);
    assert_eq!(vec![RuleId::A09], rules(&file(Access::Edit, "src/generated/a.ts", generated())));
    assert_eq!(vec![RuleId::A09], rules(&file(Access::Edit, "SRC/Generated/A.ts", generated())));
    assert!(rules(&file(Access::Edit, "src/other/a.ts", generated())).is_empty());
}

/// 6차 리뷰 4번. Python 판은 `**/` 를 뗀 패턴도 Windows 의 `fnmatch` 로 견준다. 구분자를 바꾸기 전에 떼야 한다.
#[test]
fn the_prefix_is_dropped_before_the_separators_are_unified() {
    let generated = || Generated::Known(vec!["**/src[0-_]generated/*.ts".to_owned()]);
    assert_eq!(vec![RuleId::A09], rules(&file(Access::Edit, "src/generated/a.ts", generated())));
    assert_eq!(vec![RuleId::A09], rules(&file(Access::Edit, "pkg/src/generated/a.ts", generated())));
    assert!(rules(&file(Access::Edit, "src/other/a.ts", generated())).is_empty());
}

/// 7차 리뷰 15번. `**/` 는 한 번만 뗀다. Python 판은 `**/**/*.ts` 에서 `**/*.ts` 까지만 견줘 레포 최상위의 파일은 맞지 않는다.
#[test]
fn the_prefix_is_dropped_only_once() {
    let generated = || Generated::Known(vec!["**/**/*.ts".to_owned()]);
    assert!(rules(&file(Access::Edit, "root.ts", generated())).is_empty());
    assert_eq!(vec![RuleId::A09], rules(&file(Access::Edit, "sub/root.ts", generated())));
    let once = || Generated::Known(vec!["**/*.ts".to_owned()]);
    assert_eq!(vec![RuleId::A09], rules(&file(Access::Edit, "root.ts", once())));
}

/// 25차 리뷰 4번. 22차부터 차례마다 따옴표나 주석의 자리를 셸과 다르게 읽어 보호 경로를 놓쳤다.
/// 그 자리를 읽지 않고 가른 낱말로도 판정한다. 첫 넷은 Bash 가 `.env` 를 인자로 넘기는 것을 실측한 명령이다.
#[test]
fn a_protected_path_is_found_wherever_quotes_and_comments_seem_to_open() {
    for command in [
        "cat ${x:-;#} .e$'nv'",
        "cat ${x:-;#} .e\\\n\"nv\"",
        "cat $'it\\'s' .env $'it\\'s'",
        "echo `cat .env`",
        "cat {.env,x}",
        "git show HEAD:.env",
        "docker run --env-file=.env x",
    ] {
        assert_eq!(vec![".env"], shell(Dialect::Posix, command), "{command:?}");
    }
    assert_eq!(vec![".env"], shell(Dialect::PowerShell, "gc x # 'a' .e`\n\"nv\""));
    for ordinary in ["echo ${x:-;#} done", "git log --format=%H -n1", "echo `date`"] {
        assert!(shell(Dialect::Posix, ordinary).is_empty(), "{ordinary}");
    }
}

/// 25차 리뷰 10번. 따옴표로 감싼 보호 경로 하나가 주석으로 읽힌 자리에서 두 번 보고됐다.
#[test]
fn a_path_is_reported_once_however_many_ways_it_was_read() {
    assert_eq!(vec![".env"], shell(Dialect::Posix, "cat ${x:-;#} \".env\""));
    assert_eq!(vec![".env"], shell(Dialect::Posix, "ls # \".env\""));
    assert_eq!(vec![".env"], shell(Dialect::PowerShell, "ls # \".env\""));
    assert_eq!(vec!["my dir/.env"], shell(Dialect::Posix, "cat 'my dir/.env'"));
    assert_eq!(vec!["a b/x.pem"], shell(Dialect::Posix, "cat a\\ b/x.pem"));
    // 26차 리뷰 11번. 따옴표 안의 다른 따옴표 글자는 낱말에 남는다. 따옴표를 읽지 않고 가른 낱말에서는 지워진다.
    assert_eq!(vec!["team's.pem"], shell(Dialect::Posix, "cat \"team's.pem\""));
    assert_eq!(vec!["a\"b.pem"], shell(Dialect::Posix, "cat 'a\"b.pem'"));
    // 27차 리뷰 8번. `$'` 는 큰따옴표 안에서 글자 그대로다. 따옴표를 읽지 않고 가른 낱말에서는 지워진다. 같은 자리의 같은 인자다.
    assert_eq!(vec!["team$'s.pem"], shell(Dialect::Posix, "cat \"team$'s.pem\""));
}

/// 27차 리뷰 8번. 다른 자리에 적힌 다른 보호 파일은 글자가 닮아도 따로 보고한다. Bash 가 넘기는 인자는 `team's.pem`, `teams.pem`, `foo` 다.
#[test]
fn two_protected_paths_at_different_places_are_both_reported() {
    assert_eq!(
        vec!["team's.pem", "teams.pem"],
        shell(Dialect::Posix, "cat \"team's.pem\" {teams.pem,foo}")
    );
    assert_eq!(
        vec![".env", ".env"],
        shell(Dialect::Posix, "cat .env; cat .env"),
        "Python 판도 낱말마다 보고한다"
    );
    assert_eq!(
        vec![".env"],
        shell(Dialect::Posix, "cat ${x:-;#} .env {.env,x}"),
        "따옴표를 읽지 않고 가른 낱말만으로는 같은 글이 같은 인자인지 알 수 없어 한 번만 보고한다"
    );
}

/// 28차 리뷰 8번. 한 인자를 여러 줄로 이어 쓰면 Bash 는 줄 끝의 `\` 와 개행을 모두 지운 인자 하나를 넘긴다.
/// 이어쓰기의 일부만 이은 낱말(`.e` 와 `nv` 만 이은 `.env`)은 Bash 가 넘기지 않는 인자다. 기대값은 Python 판과 Bash 5.3 이 같은 명령에 낸 결과다.
#[test]
fn a_word_continued_over_lines_is_read_whole_and_never_in_part() {
    assert!(shell(Dialect::Posix, "cat ordinary\\\n.e\\\nnv").is_empty());
    assert_eq!(vec![".env"], shell(Dialect::Posix, "cat ${x:-;#} .\\\ne\\\nnv"));
    assert_eq!(vec![".env"], shell(Dialect::Posix, "cat ${x:-;#} '\\\n' .e\\\nnv"));
    assert!(shell(Dialect::PowerShell, "gc ordinary`\n.e`\nnv").is_empty());
}

/// 28차 리뷰 9번. PowerShell 의 `-Path:값` 은 값과 낱말 전체가 같은 자리에서 나온다. 한 번만 보고한다.
#[test]
fn a_powershell_named_argument_is_reported_once() {
    assert_eq!(vec!["cert.pem"], shell(Dialect::PowerShell, "Get-Content -Path:cert.pem"));
    assert_eq!(
        vec!["cert.pem", ".env"],
        shell(Dialect::PowerShell, "Get-Content -Path:cert.pem -Other:.env")
    );
}

#[test]
fn a_locked_file_is_asked_about_only_when_edited_in_a_governed_repo() {
    let ask = |access, rel: &str, generated| {
        let targets = [Target {
            spellings: vec![spelled(rel, generated)],
        }];
        !locked_files(access, &targets, LOCKED_PATHS).is_empty()
    };
    let governed = || Generated::Known(Vec::new());
    for rel in [
        "archcheck.toml",
        "package.json",
        "web/vite.config.ts",
        "crates/app/build.rs",
        ".github/workflows/arch.yml",
        ".github/CODEOWNERS",
    ] {
        assert!(ask(Access::Edit, rel, governed()), "{rel}");
        assert!(!ask(Access::Read, rel, governed()), "{rel}");
        assert!(!ask(Access::Edit, rel, Generated::NoConfig), "{rel}");
    }
    assert!(ask(
        Access::Edit,
        "archcheck.toml",
        Generated::Unreadable {
            target_is_the_config: true
        }
    ));
    assert!(!ask(Access::Edit, "src/package.ts", governed()));
}

#[test]
fn common_shell_writes_to_a_locked_file_are_recognised() {
    let asked = |command: &str| {
        locked_words(command, LOCKED_PATHS)
            .into_iter()
            .map(|v| v.file.to_string())
            .collect::<Vec<_>>()
    };
    for command in [
        "echo x > archcheck.toml",
        "echo x>>'archcheck.toml'",
        "cat a 2>&1 | tee -a archcheck.toml",
        "sed -i '' s/a/b/ archcheck.toml",
        "/usr/bin/sed -Ei s/a/b/ archcheck.toml",
        "cd x && rm archcheck.toml",
        "git mv archcheck.toml old.toml",
        "cp /tmp/a archcheck.toml",
        "echo x >| archcheck.toml",
        "cat <<< \"$x\"\nrm archcheck.toml",
        "grep -n \"<<<<<<<\" src/a.ts\nrm archcheck.toml",
        "echo \"a << b\"\nrm archcheck.toml",
        "git commit -m \"shift << fix\"\necho x > archcheck.toml",
        "cat <<\\EOF\nx\nEOF\nrm archcheck.toml",
        "cat << \"EOF 2\"\nx\nEOF 2\nrm archcheck.toml",
        "python3 - <<EOF\nfile = \"archcheck.toml\"\nopen(file, \"w\").write(\"{}\")\nEOF",
        "node -e \"const fs = require('fs'); file = 'archcheck.toml'; fs.writeFileSync(file, '{}')\"",
        "cat <<EOF | python3 -\nfile = 'archcheck.toml'\nopen(file, 'w')\nEOF",
        "cat a # don't\nrm archcheck.toml\necho 'x'",
        "rm -f \\\n  archcheck.toml",
        "echo x >& archcheck.toml",
        "sudo rm -f archcheck.toml",
        "find . | xargs -r rm archcheck.toml",
        "find . -name archcheck.toml -exec rm {} +",
        "timeout 5 rm archcheck.toml",
        "sudo -u root rm archcheck.toml",
        "git -C . rm archcheck.toml",
        "if rm archcheck.toml; then echo gone; fi",
        "case x in x) rm archcheck.toml;; esac",
        "f() { rm archcheck.toml; }; f",
        "npx prettier --write archcheck.toml",
        "git commit -F - <<'E'\nrm package.json\nE\nrm archcheck.toml",
        "uv run python -c \"open('archcheck.toml', 'w')\"",
        "cat <<EOF > archcheck.toml\nx\nEOF",
        "git commit -F - <<'E'\nx\nE\nrm archcheck.toml",
        "python3 - <<EOF\nopen('archcheck.toml').write(x)\nEOF",
        "python3 -c \"open('archcheck.toml', 'w')\"",
        "node -e 'fs.writeFileSync(\"archcheck.toml\", x)'",
        "Set-Content -Path archcheck.toml -Value x",
    ] {
        assert_eq!(["archcheck.toml"], asked(command).as_slice(), "{command}");
    }
    for command in [
        "cat archcheck.toml 2>/dev/null",
        "sed -n 1,5p archcheck.toml",
        "cp archcheck.toml /tmp/x",
        "python3 archcheck.py --config archcheck.toml",
        "git diff archcheck.toml > /tmp/d",
        "npm install",
        "grep -n rm archcheck.toml",
        "git commit -m \"fix; rm archcheck.toml\"",
        "git commit -m \"제목\n\nrm archcheck.toml\"",
        "git tag -a v1 -m \"rm archcheck.toml\"",
        "git -c user.name=a commit -m \"rm archcheck.toml\"",
        "cd web && git commit -F - <<'E'\nrm archcheck.toml\nE",
        "tee /tmp/x < archcheck.toml",
        "cat archcheck.toml && npx prettier --write src/",
        "git log --grep rewrite -- archcheck.toml",
        "git commit -m \"rm unused keys from archcheck.toml\"",
        "git add archcheck.toml && git commit -m \"rewrite config\"",
        "python3 -m pytest && git add archcheck.toml && git commit -m \"rewrite deps\"",
        "node check.js archcheck.toml && echo \"nothing to write\"",
        "git commit -F - <<'E'\nrm unused keys from archcheck.toml\nE",
        "git commit -m \"$(cat <<'EOF'\nrewrite archcheck.toml\nEOF\n)\"",
    ] {
        assert!(asked(command).is_empty(), "{command}");
    }
    assert_eq!(
        ["archcheck.toml", "package.json"],
        asked("rm archcheck.toml package.json").as_slice()
    );
    assert_eq!([".githooks/commands.sh"], asked("echo x > .githooks/commands.sh").as_slice());
    assert_eq!([".githooks"], asked("rm -rf .githooks").as_slice());
    assert_eq!([".github/"], asked("rm -rf .github/").as_slice());
    assert_eq!([".github/workflows"], asked("rm -rf .github/workflows").as_slice());
    assert_eq!(["ARCHCHECK.TOML"], asked("echo x > ARCHCHECK.TOML").as_slice());
}
