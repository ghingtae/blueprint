//! JSDoc 주석 안의 의존과 빈 catch 찾기.
//!
//! tsc 는 JSDoc 의 타입 식 안에서 식을 읽고, 식 안의 함수 본문에서 문장을 읽는다. 그래서 주석 하나에 `import a from "m"`,
//! `export * from "m"`, `require("m")`, `try {} catch {}` 가 모두 올 수 있다(설계 7.4절).
//!
//! **의존은 문자열이 어느 문법 자리에 있는지 따지지 않는다.** 주석에서 낱말 `import`, `export`, `require` 가 처음 나온 뒤의
//! 문자열 리터럴은 모두 모듈 이름 후보다. tsc 가 읽는 모듈 이름은 그 가운데 있고, tsc 가 읽지 않는 문자열도 후보가 된다.
//!
//! 무엇이 문자열 리터럴인지는 tsc 의 스캐너가 정한다. 기본값은 "낱말 뒤의 모든 따옴표가 문자열을 연다"이다.
//! 따옴표가 열고 닫는 짝을 이룬다고(닫는 따옴표는 문자열을 열지 않는다고) 보는 것은 예외이고, 낱말 뒤로 문자열 밖의 글이
//! [`keeps_quotes_paired`] 의 글자뿐인 동안만이다. 그 밖의 글자, 낱말 `module`, `${` 가 나온 주석의 `}`, 병합 충돌 표시,
//! `@import` 바로 뒤의 따옴표, `\u` 를 만나면 주석 끝까지 기본값으로 돌아간다([`read`]). tsc 의 스캐너가 따옴표를 문자열의
//! 시작으로 읽지 않는 길(주석, 정규식, JSX, 템플릿의 가운데 조각, 병합 충돌 표시, JSDoc 스캐너)은 모두 그 글자들에서 시작한다(설계 7.4절).
//!
//! 빈 catch 는 반대로 좁게 읽는다. `catch` [`(...)`] `{` `}` 꼴이고 중괄호 사이에 공백과 `//` 주석뿐일 때만 빈 catch 다. 주석의 모든 `catch` 에서 본다.
//! tsc 가 본문을 빈 것으로 읽는 나머지 꼴(`{` 가 빠진 catch 등)은 읽지 않는다. 설명 글의 "catch" 를 막지 않으려는 것이다.
//!
//! 읽는 시간은 주석 길이에 비례한다. 리터럴을 읽은 바이트의 합에 한도가 있고, 넘으면 그 주석을 해석하지 않았다고 알린다(`refused`).
//! 값에 짝 없는 서로게이트가 든 리터럴도 그렇게 알린다. 조용히 건너뛰지 않으므로 의존을 숨기지 못한다.

use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// 리터럴을 읽은 바이트의 합이 주석 길이의 이 배수와 [`SPENT_FLOOR`] 의 합을 넘으면 읽기를 그만둔다.
/// 보통 주석에서는 따옴표 하나가 다음 따옴표까지만 읽어 합이 주석 길이를 넘지 않는다. 따옴표를 이스케이프해 리터럴을 겹쳐 놓은 입력만 넘는다.
const SPENT_PER_BYTE: usize = 16;
const SPENT_FLOOR: usize = 1 << 16;

/// 주석 하나에서 찾은 것. 위치는 주석 안의 바이트 위치다.
#[derive(Default)]
pub(crate) struct Found {
    /// (여는 따옴표의 위치, 모듈 이름 후보). 위치 순서다.
    pub(crate) modules: Vec<(usize, String)>,
    /// 본문이 빈 `catch` 의 위치.
    pub(crate) empty_catches: Vec<usize>,
    /// 해석하지 않은 리터럴이 시작하는 위치와 그 까닭. 처음 것 하나다.
    pub(crate) refused: Option<(usize, Refused)>,
}

/// 리터럴을 해석하지 않은 까닭.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refused {
    /// 리터럴을 읽은 바이트의 합이 한도를 넘었다. 그 뒤는 읽지 않았다.
    Overlapping,
    /// 값에 짝 없는 서로게이트가 있다. tsc 는 그 값을 그대로 모듈 이름으로 쓰지만 Rust 의 문자열에는 담지 못한다.
    UnpairedSurrogate,
}

/// `comment` 는 `/*` 와 `*/` 사이의 글.
pub(crate) fn read(comment: &str) -> Found {
    let scan = Scan {
        text: comment,
        bytes: comment.as_bytes(),
        spent: Cell::new(0),
    };
    let mut found = Found {
        empty_catches: scan.empty_catches(),
        ..Found::default()
    };
    // 지금 자리에서 토큰을 새로 시작하는 읽기가 있는가. 낱말을 만나기 전에는 없다.
    let mut at_a_token_start = false;
    // 읽는 중인 문자열들이 끝나는 자리. 낱말이 문자열 안에 또 나오면 읽기가 하나 더 생긴다.
    let mut string_ends: BinaryHeap<Reverse<usize>> = BinaryHeap::new();
    // 따옴표가 짝을 이룬다고 더는 보지 않는다. 모든 따옴표가 문자열을 연다.
    let mut every_quote_opens = false;
    // `@import` 바로 다음 토큰. tsc 는 이 토큰을 JSDoc 스캐너로 읽고, 그 스캐너는 따옴표를 한 글자짜리 토큰으로 읽는다.
    let mut first_token_of_a_tag = false;
    // 주석에 `${` 가 나왔는가. 낱말 앞에서 시작한 템플릿이면 낱말 뒤의 `}` 다음이 다시 템플릿의 글이다.
    let mut interpolation_seen = false;
    let mut at = 0;
    while let Some(c) = scan.char_at(at) {
        while string_ends.peek().is_some_and(|Reverse(end)| *end <= at) {
            string_ends.pop();
            at_a_token_start = true;
        }
        if let Some(end) = scan.dependency_word(at) {
            at_a_token_start = true;
            first_token_of_a_tag = at.checked_sub(1).and_then(|before| scan.byte(before)) == Some(b'@');
            at = end;
            continue;
        }
        // 이스케이프로 적은 이름이 어떤 낱말인지는 풀지 않는다. tsc 는 `\u{...}` 앞의 글자를 이름에서 빠뜨리기도 한다.
        if scan.bytes.get(at..at + 2) == Some(b"\\u") {
            at_a_token_start = true;
            every_quote_opens = true;
        }
        if matches!(c, '"' | '\'' | '`') && (at_a_token_start || every_quote_opens) {
            every_quote_opens |= first_token_of_a_tag;
            let Some(literal) = scan.literal(at) else {
                found.refused = Some((at, Refused::Overlapping));
                break;
            };
            if literal.unpaired_surrogate {
                found.refused.get_or_insert((at, Refused::UnpairedSurrogate));
            }
            found.modules.extend(literal.values.into_iter().map(|value| (at, value)));
            if literal.interpolated {
                every_quote_opens = true;
            } else {
                string_ends.push(Reverse(literal.end));
            }
            at_a_token_start = false;
        } else if at_a_token_start {
            every_quote_opens |=
                !keeps_quotes_paired(c) || c == '}' && interpolation_seen || scan.conflict_marker(at) || scan.word(at, "module").is_some();
        }
        interpolation_seen |= scan.bytes.get(at..at + 2) == Some(b"${");
        first_token_of_a_tag &= c.is_whitespace() || c == '*';
        at += c.len_utf8();
    }
    found
}

/// 리터럴 하나. `values` 는 tsc 가 그 리터럴의 값으로 읽을 수 있는 글이고, `${` 가 든 템플릿이면 비어 있다.
struct Literal {
    end: usize,
    values: Vec<String>,
    interpolated: bool,
    /// 값에 짝 없는 서로게이트가 있어 `values` 에 담지 못했다.
    unpaired_surrogate: bool,
}

struct Scan<'t> {
    text: &'t str,
    bytes: &'t [u8],
    spent: Cell<usize>,
}

fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// 토큰이 시작하는 자리의 이 글자 뒤에서도 따옴표가 열고 닫는 짝을 이루는가. tsc 의 `scan` 이 글자마다 하는 일을 읽고 고른 글자들이다.
/// 여기 없는 ASCII 글자는 짝을 깬다고 본다. `/` 는 주석과 정규식을, `<` 는 JSX 를 시작하고 `\` 는 이름의 이스케이프이거나 모르는 글자다.
/// ASCII 가 아닌 글자는 이름의 글자이거나 공백이거나 tsc 가 한 글자씩 버리는 글자다.
fn keeps_quotes_paired(c: char) -> bool {
    !c.is_ascii() || c.is_ascii_alphanumeric() || c.is_ascii_whitespace() || "\u{b}_$!%&()*+,-.:;=>?@[]^{}|~#".contains(c)
}

fn is_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$')
}

impl Scan<'_> {
    fn byte(&self, at: usize) -> Option<u8> {
        self.bytes.get(at).copied()
    }

    fn char_at(&self, at: usize) -> Option<char> {
        self.text.get(at..)?.chars().next()
    }

    /// `at` 에서 `import`, `export`, `require` 가운데 하나가 시작하면 끝나는 위치.
    fn dependency_word(&self, at: usize) -> Option<usize> {
        if !matches!(self.byte(at), Some(b'i' | b'e' | b'r' | b'\\')) {
            return None;
        }
        ["import", "export", "require"].iter().find_map(|word| self.word(at, word))
    }

    /// `at` 에서 낱말 `word` 가 시작하고 거기서 끝나면 끝나는 위치. `imports` 는 `import` 가 아니다.
    /// 낱말 앞은 보지 않는다. tsc 는 숫자 뒤에서 이름을 새로 시작하므로(`0ximport`) 앞 글자만으로는 낱말의 시작을 가릴 수 없다.
    fn word(&self, at: usize, word: &str) -> Option<usize> {
        let mut end = at;
        for want in word.chars() {
            end = match self.char_at(end)? {
                c if c == want => end + c.len_utf8(),
                '\\' => {
                    let (escaped, after) = self.unicode_escape(end)?;
                    (escaped == want).then_some(after)?
                }
                _ => return None,
            };
        }
        (!self.byte(end).is_some_and(is_name_byte)).then_some(end)
    }

    /// `at` 의 `\uXXXX` 나 `\u{X}` 가 뜻하는 글자와 끝나는 위치. 이름의 글자는 이 꼴로도 적는다.
    fn unicode_escape(&self, at: usize) -> Option<(char, usize)> {
        if self.bytes.get(at..at + 2) != Some(b"\\u") {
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

    /// 같은 글자 일곱 개는 병합 충돌 표시다. tsc 가 그 줄이나 여러 줄을 건너뛴다. `<` 일곱 개는 [`keeps_quotes_paired`] 가 먼저 거른다.
    fn conflict_marker(&self, at: usize) -> bool {
        self.byte(at).is_some_and(|marker| {
            matches!(marker, b'>' | b'=' | b'|') && self.bytes.get(at..at + 7).is_some_and(|run| run.iter().all(|b| *b == marker))
        })
    }

    /// 본문이 빈 `catch` 의 위치. `catch` 마다 그 뒤를 따로 읽는다. 빈 catch 가 아닌 `catch` 를 읽으며 지나간 글에 진짜 빈 catch 가 있을 수 있다.
    fn empty_catches(&self) -> Vec<usize> {
        let mut found = Vec::new();
        let mut skips: Option<Skips> = None;
        let mut at = 0;
        while let Some(c) = self.char_at(at) {
            let continues_a_name = at.checked_sub(1).and_then(|before| self.byte(before)).is_some_and(is_name_byte);
            match self.word(at, "catch").filter(|_| !continues_a_name) {
                Some(after_word) => {
                    if skips.get_or_insert_with(|| self.skips()).body_is_empty(self.bytes, after_word) {
                        found.push(at);
                    }
                    at = after_word;
                }
                None => at += c.len_utf8(),
            }
        }
        found
    }

    /// 자리마다 건너뛴 곳을 뒤에서부터 한 번에 구한다. `catch` 여럿이 같은 공백과 주석과 괄호 안을 되풀이해 읽지 않게 한다.
    fn skips(&self) -> Skips {
        let len = self.bytes.len();
        let mut skips = Skips {
            after_filler: vec![len; len + 1],
            bracket: vec![len; len + 1],
        };
        let (mut line_end, mut bracket) = (len, len);
        for (at, c) in self.text.char_indices().rev() {
            if is_line_end(c) {
                line_end = at;
            }
            if matches!(c, '(' | ')' | '{' | '}') {
                bracket = at;
            }
            let after = |to: usize| skips.after_filler.get(to).copied().unwrap_or(len);
            let after_filler = if c.is_whitespace() || matches!(c, '*' | '\u{feff}' | '\u{200b}') {
                after(at + c.len_utf8())
            } else if self.bytes.get(at..at + 2) == Some(b"//") {
                after(line_end)
            } else {
                at
            };
            if let (Some(filler_slot), Some(bracket_slot)) = (skips.after_filler.get_mut(at), skips.bracket.get_mut(at)) {
                *filler_slot = after_filler;
                *bracket_slot = bracket;
            }
        }
        skips
    }

    /// `quote_at` 의 따옴표에서 시작하는 리터럴. tsc 의 `scanString`, `scanTemplateAndSetTokenValue` 를 따른다.
    /// 값은 tsc 처럼 UTF-16 단위로 모은다. `\u{D83D}\uDE00` 처럼 어떤 꼴로 적은 서로게이트든 짝이 맞으면 한 글자가 된다.
    /// 짝이 맞지 않으면 값을 내지 않고 그렇다고 알린다.
    /// 한도를 넘으면 `None`.
    fn literal(&self, quote_at: usize) -> Option<Literal> {
        let quote = self.byte(quote_at).map_or('"', char::from);
        let template = quote == '`';
        let mut units: Vec<u16> = Vec::new();
        // tsc 는 템플릿의 8진 이스케이프와 `\8`, `\9` 를 타입 자리에서는 적힌 그대로, 식 자리에서는 글자로 읽는다.
        // 자리를 따지지 않으므로 두 값을 다 낸다.
        let mut digits_as_written: Option<Vec<u16>> = template.then(Vec::new);
        let mut interpolated = false;
        let mut i = quote_at + 1;
        let end = loop {
            let Some(c) = self.char_at(i) else {
                break i;
            };
            if c == quote {
                break i + 1;
            }
            let (from, had) = (i, units.len());
            let mut legacy_digit = false;
            match c {
                '\\' => {
                    let (after, escaped) = self.escape(i);
                    match escaped {
                        Escaped::Units(first, second) => {
                            units.push(first);
                            units.extend(second);
                        }
                        Escaped::LegacyDigit(unit) => {
                            legacy_digit = true;
                            units.push(unit);
                        }
                        Escaped::Nothing => {}
                        Escaped::AsWritten => units.extend(self.text.get(i..after).unwrap_or_default().encode_utf16()),
                    }
                    i = after;
                }
                '\n' | '\r' if !template => break i,
                '\r' => {
                    units.push(u16::from(b'\n'));
                    i += if self.byte(i + 1) == Some(b'\n') { 2 } else { 1 };
                }
                '$' if template && self.byte(i + 1) == Some(b'{') => {
                    interpolated = true;
                    break i;
                }
                _ => {
                    units.extend(c.encode_utf16(&mut [0; 2]).iter());
                    i += c.len_utf8();
                }
            }
            if let Some(other) = &mut digits_as_written {
                if legacy_digit {
                    other.extend(self.text.get(from..i).unwrap_or_default().encode_utf16());
                } else {
                    other.extend(units.get(had..).unwrap_or_default());
                }
            }
        };
        let spent = self.spent.get() + (end - quote_at);
        self.spent.set(spent);
        if spent > self.bytes.len() * SPENT_PER_BYTE + SPENT_FLOOR {
            return None;
        }
        let read: Vec<Vec<u16>> = if interpolated {
            Vec::new()
        } else {
            digits_as_written
                .filter(|other| *other != units)
                .into_iter()
                .chain([units])
                .collect()
        };
        let values: Vec<String> = read.iter().filter_map(|units| String::from_utf16(units).ok()).collect();
        Some(Literal {
            end,
            unpaired_surrogate: values.len() < read.len(),
            values,
            interpolated,
        })
    }

    /// `at` 의 `\` 에서 시작하는 이스케이프. tsc 의 `scanEscapeSequence` 를 따른다. (끝나는 위치, 뜻)을 돌려준다.
    fn escape(&self, at: usize) -> (usize, Escaped) {
        let one = |c: char| {
            let mut pair = [0; 2];
            let encoded = c.encode_utf16(&mut pair);
            Escaped::Units(encoded.first().copied().unwrap_or_default(), encoded.get(1).copied())
        };
        let Some(c) = self.char_at(at + 1) else {
            return (self.bytes.len(), Escaped::Nothing);
        };
        let after = at + 1 + c.len_utf8();
        let hex_run = |from: usize, max: usize| {
            self.bytes
                .get(from..)
                .map_or(0, |rest| rest.iter().take(max).take_while(|b| b.is_ascii_hexdigit()).count())
        };
        let hex = |from: usize, to: usize| self.text.get(from..to).and_then(|digits| u32::from_str_radix(digits, 16).ok());
        match c {
            '0' if !self.byte(after).is_some_and(|b| b.is_ascii_digit()) => (after, one('\0')),
            '0'..='7' => {
                let max = if c <= '3' { 3 } else { 2 };
                let digits = self.bytes.get(at + 1..).unwrap_or_default();
                let end = at + 1 + digits.iter().take(max).take_while(|b| matches!(b, b'0'..=b'7')).count();
                let code = self.text.get(at + 1..end).and_then(|digits| u16::from_str_radix(digits, 8).ok());
                (end, code.map_or(Escaped::AsWritten, Escaped::LegacyDigit))
            }
            '8' | '9' => (after, Escaped::LegacyDigit(u16::from(c as u8))),
            'b' => (after, one('\u{8}')),
            't' => (after, one('\t')),
            'n' => (after, one('\n')),
            'v' => (after, one('\u{b}')),
            'f' => (after, one('\u{c}')),
            'r' => (after, one('\r')),
            'u' if self.byte(after) == Some(b'{') => {
                let digits_end = after + 1 + hex_run(after + 1, usize::MAX);
                let closed = self.byte(digits_end) == Some(b'}');
                let end = digits_end + usize::from(closed);
                let code = hex(after + 1, digits_end).filter(|code| closed && *code <= 0x0010_FFFF);
                // 서로게이트 하나는 글자가 아니지만 UTF-16 단위로는 둔다. 뒤따르는 이스케이프와 짝이 될 수 있다.
                let escaped = code.and_then(|code| {
                    char::from_u32(code)
                        .map(one)
                        .or_else(|| u16::try_from(code).ok().map(|unit| Escaped::Units(unit, None)))
                });
                (end, escaped.unwrap_or(Escaped::AsWritten))
            }
            'u' | 'x' => {
                let want = if c == 'u' { 4 } else { 2 };
                let digits = hex_run(after, want);
                match hex(after, after + digits)
                    .and_then(|code| u16::try_from(code).ok())
                    .filter(|_| digits == want)
                {
                    Some(unit) => (after + want, Escaped::Units(unit, None)),
                    None => (after + digits, Escaped::AsWritten),
                }
            }
            // 줄 잇기. 역슬래시와 줄 끝이 함께 사라진다.
            '\r' if self.byte(after) == Some(b'\n') => (after + 1, Escaped::Nothing),
            '\n' | '\r' | '\u{2028}' | '\u{2029}' => (after, Escaped::Nothing),
            other => (after, one(other)),
        }
    }
}

/// 주석의 바이트 위치마다 미리 구해 둔 건너뛴 곳.
struct Skips {
    /// 그 자리에서 공백, 줄 끝, 줄 처음의 `*`, `//` 주석을 건너뛴 자리.
    after_filler: Vec<usize>,
    /// 그 자리나 그 뒤에서 처음 나오는 괄호나 중괄호의 자리.
    bracket: Vec<usize>,
}

impl Skips {
    /// `catch` 뒤가 [`(...)`] `{` `}` 꼴인가. 괄호 안에는 괄호와 중괄호가 오지 않는다.
    fn body_is_empty(&self, bytes: &[u8], after_word: usize) -> bool {
        let after_filler = |at: usize| self.after_filler.get(at).copied().unwrap_or(bytes.len());
        let mut at = after_filler(after_word);
        if bytes.get(at) == Some(&b'(') {
            let close = self.bracket.get(at + 1).copied().unwrap_or(bytes.len());
            if bytes.get(close) != Some(&b')') {
                return false;
            }
            at = after_filler(close + 1);
        }
        bytes.get(at) == Some(&b'{') && bytes.get(after_filler(at + 1)) == Some(&b'}')
    }
}

/// 이스케이프 하나가 뜻하는 것.
enum Escaped {
    /// UTF-16 단위 하나나 둘.
    Units(u16, Option<u16>),
    /// 8진 이스케이프나 `\8`, `\9` 가 뜻하는 글자. 템플릿에서는 적힌 그대로 읽히기도 한다.
    LegacyDigit(u16),
    /// 줄 잇기. 아무 글자도 아니다.
    Nothing,
    /// 맞지 않는 이스케이프. tsc 는 적힌 그대로를 값으로 둔다.
    AsWritten,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modules(comment: &str) -> Vec<String> {
        read(comment).modules.into_iter().map(|(_, module)| module).collect()
    }

    fn has(comment: &str, module: &str) -> bool {
        modules(comment).iter().any(|found| found == module)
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
        assert_eq!(["./a"], modules("* @type {import './a'} ").as_slice());
        assert_eq!(["m"], modules("* @import X = require('m') ").as_slice());
        assert_eq!(["a", "b"], modules("* @import X from 'a'\n * @import Y from 'b' ").as_slice());
        assert_eq!(["@team/pkg"], modules("* @type {import(\"@team/pkg\").T} ").as_slice());
        assert_eq!(["m"], modules("* @type {import(`m`).T} ").as_slice());
    }

    /// 문자열이 어느 자리에 있는지는 따지지 않는다. 6차와 7차 리뷰가 낸 자리들이다.
    #[test]
    fn a_string_after_the_word_is_a_candidate_wherever_it_sits() {
        let db = "../infrastructure/db";
        for comment in [
            "* @type {{ [require('../infrastructure/db').key]: string }} ",
            "* @type {import('./ok', { with: {type: require('../infrastructure/db')} }).X} ",
            "* @type (a = require('../infrastructure/db')) => void ",
            "* @import X from () => { export * from '../infrastructure/db' } ",
            "* @import X from () => import a from '../infrastructure/db' ",
            "* @import X from require?.<{a: `x${string}'`}>('../infrastructure/db') ",
            "* @type <T extends +require('../infrastructure/db')>() => void ",
            "* @type <T extends +import<T>('../infrastructure/db')>() => void ",
            "* @import X from () => { // }\u{2028} try {} catch {} import a from '../infrastructure/db' } ",
            "* @import X from () => { // }\u{2029} import a from '../infrastructure/db' } ",
            "* @import X from () => import * (x); try {} catch {} import a from '../infrastructure/db' ",
            "* @type {`${`}` | import('../infrastructure/db').T}`} ",
            "* @deprecated use require('../infrastructure/db') instead ",
            "* 첫 태그 앞의 import('../infrastructure/db') ",
            "*\n * @example\n * import x from '../infrastructure/db';\n ",
        ] {
            assert!(has(comment, db), "{comment}");
        }
        let jsx = "* @import X from () => { if (x) <div>}text</div>; try {} catch {} import a from 'pg' } ";
        assert!(read(jsx).modules.iter().any(|(_, module)| module == "pg"));
    }

    /// 8차 리뷰 1번. tsc 는 `module` 로 시작하는 이름 경로를 JSDoc 스캐너로 읽고, 그 스캐너는 따옴표를 한 글자짜리 토큰으로 읽는다.
    #[test]
    fn a_quote_inside_a_module_name_path_does_not_pair_with_the_next_one() {
        let db = "../infrastructure/db";
        for comment in [
            "* @type {{ [require<function(module:x',X)>('../infrastructure/db')]: string }} ",
            "* @type {{ [require<function(module 'a b'c',X)>('../infrastructure/db')]: string }} ",
            "* @type {{ [require<function(module\n * x',X)>('../infrastructure/db')]: string }} ",
            "* @type {{ [require<function(mod\\u0075le:x',X)>('../infrastructure/db')]: string }} ",
        ] {
            assert!(has(comment, db), "{comment}");
        }
        // 리뷰의 입력은 `<` 만으로도 기본값으로 돌아간다. 낱말 `module` 하나로도 그래야 한다.
        assert!(has("* require(function(module:x',X) => 1, '../infrastructure/db') ", db));
        assert_eq!(
            ["a", "b"],
            modules("* import('a') 이 모듈은 modules 를 읽는다 require('b') ").as_slice()
        );
    }

    /// 8차 리뷰 2번. tsc 는 `\u{...}` 앞의 글자를 이름에서 빠뜨린다. `\u0069junk\u{6d}port` 는 `import` 다.
    /// 이스케이프가 든 이름이 어떤 낱말인지는 풀지 않는다. `\u` 가 있으면 낱말이 있는 것으로 본다.
    #[test]
    fn a_name_with_an_escape_counts_as_the_word() {
        assert!(has(
            "* @type {\\u0069junk\\u{6d}port('../infrastructure/db')} ",
            "../infrastructure/db"
        ));
        assert!(has("* @type {{ [re\\u0071bad\\u{75}ire('pg')]: 1 }} ", "pg"));
        assert!(has("* @type {xx\\u{69}mport('pg')} ", "pg"));
        assert!(has("* @type {'a' | \\u{69}\\u{6d}port('pg')} ", "pg"));
        assert!(
            has("* import 'a \\u0072equire('pg')' ", "pg"),
            "다른 읽기의 문자열 안에 든 이스케이프"
        );
    }

    /// 낱말 뒤에서 토큰이 시작하는 자리의 `\` 는 이름의 이스케이프이거나 tsc 가 모르는 글자다. 어느 쪽인지 가리지 않는다.
    #[test]
    fn a_backslash_outside_a_string_makes_every_quote_open_a_string() {
        assert_eq!(["a", "b", ") "], modules("* import('a') \\ require('b') ").as_slice());
    }

    /// 7차 리뷰 13번의 입력. 내보내는 이름도 문자열이므로 후보다. tsc 는 모듈로 읽지 않는다(`jsdoc-superset`).
    #[test]
    fn a_string_export_name_is_a_candidate_too() {
        assert_eq!(
            ["a-b", "./local.js"],
            modules("* @import { type 'a-b' as A } from './local.js' ").as_slice()
        );
    }

    #[test]
    fn nothing_is_read_before_the_first_word() {
        assert!(modules("* @param {'a' | \"b\"} mode 설명 `c` ").is_empty());
        assert_eq!(["m"], modules("* @param {'a'} x\n * @type {import('m')} ").as_slice());
        assert!(modules("* imports 'a', exported \"b\", required `c`, ximports 'd' ").is_empty());
    }

    /// 낱말 앞은 보지 않는다. tsc 는 숫자 뒤에서 이름을 새로 시작한다.
    #[test]
    fn the_word_may_follow_anything() {
        assert_eq!(["m"], modules("* @type {0ximport('m')} ").as_slice());
        assert_eq!(["m"], modules("* @type {'x'import 'm'} ").as_slice());
        assert_eq!(["m"], modules("* @type {1nrequire('m')} ").as_slice());
    }

    #[test]
    fn the_word_may_be_written_with_escapes() {
        assert_eq!(["./a"], modules("* @type {\\u0069mport('./a').T} ").as_slice());
        assert_eq!(["./b"], modules("* @\\u{69}mport {X} from './b' ").as_slice());
        assert_eq!(
            ["m"],
            modules("* @type {{ [function(){ ex\\u0070ort * from 'm' }]: string }} ").as_slice()
        );
        assert_eq!(["o"], modules("* @type {{ [\\u0072equire('o')]: string }} ").as_slice());
    }

    /// 낱말에서 왼쪽부터 읽으면 닫는 따옴표는 문자열을 열지 않는다. 닫는 따옴표 뒤의 글은 후보가 아니다.
    #[test]
    fn a_closing_quote_does_not_open_a_string() {
        assert_eq!(["./a"], modules("* @type {import('./a').A} 설명 ").as_slice());
        assert_eq!(["a", "b"], modules("* @type {import('a').A | import(\"b\").B} it is ").as_slice());
        assert_eq!(
            ["a", "the \"name\""],
            modules("* @import X from 'a'\n * @param {string} s 'the \"name\"' ").as_slice()
        );
        assert_eq!(
            ["a", "t", "x"],
            modules("* @import X from 'a' don't\n * 'x' ").as_slice(),
            "닫히지 않은 문자열은 줄 끝까지다"
        );
    }

    /// 따옴표를 삼키는 다른 토큰이 시작할 수 있으면 그 뒤로는 모든 따옴표가 문자열을 연다.
    #[test]
    fn once_another_token_could_hide_quotes_every_quote_opens_a_string() {
        assert!(has("* @import X from () => { f(/'/); import a from 'm' } ", "m"));
        assert!(has("* @import X from () => { f(1) // it's\n import a from 'm' } ", "m"));
        assert!(has("* @import X from () => { `${'}`; import a from 'm' } ", "m"));
        assert!(
            has("* @type {`${import('a')}'${import('m')}`} ", "m"),
            "낱말 앞에서 시작한 템플릿을 닫는 중괄호 뒤"
        );
        assert!(has("* @import X from () => {\n=======\n'\n>>>>>>> x\nimport a from 'm' } ", "m"));
        assert!(has("* @import X from () => {\n<<<<<<< it's\nimport a from 'm' } ", "m"));
        let jsx = "* @import X from () => { f(<a b='>it's</a>); import a from 'm' } ";
        assert!(read(jsx).modules.iter().any(|(_, module)| module == "m"));
        assert_eq!(
            ["a", "b", ").B>} "],
            modules("* @type {import('a').A<import('b').B>} ").as_slice(),
            "`<` 뒤도 그렇다. 어느 파일이 JSX 를 읽는지 가리지 않는다"
        );
    }

    /// 낱말이 문자열 안에 또 나오면 거기서 시작하는 읽기가 하나 더 생긴다.
    #[test]
    fn a_word_inside_a_string_starts_another_reading() {
        assert_eq!(["x import", "m", ")} "], modules("* @type {import('x import'm')} ").as_slice());
    }

    /// tsc 는 `@import` 바로 다음 토큰을 JSDoc 스캐너로 읽는다. 따옴표는 한 글자짜리 토큰이라 그 뒤가 바로 다음 토큰이다.
    #[test]
    fn a_quote_right_after_the_import_tag_may_be_a_token_of_its_own() {
        assert_eq!(["a", "m", ""], modules("* @import 'a'm'").as_slice());
        assert_eq!(["a"], modules("* @import X from 'a'm").as_slice());
    }

    #[test]
    fn escapes_are_resolved_the_way_tsc_resolves_them() {
        // 리터럴에 `\u` 가 있으면 닫는 따옴표도 문자열을 연다. 그렇게 더 읽은 꼬리는 여기서 보지 않는다.
        let one = |literal: &str| {
            let mut found = modules(&format!("* @type {{import({literal})}} "));
            found.retain(|module| !matches!(module.as_str(), "" | ")} "));
            found
        };
        assert_eq!(["../infrastructure/db"], one("\"../infra\\u0073tructure/db\"").as_slice());
        assert_eq!(["../infrastructure/db"], one("'../infra\\x73tructure/db'").as_slice());
        assert_eq!(["../infrastructure/db"], one("'../infra\\u{0000073}tructure/db'").as_slice());
        assert_eq!(["a\u{1F600}b/c'"], one("'a\\uD83D\\uDE00b\\/c\\''").as_slice());
        assert_eq!(["m\n8\0"], one("'m\\012\\8\\0'").as_slice());
        assert_eq!(["ab"], one("'a\\\r\nb'").as_slice());
        assert_eq!(["a * b"], one("'a\\\n * b'").as_slice());
        assert_eq!(["m"], one("'m\n * ").as_slice(), "닫히지 않은 문자열은 줄 끝까지다");
        assert_eq!(
            ["m"],
            modules("* @type {import('m\\").as_slice(),
            "글 끝의 역슬래시는 아무 글자도 아니다"
        );
        assert_eq!(
            ["mq\\u{110000}\\xZZ\\u12"],
            one("'m\\q\\u{110000}\\xZZ\\u12'").as_slice(),
            "맞지 않는 이스케이프는 적힌 그대로다"
        );
        for pair in ["\\u{D83D}\\uDE00", "\\uD83D\\u{DE00}", "\\u{D83D}\\u{DE00}", "\\u{1F600}"] {
            assert_eq!(["\u{1F600}/db"], one(&format!("'{pair}/db'")).as_slice(), "{pair}");
        }
    }

    /// 7차 리뷰 12번. 템플릿의 8진 이스케이프는 자리에 따라 적힌 그대로이거나 글자다. 나머지 이스케이프는 어느 쪽이든 푼다.
    #[test]
    fn an_octal_escape_in_a_template_gives_both_values_tsc_can_read() {
        assert_eq!(
            ["../\\56/../infrastructure/db", ".././../infrastructure/db"],
            modules("* @type {import(`../\\56/../\\x69nfrastructure/db`)} ").as_slice()
        );
        assert_eq!(["\\8a\\08", "8a\08"], modules("* @type {import(`\\8a\\08`)} ").as_slice());
        assert_eq!(["\0a"], modules("* @type {import(`\\0a`)} ").as_slice(), "`\\0` 은 맞는 표기다");
        assert_eq!(
            [".a"],
            modules("* @type {import('\\56a')} ").as_slice(),
            "따옴표 문자열에서는 늘 글자다"
        );
    }

    #[test]
    fn a_template_with_an_interpolation_is_not_a_module() {
        assert!(has("* @import {X} from `a${require('m')}` ", "m"));
        assert!(!has("* @type {import(`a${b}`)} ", "a"));
    }

    /// 빈 catch 는 `catch [(...)] {}` 꼴만 읽는다. 중괄호 사이에는 공백과 `//` 주석만 온다.
    #[test]
    fn an_empty_catch_is_the_plain_shape_only() {
        let empty = |comment: &str| !read(comment).empty_catches.is_empty();
        for comment in [
            "* @import { X } from () => { try { foo() } catch {} } ",
            "* @import { X } from () => { try {} catch (e) {} } ",
            "* @import { X } from () => { try {} catch (e: unknown) {\n * } } ",
            "* @import { X } from () => { try {} c\\u0061tch {} } ",
            "* @import { X } from () => { try {} catch (e) { } finally { } } ",
            "* @import { X } from () => { try {} catch { // 무시한다\n } } ",
            "* @import X from () => { // }\u{2028} try {} catch {} } ",
            "* @example\n * try { f() } catch (e) {}\n ",
        ] {
            assert!(empty(comment), "{comment}");
        }
        for comment in [
            "* @import { X } from () => { try {} catch (e) { x } } ",
            "* @import { X } from () => { try {} catch { return 1 } } ",
            "* @import { X } from () => { x.catcher(() => {}) } ",
            "* @import { X } from () => { p.catch(() => {}) } ",
            "* @import { X } from () => { p.catch(e => {}) } ",
            "* @type {{catch: string}} ",
            "* @type {'catch' | 'then'} ",
            "* @import { 'catch' as Foo } from './local.js' ",
            "* 오류를 catch 한다. {} 는 빈 객체다. ",
            "* @param {string} mycatch {} ",
        ] {
            assert!(!empty(comment), "{comment}");
        }
        let comment = "*\n * @type {{ [() => { try {} catch {} }]: 1 }} ";
        assert_eq!(vec![comment.find("catch").unwrap()], read(comment).empty_catches);
    }

    /// 8차 리뷰 3번. 빈 catch 가 아닌 `catch` 를 읽다가 지나간 글에 진짜 빈 catch 가 있을 수 있다.
    #[test]
    fn a_catch_that_is_not_empty_does_not_hide_the_one_after_it() {
        for comment in [
            "* @type {{ [() => { const note = 'catch //'; try { work() } catch (e) {} }]: 1 }} ",
            "* @type {{ [() => { f('catch ('); try {} catch (e) {} }]: 1 }} ",
            "* @type {{ [() => { f('catch {'); try {} catch {} }]: 1 }} ",
            "* @type {{ [() => { f('catch (e) { //'); try {} catch {} }]: 1 }} ",
        ] {
            assert_eq!(vec![comment.rfind("catch").unwrap()], read(comment).empty_catches, "{comment}");
        }
    }

    /// tsc 는 이 꼴들의 본문도 빈 것으로 읽는다(7차 리뷰 11번 등). Rust 판은 읽지 않는다. 알려진 놓침이다(설계 7.4절).
    #[test]
    fn the_other_shapes_tsc_reads_as_an_empty_catch_are_not_read() {
        for body in [
            "try {} catch (e)",
            "try {} catch e {}",
            "try {} catch (e {}",
            "try {} catch (e) { case }",
            "try {} catch (1) { f() }",
            "try {} catch (e) { private foo }",
        ] {
            let comment = format!("* @import {{ X }} from () => {{ {body} }} ");
            assert!(read(&comment).empty_catches.is_empty(), "{body}");
        }
    }

    #[test]
    fn positions_are_those_of_the_opening_quote() {
        let comment = "*\n * 한글 설명\n * @type {import(\"./a\").A}\n ";
        assert_eq!(vec![(comment.find('"').unwrap(), "./a".to_owned())], read(comment).modules);
        let twice = "* @type {import('pg').T | { [require('pg').key]: string }} ";
        assert_eq!(2, read(twice).modules.len(), "같은 줄의 같은 모듈도 자리마다 하나다");
    }

    /// 읽는 시간은 주석 길이에 비례한다. 제곱이면 이 1 MB 입력들은 몇 분이 걸린다. 7차 리뷰 5번의 입력이 든다.
    #[test]
    fn reading_time_is_linear_in_the_comment_length() {
        let repeat = |piece: &str| format!("* @type {{{{ [() => {{ {}", piece.repeat(1_000_000 / piece.len()));
        let review_7_5 = format!("* @type {{ {}\n{}x }}", "require//".repeat(111_000), " ".repeat(111_000));
        let catches = format!("* {}\n{}x }}", "catch{//".repeat(125_000), " ".repeat(125_000));
        let comment_lines = format!("* {}{}", "catch//".repeat(100_000), "\n//".repeat(100_000));
        let inputs = [
            "@import {'m' ",
            "import {'m' ",
            "import { a, ",
            "export * as ",
            "require<'m' ",
            "import<(//(",
            "import(\n=======\n",
            "() => {",
            "catch (e ",
            "catch ( ",
            "catch // x\n",
            "catch (e) { // x\n",
            "import a from ",
            "{[('",
            "}`${",
            "'import",
            "`import",
            "' \" ` ",
            "import 'a\\\n",
        ]
        .map(repeat)
        .into_iter()
        .chain([review_7_5, catches, comment_lines]);
        for input in inputs {
            let started = std::time::Instant::now();
            let found = read(&input);
            let head: String = input.chars().take(40).collect();
            assert!(started.elapsed().as_secs() < 20, "{head:?}: {:?}", started.elapsed());
            assert!(found.modules.len() <= 1_000_000, "{head:?}");
        }
    }

    /// 8차 리뷰 11번. 짝 없는 서로게이트는 Rust 의 문자열에 담지 못한다. U+FFFD 로 바꾸면 다른 모듈 이름과 같아진다.
    /// 바꿔 읽지 않고 그 리터럴을 해석하지 않았다고 알린다.
    #[test]
    fn a_literal_with_an_unpaired_surrogate_is_refused_and_reported() {
        for literal in ["'pg/\\uD800/x'", "'a\\uDE00\\uD83Db'", "`\\u{D800}`", "'\\uD83D\\u0041'"] {
            let comment = format!("* @type {{import({literal})}} ");
            let found = read(&comment);
            assert_eq!(
                Some((comment.find(['\'', '`']).unwrap(), Refused::UnpairedSurrogate)),
                found.refused,
                "{literal}"
            );
            assert!(found.modules.iter().all(|(_, module)| !module.contains('\u{fffd}')), "{literal}");
        }
        assert_eq!(
            None,
            read("* @type {import('\\uD83D\\uDE00\\uFFFD')} ").refused,
            "짝이 맞는 것과 적어 넣은 U+FFFD 는 읽는다"
        );
        assert_eq!(None, read("* @param {'\\uD800'} x 낱말 앞의 문자열은 읽지 않는다 ").refused);
    }

    /// 따옴표를 이스케이프해 겹쳐 놓은 리터럴은 한도에서 멈추고 알린다. 조용히 건너뛰지 않는다.
    #[test]
    fn overlapping_literals_past_the_budget_are_refused_and_reported() {
        let line = format!("{}\n", "import /\\'".repeat(440));
        let overlapping = format!("* @import X from () => {{ {}", line.repeat(50));
        assert!(matches!(read(&overlapping).refused, Some((_, Refused::Overlapping))));
        let long = format!("* @type {{import('{}')}} ", "a".repeat(100_000));
        assert_eq!((1, None), (modules(&long).len(), read(&long).refused), "긴 리터럴 하나는 읽는다");
    }
}
