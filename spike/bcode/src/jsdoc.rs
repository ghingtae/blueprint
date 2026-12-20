//! JSDoc 주석 읽기. oxc 는 JSDoc 안의 타입 식을 구문 트리로 만들지 않으므로 직접 읽는다.
//!
//! 읽는 것은 tsc 가 읽던 두 가지다.
//! - 태그 뒤의 `{타입 식}`. 안의 `import("x")` 를 의존으로 읽고, 타입을 받는 태그면 타입 식의 문법 오류를 찾는다.
//! - `@import ... from "x"` 태그.
//!
//! 판정은 tsc 와 같거나 더 넓다. tsc 가 읽는 의존을 놓치지 않는 쪽으로 정했다.
//! - 태그는 주석 어디서나 인정한다(tsc 는 백틱 안을 빼지만 여기서는 빼지 않는다).
//! - 어떤 태그든 본문의 모든 `{...}` 에서 `import("x")` 를 읽는다(tsc 는 타입을 받는 태그에서만 읽는다).
//! - 첫 태그 앞의 설명 글은 읽지 않는다. 산문 속 `import("x")` 는 의존이 아니다.

use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_span::SourceType;

/// 주석 하나에서 찾은 것. 위치는 모두 원본 소스의 바이트 위치다.
#[derive(Default)]
pub struct JsDoc {
    pub imports: Vec<(usize, String)>,
    pub errors: Vec<(usize, String)>,
}

/// 타입 식을 받는 태그. 이 태그의 첫 `{...}` 는 문법까지 본다.
const TYPED_TAGS: [&str; 15] = [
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
];

/// `content` 는 `/**` 와 `*/` 사이의 글, `base` 는 그 글이 원본에서 시작하는 위치다.
pub fn read(content: &str, base: usize) -> JsDoc {
    let text = blank_line_prefixes(content);
    let mut found = JsDoc::default();
    let tags = tag_starts(&text);
    for (i, &(at, name_end)) in tags.iter().enumerate() {
        let end = tags.get(i + 1).map_or(text.len(), |next| next.0);
        let name = &text[at + 1..name_end];
        let body = &text[name_end..end];
        if name == "import" {
            import_tag(body, base + name_end, &mut found);
        } else {
            tag_types(body, base + name_end, TYPED_TAGS.contains(&name), &mut found);
        }
    }
    // 중괄호 없는 타입을 읽는 첫 줄과 `{...}` 가 겹치면 같은 의존을 두 번 읽는다.
    found.imports.sort();
    found.imports.dedup();
    found
}

/// 줄 처음의 공백과 `*` 하나를 같은 길이의 공백으로 바꾼다. 위치가 원본과 그대로 맞는다.
fn blank_line_prefixes(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    for (i, line) in content.split_inclusive('\n').enumerate() {
        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
        let star = usize::from(line[indent..].starts_with('*') && (i > 0 || indent == 0));
        out.extend(std::iter::repeat_n(' ', indent + star));
        out.push_str(&line[indent + star..]);
    }
    out
}

/// 주석 안의 `@이름` 들. (`@` 위치, 이름이 끝나는 위치).
fn tag_starts(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut tags = Vec::new();
    for (at, _) in text.match_indices('@') {
        let name_len = bytes[at + 1..].iter().take_while(|b| b.is_ascii_alphanumeric()).count();
        if name_len > 0 {
            tags.push((at, at + 1 + name_len));
        }
    }
    tags
}

/// 따옴표에서 시작하는 문자열이 끝나는 위치(닫는 따옴표 다음). 같은 줄에서 닫히지 않으면 None.
fn string_end(text: &str, at: usize) -> Option<usize> {
    let quote = text.as_bytes()[at];
    let mut i = at + 1;
    let bytes = text.as_bytes();
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'\n' if quote != b'`' => return None,
            b if b == quote => return Some(i + 1),
            _ => {}
        }
        i += 1;
    }
    None
}

fn is_quote(b: u8) -> bool {
    matches!(b, b'"' | b'\'' | b'`')
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

/// `word` 가 `at` 에서 낱말 경계로 시작하는가.
fn word_at(text: &str, at: usize, word: &str) -> bool {
    let bytes = text.as_bytes();
    bytes[at..].starts_with(word.as_bytes()) && (at == 0 || !is_word(bytes[at - 1])) && bytes.get(at + word.len()).is_none_or(|b| !is_word(*b))
}

fn skip_space(text: &str, mut at: usize) -> usize {
    let bytes = text.as_bytes();
    while at < bytes.len() && bytes[at].is_ascii_whitespace() {
        at += 1;
    }
    at
}

/// `@import { X } from "x"`. 중괄호 밖의 `from` 다음에 오는 문자열이 모듈이다.
/// 문자열을 낱말로 가르므로 파일 이름 안의 `from` 에 속지 않는다.
fn import_tag(body: &str, base: usize, found: &mut JsDoc) {
    let bytes = body.as_bytes();
    let mut depth = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            b if is_quote(b) => {
                // from 없이 나온 문자열: `@import "x"` 는 tsc 가 받지 않는 형태다. 건너뛴다.
                match string_end(body, i) {
                    Some(end) => i = end - 1,
                    None => {
                        found.errors.push((base + i, "JSDoc @import 의 문자열이 닫히지 않았다".into()));
                        return;
                    }
                }
            }
            _ if depth == 0 && word_at(body, i, "from") => {
                let quote_at = skip_space(body, i + 4);
                if quote_at < bytes.len() && is_quote(bytes[quote_at]) {
                    match string_end(body, quote_at) {
                        Some(end) => found.imports.push((base + quote_at, body[quote_at + 1..end - 1].to_string())),
                        None => found.errors.push((base + quote_at, "JSDoc @import 의 문자열이 닫히지 않았다".into())),
                    }
                    return;
                }
                i += 3;
            }
            _ => {}
        }
        i += 1;
    }
}

/// 태그 본문의 `{...}` 마다 `import("x")` 를 읽는다. `typed` 면 본문 맨 앞의 `{...}` 는 타입 식으로 보고 문법도 본다.
/// 중괄호 없이 적은 타입(`@type import("x").T`)은 첫 줄만 읽는다.
fn tag_types(body: &str, base: usize, typed: bool, found: &mut JsDoc) {
    let bytes = body.as_bytes();
    let first = skip_space(body, 0);
    if typed && bytes.get(first) != Some(&b'{') {
        let line_end = body[first..].find('\n').map_or(body.len(), |n| first + n);
        import_types(&body[first..line_end], base + first, found);
    }
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'{' {
            i += 1;
            continue;
        }
        let Some(close) = brace_end(body, i) else {
            import_types(&body[i + 1..], base + i + 1, found);
            if typed {
                found.errors.push((base + body.len(), "JSDoc 타입 식의 `{` 가 닫히지 않았다".into()));
            }
            return;
        };
        let expr = &body[i + 1..close];
        import_types(expr, base + i + 1, found);
        if typed
            && i == first
            && let Some((at, message)) = type_error(expr)
        {
            found.errors.push((base + i + 1 + at, message));
        }
        i = close + 1;
    }
}

/// `open` 의 `{` 와 짝이 맞는 `}` 의 위치. 문자열 안의 중괄호는 세지 않는다.
fn brace_end(text: &str, open: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            b if is_quote(b) => i = string_end(text, i)? - 1,
            _ => {}
        }
        i += 1;
    }
    None
}

/// 타입 식 안의 `import("x")`.
fn import_types(expr: &str, base: usize, found: &mut JsDoc) {
    let bytes = expr.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if is_quote(bytes[i]) {
            i = string_end(expr, i).unwrap_or(bytes.len());
            continue;
        }
        if word_at(expr, i, "import") {
            let paren = skip_space(expr, i + 6);
            if bytes.get(paren) == Some(&b'(') {
                let quote_at = skip_space(expr, paren + 1);
                if quote_at < bytes.len()
                    && is_quote(bytes[quote_at])
                    && let Some(end) = string_end(expr, quote_at)
                {
                    found.imports.push((base + quote_at, expr[quote_at + 1..end - 1].to_string()));
                    i = end;
                    continue;
                }
            }
            i += 6;
            continue;
        }
        i += 1;
    }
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
    let ret = Parser::new(&allocator, &wrapped, SourceType::ts()).parse();
    let offset_of = |d: &oxc_diagnostics::OxcDiagnostic| d.labels.iter().map(|l| l.offset() as usize).min().unwrap_or(0);
    let first = ret.diagnostics.iter().min_by_key(|d| offset_of(d))?;
    let at = offset_of(first).saturating_sub(PREFIX.len());
    Some((at.min(expr.len()), first.to_string()))
}

fn unbalanced(expr: &str) -> Option<(usize, String)> {
    let bytes = expr.as_bytes();
    let mut open: Vec<(usize, u8)> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        match b {
            _ if is_quote(b) => {
                i = string_end(expr, i)?;
                continue;
            }
            b'(' | b'[' | b'{' | b'<' => open.push((i, b)),
            b'>' if i > 0 && bytes[i - 1] == b'=' => {}
            b')' | b']' | b'}' | b'>' => {
                let want = match b {
                    b')' => b'(',
                    b']' => b'[',
                    b'}' => b'{',
                    _ => b'<',
                };
                if open.pop().map(|(_, o)| o) != Some(want) {
                    return Some((i, format!("JSDoc 타입 식에서 `{}` 의 짝이 맞지 않는다", b as char)));
                }
            }
            _ => {}
        }
        i += 1;
    }
    open.first()
        .map(|(_, o)| (expr.len(), format!("JSDoc 타입 식에서 `{}` 가 닫히지 않았다", *o as char)))
}
