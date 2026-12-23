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

const INTERPRETERS: [&str; 9] = ["python", "node", "ruby", "perl", "php", "deno", "bun", "pwsh", "powershell"];
/// 뒤에 오는 낱말이 명령인 것.
const PREFIXES: [&str; 16] = [
    "git",
    "sudo",
    "xargs",
    "command",
    "env",
    "then",
    "do",
    "else",
    "exec",
    "time",
    "nohup",
    "sh",
    "bash",
    "zsh",
    "pwsh",
    "powershell",
];
const SPACES: [char; 6] = [' ', '\t', '\n', '\r', '\u{b}', '\u{c}'];

/// 이 조각이 부르는 명령들. `sudo rm` 은 둘 다다. 인자와 커밋 메시지에 적힌 이름은 넣지 않는다.
fn commands_of(words: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for word in words.iter().filter(|word| !word.starts_with('-') && !word.contains('=')) {
        let name = word.rsplit('/').next().unwrap_or_default().to_lowercase();
        let more = PREFIXES.contains(&name.as_str());
        out.push(name);
        if !more {
            break;
        }
    }
    out
}

/// 셸 명령이 고치는 잠근 파일. 적힌 순서대로이고 같은 글은 한 번만 낸다.
pub fn locked_words(command: &str, locked: &[&str]) -> Vec<Violation> {
    let is_locked = |word: &str| any_matches(locked, word.trim_end_matches('/'));
    let mut found: Vec<&str> = Vec::new();
    let mut runs_script = false;
    let spaced = command
        .replace(">|", ">")
        .replace(">&", ">")
        .replace('>', " > ")
        .replace('<', " < ");
    for part in spaced.split([';', '&', '|', '\n']) {
        let words: Vec<&str> = part
            .split(SPACES)
            .map(|word| word.trim_matches(['"', '\'', '(', ')', '`', '{', '}']))
            .filter(|word| !word.is_empty())
            .collect();
        let names = commands_of(&words);
        let runs = |known: &[&str]| names.iter().any(|name| known.contains(&name.as_str()));
        runs_script = runs_script || names.iter().any(|name| INTERPRETERS.iter().any(|known| name.starts_with(known)));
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
    if runs_script && SCRIPT_WRITES.iter().any(|mark| command.contains(mark)) {
        let names = command.split(|c: char| SPACES.contains(&c) || "\"'()`,;>".contains(c));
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
