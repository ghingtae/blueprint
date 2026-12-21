//! JSDoc 주석이 가리키는 모듈 이름 찾기.
//!
//! 주석의 구조(태그, 중괄호, 줄 처음의 `*`, 템플릿의 짝)를 읽지 않는다. 주석의 첫 `@` 뒤에서 아래 꼴을 모두 찾는다.
//! tsc 가 읽는 의존은 빠짐없이 들고, tsc 가 읽지 않는 것도 든다(태그의 설명 글이나 `@example` 속의 `import("x")`).
//! 첫 `@` 앞은 읽지 않는다. tsc 는 태그 안에서만 타입과 `@import` 를 읽으므로 태그가 시작하기 전의 설명 글에는 의존이 없다.
//! 구조를 읽어 tsc 와 똑같이 맞추려던 손 파서가 리뷰마다 의존을 놓쳤기 때문에 방향을 이렇게 정했다(설계 7.4절).
//!
//! - `import` [`(`] 문자열. 첫 `@` 뒤 어디서든. 앞 글자를 보지 않는다. tsc 는 `(` 가 빠진 `import "x"` 도 타입 자리에서 읽는다.
//! - `@import` 뒤의 문자열. 절의 중괄호 안에 있는 문자열 모두와, 절 다음에 처음 오는 문자열.
//! - `@import` 가 있는 주석에서 그 뒤의 `require` `(` 문자열. tsc 는 `@import` 의 모듈 자리를 식으로 읽는다.
//!
//! 낱말 사이에는 공백, 줄 끝, `*`, `//` 주석이 얼마든지 올 수 있다고 본다. `import`, `require` 의 글자는 `\u0069`, `\u{69}` 꼴로 적어도 된다.
//! 문자열은 tsc 의 스캐너처럼 읽는다. 닫히지 않으면 줄 끝까지가 값이고, 이스케이프를 풀지 못하면 적힌 그대로도 후보로 낸다.
//!
//! 리터럴 하나는 [`MAX_LITERAL`] 바이트까지만 읽는다. 넘으면 그 주석을 해석하지 않았다고 알린다(`refused`).
//! 닫히지 않는 리터럴을 여러 번 적어 읽는 시간을 제곱으로 늘리는 입력을 막는다. 조용히 건너뛰지 않으므로 의존을 숨기지 못한다.

use std::cell::Cell;

/// 리터럴 하나의 길이 한도(바이트). 모듈 이름은 경로라 이보다 길 수 없다.
pub(crate) const MAX_LITERAL: usize = 4096;
/// 템플릿 리터럴의 `${` 를 이보다 깊게 따라가지 않는다. 스택을 지키려는 한도다.
const MAX_TEMPLATE_DEPTH: usize = 64;

/// 주석 하나에서 찾은 것. 위치는 주석 안의 바이트 위치다.
pub(crate) struct Dependencies {
    /// (여는 따옴표의 위치, 모듈 이름). 위치 순서다.
    pub(crate) modules: Vec<(usize, String)>,
    /// 한도를 넘어 읽지 않은 리터럴이 시작하는 위치.
    pub(crate) refused: Option<usize>,
}

/// `comment` 는 `/*` 와 `*/` 사이의 글.
pub(crate) fn dependencies(comment: &str) -> Dependencies {
    let scan = Scan {
        text: comment,
        bytes: comment.as_bytes(),
        refused: Cell::new(None),
    };
    let mut found = Vec::new();
    let mut first_import_tag = None;
    // 한도를 넘은 리터럴이 하나라도 있으면 그 파일은 오류다. 더 읽지 않는다. 읽는 시간이 주석 길이에 비례하게 남는다.
    let in_limit = |scan: &Scan| scan.refused.get().is_none();
    // tsc 는 태그 안에서만 타입과 `@import` 를 읽는다. 첫 `@` 앞의 설명 글에는 의존이 없다.
    let Some(first_at) = scan.bytes.iter().position(|byte| *byte == b'@') else {
        return Dependencies {
            modules: found,
            refused: None,
        };
    };
    for at in (first_at..scan.bytes.len()).take_while(|_| in_limit(&scan)) {
        let Some(end) = scan.keyword(at, "import") else {
            continue;
        };
        scan.call_argument(end, Paren::Optional, &mut found);
        if at.checked_sub(1).and_then(|before| scan.byte(before)) == Some(b'@') {
            first_import_tag.get_or_insert(end);
            scan.import_tag(end, LineComments::Code, &mut found);
            scan.import_tag(end, LineComments::Skipped, &mut found);
        }
    }
    if let Some(from) = first_import_tag {
        for at in (from..scan.bytes.len()).take_while(|_| in_limit(&scan)) {
            if let Some(end) = scan.keyword(at, "require") {
                scan.call_argument(end, Paren::Required, &mut found);
            }
        }
    }
    found.sort();
    found.dedup();
    Dependencies {
        modules: found,
        refused: scan.refused.get(),
    }
}

/// 낱말과 문자열 사이의 `(` 가 있어야 하는가. tsc 는 타입 자리의 `import` 뒤에서 `(` 가 없어도 문자열을 인자로 읽는다.
/// 식의 `require` 는 `(` 가 있어야 호출이다.
#[derive(Clone, Copy)]
enum Paren {
    Optional,
    Required,
}

/// `@import` 절 안의 `//` 를 어떻게 볼 것인가. 어느 쪽이 맞는지 가리지 않고 두 가지로 다 읽는다.
#[derive(Clone, Copy, PartialEq)]
enum LineComments {
    Code,
    Skipped,
}

/// 리터럴 하나. `values` 는 모듈 이름 후보이고 `${` 가 든 템플릿이면 비어 있다.
struct Literal {
    end: usize,
    values: Vec<String>,
}

struct Scan<'t> {
    text: &'t str,
    bytes: &'t [u8],
    refused: Cell<Option<usize>>,
}

fn is_quote(byte: u8) -> bool {
    matches!(byte, b'"' | b'\'' | b'`')
}

/// ECMAScript 의 WhiteSpace 와 LineTerminator.
fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

/// `@import` 절에서 중괄호 밖에 올 수 있는 글자. 이름(이스케이프 포함), `,`, `* as` 와 그 사이의 공백, 줄 처음의 `*` 다.
fn in_import_clause(c: char) -> bool {
    is_space(c) || c.is_alphanumeric() || matches!(c, '*' | ',' | '_' | '$' | '\\') || !c.is_ascii()
}

fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

impl Scan<'_> {
    /// 한도를 넘은 리터럴. 후보를 내지 않고 따옴표 다음부터 다시 훑게 한다.
    fn refuse(&self, quote_at: usize) -> Literal {
        self.refused
            .set(Some(self.refused.get().map_or(quote_at, |earlier| earlier.min(quote_at))));
        Literal {
            end: quote_at + 1,
            values: Vec::new(),
        }
    }

    fn byte(&self, at: usize) -> Option<u8> {
        self.bytes.get(at).copied()
    }

    fn char_at(&self, at: usize) -> Option<char> {
        self.text.get(at..)?.chars().next()
    }

    fn starts_with(&self, at: usize, what: &str) -> bool {
        self.bytes.get(at..).is_some_and(|rest| rest.starts_with(what.as_bytes()))
    }

    /// `at` 에서 `word` 가 시작하면 끝나는 위치. 글자마다 `\uXXXX`, `\u{X}` 꼴도 받는다.
    fn keyword(&self, at: usize, word: &str) -> Option<usize> {
        let mut i = at;
        for want in word.chars() {
            i = match self.char_at(i)? {
                c if c == want => i + c.len_utf8(),
                '\\' => {
                    let (escaped, end) = self.unicode_escape(i)?;
                    (escaped == want).then_some(end)?
                }
                _ => return None,
            };
        }
        Some(i)
    }

    /// `at` 의 `\uXXXX` 나 `\u{X}` 가 뜻하는 글자와 끝나는 위치.
    fn unicode_escape(&self, at: usize) -> Option<(char, usize)> {
        if !self.starts_with(at, "\\u") {
            return None;
        }
        let digits_at = at + 2;
        let hex_len = |from: usize| {
            self.bytes
                .get(from..)
                .map_or(0, |rest| rest.iter().take_while(|b| b.is_ascii_hexdigit()).count())
        };
        let (from, to, end) = if self.byte(digits_at) == Some(b'{') {
            let to = digits_at + 1 + hex_len(digits_at + 1);
            (self.byte(to) == Some(b'}')).then_some((digits_at + 1, to, to + 1))?
        } else {
            (hex_len(digits_at) >= 4).then_some((digits_at, digits_at + 4, digits_at + 4))?
        };
        let code = u32::from_str_radix(self.text.get(from..to)?, 16).ok()?;
        Some((char::from_u32(code)?, end))
    }

    /// 낱말 사이에 올 수 있는 것을 건너뛴다. 공백, 줄 끝, 줄 처음의 `*`, `//` 주석이다.
    fn skip_filler(&self, mut at: usize) -> usize {
        loop {
            match self.char_at(at) {
                Some(c) if is_space(c) || c == '*' => at += c.len_utf8(),
                Some('/') if self.byte(at + 1) == Some(b'/') => at = self.line_end(at),
                _ => return at,
            }
        }
    }

    fn line_end(&self, from: usize) -> usize {
        let rest = self.text.get(from..).unwrap_or_default();
        rest.char_indices()
            .find(|(_, c)| is_line_end(*c))
            .map_or(self.bytes.len(), |(n, _)| from + n)
    }

    /// 낱말 뒤의 문자열. `import("x")`, `require("x")` 의 첫 인자다.
    fn call_argument(&self, after_word: usize, paren: Paren, found: &mut Vec<(usize, String)>) {
        let after_filler = self.skip_filler(after_word);
        let quote = match (self.byte(after_filler), paren) {
            (Some(b'('), _) => self.skip_filler(after_filler + 1),
            (_, Paren::Optional) => after_filler,
            (_, Paren::Required) => return,
        };
        if self.byte(quote).is_some_and(is_quote) {
            found.extend(self.literal(quote, 0).values.into_iter().map(|value| (quote, value)));
        }
    }

    /// `@import` 뒤의 문자열. tsc 는 `@import` [이름] [`,`] [`* as 이름` | `{...}`] [`from`] 다음 자리의 문자열을 모듈로 읽는다.
    /// `from` 이 없어도 읽고, `{...}` 가 깨져 있으면 그 안의 문자열을 읽기도 한다.
    /// 그래서 중괄호 안의 문자열은 모두 내고, 중괄호 밖에서는 절에 올 수 있는 글자만 지나 처음 만나는 문자열 하나를 낸다.
    /// 절에 올 수 없는 글자를 중괄호 밖에서 만나면 그 뒤는 모듈 자리가 아니다(산문 속의 `@import at-rule`).
    fn import_tag(&self, start: usize, comments: LineComments, found: &mut Vec<(usize, String)>) {
        let mut depth = 0usize;
        let mut i = start;
        while let Some(c) = self.char_at(i).filter(|_| self.refused.get().is_none()) {
            match c {
                '"' | '\'' | '`' => {
                    let literal = self.literal(i, 0);
                    found.extend(literal.values.into_iter().map(|value| (i, value)));
                    if depth == 0 {
                        return;
                    }
                    i = literal.end;
                    continue;
                }
                '/' if comments == LineComments::Skipped && self.byte(i + 1) == Some(b'/') => {
                    i = self.line_end(i);
                    continue;
                }
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                _ if depth == 0 && !in_import_clause(c) => return,
                _ => {}
            }
            i += c.len_utf8();
        }
    }

    /// `quote_at` 의 따옴표에서 시작하는 리터럴. tsc 의 `scanString`, `scanTemplateAndSetTokenValue` 를 따른다.
    fn literal(&self, quote_at: usize, depth: usize) -> Literal {
        let quote = self.byte(quote_at).map_or('"', char::from);
        let template = quote == '`';
        let body_at = quote_at + 1;
        let mut value = String::new();
        let mut exact = true;
        let mut i = body_at;
        let body_end = loop {
            let Some(c) = self.char_at(i) else {
                break i;
            };
            if c == quote {
                break i;
            }
            if i - quote_at > MAX_LITERAL {
                return self.refuse(quote_at);
            }
            match c {
                '\\' => {
                    let escape = self.escape(i, template);
                    exact &= escape.exact;
                    value.push_str(&escape.value);
                    i = escape.end;
                }
                '\n' | '\r' if !template => break i,
                '\r' => {
                    value.push('\n');
                    i += if self.byte(i + 1) == Some(b'\n') { 2 } else { 1 };
                }
                '$' if template && self.byte(i + 1) == Some(b'{') => {
                    return match self.template_end(i, depth) {
                        Some(end) => Literal { end, values: Vec::new() },
                        None => self.refuse(quote_at),
                    };
                }
                _ => {
                    value.push(c);
                    i += c.len_utf8();
                }
            }
        };
        let raw = self.text.get(body_at..body_end).unwrap_or_default();
        let mut values = vec![value];
        if !exact {
            values.push(raw.to_owned());
        }
        Literal {
            end: (body_end + 1).min(self.bytes.len()).max(body_end),
            values,
        }
    }

    /// `at` 의 `${` 부터 템플릿 리터럴이 닫힌 다음 위치. `${...}` 안의 문자열과 템플릿을 건너뛴다. 한도를 넘으면 `None`.
    fn template_end(&self, at: usize, depth: usize) -> Option<usize> {
        if depth >= MAX_TEMPLATE_DEPTH {
            return None;
        }
        let mut braces = 0usize;
        let mut i = at;
        while let Some(byte) = self.byte(i) {
            if i - at > MAX_LITERAL {
                return None;
            }
            match byte {
                b'\\' if braces == 0 => i += 1,
                b'`' if braces == 0 => return Some(i + 1),
                b'$' if braces == 0 && self.byte(i + 1) == Some(b'{') => {
                    braces = 1;
                    i += 1;
                }
                _ if braces > 0 && is_quote(byte) => {
                    i = self.literal(i, depth + 1).end;
                    // 안쪽에서 한도를 넘었으면 바깥도 더 읽지 않는다. 다시 내려가면 읽는 시간이 깊이의 지수로 는다.
                    if self.refused.get().is_some() {
                        return None;
                    }
                    continue;
                }
                b'{' if braces > 0 => braces += 1,
                b'}' if braces > 0 => braces -= 1,
                _ => {}
            }
            i += 1;
        }
        Some(i)
    }

    /// `at` 의 `\` 에서 시작하는 이스케이프. tsc 의 `scanEscapeSequence` 를 따른다. 풀지 못한 것은 적힌 그대로가 값이다.
    fn escape(&self, at: usize, template: bool) -> Escape {
        let done = |value: &str, end: usize| Escape {
            value: value.to_owned(),
            end,
            exact: true,
        };
        let kept = |end: usize| Escape {
            value: self.text.get(at..end).unwrap_or_default().to_owned(),
            end,
            exact: false,
        };
        let Some(c) = self.char_at(at + 1) else {
            return kept(self.bytes.len());
        };
        let after = at + 1 + c.len_utf8();
        let hex_run = |from: usize, max: usize| {
            self.bytes
                .get(from..)
                .map_or(0, |rest| rest.iter().take(max).take_while(|b| b.is_ascii_hexdigit()).count())
        };
        match c {
            '0'..='7' => {
                let max = if c <= '3' { 3 } else { 2 };
                let len = self
                    .bytes
                    .get(at + 1..)
                    .map_or(1, |rest| rest.iter().take(max).take_while(|b| matches!(b, b'0'..=b'7')).count());
                let end = at + 1 + len;
                let code = self.text.get(at + 1..end).and_then(|digits| u32::from_str_radix(digits, 8).ok());
                match code.and_then(char::from_u32) {
                    // 템플릿에서는 `\0` 만 맞는 표기다. 나머지 8진 표기는 tsc 가 버전에 따라 다르게 읽으므로 두 값을 다 낸다.
                    Some(value) => Escape {
                        value: value.to_string(),
                        end,
                        exact: !template || (c == '0' && len == 1 && !self.byte(end).is_some_and(|b| b.is_ascii_digit())),
                    },
                    None => kept(end),
                }
            }
            'b' => done("\u{8}", after),
            't' => done("\t", after),
            'n' => done("\n", after),
            'v' => done("\u{b}", after),
            'f' => done("\u{c}", after),
            'r' => done("\r", after),
            'u' if self.byte(after) == Some(b'{') => {
                let digits = hex_run(after + 1, usize::MAX);
                let digits_end = after + 1 + digits;
                let closed = self.byte(digits_end) == Some(b'}');
                let end = digits_end + usize::from(closed);
                let code = self
                    .text
                    .get(after + 1..digits_end)
                    .and_then(|hex| u32::from_str_radix(hex, 16).ok());
                match code.and_then(char::from_u32).filter(|_| closed) {
                    Some(value) => done(&value.to_string(), end),
                    None => kept(end),
                }
            }
            'u' => match self.code_unit(after) {
                Some(high @ 0xD800..=0xDBFF) => match self.starts_with(after + 4, "\\u").then(|| self.code_unit(after + 6)).flatten() {
                    Some(low @ 0xDC00..=0xDFFF) => {
                        let code = 0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00);
                        char::from_u32(code).map_or_else(|| kept(after + 10), |value| done(&value.to_string(), after + 10))
                    }
                    _ => kept(after + 4),
                },
                Some(unit) => char::from_u32(unit).map_or_else(|| kept(after + 4), |value| done(&value.to_string(), after + 4)),
                None => kept(after + hex_run(after, 4)),
            },
            'x' => {
                let digits = hex_run(after, 2);
                let code = self
                    .text
                    .get(after..after + digits)
                    .and_then(|hex| u32::from_str_radix(hex, 16).ok());
                match code.and_then(char::from_u32).filter(|_| digits == 2) {
                    Some(value) => done(&value.to_string(), after + 2),
                    None => kept(after + digits),
                }
            }
            // 줄 잇기. 역슬래시와 줄 끝이 함께 사라진다.
            '\r' if self.byte(after) == Some(b'\n') => done("", after + 1),
            '\n' | '\r' | '\u{2028}' | '\u{2029}' => done("", after),
            other => done(&other.to_string(), after),
        }
    }

    /// `at` 의 16진수 네 자리.
    fn code_unit(&self, at: usize) -> Option<u32> {
        let digits = self.text.get(at..at + 4)?;
        digits
            .bytes()
            .all(|b| b.is_ascii_hexdigit())
            .then(|| u32::from_str_radix(digits, 16).ok())
            .flatten()
    }
}

struct Escape {
    value: String,
    end: usize,
    exact: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modules(comment: &str) -> Vec<String> {
        dependencies(comment).modules.into_iter().map(|(_, module)| module).collect()
    }

    #[test]
    fn import_calls_and_import_tags_are_found() {
        assert_eq!(["./a"], modules("* @type {import(\"./a\").A} ").as_slice());
        assert_eq!(
            ["../infrastructure/from.js"],
            modules("* @import { X } from \"../infrastructure/from.js\" ").as_slice()
        );
        assert_eq!(["./b"], modules("*\n * @import {\n *   X,\n * } from './b'\n ").as_slice());
        assert_eq!(["./c"], modules("* 글 뒤의 @type {import(\"./c\").X} ").as_slice());
        assert_eq!(
            ["./d", "./e"],
            modules("* @param {import('./d').D} d\n * @returns import('./e').E ").as_slice()
        );
        assert_eq!(["./t"], modules("* @this import('./t').T ").as_slice());
        assert_eq!(["./late"], modules("* @type Foo 설명\n * import('./late') ").as_slice());
        assert_eq!(
            ["} "],
            modules("* @type {`${string}-import`} ").as_slice(),
            "괄호 없는 import 뒤의 백틱도 문자열로 읽는다"
        );
        assert!(modules("* @param {string} a 'quoted' 산문과 require('./no') ").is_empty());
    }

    /// tsc 가 읽지 않는 자리도 읽는다. 의도한 차이다(parity/expected_diffs.toml 의 jsdoc-superset).
    #[test]
    fn more_than_tsc_reads_is_found() {
        assert_eq!(["./prose"], modules("* @param a 설명 속 import(\"./prose\") ").as_slice());
        assert_eq!(
            ["./ex"],
            modules("*\n * @example\n * const a = await import('./ex');\n ").as_slice()
        );
        assert_eq!(["./m"], modules("* @type {a.ximport('./m')} ").as_slice());
        assert_eq!(["./style.css"], modules("* @example\n * import './style.css'; ").as_slice());
    }

    /// 무작위 주석(parity/fuzz_jsdoc.py)이 찾은 것. tsc 는 타입 자리에서 `(` 가 빠진 `import "x"` 를 고쳐 읽는다.
    #[test]
    fn an_import_type_missing_its_parenthesis_is_found() {
        assert!(modules("* @type {import(\n * import`m8`{X}@example ").contains(&"m8".to_owned()));
        assert!(modules("* @type {import(\\u0069mport\"m7\", Xasrequire @typedef(import(`m3`) ").contains(&"m7".to_owned()));
        assert!(modules("* @type {import([,\n * 'm6'\\u0069mport`m8`>\\u0069mport\\[\n * require('m5') ").contains(&"m8".to_owned()));
        assert_eq!(["./a"], modules("* @type {import './a'} ").as_slice());
        assert!(
            modules("* @import X from f(require './no') ").is_empty(),
            "require 는 괄호가 있어야 호출이다"
        );
    }

    #[test]
    fn an_at_sign_inside_a_module_name_is_not_a_tag() {
        assert_eq!(["@team/pkg"], modules("* @type {import(\"@team/pkg\").T} ").as_slice());
        assert_eq!(["@team/pkg"], modules("* @import { X } from \"@team/pkg\" ").as_slice());
        assert_eq!(["@team/pkg"], modules("* @type import(\"@team/pkg\").T ").as_slice());
        assert_eq!(
            ["../@types/x", "./next"],
            modules("* @param {import('../@types/x').X} x\n * @type {import('./next').N} ").as_slice()
        );
    }

    /// 5차 리뷰 4번. 줄 처음의 `*` 는 `\n` 뒤에만 오지 않는다. CR, U+2028, U+2029 뒤에도 온다.
    #[test]
    fn a_line_prefix_after_any_line_terminator_does_not_hide_the_module() {
        for newline in ["\n", "\r", "\r\n", "\u{2028}", "\u{2029}"] {
            let comment = format!("* @type {{import({newline} * '../infrastructure/db').T}} ");
            assert_eq!(["../infrastructure/db"], modules(&comment).as_slice(), "{newline:?}");
            let tag = format!("* @import {{ X }}{newline} * from{newline} * '../infrastructure/db' ");
            assert_eq!(["../infrastructure/db"], modules(&tag).as_slice(), "{newline:?}");
        }
        assert_eq!(["./a"], modules("* @type {import(// 설명\n * './a').T} ").as_slice());
    }

    /// 3차 리뷰 2번, 5차 리뷰 5번. 템플릿의 짝을 맞추지 않으므로 어떻게 중첩해도 안의 import 를 본다.
    #[test]
    fn an_import_inside_any_template_nesting_is_found() {
        assert_eq!(["@team/pkg"], modules("* @type {`id-${import(\"@team/pkg\").ID}`} ").as_slice());
        assert_eq!(["./a"], modules("* @type {`it's ${import('./a').A}`} ").as_slice());
        assert_eq!(
            ["../infrastructure/db"],
            modules("* @type {`${`}` | import('../infrastructure/db').T}`} ").as_slice()
        );
        assert_eq!(["./deep"], modules("* @type {`${`${`${import('./deep').T}`}`}`} ").as_slice());
    }

    #[test]
    fn escapes_are_resolved_the_way_tsc_resolves_them() {
        let one = |literal: &str| modules(&format!("* @type {{import({literal})}} "));
        assert_eq!(["../infrastructure/db"], one("\"../infra\\u0073tructure/db\"").as_slice());
        assert_eq!(["../infrastructure/db"], one("'../infra\\x73tructure/db'").as_slice());
        assert_eq!(["../infrastructure/db"], one("'../infra\\u{0000073}tructure/db'").as_slice());
        assert_eq!(["a\u{1F600}b/c'"], one("'a\\uD83D\\uDE00b\\/c\\''").as_slice());
        assert_eq!(["m\n8"], one("'m\\012\\8'").as_slice());
        assert_eq!(["ab"], one("'a\\\r\nb'").as_slice());
        assert_eq!(["a * b"], one("'a\\\n * b'").as_slice());
        assert_eq!(["m"], one("`m`").as_slice());
        assert_eq!(["m"], one("'m\n * ").as_slice(), "닫히지 않은 문자열은 줄 끝까지다");
    }

    /// 풀지 못한 이스케이프는 tsc 처럼 적힌 그대로 두고, 문자열 원문도 후보로 낸다.
    #[test]
    fn an_escape_that_cannot_be_resolved_keeps_the_raw_text_as_a_candidate_too() {
        assert_eq!(
            ["m\\q\\u{110000}\\xZZ", "mq\\u{110000}\\xZZ"],
            modules("* @type {import('m\\q\\u{110000}\\xZZ')} ").as_slice()
        );
        assert_eq!(
            ["a\\uD800b"],
            modules("* @type {import('a\\uD800b')} ").as_slice(),
            "짝 없는 서로게이트"
        );
    }

    #[test]
    fn the_keyword_may_be_written_with_escapes_and_spaced_out() {
        assert_eq!(["./a"], modules("* @type {\\u0069mport('./a').T} ").as_slice());
        assert_eq!(["./b"], modules("* @\\u{69}mport {X} from './b' ").as_slice());
        assert_eq!(["./c"], modules("* @type {import\u{3000}(\u{feff}\"./c\").A} ").as_slice());
        assert_eq!(["@team/pkg"], modules("* @import { X } from\u{a0}\"@team/pkg\" ").as_slice());
    }

    /// tsc 는 `@import` 의 절이 깨졌으면 절 안의 문자열을, `from` 이 없으면 그냥 다음 문자열을, 모듈 자리가 식이면 그 안의 require 를 읽는다.
    #[test]
    fn every_string_tsc_could_take_as_the_module_of_an_import_tag_is_found() {
        assert_eq!(["a", "m"], modules("* @import {from 'a' as X} from 'm' ").as_slice());
        assert_eq!(["a", "m"], modules("* @import {\"a\" as X} from 'm' ").as_slice());
        assert_eq!(["m"], modules("* @import {X} 'm' ").as_slice());
        assert_eq!(["m"], modules("* @import X = require('m') ").as_slice());
        assert_eq!(["m"], modules("* @import {X} from `a${require('m')}` ").as_slice());
        assert!(modules("* @import {X} from //'no'\n'm' ").contains(&"m".to_owned()));
        assert!(modules("* @import {X} from // it's\n'm' ").contains(&"m".to_owned()));
        assert_eq!(["a"], modules("* @import {X} from 'a' with { type: 'json' } ").as_slice());
        assert_eq!(["a", "b"], modules("* @import X from 'a'\n * @import Y from 'b' ").as_slice());
        assert_eq!(
            ["a"],
            modules("* @import X from 'a'\n * @param {string} s 'the \"name\"' ").as_slice()
        );
        assert_eq!(["m"], modules("* @import {X @foo} from 'm' ").as_slice());
        assert!(
            modules("* @import X from f('no') ").is_empty(),
            "모듈 자리의 식 안에서는 require 와 import 호출만 읽는다"
        );
    }

    /// 첫 태그 앞의 설명 글은 tsc 가 타입으로 읽지 않는다. 산문의 `import("x")` 와 코드 표기 `` `import` `` 가 의존이 되지 않는다.
    #[test]
    fn the_description_before_the_first_tag_is_not_read() {
        assert!(modules("* 산문 속 import(\"./no\") 와 `import` 또는 `require` \n * 예: import './no';\n ").is_empty());
        assert_eq!(["./yes"], modules("* 산문 import('./no')\n * @type {import('./yes')} ").as_slice());
    }

    /// 산문이 `@import` 를 말할 때(CSS 의 at-rule) 뒤따르는 따옴표를 모듈로 읽지 않는다. typescript/lib 의 lib.dom.d.ts 에 있는 글이다.
    #[test]
    fn prose_that_mentions_the_import_tag_is_not_a_module() {
        let prose = "* corresponding to the @import at-rule which imported the stylesheet. If it wasn't imported using @import, the value is null. ";
        assert!(modules(prose).is_empty());
    }

    #[test]
    fn positions_are_those_of_the_opening_quote() {
        let comment = "*\n * 한글 설명\n * @type {import(\"./a\").A}\n ";
        assert_eq!(vec![(comment.find('"').unwrap(), "./a".to_owned())], dependencies(comment).modules);
    }

    /// 닫히지 않는 리터럴을 되풀이해 읽는 시간을 제곱으로 늘리는 입력. 한도에서 멈추고, 멈췄다고 알린다.
    #[test]
    fn a_literal_past_the_limit_is_refused_and_reported_not_skipped() {
        let nested = format!("* @import {{X}} from {}", "`${".repeat(200_000));
        assert_eq!(Some(nested.find('`').unwrap()), dependencies(&nested).refused);
        let repeated = format!("@{}", "import(`${".repeat(200_000));
        assert_eq!(Some(8), dependencies(&repeated).refused);
        let long = format!("* @type {{import('{}')}} ", "a".repeat(MAX_LITERAL + 1));
        assert!(dependencies(&long).refused.is_some());
        let fits = format!("* @type {{import('{}')}} ", "a".repeat(MAX_LITERAL - 1));
        assert_eq!((1, None), (modules(&fits).len(), dependencies(&fits).refused));
        let many = format!("@{}", "import(`".repeat(20_000));
        assert_eq!((20_000, None), (modules(&many).len(), dependencies(&many).refused));
    }
}
