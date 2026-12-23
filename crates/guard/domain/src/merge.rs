//! PR 을 합치는 명령인지, 어느 레포의 일인지를 명령의 글에서 읽는다. `scripts/merge_gate.py` 를 옮긴 것이다.
//!
//! 따옴표 안의 글과 heredoc 본문은 따로 떼어 낸다. 커밋 글이나 문서에 적은 병합 명령은 묻지 않고,
//! 그 글을 셸이나 다른 해석기에 넘길 때만 본다.
//! 보호 판정의 낱말 가르기(`shell.rs`)와는 뜻이 다르다. 저쪽은 따옴표를 벗긴 낱말을 모두 보고, 이쪽은 글을 감춘다.

use std::collections::HashMap;

use crate::scan::{Ends, Text, either, found};
use crate::shell::is_python_space;

/// Python 정규식의 `\w`. Rust 표준 라이브러리의 글자 분류는 이것과 달라(결합 부호) 밖에서 받는다.
pub type IsWord<'a> = &'a dyn Fn(char) -> bool;

/// 감춘 글의 자리에 남기는 표시. 명령에 원래 있던 것은 먼저 지운다.
const OPEN: char = '\u{e000}';
const CLOSE: char = '\u{e001}';

/// 합치는 명령 하나.
#[derive(Debug, PartialEq, Eq)]
pub struct MergeCommand {
    /// 레포를 알아볼 글.
    seen: String,
    texts: Vec<String>,
    graphql: bool,
}

/// 명령이 옮겨 가는 폴더 하나.
#[derive(Debug, PartialEq, Eq)]
pub enum Destination {
    Folder(String),
    /// 변수나 와일드카드가 들어 실행해 봐야 안다.
    Unknowable,
}

/// 실행되는 말과 떼어 낸 글.
struct Bare {
    line: String,
    texts: Vec<String>,
}

/// 합치는 명령이 아니면 `None` 이다.
pub fn merge_command(command: &str, is_word: IsWord<'_>) -> Option<MergeCommand> {
    let Bare { line, texts } = bare(command, is_word);
    let graphql = command.contains("mergePullRequest");
    // GraphQL 은 병합의 이름이 따옴표 안에 있다.
    let shown = restored(&line, &texts, |text| text.contains("mergePullRequest"));
    let seen = if merges(&shown, is_word) {
        line
    } else {
        let hidden_merge = |text: &String| merges(text, is_word) || merges(&text.replace(['\\', '\'', '"'], ""), is_word);
        if !(runs_text(&line, is_word) && texts.iter().any(hidden_merge)) {
            return None;
        }
        std::iter::once(&line)
            .chain(&texts)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n")
    };
    Some(MergeCommand { seen, texts, graphql })
}

impl MergeCommand {
    /// 지금 폴더가 아닌 레포를 가리킬 수 있는가.
    pub fn names_another_repo(&self, is_word: IsWord<'_>) -> bool {
        let seen = self.seen.as_str();
        let before = |at: usize| seen.get(..at).and_then(|head| head.chars().next_back());
        let after = |end: usize| seen.get(end..).and_then(|tail| tail.chars().next());
        let spaced = |at| before(at).is_none_or(is_python_space);
        let bounded = |at| before(at).is_none_or(|c| !is_word(c));
        self.graphql
            || seen.match_indices("-R").any(|(at, _)| spaced(at))
            || seen
                .match_indices("--repo")
                .any(|(at, word)| spaced(at) && after(at + word.len()).is_none_or(|c| !is_word(c)))
            || ["GH_REPO=", "repos/"]
                .iter()
                .any(|name| seen.match_indices(name).any(|(at, _)| bounded(at)))
            || ["http://", "https://", "mergePullRequest"].iter().any(|name| seen.contains(name))
    }

    /// `cd`, `pushd`, `-C` 의 인자. 적힌 차례다.
    pub fn destinations(&self) -> Vec<Destination> {
        moves(&self.seen)
            .into_iter()
            .map(|word| {
                let target = restored(&word, &self.texts, |_| true);
                let target = target.trim_matches(['\'', '"']);
                if target.contains(['$', '`', '*', '?']) {
                    Destination::Unknowable
                } else {
                    Destination::Folder(target.to_owned())
                }
            })
            .collect()
    }
}

fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t')
}

/// 정규식의 `[^\s;&|<>]`.
fn is_part(c: char) -> bool {
    !is_python_space(c) && !";&|<>".contains(c)
}

/// 표시를 감춘 글로 되돌린다. `shown` 이 아니라고 한 글의 표시는 남긴다.
fn restored(line: &str, texts: &[String], shown: impl Fn(&str) -> bool) -> String {
    let mut out = String::with_capacity(line.len());
    let mut pieces = line.split(OPEN);
    out.extend(pieces.next());
    for piece in pieces {
        let marked = piece.split_once(CLOSE).and_then(|(number, rest)| {
            let text = texts.get(number.parse::<usize>().ok()?)?;
            shown(text).then_some((text, rest))
        });
        match marked {
            Some((text, rest)) => out.extend([text.as_str(), rest]),
            None => {
                out.push(OPEN);
                out.push_str(piece);
            }
        }
    }
    out
}

/// 줄이 heredoc 을 닫을 수 있으면 그 낱말. 정규식의 `[ \t]*(\w+)\W*$`.
fn closing_word<'l>(line: &'l str, is_word: IsWord<'_>) -> Option<&'l str> {
    let line = line.trim_start_matches(is_blank);
    let end = line.find(|c| !is_word(c)).unwrap_or(line.len());
    let (word, rest) = line.split_at_checked(end)?;
    (!word.is_empty() && !rest.contains(is_word)).then_some(word)
}

/// 줄에서 여는 heredoc 의 끝 낱말들. 정규식의 `(?<!<)<<-?[ \t]*(['"\\]?)(\w+)['"]?(?!<)`.
fn heredoc_words(line: &str, is_word: IsWord<'_>) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    let is = |at: usize, wanted: &dyn Fn(char) -> bool| chars.get(at).is_some_and(|c| wanted(*c));
    let mut out = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let opens = is(at, &|c| c == '<') && is(at + 1, &|c| c == '<') && !(at > 0 && is(at - 1, &|c| c == '<'));
        if !opens {
            at += 1;
            continue;
        }
        let mut start = at + 2;
        start += usize::from(is(start, &|c| c == '-'));
        while is(start, &is_blank) {
            start += 1;
        }
        start += usize::from(is(start, &|c| matches!(c, '\'' | '"' | '\\')));
        let mut end = start;
        while is(end, &is_word) {
            end += 1;
        }
        // 낱말 바로 뒤가 `<` 면 정규식은 낱말을 한 글자 줄여 맞춘다.
        let mut next = end;
        if is(end, &|c| c == '<') {
            end = end.saturating_sub(1);
            next = end;
        } else if is(end, &|c| matches!(c, '\'' | '"')) && !is(end + 1, &|c| c == '<') {
            next = end + 1;
        }
        match chars.get(start..end).filter(|word| !word.is_empty()) {
            Some(word) => {
                out.push(word.iter().collect());
                at = next;
            }
            None => at += 1,
        }
    }
    out
}

/// heredoc 본문을 뗀다. 닫는 줄이 뒤에 없으면 heredoc 으로 보지 않는다.
fn without_heredocs(command: &str, is_word: IsWord<'_>) -> (String, Vec<String>) {
    let lines: Vec<&str> = command.split('\n').collect();
    let last: HashMap<&str, usize> = lines
        .iter()
        .enumerate()
        .filter_map(|(number, line)| Some((closing_word(line, is_word)?, number)))
        .collect();
    let mut kept: Vec<String> = Vec::new();
    let mut bodies = Vec::new();
    let mut at = 0;
    while let Some(line) = lines.get(at) {
        kept.push((*line).to_owned());
        at += 1;
        for word in heredoc_words(line, is_word) {
            if last.get(word.as_str()).is_none_or(|closing| *closing < at) {
                continue;
            }
            let body: Vec<&str> = lines
                .iter()
                .skip(at)
                .copied()
                .take_while(|line| closing_word(line, is_word) != Some(word.as_str()))
                .collect();
            at += body.len();
            bodies.push(body.join("\n"));
            if let Some(closing) = lines.get(at) {
                kept.push(closing.replacen(&word, "", 1));
                at += 1;
            }
        }
    }
    (kept.join("\n"), bodies)
}

/// `from` 뒤에서 따옴표를 닫는 큰따옴표의 자리를 자리마다 미리 구한다. 닫히지 않은 따옴표가 많아도 다시 훑지 않는다.
fn closing_quotes(chars: &[char]) -> Vec<Option<usize>> {
    let mut out = vec![None; chars.len() + 2];
    for (at, c) in chars.iter().enumerate().rev() {
        let found = match c {
            '"' => Some(at),
            '\\' if at + 1 < chars.len() => out.get(at + 2).copied().flatten(),
            '\\' => None,
            _ => out.get(at + 1).copied().flatten(),
        };
        if let Some(slot) = out.get_mut(at) {
            *slot = found;
        }
    }
    out
}

/// 실행되는 말과 떼어 낸 글. 글이 있던 자리에는 번호를 남긴다.
fn bare(command: &str, is_word: IsWord<'_>) -> Bare {
    let (command, bodies) = without_heredocs(&command.replace([OPEN, CLOSE], ""), is_word);
    let chars: Vec<char> = command.chars().collect();
    let closing = closing_quotes(&chars);
    let mut line = String::with_capacity(command.len());
    let mut texts = Vec::new();
    let mut hide = |line: &mut String, text: String| {
        line.push(OPEN);
        line.push_str(&texts.len().to_string());
        line.push(CLOSE);
        texts.push(text);
    };
    // 따옴표나 큰따옴표 안의 글을 낱말로 둘지 감출지 정한다.
    let quoted = |line: &mut String, text: String, expands: bool, hide: &mut dyn FnMut(&mut String, String)| {
        let one_word = !text.is_empty() && !text.contains(|c| is_python_space(c) || ";&|<>".contains(c));
        // 큰따옴표 안의 `$( )` 와 백틱은 셸이 실행한다.
        if (expands && (text.contains("$(") || text.contains('`'))) || one_word {
            line.push_str(&text);
        } else {
            hide(line, text);
        }
    };
    let mut at = 0;
    while let Some(&c) = chars.get(at) {
        let rest = at + 1;
        match c {
            '\\' if rest < chars.len() => {
                match chars.get(rest) {
                    Some('\n') => line.push(' '),
                    Some(&escaped) if is_python_space(escaped) => hide(&mut line, escaped.to_string()),
                    escaped => line.extend(escaped),
                }
                at += 2;
                continue;
            }
            '\'' => {
                if let Some(length) = chars.iter().skip(rest).position(|c| *c == '\'') {
                    let text = chars.iter().skip(rest).take(length).collect();
                    quoted(&mut line, text, false, &mut hide);
                    at = rest + length + 1;
                    continue;
                }
            }
            '"' => {
                if let Some(end) = closing.get(rest).copied().flatten() {
                    let text = unescaped(chars.get(rest..end).unwrap_or_default());
                    quoted(&mut line, text, true, &mut hide);
                    at = end + 1;
                    continue;
                }
            }
            _ => {}
        }
        line.push(c);
        at += 1;
    }
    texts.extend(bodies);
    Bare { line, texts }
}

/// 큰따옴표 안의 `\"`, `\\`, `\$`, `` \` `` 를 푼다.
fn unescaped(text: &[char]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.iter().copied().peekable();
    while let Some(c) = chars.next() {
        match chars.next_if(|next| c == '\\' && matches!(next, '"' | '\\' | '$' | '`')) {
            Some(next) => out.push(next),
            None => out.push(c),
        }
    }
    out
}

/// 명령 이름이 시작될 수 있는 자리.
fn starts(text: &Text) -> Ends {
    text.after(|c| is_python_space(c) || ";&|({`!/=".contains(c))
}

/// `gh pr merge` 나 `gh api` 로 합치는 말이 있는가.
fn merges(line: &str, is_word: IsWord<'_>) -> bool {
    let text = Text::new(line);
    let gh = text.lit(&starts(&text), "gh");
    let gh = text.optional(gh, &[".exe"]);
    let gh = text.optional(gh, &[")"]);

    let pr = text.lit(&flags(&text, &gh), "pr");
    let merge = text.lit(&flags(&text, &pr), "merge");
    if text.followed(&merge, |c| is_python_space(c) || ";&|)`<>".contains(c)) {
        return true;
    }

    let region = |c| !";&|\n".contains(c);
    let api = text.lit(&text.some(&gh, is_blank), "api");
    let api = text.one(&api, |c| !is_word(c) && region(c));
    let at = text.many(&api, region);
    let pulls = text.some(&text.lit(&at, "pulls/"), |c| !is_python_space(c) && c != '/');
    found(&text.lit(&pulls, "/merge")) || found(&text.lit(&at, "mergePullRequest"))
}

/// `gh` 와 `pr`, `pr` 와 `merge` 사이. 정규식의 `(?:[ \t]+-W+(?:[ \t]+(?!-)W+)?)*[ \t]+`.
fn flags(text: &Text, from: &[bool]) -> Ends {
    /// 묶음의 경계. 다음은 빈칸이다.
    const EDGE: u8 = 1;
    /// 처음이나 인자 값 뒤의 빈칸. 다음은 `-` 다.
    const BLANK: u8 = 2;
    const DASH: u8 = 4;
    const FLAG: u8 = 8;
    /// 플래그 뒤의 빈칸. 다음은 `-` 이거나 인자 값이다.
    const AFTER_FLAG: u8 = 16;
    const VALUE: u8 = 32;
    let step = |state: u8, c: char| {
        let was = |wanted: u8| state & wanted != 0;
        let mut next = 0;
        if is_blank(c) {
            if was(EDGE | BLANK | VALUE) {
                next |= BLANK;
            }
            if was(FLAG | AFTER_FLAG) {
                next |= AFTER_FLAG;
            }
        }
        if c == '-' && was(BLANK | AFTER_FLAG) {
            next |= DASH;
        }
        if is_part(c) {
            if was(DASH | FLAG) {
                next |= FLAG;
            }
            if was(VALUE) || (c != '-' && was(AFTER_FLAG)) {
                next |= VALUE;
            }
        }
        next
    };
    text.run(from, EDGE, step, BLANK | AFTER_FLAG)
}

/// 떼어 낸 글을 실행하는 명령이 있는가. 셸은 스크립트 파일을 주지 않았을 때만 글을 읽는다.
fn runs_text(line: &str, is_word: IsWord<'_>) -> bool {
    let text = Text::new(line);
    let start = starts(&text);
    let shell = text.lit(&text.optional(start.clone(), &["ba", "z", "da", "k"]), "sh");

    // `sh`, `sh -e`, `sh <<<`, `| sh`
    let options = either(options(&text, &shell), &shell);
    let bare_shell = text.followed(&text.many(&options, is_blank), |c| "\n;&|<>)".contains(c) || c == OPEN);

    // `sh -c`, `bash -s`
    let flag = text.lit(&text.some(&shell, is_blank), "-");
    let reads = text.one(&text.many(&flag, is_word), |c| matches!(c, 'c' | 's'));
    let reads = text.followed(&reads, |c| !is_word(c));

    let runner = text.any_of(&start, &["eval", "watch", "alias", "xargs", "ssh", "trap"]);
    let runner = found(&text.one(&runner, is_blank));

    let python = text.many(&text.lit(&start, "python"), |c| c.is_numeric() || c == '.');
    let other = text.any_of(&start, &["node", "perl", "ruby", "osascript"]);
    let at = text.one(&either(python, &other), is_blank);
    let at = text.lit(&text.many(&at, |c| !";&|\n".contains(c)), "-");
    let at = text.one(&text.many(&at, is_word), |c| matches!(c, 'c' | 'e'));
    let interpreter = found(&text.one(&text.many(&at, is_blank), |c| c == OPEN));

    bare_shell || reads || runner || interpreter
}

/// 정규식의 `(?:[ \t]+-W+)*` 가 끝날 수 있는 자리. 0번 도는 자리는 부르는 쪽이 더한다.
fn options(text: &Text, from: &[bool]) -> Ends {
    const EDGE: u8 = 1;
    const BLANK: u8 = 2;
    const DASH: u8 = 4;
    const FLAG: u8 = 8;
    let step = |state: u8, c: char| {
        let mut next = 0;
        if is_blank(c) && state & (EDGE | BLANK | FLAG) != 0 {
            next |= BLANK;
        }
        if c == '-' && state & BLANK != 0 {
            next |= DASH;
        }
        if is_part(c) && state & (DASH | FLAG) != 0 {
            next |= FLAG;
        }
        next
    };
    text.run(from, EDGE, step, FLAG)
}

/// 정규식의 `(?:(?:^|[\s;&|({])(?:cd|pushd)|[ \t]-C)[ \t]+(?:--[ \t]+)?([^\s;&|)]+)` 가 겹치지 않게 잡는 인자.
fn moves(seen: &str) -> Vec<String> {
    let chars: Vec<char> = seen.chars().collect();
    let has = |at: usize, word: &str| word.chars().enumerate().all(|(i, c)| chars.get(at + i) == Some(&c));
    let blanks = |mut at: usize| {
        while chars.get(at).is_some_and(|c| is_blank(*c)) {
            at += 1;
        }
        at
    };
    let argument = |mut at: usize| {
        let start = at;
        while chars.get(at).is_some_and(|c| !is_python_space(*c) && !";&|)".contains(*c)) {
            at += 1;
        }
        (at > start).then_some((start, at))
    };
    // `name` 이 `at` 에서 시작할 때 그 인자의 자리.
    let after = |at: usize, name: &str| {
        if !has(at, name) {
            return None;
        }
        let end = at + name.chars().count();
        let first = blanks(end);
        if first == end {
            return None;
        }
        let past_dashes = has(first, "--").then_some(first + 2).map(|end| (end, blanks(end)));
        past_dashes
            .filter(|(end, next)| next > end)
            .and_then(|(_, next)| argument(next))
            .or_else(|| argument(first))
    };
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(&c) = chars.get(at) {
        let command = |from| after(from, "cd").or_else(|| after(from, "pushd"));
        let separator = is_python_space(c) || ";&|({".contains(c);
        let matched = (at == 0)
            .then(|| command(0))
            .flatten()
            .or_else(|| separator.then(|| command(at + 1)).flatten())
            .or_else(|| is_blank(c).then(|| after(at + 1, "-C")).flatten());
        match matched {
            Some((start, end)) => {
                out.push(chars.iter().skip(start).take(end - start).collect());
                at = end;
            }
            None => at += 1,
        }
    }
    out
}
