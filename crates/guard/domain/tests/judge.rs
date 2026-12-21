//! 보호 판정. 값만 넣는다.

use core_types::{PROTECTED_PATHS, RuleId};
use guard_domain::{Access, Dialect, Generated, Target, ToolCall, judge};

fn file(access: Access, rel: &str, generated: Generated) -> ToolCall {
    ToolCall::File {
        access,
        targets: vec![Target {
            rel: rel.to_owned(),
            full: format!("/repo/{rel}"),
            generated,
        }],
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
            rel: "settings.json".to_owned(),
            full: "/home/me/.claude/settings.json".to_owned(),
            generated: Generated::NoConfig,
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
        rel: rel.to_owned(),
        full: format!("/repo/{rel}"),
        generated: Generated::NoConfig,
    };
    let call = ToolCall::File {
        access: Access::Read,
        targets: vec![end("notes.txt"), end(".env")],
    };
    let found = judge(&call, PROTECTED_PATHS);
    assert_eq!(1, found.len());
    assert_eq!(Some(".env"), found.first().map(|v| v.file.as_str()));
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
    for ordinary in ["ls -la", "python3 -m pytest", "git status", "cat env.example"] {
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
