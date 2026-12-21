//! JSDoc 주석의 타입 식에서 문법 오류(A12)를 찾는다. oxc 는 JSDoc 안의 타입 식을 구문 트리로 만들지 않으므로 직접 읽는다.
//!
//! 최선 노력이다. tsc 가 내는 JSDoc 진단을 모두 내지는 못한다(설계 7.4절의 알려진 한계).
//! 읽는 시간은 주석 길이의 제곱까지 든다. 그래서 주석 하나의 길이에 한도를 두고, 넘으면 읽지 않고 오류로 알린다.
//! 의존은 여기서 읽지 않는다. `raw_scan` 이 파일 원문에서 따로 찾으므로, 여기서 구조를 잘못 읽어도 의존은 숨지 않는다.
//!
//! 문법 오류는 tsc 가 타입 식으로 읽는 자리에서만 찾는다. 태그 바로 뒤의 `{...}`, 매개변수 이름 뒤의 `{...}`,
//! 중괄호 없이 타입을 적어도 되는 태그(`@type`, `@this`, `@enum`, `@extends` 들)의 타입이다. 산문 속의 `{` 는 오류로 보지 않는다.
//! `@import` 는 모듈 문자열이 닫히지 않은 것만 본다.
//!
//! 태그는 주석 어디서나 인정한다. 다만 `{...}`, `@import` 절, 중괄호 없는 타입 안의 문자열 속 `@` 는 태그가 아니다(`"@team/pkg"`).
//! 공백은 ECMAScript 의 공백이다(U+00A0, U+3000 같은 글자도 든다). 줄 처음의 `*` 는 공백으로 바꿔 두므로
//! 타입은 태그 다음 줄에서 시작해도 되고 줄을 넘어 이어져도 된다.

use std::cell::Cell;

use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_parser::config::TokensParserConfig;
use oxc_span::SourceType;
use oxc_syntax::identifier::{is_identifier_part, is_identifier_start};

use crate::script::{NAME_LETTER_TSC_DOES_NOT_KNOW, has_a_letter_tsc_does_not_know, name_tokens};

/// 이보다 깊은 괄호 중첩은 타입 파서에 넘기지 않는다. 소스 본문의 한도와 같다.
const MAX_TYPE_DEPTH: usize = 1000;

/// 이보다 긴 주석은 태그가 있으면 읽지 않고 오류로 알린다. 태그마다 짝과 닫는 따옴표를 주석 끝까지 찾으므로 읽는 시간이 길이의 제곱까지 든다.
/// 한도 안의 가장 느린 입력이 0.1초 안팎이다(실측, 릴리스 빌드). JS 라이브러리 12,113개 파일에서 가장 긴 주석은 22 KiB 다(설계 7.4절).
const MAX_COMMENT_BYTES: usize = 32 * 1024;

/// 주석 하나에서 찾은 문법 오류. 위치는 원본 소스의 바이트 위치다.
#[derive(Default)]
pub(crate) struct JsDoc {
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
/// 타입 자리에서 뒤에 `.` 이 와도 이름으로 다시 읽히지 않는 낱말. 타입이 거기서 끝난다.
/// tsc 는 `string`, `any`, `object` 같은 나머지 타입 낱말 열 개를 `.` 앞에서는 이름으로 다시 읽는다(`parseKeywordAndNoDot`).
const TYPES_NEVER_A_NAME: [&str; 5] = ["void", "null", "true", "false", "this"];
/// 중괄호 없이 적으면 tsc 가 타입이 아니라 클래스 이름을 읽는 태그(`Foo.Bar<T>`).
const CLASS_NAME_TAGS: [&str; 3] = ["implements", "augments", "extends"];
/// 타입을 이름 뒤에 적어도 되는 태그(`@param name {type}`).
const NAME_FIRST_TAGS: [&str; 5] = ["param", "arg", "argument", "property", "prop"];

/// `content` 는 `/**` 와 `*/` 사이의 글, `base` 는 그 글이 원본에서 시작하는 위치다.
pub(crate) fn read(content: &str, base: usize) -> JsDoc {
    if content.len() > MAX_COMMENT_BYTES && content.contains('@') {
        let message = format!(
            "JSDoc 주석이 {} KiB 를 넘어 타입 식의 문법을 읽지 않는다. 주석을 나눈다",
            MAX_COMMENT_BYTES / 1024
        );
        return JsDoc {
            errors: vec![(base, message)],
        };
    }
    let text = blank_line_prefixes(content);
    let mut reader = Reader {
        text: &text,
        bytes: text.as_bytes(),
        base,
        found: JsDoc::default(),
        unclosed: Default::default(),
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
    reader.found
}

/// 줄 처음의 공백과 `*` 하나를 같은 길이의 공백으로 바꾼다. 공백은 tsc 가 공백으로 보는 글자 모두다(U+00A0, U+3000 들). 위치가 원본과 그대로 맞는다. 줄은 ECMAScript 의 줄 끝 글자 넷에서 갈린다.
fn blank_line_prefixes(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    for (i, line) in content.split_inclusive(['\n', '\r', '\u{2028}', '\u{2029}']).enumerate() {
        let rest = line.trim_start_matches(|c| is_space(c) && !is_line_end(c));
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

fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// tsc 의 `isWhiteSpaceLike`. ECMAScript 의 공백과 줄 끝에 U+0085, U+200B 를 더한 것이다.
fn is_space(c: char) -> bool {
    is_line_end(c)
        || matches!(
            c,
            '\t' | '\u{b}' | '\u{c}' | ' ' | '\u{85}' | '\u{a0}' | '\u{1680}' | '\u{2000}'
                ..='\u{200b}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
        )
}

struct Reader<'t> {
    text: &'t str,
    bytes: &'t [u8],
    base: usize,
    found: JsDoc,
    /// 따옴표 종류마다, 닫는 따옴표를 찾지 못한 마지막 탐색이 시작한 곳과 멈춘 곳([`Reader::string_end`]).
    unclosed: [Cell<(usize, usize)>; 3],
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

    /// `at` 의 `{` 가 `{@link`, `{@linkcode`, `{@linkplain` 의 시작인가. tsc 의 `isJSDocLinkTag` 가 아는 이름은 이 셋이다.
    /// tsc 의 JSDoc 스캐너는 이름에 `-`, 유니코드의 이름 글자(결합 문자와 가운데점도 든다), `\u` 이스케이프도 넣는다. 그런 글자가 붙으면 다른 이름이다(`{@link-foo}`).
    fn link_at(&self, at: usize) -> bool {
        self.tag_at(at + 1).is_some_and(|name_end| {
            let goes_on = self
                .text
                .get(name_end..)
                .and_then(|rest| rest.chars().next())
                .is_some_and(|c| is_identifier_part(c) || matches!(c, '-' | '\\'));
            matches!(self.slice(at + 2, name_end), "link" | "linkcode" | "linkplain") && !goes_on
        })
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
    ///
    /// 닫히지 않은 탐색은 시작한 곳과 멈춘 곳을 적어 둔다. 그 사이의 같은 따옴표는 앞 탐색이 `\` 뒤의 글자로 건너뛴 것이고,
    /// 거기서 시작한 탐색은 앞 탐색과 같은 글자를 밟아 똑같이 닫히지 않는다. 적어 두지 않으면 닫히지 않는 따옴표가 이어진 주석에서
    /// 따옴표마다 끝까지 다시 읽어, 태그 수까지 곱해 길이의 세제곱이 든다(11차 리뷰 3번).
    fn string_end(&self, at: usize) -> Option<usize> {
        let quote = self.byte(at).filter(|b| is_quote(*b))?;
        let unclosed = self.unclosed.get(usize::from(quote == b'"') + 2 * usize::from(quote == b'`'))?;
        let (from, stopped) = unclosed.get();
        if from < at && at < stopped {
            return None;
        }
        let mut i = at + 1;
        while let Some(byte) = self.byte(i) {
            match byte {
                b'\\' => i += 1,
                b'\n' if quote != b'`' => break,
                _ if byte == quote => return Some(i + 1),
                _ => {}
            }
            i += 1;
        }
        unclosed.set((at, i));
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
        let rest = self.bytes.get(from..).unwrap_or_default();
        rest.iter().position(|b| *b == b'\n').map_or(self.bytes.len(), |n| from + n)
    }

    fn error(&mut self, at: usize, message: impl Into<String>) {
        self.found.errors.push((self.base + at, message.into()));
    }

    /// `@import { X } from "x"`. 중괄호 밖의 낱말 `from` 다음에 오는 문자열이 모듈이다. 닫히지 않은 문자열만 오류로 낸다.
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
                            Some(end) => end,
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

    /// 태그 본문을 다음 태그 앞까지 읽는다. tsc 가 타입 식으로 읽는 자리의 문법을 본다.
    fn tag_body(&mut self, start: usize, name: &str) -> usize {
        let typed = TYPED_TAGS.contains(&name);
        let first = self.skip_space(start);
        let mut checked_brace = None;
        let mut i = start;
        if typed && self.byte(first) == Some(b'{') {
            checked_brace = Some(first);
        } else if BARE_TYPE_TAGS.contains(&name) {
            let end = if CLASS_NAME_TAGS.contains(&name) {
                self.class_name_end(first)
            } else {
                self.bare_type_end(first)
            };
            let expr = self.slice(first, end);
            // tsc 는 중괄호 없는 타입을 숫자, 문자열, 부호로 시작하지 못한다(`@type "a" | "b"` 는 Type expected 다).
            if expr.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '"' | '\'' | '-' | '+')) {
                self.error(first, "JSDoc 의 중괄호 없는 타입은 리터럴로 시작하지 못한다. `{...}` 로 싼다");
            } else if let Some((at, message)) = type_error(expr) {
                // 뒤에 아무것도 없으면 tsc 처럼 태그가 있는 줄을 가리킨다.
                let nothing_follows = first == self.bytes.len();
                self.error(if nothing_follows { start } else { first + at }, message);
            }
            i = end;
        } else if name == "satisfies" {
            self.error(first.min(self.line_end(start)), "JSDoc @satisfies 뒤에는 `{타입}` 이 와야 한다");
        } else if typed {
            let line_end = self.line_end(first);
            let end = self.next_tag(first, true).map_or(line_end, |(tag, _)| tag.min(line_end));
            if NAME_FIRST_TAGS.contains(&name) {
                let name_end = self.name_end(first, end);
                if self.byte(first) == Some(b'[') {
                    // `[이름 = 기본값]` 의 기본값은 식이다. 괄호 짝만 본다. `<` 와 `>` 는 비교 연산자라 세지 않는다.
                    match name_end.and_then(|close| unbalanced(self.slice(first + 1, close - 1), Angles::Operators)) {
                        Some((at, message)) => self.error(first + 1 + at, message),
                        None if name_end.is_none() => self.error(first, "JSDoc 매개변수 이름의 `[` 가 닫히지 않았다"),
                        None => {}
                    }
                }
                // 타입은 이름 다음 줄에서 시작해도 된다. `{@link ...}` 는 타입이 아니다.
                checked_brace = name_end
                    .map(|after_name| self.skip_space(after_name))
                    .filter(|at| self.byte(*at) == Some(b'{') && !self.link_at(*at));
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
                if checked_brace == Some(i) {
                    self.error(end, "JSDoc 타입 식의 `{` 가 닫히지 않았다");
                }
                return end;
            };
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
            // 이름이 줄 끝까지면 거기서 끝난다. 이름이 없으면(`from == end`) 뒤의 `{` 를 타입으로 보지 않는다.
            let stop = (from..end).find(|at| self.space_at(*at).is_some() || self.byte(*at) == Some(b'{'));
            return stop.or((from < end).then_some(end));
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
                    let Some(end) = self.string_end(i) else { break };
                    i = end;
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
        let mut conditional = Conditional {
            read_to: start,
            found: false,
        };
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
                // 괄호 밖의 `,` 와 조건부 타입 밖의 `:` 는 타입을 끝낸다(`@type Foo: 설명`).
                b',' if depth == 0 => return i,
                b':' if depth == 0 && !conditional.at(self, i) => return i,
                // tsc 는 `.` 뒤의 공백을 넘어 이름을 잇는다(`Foo. Bar` 는 `Foo.Bar` 다). 이름이 오지 않으면 Identifier expected 로 거절하므로
                // 점까지 타입에 넣어 파서가 거절하게 한다. 이은 이름 뒤에서 타입이 계속되면(`Foo. Bar.`, `Foo. Bar<`) 끝까지 읽어 문법을 본다.
                // 이름에서 끝나면 점 앞에서 끊는다. tsc 는 `string. 설명` 을 받는데 TypeScript 문법으로는 `string.설명` 이 타입이 아니다.
                b'.' if depth == 0 && self.space_at(i + 1).is_some() => {
                    if self.ends_in_a_type_word(start, i) {
                        return i;
                    }
                    let name_at = self.skip_space(i + 1);
                    let rest = self.text.get(name_at..).unwrap_or_default();
                    let name_len = rest.len() - rest.trim_start_matches(is_identifier_part).len();
                    if !rest.starts_with(is_identifier_start) {
                        return i + 1;
                    }
                    // 이름 뒤의 공백 다음에서 타입이 계속되는가. `<`, `[` 는 같은 줄에 있을 때만 타입을 잇고 `.` 은 줄을 넘어서도 잇는다.
                    // `=>` 는 이름 뒤에서 타입을 잇지 못한다. tsc 는 `Foo. Bar =>` 를 받는다.
                    let name_end = name_at + name_len;
                    let gap_end = self.skip_space(name_end);
                    let glued = gap_end == name_end && gap_end < self.bytes.len();
                    let same_line = !self.slice(name_end, gap_end).contains(is_line_end);
                    if self.two_names_follow_a_break(i + 1, name_at) {
                        return i + 1;
                    }
                    let goes_on = glued
                        || self.continues_type(start, name_end, gap_end, conditional.at(self, name_end))
                            && self.bytes.get(gap_end..gap_end + 2) != Some(b"=>")
                        || same_line && matches!(self.byte(gap_end), Some(b'<' | b'['))
                        || self.dot_at(gap_end);
                    if !goes_on {
                        return i;
                    }
                    i = gap_end;
                    continue;
                }
                b'(' | b'[' | b'{' | b'<' => depth += 1,
                b'>' if i.checked_sub(1).and_then(|p| self.byte(p)) == Some(b'=') => {}
                b')' | b']' | b'}' | b'>' => depth = depth.saturating_sub(1),
                _ if depth == 0 && self.space_at(i).is_some() => {
                    let next = self.skip_space(i);
                    if !self.continues_type(start, i, next, conditional.at(self, i)) && !self.dot_continues_a_name(start, i, next) {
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

    /// `@extends`, `@augments`, `@implements` 뒤에 중괄호 없이 적은 이름이 끝나는 위치. `.` 과 `<` 는 앞 이름에 붙어 있어야 잇는다.
    /// `.` 뒤의 공백은 넘고 줄 끝은 넘지 못한다(점까지 넣어 파서가 거절하게 한다). `<` 부터는 타입이다. 그 밖의 것은 설명이라 읽지 않는다(`@extends Foo | 설명`).
    fn class_name_end(&self, start: usize) -> usize {
        let mut i = start;
        loop {
            let rest = self.text.get(i..).unwrap_or_default();
            if !rest.starts_with(is_identifier_start) {
                return i;
            }
            i += rest.len() - rest.trim_start_matches(is_identifier_part).len();
            match self.byte(i) {
                Some(b'.') => {
                    let name_at = self.skip_space(i + 1);
                    if self.slice(i + 1, name_at).contains(is_line_end) {
                        return i + 1;
                    }
                    i = name_at;
                }
                Some(b'<') => return self.bare_type_end(i),
                _ => return i,
            }
        }
    }

    /// 점 다음 줄에 이름 둘이 같은 줄에 이어지는가. tsc 는 그때 점 뒤의 이름이 빠졌다고 본다(`parseRightSideOfDot`).
    /// `after_dot..name_at` 은 점 뒤의 공백이다.
    fn two_names_follow_a_break(&self, after_dot: usize, name_at: usize) -> bool {
        let rest = self.text.get(name_at..).unwrap_or_default();
        let name_end = name_at + rest.len() - rest.trim_start_matches(is_identifier_part).len();
        let gap_end = self.skip_space(name_end);
        let second_name = self
            .text
            .get(gap_end..)
            .unwrap_or_default()
            .starts_with(|c| is_identifier_start(c) || c == '\\');
        self.slice(after_dot, name_at).contains(is_line_end)
            && gap_end > name_end
            && !self.slice(name_end, gap_end).contains(is_line_end)
            && second_name
    }

    /// 공백 `gap_start..gap_end` 를 사이에 두고 타입 식이 이어지는가. `conditional` 은 공백 앞이 조건부 타입 안인가다.
    fn continues_type(&self, start: usize, gap_start: usize, gap_end: usize, conditional: bool) -> bool {
        let before = self.slice(start, gap_start);
        let after = self.bytes.get(gap_end..).unwrap_or_default();
        let last_word = before.rsplit(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or_default();
        let joins = |text: &[u8]| text.starts_with(b"|") || text.starts_with(b"&") || text.starts_with(b"=>");
        joins(after)
            || before.ends_with(['|', '&'])
            || before.ends_with("=>")
            || matches!(last_word, "keyof" | "typeof" | "readonly" | "extends" | "infer")
            || self.word_at(gap_end, "extends")
            // `?` 와 `:` 는 조건부 타입 안에서만 타입을 잇는다. 밖에서는 산문이다.
            || conditional && (after.starts_with(b"?") || after.starts_with(b":") || before.ends_with(['?', ':']))
    }

    /// 공백 `gap_start..gap_end` 뒤의 `.` 이 앞의 이름을 잇는가. tsc 는 이름 뒤의 공백과 줄 끝을 넘어 `.` 을 읽는다(`Foo . Bar`).
    fn dot_continues_a_name(&self, start: usize, gap_start: usize, gap_end: usize) -> bool {
        let name = self.name_before(start, gap_start);
        self.dot_at(gap_end) && !name.is_empty() && !self.ends_in_a_type_word(start, gap_start)
    }

    /// `at` 에 `.` 토큰이 있는가. `...` 과 `.5` 는 `.` 토큰이 아니다.
    fn dot_at(&self, at: usize) -> bool {
        self.byte(at) == Some(b'.') && !self.byte(at + 1).is_some_and(|b| b == b'.' || b.is_ascii_digit())
    }

    fn name_before(&self, start: usize, end: usize) -> &'t str {
        let before = self.slice(start, end);
        before.rsplit(|c: char| !is_identifier_part(c)).next().unwrap_or_default()
    }

    /// `start..end` 가 `void` 같은 낱말로 끝나는가. 그 뒤의 `.` 은 이름을 잇지 않는다. 점 뒤와 `typeof` 뒤에 적은 것은(`Foo.void`, `typeof this`) 이름이라 잇는다.
    fn ends_in_a_type_word(&self, start: usize, end: usize) -> bool {
        let name = self.name_before(start, end);
        let before = self.slice(start, end - name.len()).trim_end_matches(is_space);
        let after_typeof = before.rsplit(|c: char| !is_identifier_part(c)).next() == Some("typeof");
        TYPES_NEVER_A_NAME.contains(&name) && !before.ends_with('.') && !after_typeof
    }
}

/// `start` 부터 읽은 글에 낱말 `extends` 가 있었는가. 있으면 조건부 타입을 읽는 중이다.
/// 물을 때마다 앞에서 읽은 곳 다음만 읽는다. 묻는 자리는 뒤로 가지 않고, 늘 낱말이 끝난 자리다.
struct Conditional {
    read_to: usize,
    found: bool,
}

impl Conditional {
    fn at(&mut self, reader: &Reader, at: usize) -> bool {
        self.found = self.found
            || reader
                .slice(self.read_to, at)
                .split(|c: char| !c.is_ascii_alphanumeric())
                .any(|word| word == "extends");
        self.read_to = self.read_to.max(at);
        self.found
    }
}

/// 타입 식의 문법 오류. 괄호 짝은 직접 세고, 나머지 문법은 oxc 의 TypeScript 타입 파서에 맡긴다.
/// JSDoc 에만 있는 표기(`?T`, `T=`, `!T`, `*`, `function(a)`, `Array.<T>`, `...T`)는 TypeScript 문법이 아니므로,
/// 그런 표기가 보이면 괄호 짝만 본다.
fn type_error(expr: &str) -> Option<(usize, String)> {
    if expr.trim().is_empty() {
        return Some((0, "JSDoc 타입 식이 비었다".into()));
    }
    if let Some(error) = unbalanced(expr, Angles::Brackets) {
        return Some(error);
    }
    // 템플릿 리터럴 타입의 `${...}` 안은 `unbalanced` 가 문자열로 보고 세지 않는다.
    if let Some(at) = too_deep(expr) {
        return Some((at, too_deep_message()));
    }
    let jsdoc_only = expr.contains(['?', '!', '*'])
        || expr.contains("...")
        || expr.contains(".<")
        || expr.contains("function(")
        || expr.replace("=>", "").contains('=');
    if jsdoc_only {
        // 토큰으로 가르지 않으므로 문자열 안의 글자도 막는다.
        let letter = expr
            .char_indices()
            .find(|(_, c)| has_a_letter_tsc_does_not_know(c.encode_utf8(&mut [0; 4])))?;
        return Some((letter.0, NAME_LETTER_TSC_DOES_NOT_KNOW.into()));
    }
    const PREFIX: &str = "type T = ";
    let wrapped = format!("{PREFIX}{expr}\n;");
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, &wrapped, SourceType::ts())
        .with_config(TokensParserConfig)
        .parse();
    let offset_of = |d: &oxc_diagnostics::OxcDiagnostic| d.labels.iter().map(|l| l.offset() as usize).min().unwrap_or(0);
    let syntax = parsed.diagnostics.iter().map(|d| (offset_of(d), d.to_string()));
    // tsc 가 이름의 글자로 받지 않는 글자는 타입 이름에서도 Invalid character 다(12차 리뷰 4번).
    let letters = name_tokens(&parsed.tokens, &wrapped)
        .filter(|(_, raw)| raw.is_some_and(has_a_letter_tsc_does_not_know))
        .map(|(offset, _)| (offset, NAME_LETTER_TSC_DOES_NOT_KNOW.to_owned()));
    let (offset, message) = syntax.chain(letters).min_by_key(|(offset, _)| *offset)?;
    Some((offset.saturating_sub(PREFIX.len()).min(expr.len()), message))
}

fn too_deep_message() -> String {
    format!("JSDoc 타입 식의 괄호가 {MAX_TYPE_DEPTH}겹 넘게 중첩돼 해석하지 않는다")
}

/// 템플릿 리터럴 타입의 `${...}` 안까지 센 괄호 중첩이 한도를 넘는 첫 위치. `(`, `[`, `{`, `<`, `${` 를 센다.
/// 닫는 괄호는 짝이 맞을 때만 한 겹을 내린다. 짝이 맞지 않는 닫는 괄호로 깊이를 얕게 보이게 할 수 없다.
fn too_deep(expr: &str) -> Option<usize> {
    let bytes = expr.as_bytes();
    // 열린 것들. `$` 는 템플릿의 `${` 다. 닫히면 템플릿 글로 돌아간다.
    let mut open: Vec<u8> = Vec::new();
    let template_text = |from: usize, open: &mut Vec<u8>| {
        let mut i = from;
        while let Some(&byte) = bytes.get(i) {
            match byte {
                b'\\' => i += 1,
                b'`' => return i + 1,
                b'$' if bytes.get(i + 1) == Some(&b'{') => {
                    open.push(b'$');
                    return i + 2;
                }
                _ => {}
            }
            i += 1;
        }
        i
    };
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        match byte {
            b'"' | b'\'' => {
                i += 1;
                while let Some(&inner) = bytes.get(i).filter(|inner| **inner != byte) {
                    i += if inner == b'\\' { 2 } else { 1 };
                }
            }
            b'`' => {
                i = template_text(i + 1, &mut open);
                if open.len() > MAX_TYPE_DEPTH {
                    return Some(i.saturating_sub(1));
                }
                continue;
            }
            b'(' | b'[' | b'{' | b'<' => open.push(byte),
            b'>' if i.checked_sub(1).and_then(|before| bytes.get(before)) == Some(&b'=') => {}
            b')' | b']' | b'>' => {
                let want = match byte {
                    b')' => b'(',
                    b']' => b'[',
                    _ => b'<',
                };
                if open.last() == Some(&want) {
                    open.pop();
                }
            }
            b'}' => match open.last() {
                Some(b'$') => {
                    open.pop();
                    i = template_text(i + 1, &mut open);
                    continue;
                }
                Some(b'{') => {
                    open.pop();
                }
                _ => {}
            },
            _ => {}
        }
        if open.len() > MAX_TYPE_DEPTH {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// `<` 와 `>` 를 무엇으로 볼 것인가.
#[derive(Clone, Copy, PartialEq)]
enum Angles {
    /// 타입 식. 짝이 맞아야 하는 괄호다.
    Brackets,
    /// 식. 비교 연산자다.
    Operators,
}

/// 괄호 짝이 맞지 않는 자리. 한도보다 깊은 중첩도 여기서 거절한다.
fn unbalanced(expr: &str, angles: Angles) -> Option<(usize, String)> {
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
            b'<' | b'>' if angles == Angles::Operators => {}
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

    fn has_error(comment: &str) -> bool {
        !read(comment, 0).errors.is_empty()
    }

    /// 2차 리뷰 1번. 모듈 이름 안의 `@` 는 새 태그가 아니다.
    #[test]
    fn an_at_sign_inside_a_module_name_is_not_a_tag() {
        assert!(!has_error(" @type import(\"@team/pkg\").T "));
        assert!(!has_error(" @type {import(\"@team/pkg\").T} "));
        assert!(!has_error(" @import { X } from \"@team/pkg\" "));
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

    #[test]
    fn a_template_literal_type_needs_braces() {
        assert!(has_error(" @type `x-${string}` "), "tsc 는 중괄호 없는 타입의 백틱을 거절한다");
        assert!(!has_error(" @type {`x-${string}`} "));
    }

    /// 3차 리뷰 3번. 중괄호 없는 조건부 타입의 뒤쪽과, 태그 다음 줄에서 시작하는 타입을 읽지 않았다.
    #[test]
    fn a_bare_conditional_type_and_a_bare_type_on_the_next_line_are_read() {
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
        assert!(has_error(" @satisfies Foo "));
        assert!(!has_error(" @satisfies {Foo} "));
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

    /// 5차 리뷰 4번. 줄 처음의 `*` 는 CR, U+2028, U+2029 뒤에도 온다. 남은 `*` 가 JSDoc 전용 표기로 읽혀 문법 검사를 건너뛰었다.
    #[test]
    fn a_line_prefix_after_any_line_terminator_is_blanked() {
        for newline in ["\n", "\r", "\r\n", "\u{2028}", "\u{2029}"] {
            assert!(has_error(&format!(" @type {{number |{newline} * }} ")), "{newline:?}");
            assert!(!has_error(&format!(" @type {{number |{newline} * string}} ")), "{newline:?}");
        }
    }

    /// 5차 리뷰 6번. 뒤에 이름이 오지 않는 마지막 점은 tsc 가 Identifier expected 로 거절한다.
    #[test]
    fn a_bare_type_ending_in_a_dot_is_an_error_unless_a_name_follows() {
        assert!(has_error(" @type Foo. "));
        assert!(has_error(" @type Foo. (see) "));
        assert!(has_error(" @type Foo. @param {string} a "));
        assert!(!has_error(" @type string. 설명 "));
        assert!(!has_error(" @type Foo.\n * bar "));
    }

    /// 5차 리뷰 7번. 이름 다음 줄에서 시작하는 타입도 tsc 는 타입으로 읽는다. `{@link}` 는 타입이 아니다.
    #[test]
    fn a_type_on_the_line_after_the_parameter_name_is_checked() {
        assert!(has_error(" @param [a = 1]\n * {number | } "));
        assert!(has_error(" @param a\n * {number | } "));
        assert!(has_error(" @param a\n *\n * {number | } "));
        assert!(!has_error(" @param a\n * {number} 설명 "));
        assert!(!has_error(" @param a\n * {@link Foo} 설명 "));
        assert!(!has_error(" @param a {@link Foo} 설명 "));
        assert!(!has_error(" @param a 설명\n * {number | } "));
    }

    /// 5차 리뷰 8번. 기본값은 식이다. `<` 와 `>` 는 비교 연산자이지 타입 괄호가 아니다.
    #[test]
    fn a_comparison_in_a_default_value_is_not_a_type_bracket() {
        assert!(!has_error(" @param [a = 1 < 2] {boolean} "));
        assert!(!has_error(" @param [a = 3 > 0] {boolean} "));
        assert!(has_error(" @param [a = (1] {boolean} "));
    }

    /// 5차 리뷰 9번. 템플릿 리터럴 타입의 `${...}` 안에서도 `<` 를 센다.
    #[test]
    fn generic_nesting_inside_a_template_interpolation_counts_toward_the_limit() {
        let inside = |n: usize| format!(" @type {{`${{{}string{}}}`}} ", "Array<".repeat(n), ">".repeat(n));
        assert!(!has_error(&inside(50)));
        for n in [1001, 2000] {
            let found = read(&inside(n), 0);
            assert!(found.errors.iter().any(|(_, message)| message.contains("1000겹")), "{n}");
        }
        let flat = format!(" @type {{{}string}} ", "Array<string> | ".repeat(2000));
        assert!(!has_error(&flat), "깊이가 아니라 개수가 많은 타입은 받는다");
    }

    /// 6차 리뷰 14번. 타입 자리의 `{@...}` 가운데 타입이 아닌 것은 `{@link}`, `{@linkcode}`, `{@linkplain}` 뿐이다.
    #[test]
    fn only_the_three_link_tags_are_not_a_type_after_the_name() {
        assert!(has_error(" @param [a=1]\n {@code foo} "));
        assert!(has_error(" @param x {@oops} "));
        assert!(has_error(" @param x {@linkx Foo} "));
        assert!(has_error(" @param x {@ link Foo} "));
        for link in ["link", "linkcode", "linkplain"] {
            assert!(!has_error(&format!(" @param x {{@{link} Foo}} ")), "{link}");
        }
    }

    /// 7차 리뷰 18번. tsc 는 태그 이름에 `-` 와 유니코드 글자, `\u` 이스케이프를 넣어 읽는다. `{@link-foo}` 는 링크가 아니다.
    #[test]
    fn a_link_tag_name_ends_where_tsc_ends_it() {
        // 8차 리뷰 5번. 가운데점, 결합 문자, 폭 없는 이음 글자도 tsc 가 이름에 넣는다.
        let unicode_parts = [
            "link\u{b7}Bar",
            "link\u{301}Bar",
            "link\u{200c}Bar",
            "link\u{200d}",
            "link\u{203f}x",
        ];
        for not_a_link in ["link-foo", "link한", "linkcode-x", "link\\u0061", "link_", "link$", "link1"]
            .into_iter()
            .chain(unicode_parts)
        {
            assert!(has_error(&format!(" @param x {{@{not_a_link} Bar}} ")), "{not_a_link}");
        }
        for link in [
            "link.Bar",
            "link:Bar",
            "link",
            "link|Bar",
            "link\u{a0}Bar",
            "link#Bar",
            "link\u{2026}",
            "link\u{3001}Bar",
        ] {
            assert!(!has_error(&format!(" @param x {{@{link}}} ")), "{link}");
        }
    }

    /// 8차 리뷰 6번. tsc 는 이름 뒤의 공백과 줄 끝을 넘어 `.` 으로 이름을 잇는다. `<` 와 `[` 는 같은 줄에서만 잇는다.
    #[test]
    fn a_dot_after_a_name_and_a_gap_continues_the_type() {
        for broken in [
            " @type Foo. Bar\n * . ",
            " @type Foo. Bar\n * . Baz | ",
            " @type Foo . ",
            " @type Foo\n * . ",
            " @type Foo .Bar | ",
            " @type Foo . 설명 | ",
            " @type Foo.Bar\n * . ",
            " @type Foo . 1 ",
            " @type Foo .\n ",
        ] {
            assert!(has_error(broken), "{broken}");
        }
        for fine in [
            " @type Foo . Bar ",
            " @type Foo . Bar x ",
            " @type Foo\n * . Bar ",
            " @type string\n * . x ",
            " @type Foo. Bar\n * . Baz ",
            " @type Foo. Bar\n * .Baz x ",
            " @type Foo. Bar\n * < ",
            " @type Foo. Bar\n * [ ",
            " @type Foo<string> . x | ",
            " @type Foo[] . x | ",
            " @type Foo ... ",
            " @type Foo .5 초 | ",
        ] {
            assert!(!has_error(fine), "{fine}");
        }
    }

    /// 9차 리뷰 5번. tsc 는 `string` 같은 타입 낱말 열 개 뒤에 `.` 이 오면 그 낱말을 이름으로 다시 읽는다. `void`, `null`, `true`, `false`, `this` 는 거기서 타입이 끝난다.
    #[test]
    fn a_dot_after_a_type_word_reads_the_word_as_a_name() {
        for broken in [
            " @type string . x | ",
            " @type string\n * . x | ",
            " @type undefined . x | ",
            " @type object . ",
            " @type Foo.string . ",
            " @type Foo. void . ",
            // 10차 리뷰 9번. `typeof` 뒤는 이름이라 다섯 낱말도 `.` 이 잇는다.
            " @type typeof this. ",
            " @type typeof this. x | ",
            " @type typeof void. x | ",
            " @type keyof typeof this. ",
        ] {
            assert!(has_error(broken), "{broken}");
        }
        for fine in [
            " @type string . x ",
            " @type void . x | ",
            " @type null . x | ",
            " @type true . x | ",
            " @type this . x | ",
            " @type typeof this. x ",
            " @type typeof this. 설명 ",
            " @type xtypeof this. ",
        ] {
            assert!(!has_error(fine), "{fine}");
        }
    }

    /// tsc 는 중괄호 없는 타입을 리터럴로 시작하지 못한다. 중괄호 안이나 `|` 뒤에서는 된다.
    #[test]
    fn a_bare_type_does_not_start_with_a_literal() {
        for broken in [
            " @type 1 ",
            " @type \"a\" | \"b\" ",
            " @type 'a' ",
            " @type -1 ",
            " @type +1 ",
            " @this 1 ",
            " @extends 1 ",
        ] {
            assert!(has_error(broken), "{broken}");
        }
        for fine in [
            " @type {1} ",
            " @type {\"a\" | \"b\"} ",
            " @type Foo | 1 ",
            " @type (1) ",
            " @type true ",
        ] {
            assert!(!has_error(fine), "{fine}");
        }
    }

    /// `@extends`, `@augments`, `@implements` 뒤는 타입이 아니라 이름이다. `.` 과 `<` 는 앞 이름에 붙어야 잇고, 그 뒤는 설명이다.
    #[test]
    fn a_tag_that_names_a_class_reads_a_name_not_a_type() {
        for broken in [
            " @implements this. \u{b7}Bar ",
            " @augments null.\n * null | ",
            " @extends Foo. \u{b7}x ",
            " @extends Foo.\n",
            " @extends Foo. Bar. ",
            " @extends Foo.<T> ",
            " @extends Foo.\n * Bar baz ",
            " @extends Foo.\n * Bar ",
            " @extends 1 ",
        ] {
            assert!(has_error(broken), "{broken}");
        }
        for fine in [
            " @extends Foo . \u{b7}x ",
            " @extends Foo .\n ",
            " @extends void . x | ",
            " @extends Foo |",
            " @extends Foo <",
            " @extends Foo [",
            " @extends Foo. Bar |",
            " @extends Foo. Bar .",
            " @extends Foo. Bar extends ",
            " @extends Foo<T> . ",
            " @extends Foo.Bar\n * < ",
            " @implements Foo . ",
        ] {
            assert!(!has_error(fine), "{fine}");
        }
    }

    /// 9차 리뷰 6번. 점 뒤의 이름은 이름을 시작할 수 있는 글자로 시작한다. 가운데점과 결합 문자는 이름 안에만 온다.
    #[test]
    fn the_name_after_a_dot_starts_with_a_letter_that_can_start_a_name() {
        for broken in [" @type Foo. \u{b7}Bar ", " @type Foo. \u{301}Bar ", " @type Foo . \u{b7}Bar "] {
            assert!(has_error(broken), "{broken}");
        }
        for fine in [" @type Foo. Bar\u{b7} ", " @type Foo. $a ", " @type Foo. _b "] {
            assert!(!has_error(fine), "{fine}");
        }
    }

    /// 9차 리뷰 7번. 점 다음 줄에 이름 둘이 같은 줄에 이어지면 tsc 는 점 뒤의 이름이 빠졌다고 본다.
    #[test]
    fn two_names_on_the_line_after_a_dot_mean_the_name_is_missing() {
        for broken in [
            " @type Foo.\n * Bar baz ",
            " @type Foo .\n * Bar baz ",
            " @type Foo.\r * Bar\tstring ",
            " @type Foo.\u{2028} * Bar $x ",
            " @type Foo.\n * Bar \\u0061 ",
            " @type Foo.\n * Bar 설명 ",
            " @type Foo.\n * Bar.\n * Baz qux ",
        ] {
            assert!(has_error(broken), "{broken}");
        }
        for fine in [
            " @type Foo.\n * Bar ",
            " @type Foo.\n * Bar\n * baz ",
            " @type Foo. Bar baz ",
            " @type Foo.\n * Bar | baz ",
            " @type Foo.\n * Bar. baz ",
            " @type Foo.\n * Bar <T> ",
            " @type Foo.\n * Bar 1 ",
            " @type Foo.\n * Bar.Baz qux ",
        ] {
            assert!(!has_error(fine), "{fine}");
        }
    }

    /// 10차 리뷰 8번. 읽는 시간은 주석 길이의 제곱까지 든다. 되풀이되는 꼴마다 고치지 않고 주석의 길이를 막는다.
    #[test]
    fn a_comment_past_the_limit_is_refused_and_reported_not_skipped() {
        let tag = " @type {string} ";
        let at_the_limit = tag.repeat(MAX_COMMENT_BYTES / tag.len());
        assert_eq!(MAX_COMMENT_BYTES, at_the_limit.len());
        assert!(!has_error(&at_the_limit));
        let broken = format!("{} @type {{Array<}} ", &at_the_limit[tag.len()..]);
        assert!(broken.len() == MAX_COMMENT_BYTES && has_error(&broken), "한도 안에서는 문법을 본다");
        let refused = read(&format!("{at_the_limit} "), 7).errors;
        assert_eq!(1, refused.len());
        assert_eq!(7, refused[0].0);
        assert!(refused[0].1.contains("32 KiB"), "{}", refused[0].1);
        assert!(
            !has_error(&"태그가 없는 글 {".repeat(MAX_COMMENT_BYTES)),
            "태그가 없으면 읽을 문법이 없다"
        );
    }

    /// 한도 길이에서 가장 느린 꼴들이다. 조각 470가지와 무작위 조각 4000가지를 되풀이한 주석을 재서 골랐다(설계 7.4절).
    /// 릴리스 빌드에서 가장 느린 것이 0.1초 안팎이다. 최적화하지 않은 빌드는 열 배쯤 느리다.
    #[test]
    fn the_slowest_comments_at_the_limit_are_read_in_under_a_second() {
        let limit = std::time::Duration::from_secs(if cfg!(debug_assertions) { 10 } else { 1 });
        let repeated = ["@a{", "@a{\\'", "@x {`{' {\"", "@param [x ", "@type { ", "@param x '"];
        let closed_at_the_end = "@param x \\' ";
        let bare = [". Bar ", "x : ", " extends x ? y :"];
        let comments = repeated
            .iter()
            .map(|piece| format!(" {}", piece.repeat((MAX_COMMENT_BYTES - 1) / piece.len())))
            .chain([format!(
                " {}'",
                closed_at_the_end.repeat((MAX_COMMENT_BYTES - 2) / closed_at_the_end.len())
            )])
            .chain(
                bare.iter()
                    .map(|piece| format!(" @type Foo{}", piece.repeat((MAX_COMMENT_BYTES - 10) / piece.len()))),
            )
            // 11차 리뷰 3번. 태그 천 개가 닫는 따옴표 하나를 함께 쓰고, 그 뒤로 닫히지 않는 따옴표가 만 개 이어진다.
            .chain([format!(" {}'{} ", "@arg x \\' ".repeat(1000), "\\'".repeat(11_382))]);
        for comment in comments {
            assert!(comment.len() <= MAX_COMMENT_BYTES && comment.len() > MAX_COMMENT_BYTES - 16);
            let started = std::time::Instant::now();
            read(&comment, 0);
            assert!(started.elapsed() < limit, "{:?}: {:?}", &comment[..24], started.elapsed());
        }
    }

    /// 한도 길이의 느린 꼴을 찾는 탐색이다. 위 테스트의 꼴은 여기서 골랐다. 조각 하나를 되풀이한 주석, 거기에 닫는 글자를 붙인 주석,
    /// 앞 조각을 되풀이하고 닫는 글자 뒤에 꼬리 조각을 되풀이한 주석(11차 리뷰 3번의 꼴)을 재서 느린 것부터 찍는다.
    /// `cargo test --release -p structure-outbound slow_shapes -- --ignored --nocapture`
    #[test]
    #[ignore = "탐색 도구다. 수 분이 걸린다"]
    #[rustfmt::skip]
    fn slow_shapes_at_the_limit() {
        const PIECES: &[&str] = &[
            "@param x ", "@type { ", "@x { ", "@param x '", "@x {'{' ", "@satisfies ", "@returns {a} {", "@param [x ", "@x {'{\" ", "@x {`{' {\"", "@x { it's ",
            "{@link ", "@param x {", "@param x \\' ", "@arg x \\\" ", "@arg x \\` ", "@a{", "@a'", "@a`", "@a\"", "@a{'", "@a{`", "@a[", "@type `", "@type '", "@type {'", "@type {`",
            "@type {{", "@type (", "@type <", "@type x<", "@param [", "@param ['", "@param [`", "@param a{", "@param a {`", "@import {", "@import '", "@import `",
            "@import from `", "@import {'", "@type {\\`", "@a{\\'", "@a{\\`", "@type \\'", "@enum {", "@extends A<", "@extends A.", "@type A.\n", "@this (", "@type {(",
            "@type {a|", "@type a|", "@type {a} {", "@typedef {", "@template {", "@type typeof ", "@type keyof ", "@type a extends b ? ", "@param [a='", "@param [a=`",
            "@param [a=[", "@a {\\", "@a `\\",
        ];
        const CLOSERS: &[&str] = &["'", "\"", "`", "}", "]", "}}", "'}", "`}", "']"];
        const TAILS: &[&str] = &["\\'", "\\\"", "\\`", "'", "\"", "`", "{", "[", "{'", "{`", "\\'\n", "' ", "@a{", "@a'", "@a`", "{@link "];
        let mut rows = Vec::new();
        let mut time = |label: String, comment: String| {
            assert!(comment.len() <= MAX_COMMENT_BYTES, "{label}");
            let started = std::time::Instant::now();
            read(&comment, 0);
            rows.push((started.elapsed(), label));
        };
        for piece in PIECES {
            time(format!("{piece:?}"), format!(" {}", piece.repeat((MAX_COMMENT_BYTES - 1) / piece.len())));
            for closer in CLOSERS {
                time(format!("{piece:?}+{closer:?}"), format!(" {}{closer}", piece.repeat((MAX_COMMENT_BYTES - 4) / piece.len())));
                for tail in TAILS {
                    // 앞 조각이 a 번, 꼬리가 b 번이면 세제곱 꼴의 일은 a·b² 에 비례한다. 길이의 3분의 1을 앞에 주면 가장 크다. 절반씩도 잰다.
                    for head_share in [3, 2] {
                        let head = piece.repeat(MAX_COMMENT_BYTES / head_share / piece.len());
                        let tail_count = (MAX_COMMENT_BYTES - 4 - head.len()) / tail.len();
                        time(format!("{piece:?}+{closer:?}+{tail:?} 1/{head_share}"), format!(" {head}{closer}{}", tail.repeat(tail_count)));
                    }
                }
            }
        }
        rows.sort();
        for (elapsed, label) in rows.iter().rev().take(15) {
            eprintln!("{elapsed:?} {label}");
        }
    }

    /// 6차 리뷰 15번. tsc 는 점 뒤의 공백을 넘어 이름을 잇는다. 이은 이름 뒤가 깨졌으면 오류다.
    #[test]
    fn a_name_continued_after_a_dot_and_a_space_is_checked_to_its_end() {
        assert!(has_error(" @type Foo. Bar. "));
        assert!(has_error(" @type Foo. Bar< "));
        assert!(has_error(" @type Foo. \u{2026} "));
        assert!(has_error(" @type Foo. 1 "));
        for fine in [
            " @type Foo. Bar ",
            " @type string. 설명 ",
            " @type Foo. Bar baz ",
            " @type Foo. bar. baz qux ",
        ] {
            assert!(!has_error(fine), "{fine}");
        }
    }

    /// 7차 리뷰 19번. 이은 이름 다음에 공백이 있어도 그 뒤에서 타입이 계속되면 끝까지 읽는다.
    #[test]
    fn a_type_that_goes_on_after_the_continued_name_and_a_space_is_checked() {
        for broken in [
            " @type Foo. Bar | ",
            " @type Foo. Bar < ",
            " @type Foo. Bar [ ",
            " @type Foo. Bar . ",
            " @type Foo. Bar . Baz | ",
            " @type Foo. Bar extends ",
            " @type Foo. Bar\n * | Baz | ",
        ] {
            assert!(has_error(broken), "{broken}");
        }
        for fine in [
            " @type Foo. Bar & Baz ",
            " @type Foo. Bar <string> ",
            " @type Foo. Bar [] ",
            " @type Foo. Bar x ",
            " @type Foo. Bar , ",
            " @type Foo. Bar = ",
            " @type Foo. Bar => ",
            " @type Foo. Bar\n * <설명> ",
        ] {
            assert!(!has_error(fine), "{fine}");
        }
    }

    /// 6차 리뷰 16번. 줄 머리의 `*` 앞에는 tsc 가 공백으로 보는 글자가 모두 올 수 있다.
    #[test]
    fn a_line_prefix_indented_with_any_whitespace_is_still_a_prefix() {
        for (newline, indent) in [
            ("\n", "\u{a0}"),
            ("\u{2028}", "\u{3000}"),
            ("\r", "\u{3000}"),
            ("\n", "\u{200b} "),
            ("\n", "\u{85}"),
            ("\r\n", "\u{feff}\t"),
        ] {
            assert!(
                has_error(&format!(" @type {{number |{newline}{indent}* }} ")),
                "{newline:?} {indent:?}"
            );
            assert!(
                !has_error(&format!(" @type {{number |{newline}{indent}* string}} ")),
                "{newline:?} {indent:?}"
            );
        }
    }
}
