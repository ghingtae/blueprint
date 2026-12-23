//! 셸 명령을 낱말로 가른다. 보호 경로가 낱말 하나로 드러나게 하는 것이 목적이고 셸을 그대로 흉내 내지 않는다.

use std::collections::HashSet;
use std::ops::Range;

/// 명령을 읽는 셸. 따옴표와 이스케이프 규칙이 다르다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    /// Bash 도구. `sh`, Git Bash.
    Posix,
    /// PowerShell 도구. Git Bash 가 없는 Windows 에서 셸 명령이 이쪽으로 온다.
    PowerShell,
}

/// 낱말을 끝내는 연산자 글자. `>.env`, `(cat .env)`, `cat .env;ls` 처럼 붙여 쓴 것을 가른다.
const OPERATORS: &[char] = &['<', '>', '|', ';', '&', '(', ')'];

/// 낱말 하나와 그것이 명령에서 차지한 자리(바이트). 같은 자리를 다르게 읽은 낱말을 한 번만 보고하는 데 쓴다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Word {
    pub(crate) text: String,
    pub(crate) at: Range<usize>,
}

impl Word {
    pub(crate) fn overlaps(&self, other: &Self) -> bool {
        self.at.start < other.at.end && other.at.start < self.at.end
    }
}

/// 명령의 낱말을 세 가지로 가른 것.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Words {
    /// 셸이 보는 낱말. 연산자에서 갈리고 `#` 는 낱말 처음에서만 주석이다. 따옴표가 닫히지 않은 명령에서는 비어 있다.
    /// 따옴표와 주석이 어디서 열리고 닫히는지를 셸과 다르게 읽을 수 있다(매개변수 확장, `$'...'`, 줄 이어쓰기). 그 자리는 `flat` 이 본다.
    pub(crate) shell: Vec<Word>,
    /// Python 판이 보던 낱말(`shlex.split(command, comments=True)` 뒤에 양 끝의 연산자를 뗀 것).
    /// 연산자에서 가르지 않고 낱말 중간의 `#` 뒤를 줄 끝까지 버린다. Python 판이 막던 명령을 놓치지 않으려고 함께 본다.
    /// PowerShell 은 Python 판이 판정하지 않았으므로 비어 있다.
    pub(crate) legacy: Vec<Word>,
    /// 따옴표와 주석을 읽지 않고 가른 낱말([`flat`]). 위의 둘이 따옴표나 주석을 잘못 읽어도 달라지지 않는다.
    pub(crate) flat: Vec<Word>,
}

pub(crate) fn words(dialect: Dialect, command: &str) -> Words {
    match dialect {
        Dialect::Posix => Words {
            shell: posix(command, Split::Shell).unwrap_or_default(),
            legacy: posix(command, Split::Shlex).unwrap_or_else(|| by_whitespace(command)),
            flat: flat(command, '\\', &['`', '{', '}', ',', '=', '#', ':']),
        },
        Dialect::PowerShell => Words {
            shell: powershell(command),
            legacy: Vec::new(),
            flat: flat(command, '`', &['{', '}', ',', '=', '#', ':']),
        },
    }
}

/// 경로 표기를 정리한다. `\` 를 `/` 로 바꾸고, 빈 조각과 `.` 을 버리고, `x/..` 를 지운다.
/// 링크를 풀지 않는 글자 위의 정리라 원래 낱말을 대신하지 않고 그 옆에서 한 번 더 판정하는 데만 쓴다.
pub(crate) fn tidy(token: &str) -> String {
    let slashed = token.replace('\\', "/");
    let mut kept: Vec<&str> = Vec::new();
    for part in slashed.split('/') {
        match part {
            "" | "." => {}
            ".." if kept.last().is_some_and(|last| *last != "..") => {
                kept.pop();
            }
            other => kept.push(other),
        }
    }
    let root = if slashed.starts_with('/') { "/" } else { "" };
    format!("{root}{}", kept.join("/"))
}

/// POSIX 명령을 가르는 두 방식. 따옴표와 이스케이프는 같다.
#[derive(Clone, Copy, PartialEq)]
enum Split {
    /// 따옴표 밖의 연산자에서 낱말이 끝나고, `#` 는 낱말 처음(연산자 바로 뒤 포함)에서만 주석이다.
    Shell,
    /// Python 의 shlex. 공백에서만 가르고, 따옴표 밖의 `#` 는 어디서든 주석이다. 양 끝의 연산자는 뗀다.
    Shlex,
}

impl Split {
    /// 모은 낱말 하나를 내보낸다. `start` 는 낱말이 시작된 자리, `end` 는 끝난 자리다.
    fn emit(self, token: &mut String, start: Option<usize>, end: usize, out: &mut Vec<Word>) {
        let token = std::mem::take(token);
        let kept = match self {
            Self::Shell => token.as_str(),
            Self::Shlex => token.trim_matches(OPERATORS),
        };
        if !kept.is_empty() {
            out.push(Word {
                text: kept.to_owned(),
                at: start.unwrap_or(end)..end,
            });
        }
    }
}

/// Python 의 `str.isspace`. 유니코드의 White_Space 에 U+001C~U+001F(정보 구분자)가 더 든다.
pub(crate) fn is_python_space(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{1c}'..='\u{1f}')
}

/// `text` 를 `is_separator` 인 글자에서 가른 조각과 그 자리. 빈 조각은 내지 않는다.
fn pieces(text: &str, is_separator: impl Fn(char) -> bool) -> Vec<(&str, Range<usize>)> {
    let mut out = Vec::new();
    let mut start = 0;
    let ends = text
        .char_indices()
        .filter(|(_, c)| is_separator(*c))
        .map(|(at, c)| (at, at + c.len_utf8()));
    for (end, next) in ends.chain([(text.len(), text.len())]) {
        if let Some(piece) = text.get(start..end).filter(|piece| !piece.is_empty()) {
            out.push((piece, start..end));
        }
        start = next;
    }
    out
}

/// 따옴표가 닫히지 않은 명령을 Python 판은 공백으로만 가른다(`str.split()`).
fn by_whitespace(command: &str) -> Vec<Word> {
    pieces(command, is_python_space)
        .into_iter()
        .map(|(word, at)| (word.trim_matches(OPERATORS), at))
        .filter(|(word, _)| !word.is_empty())
        .map(|(word, at)| Word { text: word.to_owned(), at })
        .collect()
}

/// 따옴표와 주석을 읽지 않고 가른 낱말. 공백, 연산자, `more` 의 글자에서 가르고 따옴표 글자를 지운다.
/// 셸이 따옴표를 벗겨 넘기는 인자는, 따옴표가 어디서 열리고 닫혔든 이 낱말들 가운데 하나를 품는다(따옴표 안에 가르는 글자가 없을 때는 그 낱말과 같다).
/// 따옴표와 주석의 자리를 셸과 다르게 읽어 보호 경로를 놓치는 일이 이 읽기에는 없다. 그 자리를 읽지 않기 때문이다(설계 부록 Y 4번).
/// - `$'nv'`, `$"nv"` 의 `$` 는 따옴표와 함께 지운다.
/// - 이스케이프 글자(`escape`)는 남긴 꼴과 지운 꼴을 둘 다 낸다. 작은따옴표 안에서는 글자 그대로고 밖에서는 지워진다.
/// - 줄 이어쓰기는 명령을 두 번 읽어 본다. 적힌 그대로 한 번, 셸처럼 줄 끝의 이스케이프와 개행을 모두 지우고 한 번이다.
///   이어쓰기의 부분 조합은 내지 않는다. 셸은 인자 안의 이어쓰기를 모두 잇거나(따옴표 밖) 모두 글자로 둔다(작은따옴표 안).
///   일부만 이은 낱말은 셸이 넘기지 않는 인자이고, 조합의 수는 이어쓰기 수의 제곱으로 는다(28차 리뷰 8번).
///
/// 같은 글의 낱말이 다른 자리에서 나오면 둘 다 낸다. 서로 다른 인자일 수 있다(27차 리뷰 8번).
/// 값을 계산해야 아는 인자는 보지 않는다. 변수와 명령 치환의 값, 와일드카드, `$'\x2e'` 같은 이스케이프 표기가 그렇다.
fn flat(command: &str, escape: char, more: &[char]) -> Vec<Word> {
    let is_separator = |c: char| is_python_space(c) || OPERATORS.contains(&c) || more.contains(&c);
    let (joined, origin) = without_continuations(command, escape);
    let as_joined = pieces(&joined, is_separator).into_iter().filter_map(|(piece, at)| {
        let last = at.end.checked_sub(1)?;
        Some((piece, *origin.get(at.start)?..*origin.get(last)? + 1))
    });
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (raw, at) in pieces(command, is_separator).into_iter().chain(as_joined) {
        let bare = raw.replace("$'", "").replace("$\"", "").replace(['\'', '"'], "");
        for text in [bare.replace(escape, ""), bare] {
            if !text.is_empty() && seen.insert((text.clone(), at.clone())) {
                out.push(Word { text, at: at.clone() });
            }
        }
    }
    out.sort_by_key(|word| word.at.start);
    out
}

/// 줄 끝의 이스케이프와 그 개행을 지운 명령. 지운 뒤의 바이트마다 원래 명령에서의 자리를 함께 돌려준다.
fn without_continuations(command: &str, escape: char) -> (String, Vec<usize>) {
    let mut joined = String::with_capacity(command.len());
    let mut origin = Vec::with_capacity(command.len());
    let mut rest = command;
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        let line_end = after.strip_prefix("\r\n").or_else(|| after.strip_prefix('\n'));
        if let Some(next) = line_end.filter(|_| c == escape) {
            rest = next;
            continue;
        }
        let at = command.len() - rest.len();
        joined.push(c);
        origin.extend(at..at + c.len_utf8());
        rest = after;
    }
    (joined, origin)
}

/// POSIX 셸의 낱말 가르기. 따옴표가 닫히지 않았거나 이스케이프 뒤가 비면 `None` 이다(shlex 의 ValueError).
fn posix(command: &str, split: Split) -> Option<Vec<Word>> {
    let mut out = Vec::new();
    let mut token = String::new();
    // 낱말이 시작된 자리. 빈 따옴표(`""`)는 글자를 더하지 않고도 낱말을 시작한다. 그 뒤의 `#` 는 주석이 아니다.
    let mut start = None;
    let mut chars = command.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            ' ' | '\t' | '\r' | '\n' => split.emit(&mut token, start.take(), at, &mut out),
            '#' if split == Split::Shlex || start.is_none() => {
                split.emit(&mut token, start.take(), at, &mut out);
                chars.by_ref().take_while(|(_, skipped)| *skipped != '\n').for_each(drop);
            }
            _ if split == Split::Shell && OPERATORS.contains(&c) => split.emit(&mut token, start.take(), at, &mut out),
            _ => {
                start.get_or_insert(at);
                match c {
                    '\\' => token.push(chars.next()?.1),
                    '\'' => loop {
                        match chars.next()?.1 {
                            '\'' => break,
                            inner => token.push(inner),
                        }
                    },
                    '"' => loop {
                        match chars.next()?.1 {
                            '"' => break,
                            '\\' => match chars.next()?.1 {
                                escaped @ ('"' | '\\') => token.push(escaped),
                                other => {
                                    token.push('\\');
                                    token.push(other);
                                }
                            },
                            inner => token.push(inner),
                        }
                    },
                    other => token.push(other),
                }
            }
        }
    }
    split.emit(&mut token, start.take(), command.len(), &mut out);
    Some(out)
}

/// PowerShell 의 낱말 가르기. 작은따옴표는 글자 그대로(`''` 는 작은따옴표 하나), 큰따옴표 안과 밖의 이스케이프는 백틱이다.
/// 닫히지 않은 따옴표는 끝까지 읽는다. 연산자와 묶음 글자(`;|&(){},=<>`)에서도 낱말이 끝난다.
/// `-Path:값` 꼴의 인자는 값도 낱말로 낸다. 주석은 줄 주석(`#` 부터 줄 끝)과 블록 주석(`<#` 부터 `#>`)이다. 주석 안의 글은 [`flat`] 이 본다.
fn powershell(command: &str) -> Vec<Word> {
    let mut out = Vec::new();
    let mut token = String::new();
    let mut start = None;
    let mut chars = command.char_indices().peekable();
    let flush = |token: &mut String, start: Option<usize>, end: usize, out: &mut Vec<Word>| {
        if token.is_empty() {
            return;
        }
        let text = std::mem::take(token);
        let at = start.unwrap_or(end)..end;
        if let Some((name, value)) = text.split_once(':')
            && name.starts_with('-')
            && !value.is_empty()
        {
            out.push(Word {
                text: value.to_owned(),
                at: at.clone(),
            });
        }
        out.push(Word { text, at });
    };
    while let Some((at, c)) = chars.next() {
        match c {
            '#' if token.is_empty() => {
                start = None;
                chars.by_ref().take_while(|(_, skipped)| *skipped != '\n').for_each(drop);
            }
            '<' if chars.next_if(|(_, next)| *next == '#').is_some() => {
                flush(&mut token, start.take(), at, &mut out);
                while let Some((_, inner)) = chars.next() {
                    if inner == '#' && chars.next_if(|(_, next)| *next == '>').is_some() {
                        break;
                    }
                }
            }
            c if c.is_whitespace() || matches!(c, ';' | '|' | '&' | '(' | ')' | '{' | '}' | ',' | '=' | '<' | '>') => {
                flush(&mut token, start.take(), at, &mut out);
            }
            _ => {
                start.get_or_insert(at);
                match c {
                    '`' => token.extend(chars.next().map(|(_, next)| next).filter(|next| *next != '\n')),
                    '\'' => {
                        while let Some((_, inner)) = chars.next() {
                            if inner != '\'' {
                                token.push(inner);
                            } else if chars.next_if(|(_, next)| *next == '\'').is_some() {
                                token.push('\'');
                            } else {
                                break;
                            }
                        }
                    }
                    '"' => {
                        while let Some((_, inner)) = chars.next() {
                            match inner {
                                '`' => token.extend(chars.next().map(|(_, next)| next)),
                                '"' if chars.next_if(|(_, next)| *next == '"').is_some() => token.push('"'),
                                '"' => break,
                                other => token.push(other),
                            }
                        }
                    }
                    other => token.push(other),
                }
            }
        }
    }
    flush(&mut token, start.take(), command.len(), &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(words: Vec<Word>) -> Vec<String> {
        words.into_iter().map(|word| word.text).collect()
    }

    fn shell_words(dialect: Dialect, command: &str) -> Vec<String> {
        texts(words(dialect, command).shell)
    }

    fn legacy(command: &str) -> Vec<String> {
        texts(words(Dialect::Posix, command).legacy)
    }

    /// 기대값은 Python 판의 `guard.command_tokens` 가 같은 입력에 돌려주는 값이다(CPython 3.15.0).
    #[test]
    fn legacy_words_are_what_shlex_gave() {
        let cases: &[(&str, &[&str])] = &[
            ("cat .env", &["cat", ".env"]),
            ("grep KEY 'app/keystore.properties'", &["grep", "KEY", "app/keystore.properties"]),
            ("echo x > .claude/settings.json", &["echo", "x", ".claude/settings.json"]),
            ("cat <.env", &["cat", ".env"]),
            ("(cat .env)", &["cat", ".env"]),
            ("cat a\\ b \"c d\" 'e f'", &["cat", "a b", "c d", "e f"]),
            ("echo \"a\\\"b\\$c\"", &["echo", "a\"b\\$c"]),
            ("ls # cat .env", &["ls"]),
            ("ls #x\ncat .env", &["ls", "cat", ".env"]),
            ("echo '' x", &["echo", "x"]),
            ("a;b|c&&d", &["a;b|c&&d"]),
            ("cat .env;#note", &["cat", ".env"]),
            ("cat .env|#note\ncat", &["cat", ".env", "cat"]),
            ("cat .env#x", &["cat", ".env"]),
            ("echo a#b; cat .env", &["echo", "a"]),
            ("cat x.pem#\"\n", &["cat", "x.pem"]),
            ("cat 'unclosed .env", &["cat", "'unclosed", ".env"]),
            ("cat ' .env\u{1c}a\u{1f}b\u{a0}c", &["cat", "'", ".env", "a", "b", "c"]),
            ("cat .env\\", &["cat", ".env\\"]),
            ("", &[]),
        ];
        for (command, wanted) in cases {
            assert_eq!(*wanted, legacy(command), "{command:?}");
        }
    }

    #[test]
    fn posix_pieces_end_at_operators_and_a_hash_is_a_comment_only_at_the_start_of_a_piece() {
        let cases: &[(&str, &[&str])] = &[
            ("a;b|c&&d", &["a", "b", "c", "d"]),
            ("cat<.env>out", &["cat", ".env", "out"]),
            ("cat .env;#note", &["cat", ".env"]),
            ("cat .env|#note\ncat x", &["cat", ".env", "cat", "x"]),
            ("echo a#b; cat .env", &["echo", "a#b", "cat", ".env"]),
            ("echo 'a;b' \"c|d\" e\\;f", &["echo", "a;b", "c|d", "e;f"]),
            ("echo '#x' \"#y\"", &["echo", "#x", "#y"]),
            ("echo \"\"#x; cat .env", &["echo", "#x", "cat", ".env"]),
            ("echo ''#x;''#y z", &["echo", "#x", "#y", "z"]),
            ("echo \"\" #x; cat .env", &["echo"]),
            // 셸은 `${x:-;#}` 를 낱말 하나로 읽는다. 여기서는 `;` 에서 갈라 `#` 뒤를 주석으로 버린다. 버린 자리는 `flat` 이 본다.
            ("cat ${x:-;#} .env", &["cat", "${x:-"]),
            ("cat 'unclosed;x .env", &[]),
        ];
        for (command, wanted) in cases {
            assert_eq!(*wanted, shell_words(Dialect::Posix, command), "{command:?}");
        }
    }

    /// 따옴표와 주석의 자리를 읽지 않는다. 셸이 따옴표를 벗겨 넘기는 인자가 그대로 낱말로 나온다. 다른 자리의 같은 글은 따로 나온다.
    #[test]
    fn flat_words_do_not_depend_on_where_quotes_and_comments_open() {
        let flat = |dialect, command: &str| texts(words(dialect, command).flat);
        let cases: &[(&str, &[&str])] = &[
            ("cat .env", &["cat", ".env"]),
            ("cat ${x:-;#} .e\"nv\"", &["cat", "$", "x", "-", ".env"]),
            ("cat .e$'nv' .e$\"nv\"", &["cat", ".env", ".env"]),
            ("ls # see '.env', \"a b\"", &["ls", "see", ".env", "a", "b"]),
            (
                "echo `cat .env`; cat {.env,x} --file=x.pem HEAD:.env",
                &["echo", "cat", ".env", "cat", ".env", "x", "--file", "x.pem", "HEAD", ".env"],
            ),
            (
                "cat 'ios\\dist.p12' a\\ b",
                &["cat", "iosdist.p12", "ios\\dist.p12", "a", "a\\", "b"],
            ),
            ("cat .e\\\n\"nv\"", &["cat", ".e", ".e\\", ".env", "nv"]),
            ("cat .e\\\r\nnv", &["cat", ".e", ".e\\", ".env", "nv"]),
        ];
        for (command, wanted) in cases {
            assert_eq!(*wanted, flat(Dialect::Posix, command), "{command:?}");
        }
        assert_eq!(
            vec!["gc", "x", ".env", ".\\dir\\.env", ".\\d`ir\\.env", "-Path", "C", "\\a.pem"],
            flat(Dialect::PowerShell, "gc x;# .e\"nv\" .\\d`ir\\.env -Path:C:\\a.pem")
        );
    }

    #[test]
    fn powershell_words_show_quoted_and_backslashed_paths() {
        let cases: &[(&str, &[&str])] = &[
            ("Get-Content .env", &["Get-Content", ".env"]),
            ("Get-Content '.\\my dir\\.env'", &["Get-Content", ".\\my dir\\.env"]),
            ("gc \"C:\\repo\\.env\";ls", &["gc", "C:\\repo\\.env", "ls"]),
            ("Get-Content -Path:.env", &["Get-Content", ".env", "-Path:.env"]),
            ("$x=Get-Content(.env)", &["$x", "Get-Content", ".env"]),
            ("echo 'it''s' `\"q", &["echo", "it's", "\"q"]),
            // 23차 리뷰 3번. 블록 주석은 `#>` 에서 끝나고 그 뒤는 실행된다. 주석 안의 글은 `flat` 이 본다.
            ("Get-Content <# conf #> .env", &["Get-Content", ".env"]),
            ("Get-Content <# don't #> '.\\my dir\\.env'", &["Get-Content", ".\\my dir\\.env"]),
            ("gc <#\n a\n#> .env <# never closed .pem", &["gc", ".env"]),
            ("ls # .env\ngc x", &["ls", "gc", "x"]),
            ("gc 'unclosed .env", &["gc", "unclosed .env"]),
        ];
        for (command, wanted) in cases {
            assert_eq!(*wanted, shell_words(Dialect::PowerShell, command), "{command:?}");
        }
    }

    #[test]
    fn tidy_removes_what_does_not_change_the_file_a_path_names() {
        let cases = [
            (".claude/./settings.json", ".claude/settings.json"),
            (".claude//settings.json", ".claude/settings.json"),
            (".claude\\.\\settings.json", ".claude/settings.json"),
            ("./a/b/../.env", "a/.env"),
            ("/repo//x/", "/repo/x"),
            ("../../.env", "../../.env"),
            ("C:\\repo\\.\\.env", "C:/repo/.env"),
        ];
        for (token, wanted) in cases {
            assert_eq!(wanted, tidy(token), "{token}");
        }
    }
}
