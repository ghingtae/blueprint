//! 셸 명령을 낱말로 가른다. 보호 경로가 낱말 하나로 드러나게 하는 것이 목적이고 셸을 그대로 흉내 내지 않는다.

/// 명령을 읽는 셸. 따옴표와 이스케이프 규칙이 다르다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    /// Bash 도구. `sh`, Git Bash.
    Posix,
    /// PowerShell 도구. Git Bash 가 없는 Windows 에서 셸 명령이 이쪽으로 온다.
    PowerShell,
}

/// 낱말 양 끝에서 떼는 글자. `>.env`, `(cat .env)` 처럼 붙여 쓴 연산자를 뗀다.
const EDGE: &[char] = &['<', '>', '|', ';', '&', '(', ')'];

pub(crate) fn tokens(dialect: Dialect, command: &str) -> Vec<String> {
    let raw = match dialect {
        Dialect::Posix => posix(command).unwrap_or_else(|| command.split_whitespace().map(str::to_owned).collect()),
        Dialect::PowerShell => powershell(command),
    };
    raw.iter()
        .map(|t| t.trim_matches(EDGE))
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
        .collect()
}

/// POSIX 셸의 낱말 가르기. Python `shlex.split(command, comments=True)` 를 옮겼다.
/// 다른 점은 하나다. `#` 는 낱말 처음에서만 주석이다(셸과 같다). shlex 는 낱말 중간의 `#` 뒤도 버려서 `a#b; cat .env` 의 `.env` 를 놓쳤다.
/// 따옴표가 닫히지 않았거나 이스케이프 뒤가 비면 `None` 이다. 부르는 쪽이 공백으로만 가른다.
fn posix(command: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut token = String::new();
    // 빈 따옴표(`''`)도 낱말이다.
    let mut started = false;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\r' | '\n' => {
                if started {
                    out.push(std::mem::take(&mut token));
                    started = false;
                }
            }
            '#' if !started => {
                for skipped in chars.by_ref() {
                    if skipped == '\n' {
                        break;
                    }
                }
            }
            '\\' => {
                token.push(chars.next()?);
                started = true;
            }
            '\'' => {
                started = true;
                loop {
                    match chars.next()? {
                        '\'' => break,
                        inner => token.push(inner),
                    }
                }
            }
            '"' => {
                started = true;
                loop {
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
                }
            }
            other => {
                token.push(other);
                started = true;
            }
        }
    }
    if started {
        out.push(token);
    }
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

    fn posix_tokens(command: &str) -> Vec<String> {
        tokens(Dialect::Posix, command)
    }

    /// 기대값은 Python 판의 `guard.command_tokens` 가 같은 입력에 돌려주는 값이다.
    #[test]
    fn posix_words_match_what_shlex_gives() {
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
            ("cat 'unclosed .env", &["cat", "'unclosed", ".env"]),
            ("cat .env\\", &["cat", ".env\\"]),
            ("", &[]),
        ];
        for (command, wanted) in cases {
            assert_eq!(*wanted, posix_tokens(command), "{command:?}");
        }
    }

    /// shlex 는 낱말 중간의 `#` 뒤를 버린다. 셸은 버리지 않는다. 셸을 따른다.
    #[test]
    fn a_hash_inside_a_word_does_not_hide_the_rest_of_the_line() {
        assert_eq!(vec!["echo", "a#b", "cat", ".env"], posix_tokens("echo a#b; cat .env"));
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
            assert_eq!(*wanted, tokens(Dialect::PowerShell, command), "{command:?}");
        }
    }
}
