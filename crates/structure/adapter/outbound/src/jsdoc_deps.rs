//! JSDoc 주석 안의 의존과 빈 catch 찾기.
//!
//! tsc 는 JSDoc 의 타입 식 안에서 식을 읽고, 식 안의 함수 본문에서 문장을 읽는다. 그래서 주석 하나에 `import a from "m"`,
//! `export * from "m"`, `require("m")`, `try {} catch {}` 가 모두 올 수 있다. tsc 가 모듈 이름을 읽는 문법 자리를 따라 적는 대신
//! 낱말 `import`, `export`, `require`, `catch` 를 닻으로 삼고, 닻 뒤에 올 수 있는 글자만 지나며 문자열을 모은다(설계 7.4절).
//! tsc 가 읽는 것은 빠짐없이 들고 tsc 가 읽지 않는 것도 든다.
//!
//! - 주석의 첫 `@` 앞은 읽지 않는다. tsc 는 태그 안에서만 타입과 `@import` 를 읽는다.
//! - 닻은 온전한 낱말이어야 한다. 글자는 `\u0069`, `\u{69}` 꼴로 적어도 된다.
//! - 호출 꼴: `import` [`(`] 문자열, `require` `(` 문자열. 낱말과 `(` 사이에 `?.` 가 와도 된다.
//!   `<` 가 오면 타입 인자다. 그 안에는 무엇이든 올 수 있으므로 주석 끝까지 `(` 다음의 문자열을 모두 든다.
//! - 절 꼴: `import`, `export` 뒤에서 이름, `,`, `*`, `{`, `}`, 문자열만 지나며 만나는 문자열. `@import` 태그와 문장 자리에서 읽는다.
//!   중괄호 안에서 `{` 나 `,` 바로 다음에 오는 문자열은 내보내는 이름이라 내지 않는다.
//! - `catch` 뒤의 본문이 비지 않았다고 확인되지 않으면 빈 catch 다.
//! - 낱말 사이에는 공백, 줄 끝, `*`, ASCII 가 아닌 글자, `//` 주석, 병합 충돌 표시 줄이 얼마든지 올 수 있다고 본다.
//!
//! 식과 문장이 올 수 없는 자리의 `require`, `export`, 문장 꼴 `import`, `catch` 는 읽지 않는다. `@example` 에 적은 코드가 그런 자리다.
//! 그 자리는 닻 앞에 열려 있는 괄호 수로 가린다. 수는 tsc 가 열어 둔 수보다 작지 않게 센다([`Before`]).
//!
//! 읽는 시간은 주석 길이에 비례한다. 리터럴 하나는 [`MAX_LITERAL`] 바이트까지만 읽고, 리터럴을 읽은 바이트의 합에도 한도가 있다.
//! 한도를 넘으면 그 주석을 해석하지 않았다고 알린다(`refused`). 조용히 건너뛰지 않으므로 의존을 숨기지 못한다.

use std::cell::{Cell, RefCell};

/// 리터럴 하나의 길이 한도(바이트). 모듈 이름은 경로라 이보다 길 수 없다.
pub(crate) const MAX_LITERAL: usize = 4096;
/// 리터럴을 읽은 바이트의 합이 주석 길이의 이 배수와 [`SPENT_FLOOR`] 의 합을 넘으면 읽기를 그만둔다.
/// 보통 주석에서는 닻 하나가 리터럴 하나를 읽어 합이 주석 길이를 넘지 않는다. 따옴표를 이스케이프해 리터럴을 겹쳐 놓은 입력만 넘는다.
const SPENT_PER_BYTE: usize = 16;
const SPENT_FLOOR: usize = 1 << 16;

/// 주석 하나에서 찾은 것. 위치는 주석 안의 바이트 위치다.
#[derive(Default)]
pub(crate) struct Found {
    /// (여는 따옴표의 위치, 모듈 이름). 위치 순서다.
    pub(crate) modules: Vec<(usize, String)>,
    /// 본문이 빈 `catch` 의 위치.
    pub(crate) empty_catches: Vec<usize>,
    /// 한도를 넘어 읽지 않은 리터럴이 시작하는 위치.
    pub(crate) refused: Option<usize>,
}

/// `comment` 는 `/*` 와 `*/` 사이의 글. `jsx` 는 그 파일에 JSX 를 적을 수 있는가다.
pub(crate) fn read(comment: &str, jsx: bool) -> Found {
    // tsc 는 태그 안에서만 타입과 `@import` 를 읽는다. 첫 `@` 앞의 설명 글에는 의존이 없다.
    let Some(first_at) = comment.bytes().position(|byte| byte == b'@') else {
        return Found::default();
    };
    let scan = Scan {
        text: comment,
        bytes: comment.as_bytes(),
        modules: RefCell::default(),
        empty_catches: RefCell::default(),
        refused: Cell::new(None),
        spent: Cell::new(0),
        clause_seen: RefCell::default(),
        type_arguments_from: Cell::new(comment.len()),
        line_end: Cell::new(None),
        marker_end: Cell::new([None; 2]),
    };
    let mut before = Before::default();
    for (at, c) in comment.char_indices().skip_while(|(at, _)| *at < first_at) {
        if scan.refused.get().is_some() {
            break;
        }
        if matches!(c, 'i' | 'e' | 'r' | 'c' | '\\') && !before.inside_a_name() {
            scan.anchor(at, &mut before);
        }
        before.push(c, jsx);
        if c == '>' && scan.arrow_opens_a_block(at) {
            before.open_a_block();
        }
    }
    let mut modules = scan.modules.into_inner();
    modules.sort();
    modules.dedup();
    Found {
        modules,
        empty_catches: scan.empty_catches.into_inner(),
        refused: scan.refused.get(),
    }
}

/// 열려 있는 괄호 수. `braces` 는 `{`, `brackets` 는 `{`, `(`, `[` 를 센다.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Depth {
    braces: usize,
    brackets: usize,
}

impl Depth {
    fn opened(self, brace: bool) -> Self {
        Self {
            braces: self.braces + usize::from(brace),
            brackets: self.brackets + 1,
        }
    }

    /// 닫는 괄호가 더 많으면 0 에서 멈춘다(산문의 `}`).
    fn closed(self, brace: bool) -> Self {
        Self {
            braces: self.braces.saturating_sub(usize::from(brace)),
            brackets: self.brackets.saturating_sub(1),
        }
    }

    fn at_least(self, other: Option<Self>) -> Self {
        other.map_or(self, |other| Self {
            braces: self.braces.max(other.braces),
            brackets: self.brackets.max(other.brackets),
        })
    }
}

fn join(one: Option<Depth>, other: Option<Depth>) -> Option<Depth> {
    one.map(|depth| depth.at_least(other)).or(other)
}

/// 닻 앞의 글에서 센 것. 닻이 식이나 문장이 올 수 있는 자리에 있는지 가리는 데 쓴다.
///
/// 괄호 수는 tsc 가 실제로 열어 둔 수보다 작지 않게 센다. 닫는 괄호는 문자열, 템플릿, 정규식, `//` 주석 안에 있으면 tsc 에게 보이지 않는다.
/// 어느 따옴표가 문자열을 여는지는 가리지 않는다. 글자마다 "지금 코드를 읽는 중", "작은따옴표 문자열 안" 같은 읽기를 모두 따라가며
/// 읽기마다 가장 큰 괄호 수를 든다. 닻은 코드를 읽는 중에만 낱말이므로 그 읽기의 수를 쓴다.
#[derive(Default)]
struct Before {
    code: Depth,
    single_quoted: Option<Depth>,
    double_quoted: Option<Depth>,
    template: Option<Depth>,
    regex: Option<Depth>,
    /// `//` 주석이나 병합 충돌 표시 줄. 줄 끝까지 건너뛴다.
    skipped_line: Option<Depth>,
    /// 닫는 괄호를 더는 세지 않는다. JSX 의 글과 여러 줄을 건너뛰는 병합 충돌 표시는 어디서 끝나는지 따라가지 않는다.
    closers_may_be_hidden: bool,
    template_head_seen: bool,
    import_tag: bool,
    /// 바로 앞에서 이어지는 이름 글자들의 첫 글자가 숫자인가. 이름 글자가 아니면 `None`.
    name_starts_with_digit: Option<bool>,
    previous: Option<char>,
    /// 줄 잇기(`\` 다음의 CR)를 지나는 중인가. 뒤따르는 LF 도 줄 잇기의 일부다.
    continued_line: bool,
    /// 공백이 아닌 마지막 글자와, 그 글자에서 끝나는 이름.
    last_solid: Option<char>,
    last_name: String,
}

/// 이 낱말 다음의 `<` 는 식을 시작한다. JSX 일 수 있다.
const BEFORE_AN_EXPRESSION: [&str; 16] = [
    "await",
    "case",
    "default",
    "delete",
    "do",
    "else",
    "extends",
    "in",
    "instanceof",
    "new",
    "of",
    "return",
    "throw",
    "typeof",
    "void",
    "yield",
];

impl Before {
    fn push(&mut self, c: char, jsx: bool) {
        let escaped = self.previous == Some('\\');
        let line_start = self.previous.is_none_or(is_line_end);
        let line_end = matches!(c, '\n' | '\r');
        let continued = line_end && (escaped || (c == '\n' && self.continued_line));
        let was = self.code;
        let closes = |open: Option<Depth>, quote: char| open.filter(|_| c == quote);
        let stays = |open: Option<Depth>, quote: char| open.filter(|_| (c != quote || escaped) && (!line_end || continued));
        let ended_lines = |open: Option<Depth>| open.filter(|_| line_end);
        let mut code = match c {
            '{' => was.opened(true),
            '(' | '[' => was.opened(false),
            '}' | ')' | ']' if self.closers_may_be_hidden => was,
            '}' => was.closed(true),
            ')' | ']' => was.closed(false),
            _ => was,
        };
        for back in [
            closes(self.single_quoted, '\''),
            closes(self.double_quoted, '"'),
            closes(self.template, '`'),
            closes(self.regex, '/'),
            ended_lines(self.single_quoted).filter(|_| !continued),
            ended_lines(self.double_quoted).filter(|_| !continued),
            ended_lines(self.regex),
            ended_lines(self.skipped_line),
            // `${` 에서 템플릿의 글이 끝나고 식이 시작한다.
            self.template
                .filter(|_| c == '{' && self.previous == Some('$'))
                .map(|depth| depth.opened(true)),
        ] {
            code = code.at_least(back);
        }
        self.single_quoted = join(stays(self.single_quoted, '\''), (c == '\'').then_some(was));
        self.double_quoted = join(stays(self.double_quoted, '"'), (c == '"').then_some(was));
        // 템플릿의 `${...}` 가 닫히는 `}` 다음은 다시 템플릿의 글이다.
        let resumed = (c == '}' && self.template_head_seen).then_some(was.closed(true));
        self.template = join(
            join(self.template.filter(|_| c != '`' || escaped), (c == '`').then_some(was)),
            resumed,
        );
        self.regex = join(self.regex.filter(|_| !line_end), (c == '/').then_some(was));
        let comment = c == '/' && self.previous == Some('/');
        let marker = line_start && matches!(c, '<' | '>');
        self.skipped_line = join(self.skipped_line.filter(|_| !line_end), (comment || marker).then_some(was));
        self.code = code;
        self.template_head_seen |= c == '{' && self.previous == Some('$');
        // `=======` 와 `|||||||` 는 다음 표시가 나올 때까지 여러 줄을 건너뛴다.
        self.closers_may_be_hidden |= line_start && matches!(c, '=' | '|');
        if c == '<' && jsx {
            let after_a_value = self.last_solid.is_some_and(|last| is_name_byte(last) || matches!(last, ')' | ']'));
            self.closers_may_be_hidden |= !after_a_value || BEFORE_AN_EXPRESSION.contains(&self.last_name.as_str());
        }
        self.name_starts_with_digit = is_name_byte(c).then(|| self.name_starts_with_digit.unwrap_or(c.is_ascii_digit()));
        self.continued_line = c == '\r' && escaped;
        if is_name_byte(c) {
            if !self.last_solid.is_some_and(is_name_byte) || self.previous != self.last_solid {
                self.last_name.clear();
            }
            // 견줄 낱말보다 길면 더 모으지 않는다.
            if self.last_name.len() <= 10 {
                self.last_name.push(c);
            }
        } else if !c.is_whitespace() {
            self.last_name.clear();
        }
        if !c.is_whitespace() {
            self.last_solid = Some(c);
        }
        self.previous = Some(c);
    }

    /// 중괄호 없이 시작한 함수 본문. `{` 가 하나 열린 것과 같다.
    fn open_a_block(&mut self) {
        self.code = self.code.opened(true);
    }

    /// 앞 글자와 이어져 한 이름이 되는 자리인가. tsc 는 숫자 뒤에서는 이름을 새로 시작한다(`0ximport`).
    fn inside_a_name(&self) -> bool {
        self.name_starts_with_digit == Some(false)
    }

    /// 문장이 올 수 있는 자리인가. 문장은 함수 본문 같은 `{` 안에만 온다.
    fn in_block(&self) -> bool {
        self.code.braces > 0
    }

    /// 식이 올 수 있는 자리인가. `@import` 의 모듈 자리이거나 괄호 안이다(계산된 속성 이름, 매개변수의 기본값).
    fn in_expression(&self) -> bool {
        self.import_tag || self.code.brackets > 0
    }
}

/// 낱말과 문자열 사이의 `(` 가 있어야 하는가. tsc 는 타입 자리의 `import` 뒤에서 `(` 가 없어도 문자열을 인자로 읽는다.
/// 식의 `require` 는 `(` 가 있어야 호출이다.
#[derive(Clone, Copy)]
enum Paren {
    Optional,
    Required,
}

/// 절을 읽는 동안 문자열 앞에 온 것. `{` 나 중괄호 안의 `,` 다음 문자열은 내보내는 이름이지 모듈이 아니다.
#[derive(Clone, Copy)]
enum Previous {
    Brace,
    Comma,
    Other,
}

/// 리터럴 하나. `values` 는 모듈 이름 후보이고 `${` 가 든 템플릿이나 한도를 넘은 리터럴이면 비어 있다.
struct Literal {
    end: usize,
    values: Vec<String>,
}

struct Scan<'t> {
    text: &'t str,
    bytes: &'t [u8],
    modules: RefCell<Vec<(usize, String)>>,
    empty_catches: RefCell<Vec<usize>>,
    refused: Cell<Option<usize>>,
    spent: Cell<usize>,
    /// 절 읽기가 지나간 (위치, 상태). 다른 닻에서 시작한 읽기가 같은 곳에 닿으면 거기서 그만둔다. 읽는 시간이 길이에 비례하게 남는다.
    clause_seen: RefCell<Vec<u8>>,
    /// 타입 인자 뒤를 읽은 구간의 시작. 구간은 주석 끝까지다.
    type_arguments_from: Cell<usize>,
    line_end: Cell<Option<(usize, usize)>>,
    marker_end: Cell<[Option<(usize, usize)>; 2]>,
}

fn is_quote(byte: u8) -> bool {
    matches!(byte, b'"' | b'\'' | b'`')
}

fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn is_name_byte(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '$')
}

/// 문장은 시작하지만 식은 시작하지 못하는 낱말. tsc 의 `isStartOfStatement` 에서 옮겼다. `import` 는 따로 본다.
const STATEMENT_ONLY: [&str; 37] = [
    "abstract",
    "accessor",
    "async",
    "await",
    "break",
    "catch",
    "const",
    "continue",
    "debugger",
    "declare",
    "defer",
    "do",
    "enum",
    "export",
    "finally",
    "for",
    "global",
    "if",
    "interface",
    "let",
    "module",
    "namespace",
    "override",
    "private",
    "protected",
    "public",
    "readonly",
    "return",
    "static",
    "switch",
    "throw",
    "try",
    "type",
    "using",
    "var",
    "while",
    "with",
];
/// `catch` 의 `{` 다음에 와도 문장을 시작하지 못하는 낱말. tsc 는 여기서 본문을 빈 채로 닫는다.
const NOT_A_STATEMENT: [&str; 7] = ["case", "catch", "default", "else", "export", "extends", "import"];

impl Scan<'_> {
    fn byte(&self, at: usize) -> Option<u8> {
        self.bytes.get(at).copied()
    }

    fn char_at(&self, at: usize) -> Option<char> {
        self.text.get(at..)?.chars().next()
    }

    fn starts_with(&self, at: usize, what: &str) -> bool {
        self.bytes.get(at..).is_some_and(|rest| rest.starts_with(what.as_bytes()))
    }

    fn anchor(&self, at: usize, before: &mut Before) {
        if let Some(end) = self.word(at, "import") {
            let tag = at.checked_sub(1).and_then(|at| self.byte(at)) == Some(b'@');
            self.call(end, Paren::Optional, before.in_expression());
            if tag || before.in_block() {
                self.clause(end);
            }
            before.import_tag |= tag;
        } else if let Some(end) = self.word(at, "export") {
            if before.in_block() {
                self.clause(end);
            }
        } else if let Some(end) = self.word(at, "require") {
            if before.in_expression() {
                self.call(end, Paren::Required, true);
            }
        } else if let Some(end) = self.word(at, "catch")
            && before.in_block()
            && self.catch_is_empty(end)
        {
            self.empty_catches.borrow_mut().push(at);
        }
    }

    /// `at` 의 `>` 가 `=>` 의 끝이고 그 뒤가 중괄호 없이 시작한 함수 본문인가.
    /// tsc 는 `=>` 다음에 문장만 시작할 수 있는 낱말이 오면 `{` 가 빠졌다고 보고 본문을 읽는다(`() => import a from "m"`).
    fn arrow_opens_a_block(&self, at: usize) -> bool {
        if at.checked_sub(1).and_then(|before| self.byte(before)) != Some(b'=') {
            return false;
        }
        let first = self.filler(at + 1);
        let names = self.bytes.get(first..).unwrap_or_default();
        let end = first + names.iter().take_while(|byte| is_name_byte(char::from(**byte))).count();
        let word = self.text.get(first..end).unwrap_or_default();
        match self.byte(first) {
            // 낱말을 이스케이프로 적었으면 무슨 낱말인지 가리지 않는다.
            Some(b'@' | b'\\') => true,
            _ if self.byte(end) == Some(b'\\') => true,
            // `import(`, `import.meta` 는 식이다.
            _ if word == "import" => !matches!(self.byte(self.filler(end)), Some(b'(' | b'<' | b'.')),
            _ => STATEMENT_ONLY.contains(&word),
        }
    }

    /// `at` 에서 낱말 `word` 가 시작하고 거기서 끝나면 끝나는 위치. `imports` 는 `import` 가 아니다.
    fn word(&self, at: usize, word: &str) -> Option<usize> {
        let end = self.letters(at, word)?;
        (!self.char_at(end).is_some_and(is_name_byte)).then_some(end)
    }

    /// `at` 에서 `word` 의 글자가 이어지면 끝나는 위치. 글자마다 `\uXXXX`, `\u{X}` 꼴도 받는다.
    fn letters(&self, at: usize, word: &str) -> Option<usize> {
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

    /// 낱말 사이에 올 수 있는 것을 건너뛴다. 공백, 줄 끝, 줄 처음의 `*`, `//` 주석, 병합 충돌 표시다.
    /// ASCII 가 아닌 글자도 모두 건너뛴다. tsc 가 공백으로 보는 글자의 목록을 따라 적지 않으려는 것이다.
    fn filler(&self, mut at: usize) -> usize {
        loop {
            match self.byte(at) {
                Some(b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c | b'*') => at += 1,
                Some(byte) if !byte.is_ascii() => at += 1,
                Some(b'/') if self.byte(at + 1) == Some(b'/') => at = self.line_end(at),
                Some(marker @ (b'<' | b'>' | b'=' | b'|')) if self.conflict_marker(at) => at = self.after_conflict_marker(at, marker),
                _ => return at,
            }
        }
    }

    fn line_end(&self, from: usize) -> usize {
        if let Some((start, end)) = self.line_end.get()
            && (start..=end).contains(&from)
        {
            return end;
        }
        let rest = self.text.get(from..).unwrap_or_default();
        let end = rest
            .char_indices()
            .find(|(_, c)| is_line_end(*c))
            .map_or(self.bytes.len(), |(n, _)| from + n);
        self.line_end.set(Some((from, end)));
        end
    }

    /// tsc 의 `isConflictMarkerTrivia`. 줄 처음에 같은 글자 일곱 개가 오고, `=` 가 아니면 그 뒤가 공백이다.
    fn conflict_marker(&self, at: usize) -> bool {
        let Some(marker) = self.byte(at) else {
            return false;
        };
        let at_line_start = self
            .text
            .get(..at)
            .and_then(|head| head.chars().next_back())
            .is_none_or(is_line_end);
        at_line_start
            && self.bytes.get(at..at + 7).is_some_and(|run| run.iter().all(|byte| *byte == marker))
            && (marker == b'=' || self.byte(at + 7) == Some(b' '))
    }

    /// tsc 의 `scanConflictMarkerTrivia`. `<`, `>` 는 그 줄을, `=`, `|` 는 다음 `=` 나 `>` 표시 앞까지를 건너뛴다.
    fn after_conflict_marker(&self, at: usize, marker: u8) -> usize {
        if matches!(marker, b'<' | b'>') {
            return self.line_end(at);
        }
        let slot = usize::from(marker == b'|');
        let mut cache = self.marker_end.get();
        if let Some((start, end)) = cache.get(slot).copied().flatten()
            && (start..=end).contains(&at)
        {
            return end;
        }
        let end = (at..self.bytes.len())
            .find(|next| matches!(self.byte(*next), Some(other @ (b'=' | b'>')) if other != marker) && self.conflict_marker(*next))
            .unwrap_or(self.bytes.len());
        if let Some(entry) = cache.get_mut(slot) {
            *entry = Some((at, end));
        }
        self.marker_end.set(cache);
        end
    }

    /// 낱말 뒤의 문자열. `import("x")`, `require("x")` 의 첫 인자다.
    fn call(&self, after_word: usize, paren: Paren, type_arguments: bool) {
        let mut at = self.filler(after_word);
        while self.starts_with(at, "?.") {
            at = self.filler(at + 2);
        }
        match (self.byte(at), paren) {
            (Some(b'<'), _) if type_arguments => self.after_type_arguments(at),
            (Some(b'('), _) => self.string_at(self.filler(at + 1)),
            (_, Paren::Optional) => self.string_at(at),
            (_, Paren::Required) => {}
        }
    }

    /// `require<T>("x")` 의 타입 인자에는 무엇이든 올 수 있다. 어디서 끝나는지 읽지 않고 주석 끝까지 `(` 다음의 문자열을 모두 든다.
    fn after_type_arguments(&self, from: usize) {
        let until = self.type_arguments_from.get();
        for at in (from..until).take_while(|_| self.refused.get().is_none()) {
            if self.byte(at) == Some(b'(') {
                self.string_at(self.filler(at + 1));
            }
        }
        self.type_arguments_from.set(until.min(from));
    }

    fn string_at(&self, at: usize) {
        if self.byte(at).is_some_and(is_quote) {
            self.add(at, self.literal(at));
        }
    }

    fn add(&self, at: usize, literal: Literal) {
        self.modules
            .borrow_mut()
            .extend(literal.values.into_iter().map(|value| (at, value)));
    }

    /// `import`, `export` 뒤의 절과 모듈 문자열. tsc 는 [이름] [`,`] [`* as 이름` | `{...}`] [`from`] 다음 자리의 문자열을 모듈로 읽는다.
    /// `from` 이 없어도 읽고, `{...}` 가 깨져 있으면 그 안의 문자열을 읽기도 한다.
    /// tsc 는 JSDoc 안에서 읽지 못한 토큰을 건너뛰지 않는다. 그래서 절에 올 수 없는 글자를 만나면 그 뒤는 이 닻의 모듈 자리가 아니다.
    fn clause(&self, after_word: usize) {
        let mut at = after_word;
        let mut in_braces = false;
        let mut previous = Previous::Other;
        while self.refused.get().is_none() {
            at = self.filler(at);
            if !self.first_visit(at, in_braces, previous) {
                return;
            }
            let Some(byte) = self.byte(at) else {
                return;
            };
            match byte {
                b'"' | b'\'' | b'`' => {
                    let literal = self.literal(at);
                    if literal.values.is_empty() {
                        return;
                    }
                    let end = literal.end;
                    // `{ "a-b" as A }` 와 `{ x, "a-b" as A }` 의 문자열은 내보내는 이름이다. tsc 는 이 자리에서 모듈을 읽지 않는다.
                    // 백틱은 이름이 되지 못하므로 tsc 가 절을 거기서 끝내고 모듈로 읽는다.
                    let export_name = byte != b'`' && matches!((previous, in_braces), (Previous::Brace, _) | (Previous::Comma, true));
                    if !export_name {
                        self.add(at, literal);
                    }
                    // 중괄호 밖의 문자열 다음에 모듈이 더 올 수 있는 꼴은 `* as "이름" from "모듈"` 뿐이다.
                    let next = self.filler(end);
                    if !in_braces && !self.byte(next).is_some_and(is_quote) && self.letters(next, "from").is_none() {
                        return;
                    }
                    at = end;
                    previous = Previous::Other;
                }
                b'{' | b'}' | b',' => {
                    in_braces = match byte {
                        b'{' => true,
                        b'}' => false,
                        _ => in_braces,
                    };
                    previous = match byte {
                        b'{' => Previous::Brace,
                        b',' => Previous::Comma,
                        _ => Previous::Other,
                    };
                    at += 1;
                }
                b'\\' => {
                    at = self.unicode_escape(at).map_or(at + 1, |(_, end)| end);
                    previous = Previous::Other;
                }
                // JSDoc 의 이름에는 `-` 도 온다(`@import a-b from "m"`).
                _ if is_name_byte(char::from(byte)) || byte == b'-' => {
                    at += 1;
                    previous = Previous::Other;
                }
                _ => return,
            }
        }
    }

    fn first_visit(&self, at: usize, in_braces: bool, previous: Previous) -> bool {
        let state = match previous {
            Previous::Brace => 0,
            Previous::Comma => 1,
            Previous::Other => 2,
        };
        let bit = 1u8 << (usize::from(in_braces) * 3 + state);
        let mut seen = self.clause_seen.borrow_mut();
        if seen.is_empty() {
            seen.resize(self.bytes.len() + 1, 0);
        }
        let Some(entry) = seen.get_mut(at) else {
            return false;
        };
        let first = *entry & bit == 0;
        *entry |= bit;
        first
    }

    /// `catch` 뒤의 본문이 비었는가. 비지 않았다고 확인되는 꼴은 `catch [(이름 [: 타입])] {` 다음에 문장을 시작하는 낱말이 올 때뿐이다.
    /// 그 밖에는 비었다고 본다. tsc 는 `(` 나 `{` 가 빠진 `catch` 의 본문도 빈 것으로 읽는다.
    fn catch_is_empty(&self, after_word: usize) -> bool {
        let name_end = |from: usize| {
            let names = self.bytes.get(from..).unwrap_or_default();
            from + names.iter().take_while(|byte| is_name_byte(char::from(**byte))).count()
        };
        let mut at = self.filler(after_word);
        if self.byte(at) == Some(b'(') {
            at = self.filler(name_end(self.filler(at + 1)));
            if self.byte(at) == Some(b':') {
                at = self.filler(name_end(self.filler(at + 1)));
            }
            if self.byte(at) != Some(b')') {
                return true;
            }
            at = self.filler(at + 1);
        }
        if self.byte(at) != Some(b'{') {
            return true;
        }
        let first = self.filler(at + 1);
        let word = self.text.get(first..name_end(first)).unwrap_or_default();
        self.byte(first) != Some(b';') && (word.is_empty() || NOT_A_STATEMENT.contains(&word))
    }

    /// 한도를 넘은 리터럴. 후보를 내지 않는다.
    fn refuse(&self, quote_at: usize) -> Literal {
        self.refused
            .set(Some(self.refused.get().map_or(quote_at, |earlier| earlier.min(quote_at))));
        Literal {
            end: quote_at + 1,
            values: Vec::new(),
        }
    }

    /// `quote_at` 의 따옴표에서 시작하는 리터럴. tsc 의 `scanString`, `scanTemplateAndSetTokenValue` 를 따른다.
    /// 값은 tsc 처럼 UTF-16 단위로 모은다. `\u{D83D}\uDE00` 처럼 어떤 꼴로 적은 서로게이트든 짝이 맞으면 한 글자가 된다.
    fn literal(&self, quote_at: usize) -> Literal {
        let quote = self.byte(quote_at).map_or('"', char::from);
        let template = quote == '`';
        let body_at = quote_at + 1;
        let mut units: Vec<u16> = Vec::new();
        let mut exact = true;
        let mut i = body_at;
        let body_end = loop {
            if i - body_at > MAX_LITERAL {
                return self.refuse(quote_at);
            }
            let Some(c) = self.char_at(i) else {
                break i;
            };
            if c == quote {
                break i;
            }
            match c {
                '\\' => {
                    let (end, escaped, resolved) = self.escape(i, template);
                    match escaped {
                        Escaped::Units(first, second) => {
                            units.push(first);
                            units.extend(second);
                        }
                        Escaped::Nothing => {}
                        Escaped::Unresolved => units.extend(self.text.get(i..end).unwrap_or_default().encode_utf16()),
                    }
                    exact &= resolved;
                    i = end;
                }
                '\n' | '\r' if !template => break i,
                '\r' => {
                    units.push(u16::from(b'\n'));
                    i += if self.byte(i + 1) == Some(b'\n') { 2 } else { 1 };
                }
                '$' if template && self.byte(i + 1) == Some(b'{') => {
                    return Literal {
                        end: i,
                        values: Vec::new(),
                    };
                }
                _ => {
                    units.extend(c.encode_utf16(&mut [0; 2]).iter());
                    i += c.len_utf8();
                }
            }
        };
        let spent = self.spent.get() + (body_end - quote_at);
        self.spent.set(spent);
        if spent > self.bytes.len() * SPENT_PER_BYTE + SPENT_FLOOR {
            return self.refuse(quote_at);
        }
        let raw = self.text.get(body_at..body_end).unwrap_or_default();
        let value = String::from_utf16(&units).unwrap_or_else(|_| {
            exact = false;
            String::from_utf16_lossy(&units)
        });
        let mut values = vec![value];
        if !exact {
            values.push(raw.to_owned());
        }
        Literal {
            end: (body_end + 1).min(self.bytes.len()).max(body_end),
            values,
        }
    }

    /// `at` 의 `\` 에서 시작하는 이스케이프. tsc 의 `scanEscapeSequence` 를 따른다. (끝나는 위치, 뜻, 뜻이 하나로 정해지는가)를 돌려준다.
    fn escape(&self, at: usize, template: bool) -> (usize, Escaped, bool) {
        let one = |c: char| {
            let mut pair = [0; 2];
            let encoded = c.encode_utf16(&mut pair);
            Escaped::Units(encoded.first().copied().unwrap_or_default(), encoded.get(1).copied())
        };
        let Some(c) = self.char_at(at + 1) else {
            return (self.bytes.len(), Escaped::Unresolved, false);
        };
        let after = at + 1 + c.len_utf8();
        let hex_run = |from: usize, max: usize| {
            self.bytes
                .get(from..)
                .map_or(0, |rest| rest.iter().take(max).take_while(|b| b.is_ascii_hexdigit()).count())
        };
        let hex = |from: usize, to: usize| self.text.get(from..to).and_then(|digits| u32::from_str_radix(digits, 16).ok());
        match c {
            '0'..='7' => {
                let max = if c <= '3' { 3 } else { 2 };
                let len = self
                    .bytes
                    .get(at + 1..)
                    .map_or(1, |rest| rest.iter().take(max).take_while(|b| matches!(b, b'0'..=b'7')).count());
                let end = at + 1 + len;
                match self.text.get(at + 1..end).and_then(|digits| u16::from_str_radix(digits, 8).ok()) {
                    // 템플릿에서는 `\0` 만 맞는 표기다. 나머지 8진 표기는 tsc 가 버전에 따라 다르게 읽으므로 두 값을 다 낸다.
                    Some(code) => (
                        end,
                        Escaped::Units(code, None),
                        !template || (c == '0' && len == 1 && !self.byte(end).is_some_and(|b| b.is_ascii_digit())),
                    ),
                    None => (end, Escaped::Unresolved, false),
                }
            }
            'b' => (after, one('\u{8}'), true),
            't' => (after, one('\t'), true),
            'n' => (after, one('\n'), true),
            'v' => (after, one('\u{b}'), true),
            'f' => (after, one('\u{c}'), true),
            'r' => (after, one('\r'), true),
            'u' if self.byte(after) == Some(b'{') => {
                let digits_end = after + 1 + hex_run(after + 1, usize::MAX);
                let closed = self.byte(digits_end) == Some(b'}');
                let end = digits_end + usize::from(closed);
                let code = hex(after + 1, digits_end).filter(|_| closed);
                // 서로게이트 하나는 글자가 아니지만 UTF-16 단위로는 둔다. 뒤따르는 이스케이프와 짝이 될 수 있다.
                let escaped = code.and_then(|code| {
                    char::from_u32(code)
                        .map(one)
                        .or_else(|| u16::try_from(code).ok().map(|unit| Escaped::Units(unit, None)))
                });
                escaped.map_or((end, Escaped::Unresolved, false), |escaped| (end, escaped, true))
            }
            'u' | 'x' => {
                let want = if c == 'u' { 4 } else { 2 };
                let digits = hex_run(after, want);
                match hex(after, after + digits)
                    .and_then(|code| u16::try_from(code).ok())
                    .filter(|_| digits == want)
                {
                    Some(unit) => (after + want, Escaped::Units(unit, None), true),
                    None => (after + digits, Escaped::Unresolved, false),
                }
            }
            // 줄 잇기. 역슬래시와 줄 끝이 함께 사라진다.
            '\r' if self.byte(after) == Some(b'\n') => (after + 1, Escaped::Nothing, true),
            '\n' | '\r' | '\u{2028}' | '\u{2029}' => (after, Escaped::Nothing, true),
            other => (after, one(other), true),
        }
    }
}

/// 이스케이프 하나가 뜻하는 것.
enum Escaped {
    /// UTF-16 단위 하나나 둘.
    Units(u16, Option<u16>),
    /// 줄 잇기. 아무 글자도 아니다.
    Nothing,
    /// 풀지 못했다. 적힌 그대로가 값이다.
    Unresolved,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modules(comment: &str) -> Vec<String> {
        read(comment, false).modules.into_iter().map(|(_, module)| module).collect()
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
        assert_eq!(["./t"], modules("* @this import('./t').T ").as_slice());
        assert_eq!(
            ["./a"],
            modules("* @type {import './a'} ").as_slice(),
            "tsc 는 `(` 가 빠진 import 도 읽는다"
        );
        assert_eq!(["m"], modules("* @import X = require('m') ").as_slice());
        assert_eq!(["m"], modules("* @import {X} 'm' ").as_slice());
        assert_eq!(["a"], modules("* @import {X} from 'a' with { type: 'json' } ").as_slice());
        assert_eq!(["a", "b"], modules("* @import X from 'a'\n * @import Y from 'b' ").as_slice());
        assert_eq!(["m"], modules("* @import a-b from 'm' ").as_slice());
        assert_eq!(["@team/pkg"], modules("* @type {import(\"@team/pkg\").T} ").as_slice());
        assert_eq!(
            ["../@types/x", "./next"],
            modules("* @param {import('../@types/x').X} x\n * @type {import('./next').N} ").as_slice()
        );
    }

    /// 6차 리뷰 1번과 전제 시험. tsc 는 타입 식 안의 식과, 식 안의 함수 본문에 든 문장을 읽는다.
    #[test]
    fn statements_and_calls_inside_a_type_expression_are_found() {
        let db = "../infrastructure/db";
        assert!(has("* @type {{ [require('../infrastructure/db').key]: string }} ", db));
        assert!(has(
            "* @type {import('./ok', { with: {type: require('../infrastructure/db')} }).X} ",
            db
        ));
        assert!(has("* @type (a = require('../infrastructure/db')) => void ", db));
        let body =
            "export * from 'a'; export {x} from 'b'; import y from 'c'; import 'd'; import z = require('e'); export * as 's' from 'f'";
        for frame in [
            "* @type {{ [() => { BODY }]: string }} ",
            "* @import X from () => { BODY } ",
            "* @type {{ [class { static { BODY } }]: 1 }} ",
        ] {
            let found = modules(&frame.replace("BODY", body));
            for module in ["a", "b", "c", "d", "e", "f"] {
                assert!(found.iter().any(|m| m == module), "{frame}: {module} 가 없다: {found:?}");
            }
        }
        assert!(
            has("* @import X from () => import a from 'm' ", "m"),
            "중괄호 없이 시작한 함수 본문"
        );
        assert!(has("* @type (a = b => return; import a from 'm') => void ", "m"));
        assert!(has("* @import X from x => \\u0069f (1) import a from 'm' ", "m"));
        assert!(has("* @type {{ [() => { import a, 'm' }]: 1 }} ", "m"));
        assert!(has("* @type {{ [() => { export {a} 'm' }]: 1 }} ", "m"));
    }

    /// 닫는 괄호가 문자열, 템플릿, 정규식, 주석 안에 있으면 tsc 에게 보이지 않는다. 그 뒤도 함수 본문 안이다.
    #[test]
    fn a_closing_brace_tsc_does_not_see_does_not_end_the_block() {
        for hidden in [
            "f('}')",
            "f(\"}\")",
            "f(`}`)",
            "f(/}/)",
            "f(1) // }\n",
            "`${1}}}}`",
            "f('\\'}')",
            "f('a\\\n}')",
        ] {
            let comment = format!("* @import X from () => {{ {hidden}; import a from 'm' }} ");
            assert!(has(&comment, "m"), "{comment}");
        }
        assert!(has("* @import X from () => {@link https://x}\n import a from 'm' ", "m"));
        assert!(
            read("* @import X from () => { f(<div>}</div>); import a from 'm' } ", true)
                .modules
                .iter()
                .any(|(_, m)| m == "m")
        );
        assert!(has("* @import X from () => {\n=======\n}\n>>>>>>> x\nimport a from 'm' } ", "m"));
    }

    /// 6차 리뷰 2번. 호출 괄호 앞에는 `?.` 와 타입 인자가 올 수 있고, 타입 인자 안에는 무엇이든 올 수 있다.
    #[test]
    fn optional_chaining_and_type_arguments_before_the_call_do_not_hide_the_module() {
        let db = "../infrastructure/db";
        assert!(has("* @import X from require?.('../infrastructure/db') ", db));
        assert!(has("* @import X from require<T>('../infrastructure/db') ", db));
        assert!(has("* @import X from import<T>('../infrastructure/db') ", db));
        assert!(has("* @import X from require?.<T>('../infrastructure/db') ", db));
        assert!(has(
            "* @import X from require<{a: `x${string}'`, b: (c: 1) => 2}>('../infrastructure/db') ",
            db
        ));
    }

    /// 6차 리뷰 3번. tsc 가 공백으로 보는 글자의 목록을 따라 적지 않는다. ASCII 가 아닌 글자는 모두 건너뛴다.
    #[test]
    fn any_whitespace_tsc_knows_may_sit_between_the_words() {
        for space in [
            "\u{85}", "\u{200b}", "\u{a0}", "\u{1680}", "\u{2000}", "\u{200a}", "\u{202f}", "\u{205f}", "\u{3000}", "\u{feff}", "\u{b}",
            "\u{c}",
        ] {
            let call = format!("* @type {{import{space}({space}'../infrastructure/db').T}} ");
            assert_eq!(["../infrastructure/db"], modules(&call).as_slice(), "{space:?}");
            let tag = format!("* @import {{ X }}{space}from{space}'../infrastructure/db' ");
            assert_eq!(["../infrastructure/db"], modules(&tag).as_slice(), "{space:?}");
            let require = format!("* @import X from require{space}({space}'../infrastructure/db') ");
            assert_eq!(["../infrastructure/db"], modules(&require).as_slice(), "{space:?}");
        }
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
        assert!(has("* @import {X} from // it's\n'm' ", "m"));
        assert!(
            has("* @type {{ [() => { require(\n<<<<<<< junk } 'x\\\n'n') }]: 1 }} ", "n"),
            "병합 충돌 표시 줄은 tsc 가 건너뛴다"
        );
        assert!(has(
            "* @type {{ [() => { require(\n=======\njunk } 'x'\n>>>>>>> x\n'n') }]: 1 }} ",
            "n"
        ));
    }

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

    /// 6차 리뷰 10번. 서로게이트는 어떤 꼴의 이스케이프로 적어도 짝이 맞으면 한 글자다.
    #[test]
    fn a_surrogate_pair_written_with_any_mix_of_escapes_is_one_character() {
        for pair in [
            "\\u{D83D}\\uDE00",
            "\\uD83D\\u{DE00}",
            "\\u{D83D}\\u{DE00}",
            "\\uD83D\\uDE00",
            "\\u{1F600}",
        ] {
            let comment = format!("* @type {{import('{pair}/db').T}} ");
            assert_eq!(["\u{1F600}/db"], modules(&comment).as_slice(), "{pair}");
        }
    }

    /// 풀지 못한 이스케이프는 tsc 처럼 적힌 그대로 두고, 문자열 원문도 후보로 낸다.
    #[test]
    fn an_escape_that_cannot_be_resolved_keeps_the_raw_text_as_a_candidate_too() {
        assert_eq!(
            ["m\\q\\u{110000}\\xZZ", "mq\\u{110000}\\xZZ"],
            modules("* @type {import('m\\q\\u{110000}\\xZZ')} ").as_slice()
        );
        assert_eq!(
            ["a\\uD800b", "a\u{fffd}b"],
            modules("* @type {import('a\\uD800b')} ").as_slice(),
            "짝 없는 서로게이트"
        );
    }

    #[test]
    fn the_keyword_may_be_written_with_escapes() {
        assert_eq!(["./a"], modules("* @type {\\u0069mport('./a').T} ").as_slice());
        assert_eq!(["./b"], modules("* @\\u{69}mport {X} from './b' ").as_slice());
        assert_eq!(["m"], modules("* @import {a} fr\\u006fm 'm' ").as_slice());
        let escaped = modules("* @type {{ [function(){ ex\\u0070ort * from 'm'; \\u0069mport 'n'; \\u0072equire('o') }]: string }} ");
        assert_eq!(["m", "n", "o"], escaped.as_slice());
    }

    /// 닻은 온전한 낱말이다. tsc 는 숫자 뒤에서 이름을 새로 시작하므로 `0ximport` 의 `import` 는 낱말이다.
    #[test]
    fn an_anchor_is_a_whole_word() {
        assert!(modules("* @type {{ [() => { imports 'm'; ximport('n'); a_require('p') }]: 1 }} ").is_empty());
        assert_eq!(["m"], modules("* @type {0ximport('m')} ").as_slice());
        assert_eq!(["m"], modules("* @type {'x'import 'm'} ").as_slice());
    }

    /// tsc 는 `@import` 의 절이 깨졌으면 절 안의 문자열을, `from` 이 없으면 그냥 다음 문자열을 읽는다.
    #[test]
    fn every_string_tsc_could_take_as_the_module_of_an_import_is_found() {
        assert_eq!(["a", "m"], modules("* @import {from 'a' as X} from 'm' ").as_slice());
        assert!(has("* @import {x, from 'a'} from 'm' ", "a"));
        assert!(has("* @import * as 'q' from 'm' ", "q"));
        assert!(has("* @import a, 'm' ", "m"));
        assert!(has("* @import {`m8` ", "m8"), "백틱은 이름이 되지 못해 tsc 가 모듈로 읽는다");
        assert!(has("* @import {X} from `a${require('m')}` ", "m"));
        assert_eq!(
            ["a"],
            modules("* @import X from 'a'\n * @param {string} s 'the \"name\"' ").as_slice()
        );
        assert!(
            modules("* @import X from f('no') ").is_empty(),
            "모듈 자리의 식 안에서는 require 와 import 호출만 읽는다"
        );
    }

    /// 6차 리뷰 12번. 중괄호 안에서 `{` 나 `,` 다음에 오는 문자열은 내보내는 이름이다. tsc 는 모듈로 읽지 않는다.
    #[test]
    fn a_string_export_name_is_not_a_module() {
        assert_eq!(["./local"], modules("* @import { 'a-b' as A } from './local' ").as_slice());
        assert_eq!(["./local"], modules("* @import { x, \"a-b\" as A } from './local' ").as_slice());
        assert_eq!(
            ["m"],
            modules("* @type {{ [() => { export { 's' as x, 'u' } from 'm' }]: 1 }} ").as_slice()
        );
    }

    /// 식과 문장이 올 수 없는 자리의 코드는 읽지 않는다. tsc 도 읽지 않는다.
    #[test]
    fn example_code_and_prose_outside_any_bracket_are_not_read() {
        let example = "*\n * @param {string} a 설명 {@link Foo}\n * @example\n * ```ts\n * import { of } from 'rxjs';\n * import x from './x';\n * export * from './y';\n * const z = require('./z');\n * try { f() } catch (e) {}\n * ```\n ";
        let found = read(example, false);
        assert!(found.modules.is_empty(), "{:?}", found.modules);
        assert!(found.empty_catches.is_empty());
        assert!(modules("* @deprecated use require('./no') instead ").is_empty());
        assert!(
            modules("* 산문 속 import(\"./no\") 와 `import` \n * 예: import './no';\n ").is_empty(),
            "첫 태그 앞"
        );
        let prose = "* corresponding to the @import at-rule which imported the stylesheet. If it wasn't imported using @import, the value is null. ";
        assert!(modules(prose).is_empty());
    }

    /// tsc 가 읽지 않는 자리도 읽는다. 의도한 차이다(parity/expected_diffs.toml 의 jsdoc-superset).
    #[test]
    fn more_than_tsc_reads_is_found() {
        assert_eq!(["./prose"], modules("* @param a 설명 속 import(\"./prose\") ").as_slice());
        assert_eq!(
            ["./ex"],
            modules("*\n * @example\n * const a = await import('./ex');\n ").as_slice()
        );
        assert_eq!(["./style.css"], modules("* @example\n * import './style.css'; ").as_slice());
        assert_eq!(["m"], modules("* @import 'm' ").as_slice());
    }

    /// 6차 리뷰 13번. tsc 는 JSDoc 안의 함수 본문에 든 빈 catch 도 읽는다. `(` 나 `{` 가 빠져도 빈 것으로 읽는다.
    #[test]
    fn an_empty_catch_inside_a_type_expression_is_found() {
        let empty = |body: &str| {
            !read(&format!("* @import {{ X }} from () => {{ {body} }} "), false)
                .empty_catches
                .is_empty()
        };
        for body in [
            "try { foo() } catch {}",
            "try {} catch (e) {}",
            "try {} catch (e: unknown) {\n * }",
            "catch {}",
            "try {} catch (e)",
            "try {} catch e {}",
            "try {} catch (e {}",
            "try {} catch (e) { ) }",
            "try {} catch (e) { case }",
            "try {} catch (e) { import }",
            "try {} c\\u0061tch {}",
            "try {} catch (e) { } finally { }",
        ] {
            assert!(empty(body), "{body}");
        }
        for body in [
            "try {} catch (e) { x }",
            "try {} catch { return 1 }",
            "try {} catch (e: unknown) { ; }",
            "x.catcher(() => {})",
            "try {} catch (e) { 1 }",
        ] {
            assert!(!empty(body), "{body}");
        }
        let comment = "*\n * @type {{ [() => { try {} catch {} }]: 1 }} ";
        assert_eq!(vec![comment.find("catch").unwrap()], read(comment, false).empty_catches);
    }

    #[test]
    fn positions_are_those_of_the_opening_quote() {
        let comment = "*\n * 한글 설명\n * @type {import(\"./a\").A}\n ";
        assert_eq!(vec![(comment.find('"').unwrap(), "./a".to_owned())], read(comment, false).modules);
        let twice = "* @type {import('pg').T | { [require('pg').key]: string }} ";
        assert_eq!(2, read(twice, false).modules.len(), "같은 줄의 같은 모듈도 자리마다 하나다");
    }

    /// 6차 리뷰 11번. 한도는 리터럴의 본문 전체에 건다. 마지막 이스케이프나 여러 바이트 글자가 한도를 넘어도 넘은 것이다.
    #[test]
    fn a_literal_past_the_limit_is_refused_and_reported_not_skipped() {
        let long = format!("* @type {{import('{}')}} ", "a".repeat(MAX_LITERAL + 1));
        assert!(read(&long, false).refused.is_some());
        let fits = format!("* @type {{import('{}')}} ", "a".repeat(MAX_LITERAL));
        assert_eq!((1, None), (modules(&fits).len(), read(&fits, false).refused));
        let escape = format!("* @type {{import('./\\u{{{}61}}')}} ", "0".repeat(MAX_LITERAL));
        assert_eq!(Some(escape.find('\'').unwrap()), read(&escape, false).refused);
        let wide = format!("* @type {{import('{}한')}} ", "a".repeat(MAX_LITERAL - 1));
        assert!(read(&wide, false).refused.is_some());
        let unterminated = format!("* @type {{import('{}", "a".repeat(MAX_LITERAL + 1));
        assert!(read(&unterminated, false).refused.is_some());
    }

    /// 6차 리뷰 5번. 읽는 시간은 주석 길이에 비례한다. 제곱이면 이 입력들은 몇 분이 걸린다.
    #[test]
    fn reading_time_is_linear_in_the_comment_length() {
        let repeat = |piece: &str| format!("* @type {{{{ [() => {{ {}", piece.repeat(1_000_000 / piece.len()));
        for piece in [
            "@import {'m' ",
            "import {'m' ",
            "import { a, ",
            "export * as ",
            "require<'m' ",
            "import<(//(",
            "import(\n=======\n",
            "() => {",
            "catch (e ",
            "import a from ",
            "{[('",
            "}`${",
        ] {
            let started = std::time::Instant::now();
            let found = read(&repeat(piece), true);
            assert!(started.elapsed().as_secs() < 20, "{piece:?}: {:?}", started.elapsed());
            assert!(found.modules.len() <= 1_000_000, "{piece:?}");
        }
        let line = format!("{}\n", "import \\'".repeat(440));
        let overlapping = format!("* @import X from () => {{ {}", line.repeat(50));
        assert!(read(&overlapping, false).refused.is_some(), "겹친 리터럴은 한도에서 멈추고 알린다");
    }
}
