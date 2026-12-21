//! 셸 명령을 낱말로 가른다. 보호 경로가 낱말 하나로 드러나게 하는 것이 목적이고 셸을 그대로 흉내 내지 않는다.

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

/// 명령의 낱말을 두 가지로 가른 것.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Words {
    /// 셸이 보는 낱말. 연산자에서 갈리고 `#` 는 낱말 처음에서만 주석이다.
    pub(crate) shell: Vec<String>,
    /// Python 판이 보던 낱말(`shlex.split(command, comments=True)` 뒤에 양 끝의 연산자를 뗀 것).
    /// 연산자에서 가르지 않고 낱말 중간의 `#` 뒤를 줄 끝까지 버린다. Python 판이 막던 명령을 놓치지 않으려고 함께 본다.
    /// PowerShell 은 Python 판이 판정하지 않았으므로 비어 있다.
    pub(crate) legacy: Vec<String>,
}

pub(crate) fn words(dialect: Dialect, command: &str) -> Words {
    match dialect {
        Dialect::Posix => Words {
            shell: posix(command, Split::Shell).unwrap_or_else(|| by_whitespace(command, Split::Shell)),
            legacy: posix(command, Split::Shlex).unwrap_or_else(|| by_whitespace(command, Split::Shlex)),
        },
        Dialect::PowerShell => Words {
            shell: powershell(command),
            legacy: Vec::new(),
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
    /// 모은 낱말 하나를 내보낸다.
    fn emit(self, token: &mut String, out: &mut Vec<String>) {
        let token = std::mem::take(token);
        let kept = match self {
            Self::Shell => token.as_str(),
            Self::Shlex => token.trim_matches(OPERATORS),
        };
        if !kept.is_empty() {
            out.push(kept.to_owned());
        }
    }
}

/// Python 의 `str.isspace`. 유니코드의 White_Space 에 U+001C~U+001F(정보 구분자)가 더 든다.
fn is_python_space(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{1c}'..='\u{1f}')
}

/// 따옴표가 닫히지 않은 명령은 Python 판처럼 공백으로만 가른다(`str.split()`).
fn by_whitespace(command: &str, split: Split) -> Vec<String> {
    let parts = command.split(is_python_space).filter(|word| !word.is_empty());
    match split {
        Split::Shell => parts
            .flat_map(|word| word.split(OPERATORS))
            .filter(|piece| !piece.is_empty())
            .map(str::to_owned)
            .collect(),
        Split::Shlex => parts
            .map(|word| word.trim_matches(OPERATORS))
            .filter(|word| !word.is_empty())
            .map(str::to_owned)
            .collect(),
    }
}

/// POSIX 셸의 낱말 가르기. 따옴표가 닫히지 않았거나 이스케이프 뒤가 비면 `None` 이다(shlex 의 ValueError).
fn posix(command: &str, split: Split) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut token = String::new();
    // 낱말이 시작됐는가. 빈 따옴표(`""`)는 글자를 더하지 않고도 낱말을 시작한다. 그 뒤의 `#` 는 주석이 아니다.
    let mut in_word = false;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        let was_in_word = std::mem::replace(&mut in_word, true);
        match c {
            ' ' | '\t' | '\r' | '\n' => {
                split.emit(&mut token, &mut out);
                in_word = false;
            }
            '#' if split == Split::Shlex || !was_in_word => {
                split.emit(&mut token, &mut out);
                in_word = false;
                for skipped in chars.by_ref() {
                    if skipped == '\n' {
                        break;
                    }
                }
            }
            _ if split == Split::Shell && OPERATORS.contains(&c) => {
                split.emit(&mut token, &mut out);
                in_word = false;
            }
            '\\' => token.push(chars.next()?),
            '\'' => loop {
                match chars.next()? {
                    '\'' => break,
                    inner => token.push(inner),
                }
            },
            '"' => loop {
                match chars.next()? {
                    '"' => break,
                    '\\' => match chars.next()? {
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
    split.emit(&mut token, &mut out);
    Some(out)
}

/// PowerShell 의 낱말 가르기. 작은따옴표는 글자 그대로(`''` 는 작은따옴표 하나), 큰따옴표 안과 밖의 이스케이프는 백틱이다.
/// 닫히지 않은 따옴표는 끝까지 읽는다. 연산자와 묶음 글자(`;|&(){},=<>`)에서도 낱말이 끝난다.
/// `-Path:값` 꼴의 인자는 값도 낱말로 낸다.
fn powershell(command: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut token = String::new();
    let mut chars = command.chars().peekable();
    let mut flush = |token: &mut String| {
        if token.is_empty() {
            return;
        }
        let word = std::mem::take(token);
        if let Some((name, value)) = word.split_once(':')
            && name.starts_with('-')
            && !value.is_empty()
        {
            out.push(value.to_owned());
        }
        out.push(word);
    };
    while let Some(c) = chars.next() {
        match c {
            '`' => token.extend(chars.next().filter(|next| *next != '\n')),
            '\'' => {
                while let Some(inner) = chars.next() {
                    if inner != '\'' {
                        token.push(inner);
                    } else if chars.next_if_eq(&'\'').is_some() {
                        token.push('\'');
                    } else {
                        break;
                    }
                }
            }
            '"' => {
                while let Some(inner) = chars.next() {
                    match inner {
                        '`' => token.extend(chars.next()),
                        '"' if chars.next_if_eq(&'"').is_some() => token.push('"'),
                        '"' => break,
                        other => token.push(other),
                    }
                }
            }
            '#' if token.is_empty() => {
                for skipped in chars.by_ref() {
                    if skipped == '\n' {
                        break;
                    }
                }
            }
            c if c.is_whitespace() || matches!(c, ';' | '|' | '&' | '(' | ')' | '{' | '}' | ',' | '=' | '<' | '>') => flush(&mut token),
            other => token.push(other),
        }
    }
    flush(&mut token);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pieces(dialect: Dialect, command: &str) -> Vec<String> {
        words(dialect, command).shell
    }

    fn legacy(command: &str) -> Vec<String> {
        words(Dialect::Posix, command).legacy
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
            ("cat 'unclosed;x .env", &["cat", "'unclosed", "x", ".env"]),
        ];
        for (command, wanted) in cases {
            assert_eq!(*wanted, pieces(Dialect::Posix, command), "{command:?}");
        }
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
            ("ls # .env", &["ls"]),
            ("gc 'unclosed .env", &["gc", "unclosed .env"]),
        ];
        for (command, wanted) in cases {
            assert_eq!(*wanted, pieces(Dialect::PowerShell, command), "{command:?}");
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
