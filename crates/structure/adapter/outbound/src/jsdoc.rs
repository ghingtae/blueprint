//! JSDoc 주석 읽기. oxc 는 JSDoc 안의 타입 식을 구문 트리로 만들지 않으므로 직접 읽는다.
//!
//! 읽는 것은 tsc 가 읽던 두 가지다.
//! - 태그 뒤의 `{타입 식}`. 안의 `import("x")` 를 의존으로 읽고, 타입을 받는 태그면 타입 식의 문법 오류를 찾는다.
//! - `@import ... from "x"` 태그.
//!
//! 의존은 tsc 와 같거나 더 넓게 읽는다. tsc 가 읽는 의존을 놓치지 않는 쪽으로 정했다.
//! - 태그는 주석 어디서나 인정한다. 다만 `{...}`, `@import` 절, 중괄호 없는 타입 안의 문자열 속 `@` 는 태그가 아니다(`"@team/pkg"`).
//! - 어떤 태그든 본문의 모든 `{...}` 에서 `import("x")` 를 읽는다(tsc 는 타입을 받는 태그에서만 읽는다).
//! - 첫 태그 앞의 설명 글은 읽지 않는다. 산문 속 `import("x")` 는 의존이 아니다.
//!
//! 문법 오류는 tsc 가 타입 식으로 읽는 자리에서만 찾는다. 태그 바로 뒤의 `{...}`, 매개변수 이름 뒤의 `{...}`,
//! 중괄호 없이 타입을 적어도 되는 태그(`@type`, `@this`, `@enum`, `@extends` 들)의 타입이다. 산문 속의 `{` 는 오류로 보지 않는다.
//!
//! 공백은 ECMAScript 의 공백이다(U+00A0, U+3000 같은 글자도 든다). 줄 처음의 `*` 는 공백으로 바꿔 두므로
//! 타입은 태그 다음 줄에서 시작해도 되고 줄을 넘어 이어져도 된다.

use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_span::SourceType;

use crate::js_depth;

/// 이보다 깊은 괄호 중첩은 타입 파서에 넘기지 않는다. 소스 본문의 한도와 같다.
const MAX_TYPE_DEPTH: usize = 1000;

/// 주석 하나에서 찾은 것. 위치는 모두 원본 소스의 바이트 위치다.
#[derive(Default)]
pub(crate) struct JsDoc {
    pub(crate) imports: Vec<(usize, String)>,
    pub(crate) errors: Vec<(usize, String)>,
}

/// 타입 식을 받는 태그.
const TYPED_TAGS: [&str; 18] = [
    "type",
    "param",
    "arg",
    "argument",
    "returns",
    "return",
    "typedef",
    "property",
    "prop",
    "this",
    "enum",
    "template",
    "satisfies",
    "throws",
    "exception",
    "implements",
    "augments",
    "extends",
];
/// 중괄호 없이 타입을 적어도 되는 태그. tsc 는 태그 뒤에서 바로 타입을 읽고, 타입이 없으면 오류다.
const BARE_TYPE_TAGS: [&str; 6] = ["type", "this", "enum", "implements", "augments", "extends"];
/// 타입을 이름 뒤에 적어도 되는 태그(`@param name {type}`).
const NAME_FIRST_TAGS: [&str; 5] = ["param", "arg", "argument", "property", "prop"];

/// `content` 는 `/**` 와 `*/` 사이의 글, `base` 는 그 글이 원본에서 시작하는 위치다.
pub(crate) fn read(content: &str, base: usize) -> JsDoc {
    let text = blank_line_prefixes(content);
    let mut reader = Reader {
        text: &text,
        bytes: text.as_bytes(),
        base,
        found: JsDoc::default(),
    };
    let mut at = 0;
    while let Some((tag_at, name_end)) = reader.next_tag(at, false) {
        let name = reader.slice(tag_at + 1, name_end);
        at = if name == "import" {
            reader.import_tag(name_end)
        } else {
            reader.tag_body(name_end, name)
        };
    }
    // 중괄호 없는 타입을 읽는 첫 줄과 `{...}` 가 겹치면 같은 의존을 두 번 읽는다.
    reader.found.imports.sort();
    reader.found.imports.dedup();
    reader.found
}

/// 줄 처음의 공백과 `*` 하나를 같은 길이의 공백으로 바꾼다. 위치가 원본과 그대로 맞는다.
fn blank_line_prefixes(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    for (i, line) in content.split_inclusive('\n').enumerate() {
        let rest = line.trim_start_matches([' ', '\t']);
        let indent = line.len() - rest.len();
        let star = usize::from(rest.starts_with('*') && (i > 0 || indent == 0));
        out.extend(std::iter::repeat_n(' ', indent + star));
        out.push_str(rest.get(star..).unwrap_or_default());
    }
    out
}

fn is_quote(byte: u8) -> bool {
    matches!(byte, b'"' | b'\'' | b'`')
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$'
}

/// ECMAScript 의 WhiteSpace 와 LineTerminator.
fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

struct Reader<'t> {
    text: &'t str,
    bytes: &'t [u8],
    base: usize,
    found: JsDoc,
}

impl<'t> Reader<'t> {
    fn byte(&self, at: usize) -> Option<u8> {
        self.bytes.get(at).copied()
    }

    /// 구분 글자(ASCII) 사이만 자르므로 글자 경계가 어긋나지 않는다. 어긋나면 빈 글이다.
    fn slice(&self, from: usize, to: usize) -> &'t str {
        self.text.get(from..to).unwrap_or_default()
    }

    /// `at` 이 `@이름` 의 시작이면 이름이 끝나는 위치.
    fn tag_at(&self, at: usize) -> Option<usize> {
        if self.byte(at) != Some(b'@') {
            return None;
        }
        let name_len = self.bytes.get(at + 1..)?.iter().take_while(|b| b.is_ascii_alphanumeric()).count();
        (name_len > 0).then_some(at + 1 + name_len)
    }

    /// `from` 부터 다음 태그. (`@` 위치, 이름이 끝나는 위치). `skip_strings` 면 문자열 속 `@` 를 건너뛴다.
    fn next_tag(&self, from: usize, skip_strings: bool) -> Option<(usize, usize)> {
        let mut i = from;
        while let Some(byte) = self.byte(i) {
            if let Some(name_end) = self.tag_at(i) {
                return Some((i, name_end));
            }
            let string_end = if skip_strings && is_quote(byte) { self.string_end(i) } else { None };
            i = string_end.unwrap_or(i + 1);
        }
        None
    }

    /// 따옴표에서 시작하는 문자열이 끝나는 위치(닫는 따옴표 다음). 따옴표가 아니거나 같은 줄에서 닫히지 않으면 `None`.
    fn string_end(&self, at: usize) -> Option<usize> {
        let quote = self.byte(at).filter(|b| is_quote(*b))?;
        let mut i = at + 1;
        while let Some(byte) = self.byte(i) {
            match byte {
                b'\\' => i += 1,
                b'\n' if quote != b'`' => return None,
                _ if byte == quote => return Some(i + 1),
                _ => {}
            }
            i += 1;
        }
        None
    }

    /// `word` 가 `at` 에서 낱말 경계로 시작하는가.
    fn word_at(&self, at: usize, word: &str) -> bool {
        let starts = self.bytes.get(at..).is_some_and(|rest| rest.starts_with(word.as_bytes()));
        let before = at.checked_sub(1).and_then(|p| self.byte(p)).is_some_and(is_word);
        starts && !before && !self.byte(at + word.len()).is_some_and(is_word)
    }

    fn skip_space(&self, at: usize) -> usize {
        let rest = self.text.get(at..).unwrap_or_default();
        at + (rest.len() - rest.trim_start_matches(is_space).len())
    }

    /// `at` 에서 시작하는 공백 글자의 바이트 길이. 공백이 아니면 `None`.
    fn space_at(&self, at: usize) -> Option<usize> {
        let c = self.text.get(at..)?.chars().next()?;
        is_space(c).then_some(c.len_utf8())
    }

    fn line_end(&self, from: usize) -> usize {
        self.bytes
            .get(from..)
            .and_then(|rest| rest.iter().position(|b| *b == b'\n'))
            .map_or(self.bytes.len(), |n| from + n)
    }

    fn import_found(&mut self, quote_at: usize, end: usize) {
        self.found
            .imports
            .push((self.base + quote_at, unescape(self.slice(quote_at + 1, end - 1))));
    }

    fn error(&mut self, at: usize, message: impl Into<String>) {
        self.found.errors.push((self.base + at, message.into()));
    }

    /// `@import { X } from "x"`. 중괄호 밖의 낱말 `from` 다음에 오는 문자열이 모듈이다.
    /// 문자열을 통째로 건너뛰므로 파일 이름 안의 `from` 이나 `@` 에 속지 않는다. 다음 태그를 찾기 시작할 위치를 돌려준다.
    fn import_tag(&mut self, start: usize) -> usize {
        let mut depth = 0usize;
        let mut i = start;
        while let Some(byte) = self.byte(i) {
            match byte {
                b'{' => depth += 1,
                b'}' => depth = depth.saturating_sub(1),
                _ if is_quote(byte) => match self.string_end(i) {
                    // from 없이 나온 문자열: `@import "x"` 는 tsc 가 받지 않는 형태다. 건너뛴다.
                    Some(end) => {
                        i = end;
                        continue;
                    }
                    None => {
                        self.error(i, "JSDoc @import 의 문자열이 닫히지 않았다");
                        return self.line_end(i);
                    }
                },
                b'@' if self.tag_at(i).is_some() => return i,
                _ if depth == 0 && self.word_at(i, "from") => {
                    let quote_at = self.skip_space(i + 4);
                    if self.byte(quote_at).is_some_and(is_quote) {
                        return match self.string_end(quote_at) {
                            Some(end) => {
                                self.import_found(quote_at, end);
                                end
                            }
                            None => {
                                self.error(quote_at, "JSDoc @import 의 문자열이 닫히지 않았다");
                                self.line_end(quote_at)
                            }
                        };
                    }
                    i += 3;
                }
                _ => {}
            }
            i += 1;
        }
        i
    }

    /// 태그 본문을 다음 태그 앞까지 읽는다. 모든 `{...}` 에서 `import("x")` 를 읽고, tsc 가 타입 식으로 읽는 자리는 문법도 본다.
    fn tag_body(&mut self, start: usize, name: &str) -> usize {
        let typed = TYPED_TAGS.contains(&name);
        let first = self.skip_space(start);
        let mut checked_brace = None;
        let mut i = start;
        if typed && self.byte(first) == Some(b'{') {
            checked_brace = Some(first);
        } else if BARE_TYPE_TAGS.contains(&name) {
            let end = self.bare_type_end(first);
            let expr = self.slice(first, end);
            // 타입이 어디서 끝나는지는 추정이다. 의존은 다음 태그 앞까지 넓게 읽는다.
            let next_tag = self.next_tag(first, true).map_or(self.bytes.len(), |(tag, _)| tag);
            self.import_types(first, next_tag);
            if let Some((at, message)) = type_error(expr) {
                // 뒤에 아무것도 없으면 tsc 처럼 태그가 있는 줄을 가리킨다.
                let nothing_follows = first == self.bytes.len();
                self.error(if nothing_follows { start } else { first + at }, message);
            }
            i = end;
        } else if name == "satisfies" {
            self.error(first.min(self.line_end(start)), "JSDoc @satisfies 뒤에는 `{타입}` 이 와야 한다");
        } else if typed {
            // 중괄호 없이 적은 타입(`@returns import("x").T`)은 tsc 가 읽지 않지만 첫 줄의 의존은 읽는다.
            let line_end = self.line_end(first);
            let end = self.next_tag(first, true).map_or(line_end, |(tag, _)| tag.min(line_end));
            self.import_types(first, end);
            if NAME_FIRST_TAGS.contains(&name) {
                let name_end = self.name_end(first, end);
                if self.byte(first) == Some(b'[') {
                    // `[이름 = 기본값]` 의 기본값은 식이다. 괄호 짝만 본다.
                    match name_end.and_then(|close| unbalanced(self.slice(first + 1, close - 1))) {
                        Some((at, message)) => self.error(first + 1 + at, message),
                        None if name_end.is_none() => self.error(first, "JSDoc 매개변수 이름의 `[` 가 닫히지 않았다"),
                        None => {}
                    }
                }
                checked_brace = name_end
                    .map(|after_name| self.skip_space(after_name))
                    .filter(|at| *at < end && self.byte(*at) == Some(b'{'));
            }
        }
        while let Some(byte) = self.byte(i) {
            if self.tag_at(i).is_some() {
                return i;
            }
            if byte != b'{' {
                i += 1;
                continue;
            }
            let Some(close) = self.brace_end(i) else {
                let end = self.next_tag(i + 1, true).map_or(self.bytes.len(), |(tag, _)| tag);
                self.import_types(i + 1, end);
                if checked_brace == Some(i) {
                    self.error(end, "JSDoc 타입 식의 `{` 가 닫히지 않았다");
                }
                return end;
            };
            self.import_types(i + 1, close);
            if checked_brace == Some(i)
                && let Some((at, message)) = type_error(self.slice(i + 1, close))
            {
                self.error(i + 1 + at, message);
            }
            i = close + 1;
        }
        i
    }

    /// `from..end` 에서 매개변수 이름이 끝나는 위치. `[이름 = 기본값]` 은 닫는 `]` 까지가 이름이다.
    fn name_end(&self, from: usize, end: usize) -> Option<usize> {
        if self.byte(from) != Some(b'[') {
            return (from..end).find(|at| self.space_at(*at).is_some() || self.byte(*at) == Some(b'{'));
        }
        let mut depth = 0usize;
        let mut i = from;
        while i < end {
            match self.byte(i)? {
                b'[' => depth += 1,
                b']' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(i + 1);
                    }
                }
                byte if is_quote(byte) => {
                    i = self.string_end(i)?;
                    continue;
                }
                _ => {}
            }
            i += 1;
        }
        None
    }

    /// `open` 의 `{` 와 짝이 맞는 `}` 의 위치. 문자열 안의 중괄호는 세지 않는다.
    fn brace_end(&self, open: usize) -> Option<usize> {
        let mut depth = 0usize;
        let mut i = open;
        while let Some(byte) = self.byte(i) {
            match byte {
                b'{' => depth += 1,
                b'}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ if is_quote(byte) => {
                    i = self.string_end(i)?;
                    continue;
                }
                _ => {}
            }
            i += 1;
        }
        None
    }

    /// `@type` 뒤에 중괄호 없이 적은 타입이 끝나는 위치. 괄호가 열려 있는 동안은 이어지고, 괄호 밖에서는 공백에서 끝난다.
    /// `|`, `&`, `=>` 로 이어지거나 `keyof` 같은 앞말 뒤면 줄을 넘어서도 계속 읽는다. 조건부 타입(`A extends B ? C : D`)도 잇는다.
    fn bare_type_end(&self, start: usize) -> usize {
        let mut depth = 0usize;
        let mut i = start;
        while let Some(byte) = self.byte(i) {
            match byte {
                // tsc 는 중괄호 없는 타입에서 백틱을 템플릿 리터럴로 읽지 않는다. 타입이 거기서 끝난다.
                b'`' => return i,
                _ if is_quote(byte) => match self.string_end(i) {
                    Some(end) => {
                        i = end;
                        continue;
                    }
                    None => return self.line_end(i),
                },
                b'@' if self.tag_at(i).is_some() => return i,
                // 괄호 밖의 `,` 와 조건부 타입 밖의 `:` 는 타입을 끝낸다(`@type Foo: 설명`). 뒤에 공백이 오는 `.` 도 그렇다.
                b',' if depth == 0 => return i,
                b':' if depth == 0 && !self.in_conditional(start, i) => return i,
                b'.' if depth == 0 && self.space_at(i + 1).is_some() => return i,
                b'(' | b'[' | b'{' | b'<' => depth += 1,
                b'>' if i.checked_sub(1).and_then(|p| self.byte(p)) == Some(b'=') => {}
                b')' | b']' | b'}' | b'>' => depth = depth.saturating_sub(1),
                _ if depth == 0 && self.space_at(i).is_some() => {
                    let next = self.skip_space(i);
                    if !self.continues_type(start, i, next) {
                        return i;
                    }
                    i = next;
                    continue;
                }
                _ => {}
            }
            i += 1;
        }
        i
    }

    /// 공백 `gap_start..gap_end` 를 사이에 두고 타입 식이 이어지는가.
    fn continues_type(&self, start: usize, gap_start: usize, gap_end: usize) -> bool {
        let before = self.slice(start, gap_start);
        let after = self.bytes.get(gap_end..).unwrap_or_default();
        let last_word = before.rsplit(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or_default();
        // `?` 와 `:` 는 조건부 타입 안에서만 타입을 잇는다. 밖에서는 산문이다.
        let conditional = self.in_conditional(start, gap_start);
        let joins = |text: &[u8]| text.starts_with(b"|") || text.starts_with(b"&") || text.starts_with(b"=>");
        joins(after)
            || before.ends_with(['|', '&'])
            || before.ends_with("=>")
            || matches!(last_word, "keyof" | "typeof" | "readonly" | "extends" | "infer")
            || self.word_at(gap_end, "extends")
            || conditional && (after.starts_with(b"?") || after.starts_with(b":") || before.ends_with(['?', ':']))
    }

    /// `start..at` 에 낱말 `extends` 가 있는가. 있으면 조건부 타입을 읽는 중이다.
    fn in_conditional(&self, start: usize, at: usize) -> bool {
        self.slice(start, at)
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| word == "extends")
    }

    /// `from..to` 의 타입 식 안의 `import("x")`.
    fn import_types(&mut self, from: usize, to: usize) {
        let mut i = from;
        while i < to {
            if self.byte(i) == Some(b'`') {
                i = self.template_imports(i, to);
                continue;
            }
            if self.byte(i).is_some_and(is_quote) {
                i = self.string_end(i).unwrap_or(to);
                continue;
            }
            if !self.word_at(i, "import") {
                i += 1;
                continue;
            }
            let paren = self.skip_space(i + 6);
            let quote_at = self.skip_space(paren + 1);
            match self.string_end(quote_at) {
                Some(end) if self.byte(paren) == Some(b'(') && end <= to => {
                    self.import_found(quote_at, end);
                    i = end;
                }
                _ => i += 6,
            }
        }
    }

    /// 템플릿 리터럴 타입 `open..` 의 `${...}` 안을 타입 식으로 읽는다. 템플릿이 끝난 다음 위치를 돌려준다.
    fn template_imports(&mut self, open: usize, to: usize) -> usize {
        let mut i = open + 1;
        while i < to {
            match self.byte(i) {
                Some(b'\\') => i += 2,
                Some(b'`') => return i + 1,
                Some(b'$') if self.byte(i + 1) == Some(b'{') => {
                    // 짝을 찾지 못하면 끝까지 타입 식으로 본다. 놓치는 것보다 넓게 읽는다.
                    let close = self.brace_end(i + 1).filter(|close| *close < to).unwrap_or(to);
                    self.import_types(i + 2, close);
                    i = close + 1;
                }
                _ => i += 1,
            }
        }
        to
    }
}

/// JavaScript 문자열 리터럴의 이스케이프를 푼다. tsc 가 모듈 이름으로 쓰는 것은 푼 값이다(`"../infrastructure"`).
fn unescape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let Some(escaped) = chars.next() else {
            break;
        };
        let hex = |chars: &mut std::iter::Peekable<std::str::Chars<'_>>, max: usize| {
            let mut digits = String::new();
            while digits.len() < max
                && let Some(d) = chars.next_if(char::is_ascii_hexdigit)
            {
                digits.push(d);
            }
            u32::from_str_radix(&digits, 16).ok().and_then(char::from_u32)
        };
        match escaped {
            'n' => out.push('\n'),
            't' => out.push('\t'),
            'r' => out.push('\r'),
            'b' => out.push('\u{8}'),
            'f' => out.push('\u{c}'),
            'v' => out.push('\u{b}'),
            '0' => out.push('\0'),
            'x' => out.extend(hex(&mut chars, 2)),
            // `\u{...}` 의 자릿수에는 한도가 없다. 앞에 0 을 얼마든지 붙일 수 있다.
            'u' if chars.next_if_eq(&'{').is_some() => {
                out.extend(hex(&mut chars, usize::MAX));
                chars.next_if_eq(&'}');
            }
            'u' => out.extend(hex(&mut chars, 4)),
            // 줄 잇기. 역슬래시와 줄 끝이 함께 사라진다.
            '\n' => {}
            '\r' => {
                chars.next_if_eq(&'\n');
            }
            other => out.push(other),
        }
    }
    out
}

/// 타입 식의 문법 오류. 괄호 짝은 직접 세고, 나머지 문법은 oxc 의 TypeScript 타입 파서에 맡긴다.
/// JSDoc 에만 있는 표기(`?T`, `T=`, `!T`, `*`, `function(a)`, `Array.<T>`, `...T`)는 TypeScript 문법이 아니므로,
/// 그런 표기가 보이면 괄호 짝만 본다.
fn type_error(expr: &str) -> Option<(usize, String)> {
    if expr.trim().is_empty() {
        return Some((0, "JSDoc 타입 식이 비었다".into()));
    }
    if let Some(error) = unbalanced(expr) {
        return Some(error);
    }
    // 템플릿 리터럴 타입의 `${...}` 안은 `unbalanced` 가 문자열로 보고 세지 않는다.
    if let Some(at) = js_depth::too_deep(expr, MAX_TYPE_DEPTH) {
        return Some((at, too_deep_message()));
    }
    let jsdoc_only = expr.contains(['?', '!', '*'])
        || expr.contains("...")
        || expr.contains(".<")
        || expr.contains("function(")
        || expr.replace("=>", "").contains('=');
    if jsdoc_only {
        return None;
    }
    const PREFIX: &str = "type T = ";
    let wrapped = format!("{PREFIX}{expr}\n;");
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, &wrapped, SourceType::ts()).parse();
    let offset_of = |d: &oxc_diagnostics::OxcDiagnostic| d.labels.iter().map(|l| l.offset() as usize).min().unwrap_or(0);
    let first = parsed.diagnostics.iter().min_by_key(|d| offset_of(d))?;
    let at = offset_of(first).saturating_sub(PREFIX.len());
    Some((at.min(expr.len()), first.to_string()))
}

fn too_deep_message() -> String {
    format!("JSDoc 타입 식의 괄호가 {MAX_TYPE_DEPTH}겹 넘게 중첩돼 해석하지 않는다")
}

/// 괄호 짝이 맞지 않는 자리. 한도보다 깊은 중첩도 여기서 거절한다(`<` 까지 센다).
fn unbalanced(expr: &str) -> Option<(usize, String)> {
    let bytes = expr.as_bytes();
    let mut open: Vec<u8> = Vec::new();
    let mut quote: Option<u8> = None;
    let mut previous = 0u8;
    let mut skip = false;
    for (i, &byte) in bytes.iter().enumerate() {
        let before = std::mem::replace(&mut previous, byte);
        if std::mem::take(&mut skip) {
            continue;
        }
        if let Some(q) = quote {
            match byte {
                b'\\' => skip = true,
                _ if byte == q => quote = None,
                _ => {}
            }
            continue;
        }
        match byte {
            _ if is_quote(byte) => quote = Some(byte),
            b'(' | b'[' | b'{' | b'<' => {
                open.push(byte);
                if open.len() > MAX_TYPE_DEPTH {
                    return Some((i, too_deep_message()));
                }
            }
            b'>' if before == b'=' => {}
            b')' | b']' | b'}' | b'>' => {
                let want = match byte {
                    b')' => b'(',
                    b']' => b'[',
                    b'}' => b'{',
                    _ => b'<',
                };
                if open.pop() != Some(want) {
                    return Some((i, format!("JSDoc 타입 식에서 `{}` 의 짝이 맞지 않는다", char::from(byte))));
                }
            }
            _ => {}
        }
    }
    // 닫히지 않은 문자열이 있으면 괄호 짝을 판정하지 않는다.
    if quote.is_some() {
        return None;
    }
    open.first()
        .map(|o| (expr.len(), format!("JSDoc 타입 식에서 `{}` 가 닫히지 않았다", char::from(*o))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn imports(comment: &str) -> Vec<String> {
        read(comment, 0).imports.into_iter().map(|(_, module)| module).collect()
    }

    fn has_error(comment: &str) -> bool {
        !read(comment, 0).errors.is_empty()
    }

    #[test]
    fn type_imports_and_import_tags_are_read() {
        assert_eq!(["./a"], imports(" @type {import(\"./a\").A} ").as_slice());
        assert_eq!(
            ["../infrastructure/from.js"],
            imports(" @import { X } from \"../infrastructure/from.js\" ").as_slice()
        );
        assert_eq!(["./b"], imports("\n * @import {\n *   X,\n * } from './b'\n ").as_slice());
        assert_eq!(["./c"], imports(" 글 뒤의 @type {import(\"./c\").X} ").as_slice());
        assert_eq!(
            ["./d", "./e"],
            imports(" @param {import('./d').D} d\n * @returns import('./e').E ").as_slice()
        );
        assert!(imports(" 산문 속 import(\"./no\") 는 의존이 아니다 ").is_empty());
    }

    /// 2차 리뷰 1번. 모듈 이름 안의 `@` 를 새 태그로 읽어 scoped package 의존을 놓쳤다.
    #[test]
    fn an_at_sign_inside_a_module_name_is_not_a_tag() {
        assert_eq!(["@team/pkg"], imports(" @type {import(\"@team/pkg\").T} ").as_slice());
        assert_eq!(["@team/pkg"], imports(" @import { X } from \"@team/pkg\" ").as_slice());
        assert_eq!(["@team/pkg"], imports(" @type import(\"@team/pkg\").T ").as_slice());
        assert_eq!(
            ["../@types/x", "./next"],
            imports(" @param {import('../@types/x').X} x\n * @type {import('./next').N} ").as_slice()
        );
        assert!(!has_error(" @type {import(\"@team/pkg\").T} "));
        assert!(!has_error(" @import { X } from \"@team/pkg\" "));
    }

    /// 2차 리뷰 2번. 이스케이프를 풀지 않아 `infrastructure` 가 infrastructure 로 읽히지 않았다.
    #[test]
    fn escapes_in_a_module_name_are_resolved() {
        assert_eq!(
            ["../infrastructure/db"],
            imports(" @import { X } from \"../infra\\u0073tructure/db\" ").as_slice()
        );
        assert_eq!(
            ["../infrastructure/db"],
            imports(" @type {import('../infra\\x73tructure/db').X} ").as_slice()
        );
        assert_eq!("a\u{1F600}b/c'", unescape("a\\u{1F600}b\\/c\\'"));
    }

    #[test]
    fn a_broken_type_expression_is_an_error() {
        assert!(has_error(" @type {Array<} "));
        assert!(has_error(" @type {} "));
        assert!(has_error(" @param {number | } a "));
        assert!(has_error(" @type {Array<string "));
        assert!(has_error(" @import { X } from \"./x "));
        assert!(!has_error(" @type {Array<string>} "));
        assert!(!has_error(" @param {(a: number) => string} f "));
        assert!(!has_error(" @type {?string} "), "JSDoc 전용 표기는 괄호 짝만 본다");
    }

    /// 2차 리뷰 3번. 중괄호 없는 타입과 매개변수 이름 뒤의 타입은 문법 검사를 건너뛰었다.
    #[test]
    fn a_bare_type_and_a_type_after_the_parameter_name_are_checked_too() {
        assert!(has_error(" @type Array< "));
        assert!(has_error(" @param a {number | } "));
        assert!(has_error(" @type number | "));
        assert!(!has_error(" @type Array<string> "));
        assert!(!has_error(" @type Map<string,\n *   number> "));
        assert!(!has_error(" @type string | number 설명이 뒤따른다 "));
        assert!(!has_error(" @type Foo 설명 (괄호가 닫히지 않은 산문 "));
        assert!(!has_error(" @param a {number} 설명 "));
        assert!(!has_error(" @param a 설명에 나오는 {짝 없는 중괄호 "));
        assert!(!has_error(" @returns {string} 설명에 나오는 { 는 산문이다 "));
    }

    /// 3차 리뷰 2번. 템플릿 리터럴 타입의 `${...}` 안은 타입 식이다. 통째로 문자열로 건너뛰어 의존을 놓쳤다.
    #[test]
    fn an_import_inside_a_template_literal_type_is_read() {
        assert_eq!(["@team/pkg"], imports(" @type {`id-${import(\"@team/pkg\").ID}`} ").as_slice());
        assert_eq!(["./a"], imports(" @type {`it's ${import('./a').A}`} ").as_slice());
        assert_eq!(["./b"], imports(" @type `x-${import('./b').B}` ").as_slice());
        assert!(has_error(" @type `x-${string}` "), "tsc 는 중괄호 없는 타입의 백틱을 거절한다");
        assert!(imports(" @type {`${string}-import`} ").is_empty());
    }

    /// 3차 리뷰 3번. 중괄호 없는 조건부 타입의 뒤쪽과, 태그 다음 줄에서 시작하는 타입을 읽지 않았다.
    #[test]
    fn a_bare_conditional_type_and_a_bare_type_on_the_next_line_are_read() {
        assert_eq!(
            ["@team/pkg"],
            imports(" @type string extends string ? import(\"@team/pkg\").T : never ").as_slice()
        );
        assert!(has_error(" @type string extends string ? Array< : never "));
        assert!(has_error(" @type\n * Array< "));
        assert!(has_error(" @type "), "tsc 는 타입이 없는 @type 을 Type expected 로 거절한다");
        assert!(has_error(" @type\n * @param {number} a "));
        assert!(!has_error(" @type\n * 설명 "));
        assert!(!has_error(" @type string |\n *   number "));
        assert!(!has_error(" @type string: 설명 "), "조건부 타입 밖의 `:` 는 타입을 잇지 않는다");
        assert!(!has_error(" @type string, 설명 ") && !has_error(" @type string. 설명 "));
        let after_blank_line = read("\n * @type\n ", 0);
        assert_eq!(
            Some(9),
            after_blank_line.errors.first().map(|(at, _)| *at),
            "뒤가 비면 태그가 있는 줄을 가리킨다"
        );
        assert_eq!(["./late"], imports(" @type Foo 설명\n * import('./late') ").as_slice());
    }

    /// 3차 리뷰를 고치며 tsc 와 견줘 찾은 것. `@this`, `@enum`, `@extends` 들도 중괄호 없는 타입을 받고, `@satisfies` 는 중괄호가 있어야 한다.
    #[test]
    fn the_other_tags_that_take_a_bare_type_are_checked_like_type() {
        for tag in ["this", "enum", "implements", "augments", "extends"] {
            assert!(has_error(&format!(" @{tag} Array< ")), "{tag}");
            assert!(has_error(&format!(" @{tag} {{Array<}} ")), "{tag}");
            assert!(!has_error(&format!(" @{tag} Foo 설명 ")), "{tag}");
        }
        assert!(has_error(" @enum ") && has_error(" @implements "));
        assert_eq!(["./t"], imports(" @this import('./t').T ").as_slice());
        assert!(has_error(" @satisfies Foo "));
        assert!(!has_error(" @satisfies {Foo} "));
    }

    /// 3차 리뷰 4번. `\u{...}` 의 자릿수는 여섯으로 끝나지 않는다. 앞에 0 을 얼마든지 붙일 수 있다.
    #[test]
    fn a_braced_unicode_escape_takes_every_digit() {
        assert_eq!(
            ["../infrastructure/db"],
            imports(" @import {DB} from \"../infra\\u{0000073}tructure/db\" ").as_slice()
        );
        assert_eq!("s", unescape("\\u{00000000073}"));
    }

    /// 3차 리뷰 5번. JavaScript 의 공백은 ASCII 공백만이 아니다.
    #[test]
    fn non_ascii_whitespace_is_whitespace() {
        assert_eq!(["@team/pkg"], imports(" @import { X } from\u{a0}\"@team/pkg\" ").as_slice());
        assert_eq!(["./a"], imports(" @type {import\u{3000}(\u{feff}\"./a\").A} ").as_slice());
    }

    /// 3차 리뷰 6번. `[이름 = 기본값]` 은 이름 하나다. 첫 공백에서 이름을 끊어 뒤의 타입을 검사하지 않았다.
    #[test]
    fn a_type_after_an_optional_parameter_with_a_default_is_checked() {
        assert!(has_error(" @param [a = 1] {number | } "));
        assert!(has_error(" @param [a = [1, 2]] {Array<} "));
        assert!(!has_error(" @param [a = 1] {number} 설명 "));
        assert!(!has_error(" @param [a = 1] 설명에 나오는 {짝 없는 중괄호 "));
        assert!(has_error(" @param [a={] {number} "), "기본값의 괄호 짝도 본다");
    }

    /// 3차 리뷰 10번. 타입 식을 읽는 두 번째 oxc 호출에도 괄호 한도를 건다.
    #[test]
    fn nesting_past_the_limit_inside_a_type_is_refused_before_parsing() {
        let nested = |open: &str, close: &str, n: usize| format!(" @type {{{}string{}}} ", open.repeat(n), close.repeat(n));
        assert!(!has_error(&nested("(", ")", 50)));
        for (open, close) in [("(", ")"), ("Array<", ">"), ("[", "]"), ("`${", "}`")] {
            let found = read(&nested(open, close, 1001), 0);
            assert!(found.errors.iter().any(|(_, message)| message.contains("1000겹")), "{open}");
        }
        assert!(has_error(&nested("(", ")", 200_000)));
    }

    #[test]
    fn positions_point_into_the_original_source() {
        let comment = "*\n * 한글 설명\n * @type {import(\"./a\").A}\n ";
        let found = read(comment, 100);
        let quote = comment.find('"').unwrap();
        assert_eq!(vec![(100 + quote, "./a".to_owned())], found.imports);
    }
}
