//! TypeScript, JavaScript 의 괄호 중첩 한도. oxc 는 중첩마다 스택을 쓰고 깊은 괄호에서 시간이 제곱으로 는다.
//! 한도를 넘는 파일은 파서에 넘기지 않고 구문 오류로 돌려준다.
//!
//! 문자열, 템플릿 리터럴, 주석, 정규식 리터럴 안의 괄호는 세지 않는다. 한 줄 주석과 정규식은 ECMAScript 의 줄 끝 글자 넷에서 끝난다. 그 안의 닫는 괄호가 실제 중첩을 상쇄하지 못한다.
//! oxc 가 렉서를 공개하지 않아 직접 훑는다. 알려진 한계가 둘 있다. `/` 가 나눗셈인지 정규식인지는 앞 토큰으로
//! 추정하고(`)` 와 `}` 뒤의 정규식을 나눗셈으로 본다), JSX 의 글 안에 적힌 괄호와 따옴표는 코드로 센다.
//! 그 두 자리에서는 실제보다 얕게 셀 수 있다.

#[derive(Clone, Copy, PartialEq)]
enum Frame {
    Bracket,
    /// 템플릿 리터럴의 `${`. 닫히면 템플릿 글로 돌아간다.
    TemplateExpr,
}

/// 정규식 리터럴 앞에 올 수 있는 낱말. 그 밖의 낱말(식별자, 숫자) 뒤의 `/` 는 나눗셈이다.
const BEFORE_EXPRESSION: [&str; 14] = [
    "return",
    "typeof",
    "instanceof",
    "in",
    "of",
    "new",
    "delete",
    "void",
    "throw",
    "case",
    "do",
    "else",
    "yield",
    "await",
];

/// 괄호 중첩이 `limit` 겹을 넘는 첫 위치.
pub(crate) fn too_deep(source: &str, limit: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut frames: Vec<Frame> = Vec::new();
    let mut regex_may_start = true;
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        match byte {
            b'"' | b'\'' => {
                i = quoted_end(bytes, i);
                regex_may_start = false;
            }
            b'`' => {
                i = template_text_end(bytes, i + 1, &mut frames);
                regex_may_start = false;
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => i = line_end(bytes, i),
            b'/' if bytes.get(i + 1) == Some(&b'*') => i = find(bytes, i + 2, b"*/").map_or(bytes.len(), |at| at + 2),
            b'/' => {
                let regex_end = if regex_may_start { regex_end(bytes, i) } else { None };
                regex_may_start = regex_end.is_none();
                i = regex_end.unwrap_or(i + 1);
            }
            b'(' | b'[' | b'{' => {
                frames.push(Frame::Bracket);
                regex_may_start = true;
                i += 1;
            }
            b')' | b']' => {
                frames.pop();
                regex_may_start = false;
                i += 1;
            }
            b'}' => {
                i = match frames.pop() {
                    Some(Frame::TemplateExpr) => template_text_end(bytes, i + 1, &mut frames),
                    _ => i + 1,
                };
                regex_may_start = false;
            }
            _ if is_word(byte) => {
                let end = bytes
                    .get(i..)
                    .map_or(bytes.len(), |rest| i + rest.iter().take_while(|b| is_word(**b)).count());
                let word = source.get(i..end).unwrap_or_default();
                regex_may_start = BEFORE_EXPRESSION.contains(&word);
                i = end;
            }
            _ if byte.is_ascii_whitespace() => i += 1,
            _ => {
                regex_may_start = true;
                i += 1;
            }
        }
        if frames.len() > limit {
            return Some(i.saturating_sub(1));
        }
    }
    None
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$' || byte >= 0x80
}

fn find(bytes: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    bytes
        .get(from..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|at| from + at)
}

/// `at` 이 ECMAScript 의 줄 끝 글자(`\n`, `\r`, U+2028, U+2029)에서 시작하는가.
fn line_terminator_at(bytes: &[u8], at: usize) -> bool {
    match bytes.get(at) {
        Some(b'\n' | b'\r') => true,
        Some(0xE2) => bytes.get(at + 1) == Some(&0x80) && matches!(bytes.get(at + 2), Some(0xA8 | 0xA9)),
        _ => false,
    }
}

fn line_end(bytes: &[u8], from: usize) -> usize {
    (from..bytes.len()).find(|at| line_terminator_at(bytes, *at)).unwrap_or(bytes.len())
}

/// 따옴표 문자열이 끝난 다음 위치. 닫히지 않으면 줄 끝이다(문자열은 줄을 넘지 못한다).
fn quoted_end(bytes: &[u8], open: usize) -> usize {
    let quote = bytes.get(open).copied();
    let mut i = open + 1;
    while let Some(&byte) = bytes.get(i) {
        match byte {
            b'\\' => i += 1,
            b'\n' | b'\r' => return i,
            _ if Some(byte) == quote => return i + 1,
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

/// 템플릿 글을 `from` 부터 읽는다. 닫는 백틱 다음 위치, 또는 `${` 를 만나면 그 다음 위치(식 안으로 들어간다)를 돌려준다.
fn template_text_end(bytes: &[u8], from: usize, frames: &mut Vec<Frame>) -> usize {
    let mut i = from;
    while let Some(&byte) = bytes.get(i) {
        match byte {
            b'\\' => i += 1,
            b'`' => return i + 1,
            b'$' if bytes.get(i + 1) == Some(&b'{') => {
                frames.push(Frame::TemplateExpr);
                return i + 2;
            }
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

/// `/` 에서 시작하는 정규식 리터럴이 끝난 다음 위치. 같은 줄에서 닫히지 않으면 정규식이 아니다.
fn regex_end(bytes: &[u8], open: usize) -> Option<usize> {
    let mut in_class = false;
    let mut i = open + 1;
    while let Some(&byte) = bytes.get(i) {
        match byte {
            b'\\' => i += 1,
            _ if line_terminator_at(bytes, i) => return None,
            b'[' => in_class = true,
            b']' => in_class = false,
            b'/' if !in_class => return Some(i + 1),
            _ => {}
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::too_deep;

    fn nested(n: usize) -> String {
        format!("x = {}1{};", "(".repeat(n), ")".repeat(n))
    }

    #[test]
    fn real_nesting_past_the_limit_is_found() {
        assert_eq!(None, too_deep(&nested(1000), 1000));
        assert_eq!(Some(4 + 1000), too_deep(&nested(1001), 1000));
        assert!(too_deep(&"[{(".repeat(400), 1000).is_some());
    }

    /// 2차 리뷰 12번. 문자열과 주석 속 닫는 괄호가 실제 중첩을 상쇄했다.
    #[test]
    fn closers_inside_strings_comments_templates_and_regexes_do_not_cancel_nesting() {
        let wrap = |fake: &str| format!("x = {}1{};", format!("({fake} + ").repeat(1500), ")".repeat(1500));
        for fake in ["\")\"", "')'", "`)`", "/* ) */ 0", "/\\)/.source", "`${0})`"] {
            assert!(too_deep(&wrap(fake), 1000).is_some(), "{fake}");
        }
        let line_comments = format!("x = {}1{};", "( // )\n".repeat(1500), ")".repeat(1500));
        assert!(too_deep(&line_comments, 1000).is_some());
    }

    #[test]
    fn openers_inside_strings_comments_templates_and_regexes_are_not_nesting() {
        let many = "(".repeat(5000);
        for source in [
            format!("x = \"{many}\";"),
            format!("x = '{many}';"),
            format!("x = `{many}`;"),
            format!("// {many}\nx = 1;"),
            format!("/* {many} */ x = 1;"),
            format!("x = /[{many}]/;"),
        ] {
            assert_eq!(None, too_deep(&source, 1000), "{}", source.get(..12).unwrap_or_default());
        }
        let flat = "f(a / 2, b / 3);\n".repeat(5000);
        assert_eq!(None, too_deep(&flat, 1000), "나눗셈은 정규식이 아니다");
        let templates = "x = `a${f(`b${g(1)}`)}c`;\n".repeat(2000);
        assert_eq!(None, too_deep(&templates, 1000));
    }

    /// 3차 리뷰 9번. U+2028, U+2029 도 한 줄 주석을 끝낸다. 그 뒤는 코드다.
    #[test]
    fn a_unicode_line_separator_ends_a_line_comment() {
        for separator in ['\u{2028}', '\u{2029}'] {
            let source = format!("// comment{separator}x = {}1{};", "(".repeat(1001), ")".repeat(1001));
            assert!(too_deep(&source, 1000).is_some(), "{separator:?}");
        }
        let regex = format!("x = /a\u{2028}{}/;", "(".repeat(1001));
        assert!(too_deep(&regex, 1000).is_some(), "정규식은 줄을 넘지 못한다");
    }

    #[test]
    fn nesting_inside_a_template_expression_is_real() {
        let source = format!("x = `${{{}1{}}}`;", "(".repeat(1500), ")".repeat(1500));
        assert!(too_deep(&source, 1000).is_some());
    }
}
