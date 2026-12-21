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
    /// 주석 안의 글도 낱말로 낸다. 어디가 주석인지를 셸과 다르게 읽으면 그 뒤의 보호 경로를 놓치기 때문이다.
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
        // 따옴표를 어떻게 읽을지 모르는 명령이다. 적힌 그대로와 따옴표를 벗긴 꼴을 함께 낸다.
        Split::Shell => parts
            .flat_map(|word| word.split(OPERATORS))
            .filter(|piece| !piece.is_empty())
            .flat_map(|piece| std::iter::once(piece.to_owned()).chain(unquoted(piece, '\\')))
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
                let body: String = chars.by_ref().take_while(|skipped| *skipped != '\n').collect();
                if split == Split::Shell {
                    out.extend(comment_words(&body, '\\'));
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

/// 주석으로 읽은 글에서 뽑은 낱말. 두 가지로 읽어 둘 다 낸다.
/// - 정말 주석일 때. 따옴표와 이스케이프에 뜻이 없으므로 공백, 연산자, 따옴표, `#`, `,` 에서 가른다.
/// - 주석이 아니라 실행되는 글일 때([`unquoted`]). `${x:-;#} .e"nv"` 의 `#` 는 주석이 아니고 셸은 `.env` 를 인자로 넘긴다.
///   어디가 주석인지를 셸만큼 알지 못하므로(매개변수 확장, 확장 패턴, `[[ ]]` 안의 연산자 글자) 그 줄을 실행되는 글로도 읽는다.
fn comment_words(body: &str, escape: char) -> impl Iterator<Item = String> + '_ {
    body.split(|c: char| is_python_space(c) || OPERATORS.contains(&c) || matches!(c, '\'' | '"' | '`' | '#' | ','))
        .filter(|piece| !piece.is_empty())
        .map(str::to_owned)
        .chain(unquoted(body, escape))
}

/// 글을 공백과 연산자에서만 가르고 따옴표와 이스케이프 글자(`escape`)를 지운 낱말. 셸이 따옴표를 벗겨 한 낱말로 넘기는 꼴이다.
/// 따옴표가 어디서 열리고 닫히는지는 보지 않는다. 그것을 잘못 읽은 자리에서 쓰기 때문이다. 지울 글자가 없는 조각은 내지 않는다.
fn unquoted(text: &str, escape: char) -> impl Iterator<Item = String> + '_ {
    let dropped = move |c: char| matches!(c, '\'' | '"') || c == escape;
    text.split(|c: char| is_python_space(c) || OPERATORS.contains(&c))
        .filter(move |piece| piece.contains(dropped))
        .map(move |piece| piece.replace(dropped, ""))
        .filter(|piece| !piece.is_empty())
}

/// PowerShell 의 낱말 가르기. 작은따옴표는 글자 그대로(`''` 는 작은따옴표 하나), 큰따옴표 안과 밖의 이스케이프는 백틱이다.
/// 닫히지 않은 따옴표는 끝까지 읽는다. 연산자와 묶음 글자(`;|&(){},=<>`)에서도 낱말이 끝난다.
/// `-Path:값` 꼴의 인자는 값도 낱말로 낸다. 주석은 줄 주석(`#` 부터 줄 끝)과 블록 주석(`<#` 부터 `#>`)이고, 주석 안의 글도 낱말로 낸다.
fn powershell(command: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut token = String::new();
    let mut chars = command.chars().peekable();
    let flush = |token: &mut String, out: &mut Vec<String>| {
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
                let body: String = chars.by_ref().take_while(|skipped| *skipped != '\n').collect();
                out.extend(comment_words(&body, '`'));
            }
            '<' if chars.next_if_eq(&'#').is_some() => {
                flush(&mut token, &mut out);
                let mut body = String::new();
                while let Some(inner) = chars.next() {
                    if inner == '#' && chars.next_if_eq(&'>').is_some() {
                        break;
                    }
                    body.push(inner);
                }
                out.extend(comment_words(&body, '`'));
            }
            c if c.is_whitespace() || matches!(c, ';' | '|' | '&' | '(' | ')' | '{' | '}' | ',' | '=' | '<' | '>') => {
                flush(&mut token, &mut out)
            }
            other => token.push(other),
        }
    }
    flush(&mut token, &mut out);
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
            ("cat .env;#note", &["cat", ".env", "note"]),
            ("cat .env|#note\ncat x", &["cat", ".env", "note", "cat", "x"]),
            ("echo a#b; cat .env", &["echo", "a#b", "cat", ".env"]),
            ("echo 'a;b' \"c|d\" e\\;f", &["echo", "a;b", "c|d", "e;f"]),
            ("echo '#x' \"#y\"", &["echo", "#x", "#y"]),
            ("echo \"\"#x; cat .env", &["echo", "#x", "cat", ".env"]),
            ("echo ''#x;''#y z", &["echo", "#x", "#y", "z"]),
            ("echo \"\" #x; cat .env", &["echo", "x", "cat", ".env"]),
            // 셸은 `${x:-;#}` 를 낱말 하나로 읽는다. 여기서는 `;` 에서 갈라 `#` 를 주석으로 보므로, 주석 안의 글을 버리면 뒤의 경로를 놓친다.
            ("cat ${x:-;#} .env", &["cat", "${x:-", "}", ".env"]),
            (
                "ls # see '.env', \"a b\"\ncat x",
                &["ls", "see", ".env", "a", "b", ".env,", "a", "b", "cat", "x"],
            ),
            ("cat 'unclosed;x .env", &["cat", "'unclosed", "unclosed", "x", ".env"]),
            // 24차 리뷰 5번. 주석으로 읽은 글이 실은 실행되는 인자다. 따옴표를 벗긴 꼴이 셸이 넘기는 낱말이다.
            ("cat ${x:-;#} .e\"nv\"", &["cat", "${x:-", "}", ".e", "nv", ".env"]),
            (
                "cat ${x:-;#} .claude/\"settings.json\" '.e'n\\v",
                &[
                    "cat",
                    "${x:-",
                    "}",
                    ".claude/",
                    "settings.json",
                    ".e",
                    "n\\v",
                    ".claude/settings.json",
                    ".env",
                ],
            ),
            // 따옴표가 줄을 넘으면 그 뒤는 닫히지 않은 따옴표로 읽힌다. 공백으로 가른 조각도 따옴표를 벗긴다.
            (
                "cat ${x:-;#} \"a\nb\" .e\"nv\"",
                &["cat", "${x:-", "#}", "\"a", "a", "b\"", "b", ".e\"nv\"", ".env"],
            ),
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
            // 23차 리뷰 3번. 블록 주석은 `#>` 에서 끝나고 그 뒤는 실행된다. 주석 안의 글도 낱말로 낸다.
            ("Get-Content <# conf #> .env", &["Get-Content", "conf", ".env"]),
            (
                "Get-Content <# don't #> '.\\my dir\\.env'",
                &["Get-Content", "don", "t", "dont", ".\\my dir\\.env"],
            ),
            (
                "gc <#\n a\n#> .env <# never closed .pem",
                &["gc", "a", ".env", "never", "closed", ".pem"],
            ),
            ("ls # .env", &["ls", ".env"]),
            ("ls # it's '.env'\ngc x", &["ls", "it", "s", ".env", "its", ".env", "gc", "x"]),
            (
                "gc x;# .e\"nv\" .\\d`ir\\.env",
                &["gc", "x", ".e", "nv", ".\\d", "ir\\.env", ".env", ".\\dir\\.env"],
            ),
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
