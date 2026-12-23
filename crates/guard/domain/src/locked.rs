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

/// 읽기만 한다고 아는 명령. 이 조각의 낱말은 리다이렉트만 본다. 모르는 명령은 쓴다고 의심한다.
const READERS: [&str; 16] = [
    "cat", "head", "tail", "less", "grep", "egrep", "rg", "wc", "diff", "ls", "stat", "file", "jq", "echo", "printf", "gh",
];
const GIT_READERS: [&str; 9] = ["add", "commit", "log", "diff", "show", "status", "grep", "blame", "push"];
const SPACES: [char; 6] = [' ', '\t', '\n', '\r', '\u{b}', '\u{c}'];
const WRAPPERS: [char; 7] = ['"', '\'', '(', ')', '`', '{', '}'];

fn only_reads(words: &[&str]) -> bool {
    let mut called = words.iter().filter(|word| !word.contains('='));
    let name = called.next().and_then(|word| word.rsplit('/').next()).unwrap_or_default();
    READERS.contains(&name) || (name == "git" && called.next().is_some_and(|sub| GIT_READERS.contains(sub)))
}

/// `<<'EOF'` 의 EOF. 읽기만 하는 명령에 딸린 글(커밋 메시지 같은 것)은 명령이 아니다.
fn heredoc_end<'w>(words: &[&'w str]) -> Option<&'w str> {
    words.windows(3).find_map(|three| match three {
        ["<", "<", end] => Some(end.trim_start_matches('-').trim_matches(['"', '\''])),
        _ => None,
    })
}

/// 셸 명령이 고치는 잠근 파일. 적힌 순서대로이고 같은 글은 한 번만 낸다.
pub fn locked_words(command: &str, locked: &[&str]) -> Vec<Violation> {
    let is_locked = |word: &str| any_matches(locked, word.trim_end_matches('/'));
    let mut found: Vec<&str> = Vec::new();
    let mut suspects: Vec<&str> = Vec::new();
    let mut until: Option<&str> = None;
    let spaced = command
        .replace(">|", ">")
        .replace(">&", ">")
        .replace('>', " > ")
        .replace('<', " < ");
    for line in spaced.split('\n') {
        if let Some(end) = until {
            if line.trim() == end {
                until = None;
            }
            continue;
        }
        for part in line.split([';', '&', '|']) {
            let words: Vec<&str> = part
                .split(SPACES)
                .map(|word| word.trim_matches(WRAPPERS))
                .filter(|word| !word.is_empty())
                .collect();
            let reads = only_reads(&words);
            if reads {
                until = until.or_else(|| heredoc_end(&words));
            } else {
                suspects.push(part);
            }
            let runs = |known: &[&str]| {
                !reads
                    && words
                        .iter()
                        .any(|word| known.contains(&word.rsplit('/').next().unwrap_or_default().to_lowercase().as_str()))
            };
            let in_place =
                |word: &&str| word.starts_with("--in-place") || (word.starts_with('-') && !word.starts_with("--") && word.contains('i'));
            let writes_all = runs(&WRITERS) || (runs(&EDITORS) && words.iter().any(in_place));
            let writes_last = runs(&COPIERS);
            let mut before = "";
            for (i, word) in words.iter().copied().enumerate() {
                let written = before == ">" || (before != "<" && (writes_all || (writes_last && i + 1 == words.len())));
                if written && is_locked(word) {
                    found.push(word);
                }
                before = word;
            }
        }
    }
    if suspects.iter().any(|part| SCRIPT_WRITES.iter().any(|mark| part.contains(mark))) {
        let names = suspects
            .iter()
            .flat_map(|part| part.split(|c: char| SPACES.contains(&c) || "\"'()`,>".contains(c)));
        found.extend(names.filter(|name| is_locked(name)));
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
