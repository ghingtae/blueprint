//! 사람에게 물어야 하는 수정(A13). 막는 판정(A09, A10)과 달리 사람이 승인하면 그대로 간다.
//!
//! 셸 명령은 흔한 쓰기만 알아본다. 셸을 해석하지 않으므로 모든 쓰기를 잡지는 못한다. 놓친 것은 PR 에서 사람이 본다.

use core_types::{ReportPath, RuleId, Violation};

use crate::{Access, Generated, Target, any_matches};

/// 파일을 고치는 호출이 잠근 파일을 다루는가. archcheck.toml 이 없는 레포는 묻지 않는다.
pub fn locked_files(access: Access, targets: &[Target], locked: &[&str]) -> Vec<Violation> {
    if access == Access::Read {
        return Vec::new();
    }
    let governed = |target: &&Target| target.spellings.iter().any(|at| at.generated != Generated::NoConfig);
    targets
        .iter()
        .filter(governed)
        .filter_map(|target| target.spellings.iter().find(|at| any_matches(locked, &at.rel)))
        .map(|at| Violation::new(RuleId::A13, ReportPath::new(at.rel.clone()), 0, "구조를 지키는 설정 파일을 고친다"))
        .collect()
}

/// 적힌 파일을 지우거나 덮어쓰는 명령. PowerShell 의 것은 소문자로 견준다.
const WRITERS: [&str; 9] = [
    "tee",
    "rm",
    "mv",
    "truncate",
    "set-content",
    "add-content",
    "out-file",
    "remove-item",
    "move-item",
];
/// 마지막에 적힌 파일에 쓰는 명령.
const COPIERS: [&str; 3] = ["cp", "ln", "copy-item"];
/// `-i` 를 붙이면 파일을 그 자리에서 고치는 명령.
const EDITORS: [&str; 3] = ["sed", "perl", "ruby"];
/// 명령 안에 적힌 스크립트가 파일을 쓴다는 표시.
const SCRIPT_WRITES: [&str; 3] = ["write", "\"w\"", "'w'"];

/// 셸 명령이 고치는 잠근 파일. 적힌 순서대로이고 같은 글은 한 번만 낸다.
pub fn locked_words(command: &str, locked: &[&str]) -> Vec<Violation> {
    let mut found: Vec<&str> = Vec::new();
    let spaced = command.replace('>', " > ");
    for part in spaced.split([';', '&', '|', '\n']) {
        let words: Vec<&str> = part
            .split_whitespace()
            .map(|word| word.trim_matches(['"', '\'', '(', ')', '`', '{', '}']))
            .filter(|word| !word.is_empty())
            .collect();
        let runs = |names: &[&str]| {
            words
                .iter()
                .any(|word| names.contains(&word.rsplit('/').next().unwrap_or_default().to_lowercase().as_str()))
        };
        let in_place =
            |word: &&str| word.starts_with("--in-place") || (word.starts_with('-') && !word.starts_with("--") && word.contains('i'));
        let writes_all = runs(&WRITERS) || (runs(&EDITORS) && words.iter().any(in_place));
        let writes_last = runs(&COPIERS);
        let mut after_redirect = false;
        for (i, word) in words.iter().enumerate() {
            if (writes_all || after_redirect || (writes_last && i + 1 == words.len())) && any_matches(locked, word) {
                found.push(word);
            }
            after_redirect = *word == ">";
        }
    }
    if SCRIPT_WRITES.iter().any(|mark| command.contains(mark)) {
        let names = command.split(|c: char| c.is_whitespace() || "\"'()`,;>".contains(c));
        found.extend(names.filter(|name| any_matches(locked, name)));
    }
    let mut hits: Vec<Violation> = Vec::new();
    for (i, word) in found.iter().enumerate() {
        if !found.iter().take(i).any(|earlier| earlier == word) {
            hits.push(Violation::new(
                RuleId::A13,
                ReportPath::new(*word),
                0,
                "셸 명령이 구조를 지키는 설정 파일을 고친다",
            ));
        }
    }
    hits
}
