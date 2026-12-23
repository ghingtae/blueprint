//! 사람에게 물어야 하는 수정(A13). 막는 판정(A09, A10)과 달리 사람이 승인하면 그대로 간다.
//!
//! 셸 명령은 흔한 쓰기만 알아본다. 셸을 해석하지 않으므로 모든 쓰기를 잡지는 못한다. 놓친 것은 PR 에서 사람이 본다.

use core_types::{ReportPath, RuleId, Violation};

use crate::{Access, Generated, Matcher, Target};

/// 파일을 고치는 호출이 잠근 파일을 다루는가. archcheck.toml 이 없는 레포는 묻지 않는다.
pub fn locked_files(access: Access, targets: &[Target], locked: &[&str]) -> Vec<Violation> {
    if access == Access::Read {
        return Vec::new();
    }
    let locked = Matcher::new(locked);
    let governed = |target: &&Target| target.spellings.iter().any(|at| at.generated != Generated::NoConfig);
    targets
        .iter()
        .filter(governed)
        .filter_map(|target| target.spellings.iter().find(|at| locked.matches(&at.rel)))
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
const GIT_READERS: [&str; 10] = ["add", "commit", "log", "diff", "show", "status", "grep", "blame", "push", "tag"];
const SPACES: [char; 6] = [' ', '\t', '\n', '\r', '\u{b}', '\u{c}'];
const WRAPPERS: [char; 7] = ['"', '\'', '(', ')', '`', '{', '}'];

fn words_of(part: &str) -> Vec<&str> {
    part.split(SPACES)
        .map(|word| word.trim_matches(WRAPPERS))
        .filter(|word| !word.is_empty())
        .collect()
}

fn only_reads(words: &[&str]) -> bool {
    let mut called = words.iter().filter(|word| !word.contains('=') && !word.starts_with('-'));
    let name = called.next().and_then(|word| word.rsplit('/').next()).unwrap_or_default();
    READERS.contains(&name) || (name == "git" && called.next().is_some_and(|sub| GIT_READERS.contains(sub)))
}

/// `<<'EOF'` 의 EOF. `<<<` 는 heredoc 이 아니다.
fn heredoc_end(words: &[&str]) -> Option<String> {
    let mut before = "";
    for three in words.windows(3) {
        if let ["<", "<", end] = three
            && *end != "<"
            && before != "<"
        {
            return Some(end.trim_start_matches('-').replace(['"', '\'', '\\'], "")).filter(|end| !end.is_empty());
        }
        before = three.first().copied().unwrap_or_default();
    }
    None
}

struct Piece<'c> {
    text: &'c str,
    /// 따옴표 안에서 시작했는가.
    began_quoted: bool,
}

/// 줄을 `;`, `&`, `|` 에서 자르고 줄 끝의 따옴표 상태를 함께 낸다. 끝내 닫히지 않는 따옴표는 글자로 본다.
fn split_line<'c>(line: &'c str, later: &[&str], mut quote: Option<char>) -> (Vec<Piece<'c>>, Option<char>) {
    let mut pieces = Vec::new();
    let mut start = 0;
    let mut began_quoted = quote.is_some();
    let mut escaped = false;
    let mut before = ' ';
    for (i, c) in line.char_indices() {
        let after = line.get(i + c.len_utf8()..).unwrap_or_default();
        if escaped {
            escaped = false;
        } else if c == '\\' && quote != Some('\'') {
            escaped = true;
        } else if quote == Some(c) {
            quote = None;
        } else if quote.is_none() && c == '#' && SPACES.contains(&before) {
            break;
        } else if quote.is_none() && matches!(c, '"' | '\'') && (after.contains(c) || later.iter().any(|other| other.contains(c))) {
            quote = Some(c);
        }
        if matches!(c, ';' | '&' | '|') {
            pieces.push(Piece {
                text: line.get(start..i).unwrap_or_default(),
                began_quoted,
            });
            start = i + 1;
            began_quoted = quote.is_some();
        }
        before = c;
    }
    pieces.push(Piece {
        text: line.get(start..).unwrap_or_default(),
        began_quoted,
    });
    (pieces, quote)
}

/// 명령의 조각과, 그 조각이 읽기만 하는지. 따옴표와 heredoc 안의 글은 그것을 연 명령을 따른다.
fn parts_of(text: &str) -> Vec<(&str, bool)> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut rest = lines.as_slice();
    let mut out = Vec::new();
    let mut quote = None;
    let mut reads = false;
    while let Some((line, later)) = rest.split_first() {
        rest = later;
        let (pieces, open) = split_line(line, later, quote);
        quote = open;
        let mut end = None;
        let mut body_reads = true;
        for piece in pieces {
            let words = words_of(piece.text);
            if !piece.began_quoted {
                reads = only_reads(&words);
            }
            out.push((piece.text, reads));
            end = end.or_else(|| heredoc_end(&words));
            body_reads = body_reads && (reads || end.is_none());
        }
        let closing = end.and_then(|end| later.iter().position(|line| line.trim_matches(SPACES) == end));
        if let Some(closing) = closing {
            if !body_reads {
                let body = later.iter().take(closing);
                out.extend(body.flat_map(|line| line.split([';', '&', '|'])).map(|part| (part, false)));
            }
            rest = later.get(closing + 1..).unwrap_or_default();
        }
    }
    out
}

/// 셸 명령이 고치는 잠근 파일. 적힌 순서대로이고 같은 글은 한 번만 낸다.
pub fn locked_words(command: &str, locked: &[&str]) -> Vec<Violation> {
    let locked = Matcher::new(locked);
    let is_locked = |word: &str| locked.matches(word.trim_end_matches('/'));
    let mut found: Vec<&str> = Vec::new();
    let text = command
        .replace("\\\n", " ")
        .replace(">|", ">")
        .replace(">&", ">")
        .replace('>', " > ")
        .replace('<', " < ");
    let parts = parts_of(&text);
    for (part, reads) in &parts {
        let words = words_of(part);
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
    let suspects = || parts.iter().filter(|(_, reads)| !reads).map(|(part, _)| *part);
    if suspects().any(|part| SCRIPT_WRITES.iter().any(|mark| part.contains(mark))) {
        let names = suspects().flat_map(|part| part.split(|c: char| SPACES.contains(&c) || "\"'()`,>".contains(c)));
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
