//! 파일 원문에서 의존과 빈 catch 찾기. 구문 트리가 읽은 것에 더한다(`script.rs`).
//!
//! oxc 와 tsc 는 같은 글을 다르게 읽는 자리가 있다(`/` 가 정규식인가 나눗셈인가, JSX 의 글, 타입 인자, HTML 주석 표시).
//! 그런 자리를 하나씩 찾아 맞추지 않는다. tsc 가 읽는 의존은 원문 어딘가에 낱말과 문자열로 적혀 있으므로 원문에서 다시 찾는다(설계 7.3절).
//! 찾는 길은 둘이고, 둘 다 tsc 가 읽는 것을 품고 더 읽는 쪽이다.
//!
//! **코드의 의존은 문자열 바로 앞의 글만 본다([`Scan::may_name_a_module`]).** tsc 가 진단 없이 읽은 코드에서 모듈 이름의 앞 토큰은
//! `from`, `import`, 또는 `require` 나 `import` 호출의 `(` 다. 그 사이에는 공백과 주석만 온다. 파일의 모든 따옴표에서 앞의 글이
//! 그 꼴인지 본다. 앞 토큰을 어느 파서가 어떻게 갈랐는지는 쓰지 않는다. 주석일 수 있는 글은 건너뛴 읽기와 건너뛰지 않은 읽기를 다 본다.
//!
//! **JSDoc 안에서는 자리를 따지지 않는다([`Scan::comment_modules`]).** tsc 는 JSDoc 의 타입 식 안에서 식을 읽고, 식 안의 함수 본문에서
//! 문장을 읽으며, `.ts` 파일에서는 그 진단을 버린다. 그래서 주석 하나에 `import a from "m"`, `export * from "m"`, `require("m")`,
//! `try {} catch {}` 가 깨진 꼴로도 올 수 있다(설계 7.4절). 원문의 `/**` 부터 다음 `*/` 까지가 JSDoc 일 수 있는 글이고([`jsdoc_zones`]),
//! 그 안에서 낱말 `import`, `export`, `require` 가 처음 나온 뒤의 문자열 리터럴은 모두 모듈 이름 후보다.
//!
//! 무엇이 문자열 리터럴인지는 tsc 의 스캐너가 정한다. 기본값은 "낱말 뒤의 모든 따옴표가 문자열을 연다"이다.
//! 따옴표가 열고 닫는 짝을 이룬다고(닫는 따옴표는 문자열을 열지 않는다고) 보는 것은 예외이고, 낱말 뒤로 문자열 밖의 글이
//! [`keeps_quotes_paired`] 의 글자뿐인 동안만이다. 그 밖의 글자, 낱말 `module`, `${` 가 나온 주석의 `}`, 병합 충돌 표시,
//! `@import` 바로 뒤의 따옴표, `\u` 를 만나면 주석 끝까지 기본값으로 돌아간다. tsc 의 스캐너가 따옴표를 문자열의
//! 시작으로 읽지 않는 길(주석, 정규식, JSX, 템플릿의 가운데 조각, 병합 충돌 표시, JSDoc 스캐너)은 모두 그 글자들에서 시작한다(설계 7.4절).
//!
//! 빈 catch 는 좁게 읽는다. `catch` [`(...)`] `{` `}` 꼴이고 중괄호 사이에 공백과 주석뿐일 때만 빈 catch 다. 파일의 모든 `catch` 에서 본다.
//! tsc 가 본문을 빈 것으로 읽는 나머지 꼴(`{` 가 빠진 catch 등)은 읽지 않는다. 설명 글의 "catch" 를 막지 않으려는 것이다.
//!
//! 읽는 시간은 글 길이에 비례한다. 리터럴과 앞의 글을 읽은 바이트의 합에 한도가 있고, 넘으면 해석하지 않았다고 알린다(`refused`).
//! 값에 짝 없는 서로게이트가 든 리터럴도 그렇게 알린다. 조용히 건너뛰지 않으므로 의존을 숨기지 못한다.

use std::cell::{Cell, OnceCell};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// 리터럴과 앞의 글을 읽은 바이트의 합이 글 길이의 이 배수와 [`SPENT_FLOOR`] 의 합을 넘으면 읽기를 그만둔다.
/// 보통 글에서는 따옴표 하나가 다음 따옴표까지만 읽어 합이 글 길이를 넘지 않는다. 따옴표를 이스케이프해 리터럴을 겹쳐 놓은 입력만 넘는다.
const SPENT_PER_BYTE: usize = 16;
const SPENT_FLOOR: usize = 1 << 16;

/// 파일 하나에서 찾은 것. 위치는 파일 안의 바이트 위치다.
#[derive(Default)]
pub(crate) struct Found {
    /// (여는 따옴표의 위치, 모듈 이름 후보). 위치 순서이고 같은 것은 하나다.
    pub(crate) modules: Vec<(usize, String)>,
    /// 본문이 빈 `catch` 의 위치.
    pub(crate) empty_catches: Vec<usize>,
    /// 해석하지 않은 리터럴이 시작하는 위치와 그 까닭. 가장 앞의 것 하나다.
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

/// `source` 는 파일 전체의 글.
pub(crate) fn read(source: &str) -> Found {
    let scan = Scan::new(source);
    let mut found = Found {
        empty_catches: scan.empty_catches(),
        ..Found::default()
    };
    scan.code_modules(&mut found);
    for (start, comment) in jsdoc_zones(source) {
        Scan::new(comment).comment_modules(start, &mut found);
    }
    found.modules.sort();
    found.modules.dedup();
    found
}

/// JSDoc 일 수 있는 글들. (시작 위치, `/*` 와 `*/` 사이의 글). 원문의 `/**` 부터 그 뒤의 첫 `*/` 까지다.
/// tsc 가 어느 `/**` 를 주석의 시작으로 읽든 그 주석은 여기서 낸 글 하나에 통째로 든다. 주석은 첫 `*/` 에서 끝나고,
/// 닫는 `*/` 의 `/` 에서 다음 `/**` 가 시작할 수 있어(`a */** … */`) 다음 글은 그 `/` 부터 찾는다.
fn jsdoc_zones(source: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut from = 0;
    std::iter::from_fn(move || {
        let body = from + source.get(from..)?.find("/**")? + 2;
        let close = source.get(body..)?.find("*/").map_or(source.len(), |close| body + close);
        from = close + 1;
        Some((body, source.get(body..close)?))
    })
}

impl Found {
    fn refuse(&mut self, at: usize, why: Refused) {
        if self.refused.is_none_or(|(first, _)| at < first) {
            self.refused = Some((at, why));
        }
    }

    fn add(&mut self, at: usize, literal: &Literal) {
        if literal.unpaired_surrogate {
            self.refuse(at, Refused::UnpairedSurrogate);
        }
        self.modules.extend(literal.values.iter().map(|value| (at, value.clone())));
    }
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
    /// 타입 인자가 따를 수 있는 `require` 나 `import` 가 처음 나오는 위치. 물을 때 한 번 찾는다.
    typed_word: OnceCell<Option<usize>>,
}

fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// 줄이 `//` 나 `/*` 로 시작하고, tsc 가 그 줄을 어떻게 읽든 지금 자리가 코드도 JSDoc 도 아닌가. 글자를 하나씩 받아 가며 안다.
///
/// 줄 처음에서 tsc 는 토큰 사이에 있거나, 여러 줄에 걸치는 토큰(템플릿, 블록 주석, JSX 의 글과 속성 문자열, 줄을 이은 문자열) 안에 있다.
/// 토큰 사이면 `//` 부터 줄 끝까지, `/*` 부터 `*/` 까지가 주석이다. 토큰 안이면 그 토큰이 끝나거나(백틱, `*/`, `<`, 따옴표) `{` 로 식이 열려야 코드가 된다.
/// 그래서 토큰을 끝내는 글자가 없고 `{` 가 모두 닫혔으면 코드가 아니다. `{` 안의 `/` 는 중괄호가 든 정규식일 수 있어 그 뒤는 가리지 않는다.
/// `/**` 로 시작하는 주석은 tsc 가 JSDoc 으로 읽으므로 여기서 가리지 않는다.
#[derive(Clone, Copy)]
enum LineStart {
    Spaces,
    Slash,
    /// `/*` 까지 읽었다. 다음 글자가 `*` 면 JSDoc 이다.
    BlockOpen,
    Comment {
        /// `*/` 까지 이어진다. 아니면 줄 끝까지다.
        block: bool,
        open_braces: usize,
        after_a_star: bool,
    },
    /// 코드일 수 있다. 줄 끝까지 그대로다.
    Code,
}

impl LineStart {
    fn is_comment_text(self) -> bool {
        matches!(self, Self::Comment { open_braces: 0, .. })
    }

    fn after(self, c: char) -> Self {
        let comment = |block: bool, open_braces: usize, after_a_star: bool| Self::Comment {
            block,
            open_braces,
            after_a_star,
        };
        match self {
            Self::Comment {
                block: true, open_braces, ..
            } if is_line_end(c) => comment(true, open_braces, false),
            Self::BlockOpen if is_line_end(c) => comment(true, 0, false),
            _ if is_line_end(c) => Self::Spaces,
            Self::Spaces if is_trivia_space(c) => Self::Spaces,
            Self::Spaces if c == '/' => Self::Slash,
            Self::Slash if c == '/' => comment(false, 0, false),
            Self::Slash if c == '*' => Self::BlockOpen,
            Self::BlockOpen if c != '*' => comment(true, 0, false).after(c),
            Self::Spaces | Self::Slash | Self::BlockOpen | Self::Code => Self::Code,
            Self::Comment {
                block,
                open_braces,
                after_a_star,
            } => match c {
                '"' | '\'' | '`' | '<' => Self::Code,
                '/' if open_braces > 0 || after_a_star => Self::Code,
                '{' => comment(block, open_braces + 1, false),
                '}' => comment(block, open_braces.saturating_sub(1), false),
                _ => comment(block, open_braces, c == '*'),
            },
        }
    }
}

/// 이 글자 뒤에 붙은 낱말은 따로 선 낱말이 아니다. 숫자는 넣지 않는다. tsc 는 숫자 뒤에서 이름을 새로 시작한다.
fn continues_a_name(c: char) -> bool {
    c.is_ascii_alphabetic() || matches!(c, '_' | '$') || !c.is_ascii() && !is_trivia_space(c)
}

/// tsc 가 토큰 사이에서 건너뛰는 공백과 줄 끝. `isWhiteSpaceLike` 의 글자 전부다.
fn is_trivia_space(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{feff}' | '\u{200b}')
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

impl<'t> Scan<'t> {
    fn new(text: &'t str) -> Self {
        Self {
            text,
            bytes: text.as_bytes(),
            spent: Cell::new(0),
            typed_word: OnceCell::new(),
        }
    }

    /// 읽은 바이트를 한도에 더한다. 한도를 넘으면 `None`.
    fn spend(&self, bytes: usize) -> Option<()> {
        let spent = self.spent.get() + bytes;
        self.spent.set(spent);
        (spent <= self.bytes.len() * SPENT_PER_BYTE + SPENT_FLOOR).then_some(())
    }

    /// 코드의 의존. 앞의 글이 모듈 이름의 자리인 따옴표마다 리터럴을 읽는다. 따옴표가 문자열 안에 있는지는 가리지 않는다.
    /// `//` 나 `/*` 로 시작하는 줄의 따옴표는 어떻게 읽어도 코드가 아닐 때 건너뛴다([`LineStart`]).
    fn code_modules(&self, found: &mut Found) {
        let mut line = LineStart::Spaces;
        for (at, c) in self.text.char_indices() {
            if matches!(c, '"' | '\'' | '`') && !line.is_comment_text() && self.may_name_a_module(at) {
                match self.literal(at) {
                    Some(literal) => found.add(at, &literal),
                    None => return found.refuse(at, Refused::Overlapping),
                }
            }
            line = line.after(c);
        }
    }

    /// `quote_at` 의 따옴표가 tsc 가 모듈 이름을 읽는 자리일 수 있는가. Python 판이 읽는 구문은 다섯이고(`archcheck.py` 의 `TS_READER`),
    /// tsc 가 진단 없이 읽었으면 모듈 이름의 앞 토큰은 다음 가운데 하나다.
    ///
    /// - `import` 이고 문장의 처음이다(`import "m"`, [`Scan::may_start_a_statement`])
    /// - `from` 이고 그 앞이 import 선언이나 export 선언의 절이다([`Scan::may_end_a_clause`])
    /// - `(` 이고 그 앞이 `require`, `import`, 타입 인자를 닫는 `>` 다. `?.` 은 건너뛴다(`require?.("m")`, `require<T>("m")`, 타입의 `import("m")`).
    ///
    /// 낱말을 이스케이프로 적었으면 어떤 낱말인지 풀지 않고 그 낱말로 본다. 한도를 넘어 앞의 글을 다 읽지 못했으면 자리라고 본다.
    fn may_name_a_module(&self, quote_at: usize) -> bool {
        let Some(ends) = self.token_ends_before(quote_at) else {
            return true;
        };
        ends.into_iter().any(|end| {
            let before = self.text.get(..end).unwrap_or_default();
            if let Some(clause) = before.strip_suffix("from").filter(|clause| !clause.ends_with(continues_a_name)) {
                return self.may_end_a_clause(clause.len());
            }
            if let Some(statement) = before
                .strip_suffix("import")
                .filter(|statement| !statement.ends_with(continues_a_name))
            {
                return self.may_start_a_statement(statement.len());
            }
            if !before.ends_with('(') {
                return self.ends_a_word(end, &["from", "import"]);
            }
            let Some(callee_ends) = self.token_ends_before(end - 1) else {
                return true;
            };
            callee_ends.into_iter().any(|callee_end| {
                let is_callee = |end: usize| {
                    let closes_type_arguments = self.text.get(..end).is_some_and(|before| before.ends_with('>'));
                    self.ends_a_word(end, &["require", "import"]) || closes_type_arguments && self.type_arguments_may_start_before(end)
                };
                if !self.text.get(..callee_end).is_some_and(|before| before.ends_with("?.")) {
                    return is_callee(callee_end);
                }
                self.token_ends_before(callee_end - 2)
                    .is_none_or(|ends| ends.into_iter().any(is_callee))
            })
        })
    }

    /// `at` 에서 문장이 시작할 수 있는가. tsc 가 진단 없이 읽은 코드에서 문장의 앞 토큰은 `;`, `{`, `}`, `)`, `:`, `else`, `do` 이거나,
    /// 앞 문장과의 사이에 줄 끝이 있다(자동 세미콜론). 파일의 처음도 문장의 처음이다.
    /// 설명 글의 "import 'x'" 와 문자열 값 `"import"` 를 닫는 따옴표를 의존으로 읽지 않으려는 것이다.
    fn may_start_a_statement(&self, at: usize) -> bool {
        let Some(ends) = self.token_ends_before(at) else {
            return true;
        };
        ends.into_iter().any(|end| {
            let (before, between) = self.text.split_at_checked(end).unwrap_or_default();
            before.is_empty()
                || before.ends_with([';', '{', '}', ')', ':'])
                || between.get(..at - end).is_none_or(|between| between.contains(is_line_end))
                || self.ends_a_word(end, &["else", "do"])
        })
    }

    /// `from_at` 의 `from` 앞이 import 선언이나 export 선언의 절일 수 있는가. tsc 가 진단 없이 읽은 선언에서 `from` 의 앞 토큰은 셋 가운데 하나다.
    ///
    /// - `}`. 이름 목록을 닫는다(`import { a } from`, `export { a } from`)
    /// - `*`. 그 앞은 `export` 나 `type` 이다(`export * from`, `export type * from`)
    /// - 이름. 그 앞은 `import`, `as`, `type`, `defer` 다(`import a from`, `* as a from`, `import type a from`).
    ///   이름 자리의 문자열은 그 앞이 `as` 다(`export * as "a" from`)
    ///
    /// 설명 글의 "from 'x'" 를 의존으로 읽지 않으려는 것이다. 이스케이프가 든 이름과 한도를 넘은 읽기는 절이라고 본다.
    fn may_end_a_clause(&self, from_at: usize) -> bool {
        let follows = |at: usize, words: &[&str]| {
            self.token_ends_before(at)
                .is_none_or(|ends| ends.into_iter().any(|end| self.ends_a_word(end, words)))
        };
        let Some(ends) = self.token_ends_before(from_at) else {
            return true;
        };
        ends.into_iter().any(|end| {
            let before = self.text.get(..end).unwrap_or_default();
            if before.ends_with('}') {
                return true;
            }
            if before.ends_with('*') {
                return follows(end - 1, &["export", "type"]);
            }
            if let Some(quote) = before.chars().next_back().filter(|c| matches!(c, '"' | '\'')) {
                // 여는 따옴표는 같은 줄의 같은 따옴표 가운데 하나다. 어느 것인지는 가리지 않는다.
                let line = before.rfind(is_line_end).unwrap_or(0);
                if self.spend(end - line).is_none() {
                    return true;
                }
                let on_the_line = before.get(line..end - 1).unwrap_or_default();
                return on_the_line.match_indices(quote).any(|(open, _)| follows(line + open, &["as"]));
            }
            let name = before.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || continues_a_name(c));
            name.len() < end && (name.ends_with('\\') || follows(name.len(), &["import", "as", "type", "defer"]))
        })
    }

    /// `at` 앞에서 tsc 의 앞 토큰이 끝날 수 있는 자리들. 0 은 파일의 처음이다. 공백과 줄 끝은 건너뛴다.
    /// 그 앞의 글이 주석일 수 있으면(`*/` 로 끝나거나, 줄 끝을 건너왔고 그 줄에 `//` 가 있으면) 주석이 아닌 읽기의 자리와
    /// 주석이 시작할 수 있는 자리마다 그 앞을 다시 본 자리를 모두 낸다. 한도를 넘으면 `None`.
    fn token_ends_before(&self, at: usize) -> Option<Vec<usize>> {
        let mut ends = Vec::new();
        let mut todo = vec![at];
        while let Some(from) = todo.pop() {
            let before = self.text.get(..from)?;
            let token = before.trim_end_matches(is_trivia_space);
            let end = token.len();
            self.spend(from - end + 1)?;
            ends.push(end);
            if let Some(body) = token.strip_suffix("*/") {
                // 이 `*/` 로 끝나는 주석은 앞의 `*/` 뒤에 있는 `/*` 에서만 시작한다. `/*/` 의 `/*` 는 그 `*/` 에서 끝나지 않는다.
                let floor = body
                    .rfind("*/")
                    .map_or(0, |close| close - usize::from(self.byte(close.wrapping_sub(1)) == Some(b'/')));
                self.spend(end - floor)?;
                let tail = body.get(floor..)?;
                todo.extend(tail.match_indices("/*").map(|(open, _)| floor + open));
            }
            if before.get(end..)?.contains(is_line_end) {
                let line = token
                    .char_indices()
                    .rev()
                    .find(|(_, c)| is_line_end(*c))
                    .map_or(0, |(ended, c)| ended + c.len_utf8());
                self.spend(end - line)?;
                todo.extend(token.get(line..)?.match_indices("//").map(|(open, _)| line + open));
            }
        }
        Some(ends)
    }

    /// `end` 에서 끝나는 글이 `words` 가운데 한 낱말로 끝나는가. 낱말 앞이 숫자인 것은 가리지 않는다(`0from`).
    ///
    /// 이스케이프로 적은 이름은 tsc 가 읽을 수 있는 낱말을 모두 견준다. tsc 는 `\u{...}` 를 만나면 그 앞에 모아 둔 글자를 버린다
    /// (`re\u0071bad\u{75}ire` 는 `require`). 어느 글자를 버리는지는 따라 적지 않고, 이스케이프 사이의 글자 묶음마다 있는 읽기와 없는 읽기를 다 본다.
    fn ends_a_word(&self, end: usize, words: &[&str]) -> bool {
        let Some(before) = self.text.get(..end) else {
            return true;
        };
        if words
            .iter()
            .any(|word| before.strip_suffix(*word).is_some_and(|rest| !rest.ends_with(continues_a_name)))
        {
            return true;
        }
        // 이름을 뒤에서부터 조각으로 가른다. 조각은 글자 묶음이거나 이스케이프 하나가 뜻하는 글자다.
        let mut pieces: Vec<Result<char, &str>> = Vec::new();
        let mut rest = before;
        loop {
            let plain = rest.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || continues_a_name(c));
            let chunk = rest.get(plain.len()..).unwrap_or_default();
            // `\uXXXX` 의 `uXXXX` 는 이름의 글자로도 읽힌다. 역슬래시 뒤의 다섯 글자가 이스케이프다.
            let (escape, tail) = match plain.strip_suffix('\\') {
                Some(_) => (plain.len() - 1, chunk.get(5..)),
                None => match plain
                    .strip_suffix('}')
                    .map(|open| open.trim_end_matches(|c: char| c.is_ascii_hexdigit()))
                {
                    Some(digits) if digits.ends_with("\\u{") => (digits.len() - 3, Some(chunk)),
                    _ => {
                        pieces.push(Err(chunk));
                        break;
                    }
                },
            };
            let (Some(tail), Some((escaped, _))) = (tail, self.unicode_escape(escape)) else {
                // 맞지 않는 이스케이프에서 tsc 의 이름은 끊긴다.
                pieces.push(Err(chunk));
                break;
            };
            pieces.push(Err(tail));
            pieces.push(Ok(escaped));
            rest = before.get(..escape).unwrap_or_default();
        }
        if pieces.len() == 1 {
            return false;
        }
        pieces.reverse();
        // 낱말의 글자를 조각에 차례로 맞춘다. 글자 묶음은 통째로 맞거나 통째로 빠진다. 조각이 많으면 맞는다고 본다.
        fn reads(pieces: &[Result<char, &str>], word: &str) -> bool {
            match pieces.split_first() {
                None => word.is_empty(),
                Some((Ok(escaped), rest)) => word.strip_prefix(*escaped).is_some_and(|word| reads(rest, word)),
                Some((Err(chunk), rest)) => reads(rest, word) || word.strip_prefix(*chunk).is_some_and(|word| reads(rest, word)),
            }
        }
        pieces.len() > 16 || words.iter().any(|word| reads(&pieces, word))
    }

    /// `end` 앞 어딘가에서 `require` 나 `import` 의 타입 인자가 시작할 수 있는가. 낱말(이스케이프가 든 이름 포함) 뒤에 공백과 `?.` 을 건너
    /// `<` 나 주석이 오는 자리가 `end` 앞에 하나라도 있으면 그렇다. `>` 가 어느 `<` 와 짝인지는 세지 않는다.
    fn type_arguments_may_start_before(&self, end: usize) -> bool {
        let follows = |word_end: usize| {
            let rest = self.text.get(word_end..).unwrap_or_default().trim_start_matches(is_trivia_space);
            let rest = rest.strip_prefix("?.").unwrap_or(rest).trim_start_matches(is_trivia_space);
            rest.starts_with('<') || rest.starts_with("//") || rest.starts_with("/*")
        };
        let first = self.typed_word.get_or_init(|| {
            (0..self.bytes.len()).find(|at| match self.byte(*at) {
                Some(b'i' | b'r') => ["import", "require"]
                    .iter()
                    .any(|word| self.bytes.get(*at..).is_some_and(|rest| rest.starts_with(word.as_bytes())) && follows(at + word.len())),
                Some(b'\\') => {
                    let name = self.bytes.get(*at..).unwrap_or_default();
                    let len = name
                        .iter()
                        .take_while(|b| is_name_byte(**b) || matches!(b, b'\\' | b'{' | b'}'))
                        .count();
                    follows(at + len)
                }
                _ => false,
            })
        });
        first.is_some_and(|first| first < end)
    }

    /// JSDoc 일 수 있는 글 하나의 의존. `self` 는 그 글이고 `shift` 는 파일에서 그 글이 시작하는 위치다.
    fn comment_modules(&self, shift: usize, found: &mut Found) {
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
        while let Some(c) = self.char_at(at) {
            while string_ends.peek().is_some_and(|Reverse(end)| *end <= at) {
                string_ends.pop();
                at_a_token_start = true;
            }
            if let Some(end) = self.dependency_word(at) {
                at_a_token_start = true;
                first_token_of_a_tag = at.checked_sub(1).and_then(|before| self.byte(before)) == Some(b'@');
                at = end;
                continue;
            }
            // 이스케이프로 적은 이름이 어떤 낱말인지는 풀지 않는다. tsc 는 `\u{...}` 앞의 글자를 이름에서 빠뜨리기도 한다.
            if self.bytes.get(at..at + 2) == Some(b"\\u") {
                at_a_token_start = true;
                every_quote_opens = true;
            }
            if matches!(c, '"' | '\'' | '`') && (at_a_token_start || every_quote_opens) {
                every_quote_opens |= first_token_of_a_tag;
                let Some(literal) = self.literal(at) else {
                    found.refuse(shift + at, Refused::Overlapping);
                    break;
                };
                found.add(shift + at, &literal);
                if literal.interpolated {
                    every_quote_opens = true;
                } else {
                    string_ends.push(Reverse(literal.end));
                }
                at_a_token_start = false;
            } else if at_a_token_start {
                every_quote_opens |= !keeps_quotes_paired(c)
                    || c == '}' && interpolation_seen
                    || self.conflict_marker(at)
                    || self.word(at, "module").is_some();
            }
            interpolation_seen |= self.bytes.get(at..at + 2) == Some(b"${");
            first_token_of_a_tag &= c.is_whitespace() || c == '*';
            at += c.len_utf8();
        }
    }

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
        let mut line = LineStart::Spaces;
        let mut at = 0;
        while let Some(c) = self.char_at(at) {
            let continues_a_name = at.checked_sub(1).and_then(|before| self.byte(before)).is_some_and(is_name_byte);
            let after = match self.word(at, "catch").filter(|_| !continues_a_name) {
                Some(after_word) => {
                    if !line.is_comment_text() && skips.get_or_insert_with(|| self.skips()).body_is_empty(self.bytes, after_word) {
                        found.push(at);
                    }
                    after_word
                }
                None => at + c.len_utf8(),
            };
            line = self.text.get(at..after).unwrap_or_default().chars().fold(line, LineStart::after);
            at = after;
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
        // 이 자리나 그 뒤에서 처음 나오는 `*/`. 한 글자 앞과 두 글자 앞에서 본 값도 둔다. `/*` 는 두 글자 뒤의 `*/` 부터 닫힌다.
        let (mut close, mut close_one_back) = (len, len);
        for (at, c) in self.text.char_indices().rev() {
            let close_two_back = std::mem::replace(&mut close_one_back, close);
            if self.bytes.get(at..at + 2) == Some(b"*/") {
                close = at;
            }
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
            } else if self.bytes.get(at..at + 2) == Some(b"/*") && close_two_back < len {
                after(close_two_back + 2)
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
        self.spend(end - quote_at)?;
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
    /// 그 자리에서 공백, 줄 끝, 줄 처음의 `*`, `//` 주석, `/* */` 주석을 건너뛴 자리.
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

    /// 주석 글 하나에서 찾은 것. 위치는 그 글 안의 바이트 위치다.
    fn in_comment(comment: &str) -> Found {
        let scan = Scan::new(comment);
        let mut found = Found {
            empty_catches: scan.empty_catches(),
            ..Found::default()
        };
        scan.comment_modules(0, &mut found);
        found
    }

    fn modules(comment: &str) -> Vec<String> {
        in_comment(comment).modules.into_iter().map(|(_, module)| module).collect()
    }

    fn has(comment: &str, module: &str) -> bool {
        modules(comment).iter().any(|found| found == module)
    }

    fn in_file(source: &str) -> Vec<String> {
        read(source).modules.into_iter().map(|(_, module)| module).collect()
    }

    /// Python 판이 읽는 구문 전부와 그 사이의 공백, 주석. 기대값은 TypeScript 6.0.3 이 진단 없이 읽은 것과 같다.
    #[test]
    fn every_place_tsc_reads_a_module_name_in_code_is_read() {
        let statements = "import 'a'; import\n'b'; import /* c */ 'c'; import // d\n'd';\nif (x) import 'e'; else import 'f'; do import 'g'; while (0);\nlabel: import 'h';\n{ import 'i' }\n";
        assert_eq!(["a", "b", "c", "d", "e", "f", "g", "h", "i"], in_file(statements).as_slice());
        let clauses = "import a from 'a'; import type b from 'b'; import c, { d } from 'c'; import e, * as f from 'e'; import * as g from 'g'; import defer * as h from 'h';\n\
            export * from 'i'; export * as j from 'j'; export * as \"k\" from 'k'; export { l } from 'l'; export type { m } from 'm'; export type * from 'n'; export type * as o from 'o';\n\
            import type from 'p'; import from from 'q'; import { \"s\" as t } from 'r';\n\
            import u /* x */ from /* y */ 's'; import v // c\nfrom // d\n't';\nexport * /* e */ from 'u'; export * as /* f */ w from 'v'; export /* h */ * from 'w';\n";
        let want: Vec<String> = "abceghijklmnopqrstuvw".chars().map(String::from).collect();
        assert_eq!(want, in_file(clauses));
        let calls = "const a = require('a'), b = require /* c */ ('b'), c = require // d\n('c'), d = require?.('d'), e = require<T>('e'), f = require?.<T>('f'), g = require<{ a: 1; b: 2 }>('g');\n\
            const h = await import('h'), i: import('i').T = 1, j = import(/* k */ 'j'), k = import(// l\n'k');\n\
            import l = require('l'); export import m = require('m'); type N = typeof import('n'); const o = [...require('o'), require(`p`)];\n";
        let want: Vec<String> = "abcdefghijklmnop".chars().map(String::from).collect();
        assert_eq!(want, in_file(calls));
        assert_eq!(["m"], in_file("\u{feff}import\u{a0}a\u{2028}from\u{3000}\u{200b}'m'").as_slice());
    }

    /// 이름을 이스케이프로 적어도 읽는다. tsc 가 `\u{...}` 앞의 글자를 버리는 것까지 품는다.
    #[test]
    fn a_word_written_with_escapes_in_code_is_read() {
        for source in [
            "re\\u0071bad\\u{75}ire('m')",
            "\\u0072equire('m')",
            "x = \\u{69}\\u{6d}port('m')",
            "requir\\u{65}\n('m')",
            "import a fr\\u006fm 'm'",
            "import a junk\\u{66}rom 'm'",
            "\\u0069mport 'm'",
            "\\u0072equire<T>('m')",
        ] {
            assert_eq!(["m"], in_file(source).as_slice(), "{source}");
        }
        assert!(in_file("x = '\\u000b' + \"\\u{2666}\" + f('\\n') + `\\u0066ro`;").is_empty());
    }

    /// 앞의 글이 모듈 이름의 자리가 아닌 문자열은 읽지 않는다. 문자열 값, 설명 글, 다른 함수의 인자다.
    #[test]
    fn a_string_that_does_not_follow_a_module_position_is_not_read() {
        let source = "export const a = 'active'; const b = \"from\", c = \"import\", d = { from: 'e', import: 'f' };\n\
            g.from('h'); i = cond ? 'j' : k('l'); m = 'x' + require; n = requires('o'); p = ximport('q'); r = x > ('s');\n\
            x = 1; // the value from `cache`, to import 'y' or re-export \"z\"\nthrow new Error('testing-library/no-dom-import');\n";
        assert!(in_file(source).is_empty(), "{:?}", in_file(source));
        // 타입 인자가 붙은 `require` 가 한 번 나온 뒤로는 `>(` 뒤의 문자열을 가리지 않는다.
        assert_eq!(["m", "b"], in_file("x = f<T>('a'); y = require<T>('m'); z = g<U>('b');").as_slice());
    }

    /// `//` 나 `/*` 로 시작하는 줄은 어떻게 읽어도 코드가 아닐 때만 건너뛴다. 템플릿이나 JSX 의 글 안일 수 있는 줄은 읽는다.
    #[test]
    fn a_commented_line_is_skipped_only_when_it_cannot_be_code() {
        let commented = "// import a from 'a'\n  // const b = require('b')\n/* import { c } from 'c' */\n/*\n * try {} catch {}\n * import d from 'd'\n */\n// try { f() } catch (e) {}\n";
        let found = read(commented);
        assert!(found.modules.is_empty() && found.empty_catches.is_empty(), "{:?}", found.modules);
        for source in [
            "x = `\n// ${require('m')}\n`;",
            "x = `\n// `; import a from 'm';",
            "x = <a>\n// {require('m')}\n</a>;",
            "x = <a b='\n// ' c={require('m')} />;",
            "x = `\n/* ${0}`; require('m'); `\n*/`;",
            "x = 1 /*\n*/ import 'm';",
            "/* a */ import 'm';",
            "x = `\n// ${ f(/}/) + require('m') }`;",
        ] {
            assert_eq!(["m"], in_file(source).as_slice(), "{source}");
        }
        let catches = "x = `\n// ${ (() => { try {} catch {} })() }\n`;";
        assert_eq!(vec![catches.find("catch").unwrap()], read(catches).empty_catches);
    }

    /// JSDoc 일 수 있는 글은 원문의 `/**` 부터 첫 `*/` 까지다. 문자열 안의 `/**` 에서 시작해도, 닫는 `*/` 의 `/` 에서 다음 것이 시작해도 읽는다.
    #[test]
    fn a_jsdoc_is_read_wherever_the_text_may_open_one() {
        assert_eq!(["pg"], in_file("/** @import X 'pg' */").as_slice());
        assert!(in_file("/* @import X 'pg' */").is_empty());
        assert_eq!(
            ["pg", "db"],
            in_file("x = '/**'; import a from 'pg';\ny = 1 */** @import X 'db' */ (z);").as_slice()
        );
        assert!(in_file("/**/ x = 'a'; /** */ y = 'b'; /** @param {'c'} z */").is_empty());
        let zones: Vec<_> = jsdoc_zones("a /** b */ c /**/ d */** e").collect();
        assert_eq!(vec![(4, "* b "), (15, ""), (23, "* e")], zones);
    }

    /// 빈 catch 는 파일 어디서나 찾는다. 본문의 블록 주석은 건너뛴다.
    #[test]
    fn an_empty_catch_is_found_anywhere_in_the_file() {
        let source = "try {} catch {}\ntry {} catch (e) { /* 무시 */ // 한다\n /* 둘 */ }\ntry {} catch (e) { /* 닫히지 않음 }\n";
        let at: Vec<usize> = source.match_indices("catch").map(|(at, _)| at).take(2).collect();
        assert_eq!(at, read(source).empty_catches);
        assert!(read("try {} catch { /*/ }").empty_catches.is_empty(), "`/*/` 는 닫힌 주석이 아니다");
    }

    /// 읽는 시간은 파일 길이에 비례한다.
    #[test]
    fn reading_a_file_takes_time_linear_in_its_length() {
        let repeat = |piece: &str| piece.repeat(1_000_000 / piece.len());
        for input in [
            "require('a' + ",
            "from 'x' ",
            "import 'x'\n",
            "// 'x' ",
            "a */ 'x' ",
            "/* 'x' ",
            "// a\n'x'",
            "\n'x'",
            "'x' from ",
            "x<T>('a')",
            "require?.('a')",
            "catch(e){} ",
            "// catch{} ",
            "/* */ catch {} ",
            "import `",
            "require(`a",
            "\\u0066 'x' ",
            "\\u{66}'x' ",
            " ",
            "\n",
            "/** 'a' */",
        ]
        .map(repeat)
        {
            let started = std::time::Instant::now();
            let found = read(&input);
            let head: String = input.chars().take(20).collect();
            assert!(started.elapsed().as_secs() < 20, "{head:?}: {:?}", started.elapsed());
            assert!(found.modules.len() <= 1_000_000, "{head:?}");
        }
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
        assert!(in_comment(jsx).modules.iter().any(|(_, module)| module == "pg"));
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
        assert!(in_comment(jsx).modules.iter().any(|(_, module)| module == "m"));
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
    fn an_octal_escape_in_a_template_gives_both_values_tsc_can_in_comment() {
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
        let empty = |comment: &str| !in_comment(comment).empty_catches.is_empty();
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
        assert_eq!(vec![comment.find("catch").unwrap()], in_comment(comment).empty_catches);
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
            assert_eq!(
                vec![comment.rfind("catch").unwrap()],
                in_comment(comment).empty_catches,
                "{comment}"
            );
        }
    }

    /// tsc 는 이 꼴들의 본문도 빈 것으로 읽는다(7차 리뷰 11번 등). Rust 판은 읽지 않는다. 알려진 놓침이다(설계 7.4절).
    #[test]
    fn the_other_shapes_tsc_reads_as_an_empty_catch_are_not_in_comment() {
        for body in [
            "try {} catch (e)",
            "try {} catch e {}",
            "try {} catch (e {}",
            "try {} catch (e) { case }",
            "try {} catch (1) { f() }",
            "try {} catch (e) { private foo }",
        ] {
            let comment = format!("* @import {{ X }} from () => {{ {body} }} ");
            assert!(in_comment(&comment).empty_catches.is_empty(), "{body}");
        }
    }

    #[test]
    fn positions_are_those_of_the_opening_quote() {
        let comment = "*\n * 한글 설명\n * @type {import(\"./a\").A}\n ";
        assert_eq!(vec![(comment.find('"').unwrap(), "./a".to_owned())], in_comment(comment).modules);
        let twice = "* @type {import('pg').T | { [require('pg').key]: string }} ";
        assert_eq!(2, in_comment(twice).modules.len(), "같은 줄의 같은 모듈도 자리마다 하나다");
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
            let found = in_comment(&input);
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
            let found = in_comment(&comment);
            assert_eq!(
                Some((comment.find(['\'', '`']).unwrap(), Refused::UnpairedSurrogate)),
                found.refused,
                "{literal}"
            );
            assert!(found.modules.iter().all(|(_, module)| !module.contains('\u{fffd}')), "{literal}");
        }
        assert_eq!(
            None,
            in_comment("* @type {import('\\uD83D\\uDE00\\uFFFD')} ").refused,
            "짝이 맞는 것과 적어 넣은 U+FFFD 는 읽는다"
        );
        assert_eq!(None, in_comment("* @param {'\\uD800'} x 낱말 앞의 문자열은 읽지 않는다 ").refused);
    }

    /// 따옴표를 이스케이프해 겹쳐 놓은 리터럴은 한도에서 멈추고 알린다. 조용히 건너뛰지 않는다.
    #[test]
    fn overlapping_literals_past_the_budget_are_refused_and_reported() {
        let line = format!("{}\n", "import /\\'".repeat(440));
        let overlapping = format!("* @import X from () => {{ {}", line.repeat(50));
        assert!(matches!(in_comment(&overlapping).refused, Some((_, Refused::Overlapping))));
        let long = format!("* @type {{import('{}')}} ", "a".repeat(100_000));
        assert_eq!(
            (1, None),
            (modules(&long).len(), in_comment(&long).refused),
            "긴 리터럴 하나는 읽는다"
        );
    }
}
