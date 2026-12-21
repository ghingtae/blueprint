//! TypeScript, JavaScript 읽기. oxc 의 파서를 쓰고 JSDoc 은 직접 읽는다. 파서 타입은 이 파일 밖으로 나가지 않는다.

use oxc_allocator::Allocator;
use oxc_ast::CommentKind;
use oxc_ast::ast::{
    Argument, CallExpression, CatchClause, ExportAllDeclaration, ExportFromDeclaration, Expression, ImportDeclaration, ImportExpression,
    TSImportEqualsDeclaration, TSImportType, TSModuleReference,
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::config::TokensParserConfig;
use oxc_parser::{Kind, Parser, Token};
use oxc_span::SourceType;
use oxc_str::JSStr;
use structure_domain::{RawImport, ScriptExt, SourceFacts, Unparseable};

use crate::text::{LineIndex, Newlines};
use crate::{identifier_gap, js_depth, jsdoc, jsdoc_deps};

/// 이보다 깊은 괄호 중첩은 해석하지 않는다. 정상 코드는 여기에 가지 않는다.
const MAX_BRACKET_DEPTH: usize = 1000;

pub(crate) fn facts(source: &str, ext: ScriptExt, declaration: bool) -> Result<SourceFacts, Unparseable> {
    let lines = LineIndex::new(source, Newlines::EcmaScript);
    let fail = |offset: usize, message: String| Unparseable {
        line: lines.line_of(offset),
        message,
    };
    // oxc 가 확장자로 정하는 것(JSX, 모듈 종류, 선언 파일)을 그대로 따르려고 파일 이름을 만들어 넘긴다.
    let name = format!("file{}.{}", if declaration { ".d" } else { "" }, ext.as_str());
    let Ok(source_type) = SourceType::from_path(&name) else {
        return Err(fail(0, "알 수 없는 확장자".into()));
    };
    if let Some(offset) = js_depth::too_deep(source, MAX_BRACKET_DEPTH) {
        return Err(fail(offset, format!("괄호가 {MAX_BRACKET_DEPTH}겹 넘게 중첩돼 해석하지 않는다")));
    }
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, source_type).with_config(TokensParserConfig).parse();
    let mut errors: Vec<(usize, String)> = parsed.diagnostics.iter().map(|d| (offset_of(d), d.to_string())).collect();
    // tsc 와 oxc 가 다르게 읽는 꼴이다. 어느 쪽의 읽기도 흉내 내지 않고 파일을 해석하지 않는다.
    // 문자열, 템플릿, 정규식, JSX 글 밖의 토큰에 `\` 가 있으면 이름을 이스케이프로 적은 것이다
    // (tsc 는 `\u{...}` 앞의 글자를 버리고, 풀어 낸 이름이 키워드면 키워드로 읽는다). 이름의 글자 표도 두 쪽이 다르다.
    let names = parsed.tokens.iter().filter(|token| {
        !matches!(
            token.kind(),
            Kind::Str
                | Kind::RegExp
                | Kind::NoSubstitutionTemplate
                | Kind::TemplateHead
                | Kind::TemplateMiddle
                | Kind::TemplateTail
                | Kind::JSXText
        )
    });
    for token in names {
        let raw = source.get(token.start() as usize..token.end() as usize);
        if raw.is_none_or(|raw| raw.contains('\\')) {
            errors.push((token.start() as usize, ESCAPED_NAME.into()));
        } else if raw.is_some_and(|raw| raw.chars().any(tsc_does_not_know)) {
            errors.push((token.start() as usize, NAME_LETTER_TSC_DOES_NOT_KNOW.into()));
        }
    }
    errors.extend(slash_read_by_context(&parsed.tokens).map(|offset| (offset, SLASH_READ_BY_CONTEXT.into())));
    // oxc 는 모듈 문법이 없는 파일에서 `<!--` 와 줄 머리의 `-->` 부터 줄 끝까지를 주석으로 버린다. tsc 는 그 글자를 연산자로, 뒤를 코드로 읽는다.
    let html_comment = parsed
        .program
        .comments
        .iter()
        .find(|c| matches!(c.kind, CommentKind::HtmlOpen | CommentKind::HtmlClose));
    errors.extend(html_comment.map(|c| (c.span.start as usize, HTML_COMMENT.into())));
    let mut collector = Collector {
        lines: &lines,
        specifiers: Vec::new(),
        empty_catches: Vec::new(),
        unpaired_surrogate: None,
    };
    collector.visit_program(&parsed.program);
    errors.extend(
        collector
            .unpaired_surrogate
            .map(|offset| (offset as usize, UNPAIRED_SURROGATE.into())),
    );
    // tsc 는 JSDoc 을 모든 파일에서 읽지만 JSDoc 진단은 JavaScript 파일에서만 낸다.
    let report_jsdoc_errors = source_type.is_javascript();
    // oxc 의 `is_jsdoc()` 은 뒤따르는 토큰에 붙은 주석만 참이다. 앞 토큰과 같은 줄에서 시작한 `/** */` 는 빠진다.
    // tsc 는 그런 주석도 읽으므로(괄호 식, 매개변수, 변수 선언 앞) `/**` 로 시작하는 블록 주석을 모두 읽는다.
    for comment in parsed.program.comments.iter().filter(|c| c.is_block()) {
        let span = comment.content_span();
        let (start, end) = (span.start as usize, span.end as usize);
        let Some(content) = source.get(start..end).filter(|content| content.starts_with('*')) else {
            continue;
        };
        // 의존과 빈 catch 는 주석 원문에서 찾고(놓치지 않는 쪽), 타입 식의 문법 오류는 따로 읽는다(최선 노력).
        let found = jsdoc_deps::read(content);
        collector.specifiers.extend(
            found
                .modules
                .into_iter()
                .map(|(offset, module)| (lines.line_of(start + offset), module)),
        );
        collector
            .empty_catches
            .extend(found.empty_catches.into_iter().map(|offset| lines.line_of(start + offset)));
        if let Some((offset, why)) = found.refused {
            let message = match why {
                jsdoc_deps::Refused::Overlapping => "JSDoc 안의 문자열이 서로 겹쳐 의존을 해석하지 않는다",
                jsdoc_deps::Refused::UnpairedSurrogate => UNPAIRED_SURROGATE,
            };
            errors.push((start + offset, message.into()));
        }
        if report_jsdoc_errors {
            errors.extend(jsdoc::read(content, start).errors);
        }
    }
    if let Some((offset, message)) = errors.into_iter().min_by_key(|(offset, _)| *offset) {
        return Err(fail(offset, message));
    }
    Ok(SourceFacts {
        imports: collector
            .specifiers
            .into_iter()
            .map(|(line, text)| RawImport::Specifier { line, text })
            .collect(),
        empty_catches: {
            collector.empty_catches.sort_unstable();
            collector.empty_catches
        },
        package: None,
    })
}

fn offset_of(diagnostic: &oxc_diagnostics::OxcDiagnostic) -> usize {
    diagnostic.labels.iter().map(|l| l.offset() as usize).min().unwrap_or(0)
}

/// tsc 는 짝 없는 서로게이트가 든 값을 그대로 모듈 이름으로 쓴다. Rust 의 문자열에는 담지 못하고, 다른 글자로 바꾸면 다른 이름과 같아진다.
const UNPAIRED_SURROGATE: &str = "모듈 이름일 수 있는 문자열에 짝 없는 서로게이트가 있어 의존을 해석하지 않는다";

const ESCAPED_NAME: &str = "이름을 이스케이프로 적은 코드는 읽지 않는다";

const NAME_LETTER_TSC_DOES_NOT_KNOW: &str = "TypeScript 컴파일러가 이름의 글자로 받지 않는 글자가 이름에 있어 읽지 않는다";

const SLASH_READ_BY_CONTEXT: &str =
    "`/` 가 정규식인지 나눗셈인지를 앞 문맥이 정하는 자리라 읽지 않는다. 그 `/` 앞의 식이나 정규식을 괄호로 싼다";

const HTML_COMMENT: &str = "HTML 주석 표시(`<!--`, 줄 머리의 `-->`)가 있는 코드는 읽지 않는다. 연산자 사이를 띄어 쓴다";

/// oxc 는 이름의 글자로 받고 tsc 는 받지 않는 글자인가. 표는 두 파서에 물어 만든 차이다(`scripts/gen_identifier_gap.py`).
fn tsc_does_not_know(c: char) -> bool {
    let c = u32::from(c);
    let after = identifier_gap::RANGES.partition_point(|(first, _)| *first <= c);
    after
        .checked_sub(1)
        .and_then(|i| identifier_gap::RANGES.get(i))
        .is_some_and(|(_, last)| c <= *last)
}

/// `/` 를 정규식으로 읽을지 나눗셈으로 읽을지는 파서가 앞 문맥으로 정한다. 문맥을 달리 읽으면 `/` 의 읽기가 뒤집히고 그 뒤의 글이 통째로 달라진다.
/// tsc 는 모듈이 아닌 파일의 `await` 를 이름으로, JavaScript 파일의 `a<b>` 를 타입 인자로 읽어 oxc 가 정규식으로 읽은 것을 나눗셈으로 읽는다(11차 리뷰 1번).
/// 그런 자리를 하나씩 찾지 않는다. 바로 앞 토큰만으로 읽기가 하나로 정해지는 `/` 만 받고, 나머지는 그 위치를 돌려준다.
///
/// - 정규식은 앞 토큰 뒤에 피연산자가 와야만 할 때 받는다(`(`, `,`, `=`, `:`, `return` 들). 앞에 붙은 `!` 는 건너뛰고 그 앞을 본다. tsc 는 `x!` 를 식의 끝으로도 읽는다.
/// - 나눗셈은 앞 토큰이 식의 시작일 수도 있는 것이면 받지 않는다(`await`, `yield`, `>`, `}`). `!`, `++`, `--` 뒤면 그 앞이 이름, `]`, `)`, `this` 일 때만 받는다(`x! / 2`, `x++ / 2`).
/// - `)` 뒤는 그 괄호 앞의 낱말이 정한다. `if`, `while`, `for`, `with` 의 괄호 뒤는 정규식, 나머지는 나눗셈이어야 한다.
fn slash_read_by_context(tokens: &[Token]) -> Option<usize> {
    let kind = |at: Option<usize>| at.and_then(|at| tokens.get(at)).map(Token::kind);
    let is_a_name = |at: usize| matches!(kind(at.checked_sub(1)), Some(Kind::Dot | Kind::QuestionDot));
    let before_the_bangs = |at: usize| (0..at).rev().find(|before| kind(Some(*before)) != Some(Kind::Bang));
    let mut open_parens = Vec::new();
    // 가장 가까운 `)` 가 `if (…)` 같은 문장 머리의 괄호를 닫았는가.
    let mut closed_a_statement_head = false;
    for (at, token) in tokens.iter().enumerate() {
        let sure = match token.kind() {
            Kind::LParen => {
                open_parens.push(at);
                continue;
            }
            Kind::RParen => {
                let word = open_parens.pop().and_then(|open| open.checked_sub(1));
                closed_a_statement_head =
                    matches!(kind(word), Some(Kind::If | Kind::While | Kind::For | Kind::With)) && !word.is_some_and(is_a_name);
                continue;
            }
            Kind::RegExp => {
                let before = before_the_bangs(at);
                match kind(before) {
                    None => true,
                    Some(Kind::RParen) => closed_a_statement_head,
                    Some(Kind::Return | Kind::Typeof | Kind::Case | Kind::Do | Kind::Else | Kind::In | Kind::Instanceof | Kind::New)
                    | Some(Kind::Delete | Kind::Void | Kind::Throw) => !before.is_some_and(is_a_name),
                    Some(before) => operand_must_follow(before),
                }
            }
            // `<p a={1} />`. 나눗셈 뒤에 `>` 가 바로 오는 식은 없으므로 JSX 태그를 닫는 `/` 다.
            Kind::Slash if kind(Some(at + 1)) == Some(Kind::RAngle) => continue,
            Kind::Slash | Kind::SlashEq => match kind(at.checked_sub(1)) {
                Some(Kind::RParen) => !closed_a_statement_head,
                // `x! / 2`, `x++ / 2`. 뒤에 붙은 연산자 앞이 식을 끝내는 토큰이어야 한다.
                Some(Kind::Bang | Kind::Plus2 | Kind::Minus2) => {
                    let operand = (0..at)
                        .rev()
                        .find(|before| !matches!(kind(Some(*before)), Some(Kind::Bang | Kind::Plus2 | Kind::Minus2)));
                    match kind(operand) {
                        Some(Kind::RParen) => !closed_a_statement_head,
                        operand => matches!(operand, Some(Kind::Ident | Kind::RBrack | Kind::This)),
                    }
                }
                Some(Kind::Await | Kind::Yield | Kind::RCurly) => false,
                Some(Kind::RAngle | Kind::ShiftRight | Kind::ShiftRight3) => false,
                _ => true,
            },
            _ => continue,
        };
        if !sure {
            return Some(token.start() as usize);
        }
    }
    None
}

/// 이 토큰 뒤에는 어떻게 읽어도 피연산자가 온다. 식을 끝낼 수 있는 토큰(`)`, `]`, `}`, `>`, `!`, `++`, 낱말)과 JSX 를 여는 `<` 는 없다.
#[rustfmt::skip]
fn operand_must_follow(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::LParen | Kind::LBrack | Kind::LCurly | Kind::Comma | Kind::Semicolon | Kind::Colon | Kind::Question | Kind::Question2 | Kind::Dot3
            | Kind::Eq | Kind::Eq2 | Kind::Eq3 | Kind::Neq | Kind::Neq2 | Kind::LtEq | Kind::Arrow | Kind::TemplateHead | Kind::TemplateMiddle
            | Kind::Plus | Kind::Minus | Kind::Star | Kind::Star2 | Kind::Slash | Kind::Percent | Kind::Amp | Kind::Amp2 | Kind::Pipe | Kind::Pipe2
            | Kind::Caret | Kind::Tilde | Kind::ShiftLeft | Kind::PlusEq | Kind::MinusEq | Kind::StarEq | Kind::Star2Eq | Kind::SlashEq | Kind::PercentEq
            | Kind::AmpEq | Kind::Amp2Eq | Kind::PipeEq | Kind::Pipe2Eq | Kind::CaretEq | Kind::Question2Eq | Kind::ShiftLeftEq
    )
}

struct Collector<'s> {
    lines: &'s LineIndex,
    specifiers: Vec<(u32, String)>,
    empty_catches: Vec<u32>,
    /// 짝 없는 서로게이트가 든 모듈 이름의 위치. 처음 것 하나다.
    unpaired_surrogate: Option<u32>,
}

impl Collector<'_> {
    fn add(&mut self, offset: u32, specifier: JSStr<'_>) {
        if specifier.has_lone_surrogate() {
            self.unpaired_surrogate.get_or_insert(offset);
        } else {
            self.specifiers
                .push((self.lines.line_of(offset as usize), specifier.display().to_string()));
        }
    }

    /// tsc 의 `isStringLiteralLike`: 문자열 리터럴이거나 `${}` 가 없는 템플릿 리터럴.
    fn add_expression(&mut self, expression: &Expression) {
        match expression {
            Expression::StringLiteral(lit) => self.add(lit.span.start, lit.value),
            Expression::TemplateLiteral(lit) => {
                if let Some(text) = lit.single_quasi() {
                    self.add(lit.span.start, text);
                }
            }
            _ => {}
        }
    }
}

impl<'a> Visit<'a> for Collector<'_> {
    fn visit_import_declaration(&mut self, it: &ImportDeclaration<'a>) {
        self.add(it.source.span.start, it.source.value);
    }

    fn visit_export_from_declaration(&mut self, it: &ExportFromDeclaration<'a>) {
        self.add(it.source.span.start, it.source.value);
    }

    fn visit_export_all_declaration(&mut self, it: &ExportAllDeclaration<'a>) {
        self.add(it.source.span.start, it.source.value);
    }

    fn visit_ts_import_equals_declaration(&mut self, it: &TSImportEqualsDeclaration<'a>) {
        if let TSModuleReference::ExternalModuleReference(reference) = &it.module_reference {
            self.add(reference.expression.span.start, reference.expression.value);
        }
    }

    fn visit_import_expression(&mut self, it: &ImportExpression<'a>) {
        self.add_expression(&it.source);
        walk::walk_import_expression(self, it);
    }

    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        // tsc 의 `ts.isIdentifier(n.expression)` 과 같다. 괄호나 타입 단언으로 싼 `(require)(...)` 는 읽지 않는다.
        if matches!(&it.callee, Expression::Identifier(id) if id.name == "require")
            && let Some(first) = it.arguments.first().and_then(Argument::as_expression)
        {
            self.add_expression(first);
        }
        walk::walk_call_expression(self, it);
    }

    fn visit_ts_import_type(&mut self, it: &TSImportType<'a>) {
        self.add(it.source.span.start, it.source.value);
        walk::walk_ts_import_type(self, it);
    }

    fn visit_catch_clause(&mut self, it: &CatchClause<'a>) {
        if it.body.body.is_empty() {
            self.empty_catches.push(self.lines.line_of(it.span.start as usize));
        }
        walk::walk_catch_clause(self, it);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn specifiers(source: &str, ext: ScriptExt) -> Result<Vec<(u32, String)>, Unparseable> {
        facts(source, ext, false).map(|f| {
            f.imports
                .into_iter()
                .filter_map(|i| match i {
                    RawImport::Specifier { line, text } => Some((line, text)),
                    _ => None,
                })
                .collect()
        })
    }

    /// 8차 리뷰 11번. 짝 없는 서로게이트가 든 모듈 이름은 다른 글자로 바꿔 읽지 않고 그 파일을 해석하지 못했다고 알린다.
    #[test]
    fn a_module_name_with_an_unpaired_surrogate_is_not_read_as_another_name() {
        for source in [
            "/** @type {import('pg/\\uD800/x')} */\nlet x;\n",
            "import a from 'pg/\\uD800/x';\n",
            "export * from 'pg/\\uD800/x';\n",
            "const a = require('pg/\\uD800/x');\n",
            "const a = import(`pg/\\uD800/x`);\n",
            "let a: import('pg/\\uD800/x');\n",
        ] {
            let error = specifiers(source, ScriptExt::Ts).expect_err(source);
            assert!(error.message.contains("서로게이트"), "{source}: {}", error.message);
        }
        let paired = "import a from 'pg/\\uD83D\\uDE00/x';\n/** @type {import('\\u{D83D}\\uDE00')} */\nlet x;\n";
        assert_eq!(
            Ok(vec![row(1, "pg/\u{1F600}/x"), row(2, "\u{1F600}"), row(2, ")} ")]),
            specifiers(paired, ScriptExt::Ts)
        );
    }

    /// 11차 리뷰 1번. `await /…/g` 를 oxc 는 정규식으로, tsc 는 모듈이 아닌 파일에서 나눗셈 둘로 읽는다. 어느 쪽인지 앞 문맥이 정하는 `/` 는 읽지 않는다.
    #[test]
    fn a_slash_whose_reading_depends_on_the_context_is_not_read() {
        for (source, ext, line) in [
            ("await /\\u0072equire(\"pg\")/g;\n", ScriptExt::Mts, 1),
            ("await /require(\"pg\")/g;\n", ScriptExt::Mjs, 1),
            ("await /require(\"pg\")/g;\n", ScriptExt::Js, 1),
            ("await !/require(\"pg\")/g;\n", ScriptExt::Mjs, 1),
            ("a<b>/require(\"pg\")/g;\n", ScriptExt::Js, 1),
            ("await /require(/ / (1,\n\"pg\")/g;\n", ScriptExt::Mjs, 1),
            ("await /`/ + `+ require(\"pg\") +`+ /`/g;\n", ScriptExt::Mjs, 1),
            ("x = a < /re/g;\n", ScriptExt::Js, 1),
            ("let x = {}\n/re/g;\n", ScriptExt::Js, 2),
            ("function f() {}\n/re/.test(a);\n", ScriptExt::Js, 2),
            ("x = await! / 2;\n", ScriptExt::Cts, 1),
            ("x = await++ / 2;\n", ScriptExt::Cjs, 1),
            ("function* g() { yield /re/g; }\n", ScriptExt::Js, 1),
            ("for (const m of /re/g[Symbol.matchAll](s)) {}\n", ScriptExt::Js, 1),
        ] {
            let error = specifiers(source, ext).expect_err(source);
            assert_eq!((line, SLASH_READ_BY_CONTEXT), (error.line, error.message.as_str()), "{source}");
        }
        let unsure = specifiers("let ok = 1;\nawait /a/g;\n", ScriptExt::Mjs).expect_err("둘째 줄");
        assert_eq!((2, SLASH_READ_BY_CONTEXT), (unsure.line, unsure.message.as_str()));
        // 앞 토큰이 읽기를 하나로 정하는 자리다. 정규식 앞에는 피연산자가 와야 하는 토큰이, 나눗셈 앞에는 식을 끝내는 토큰이 있다.
        let sure = "const a = /a\\/b/.test(s) / 2, b = [/a/, !/b/.test(s), (/c/)];\n\
            function f(x, y) { if (x) /a/.test(y); while (x) /a/.test(y); return !/a/.test(y) || typeof /b/ === 'object'; }\n\
            const c = a ? /a/ : /b/, d = { k: /a/ }, e = (a + b) / 2 / a[0] / f(1) / 'x'.length / `${/a/.source}`.length;\n\
            let g = 1; g /= 2; g = g / 1 /* 주석 */ / 2; g = a && /a/ || /b/; g = (await (/a/)); f(/a/, x => /b/);\n";
        assert_eq!(
            Ok(Vec::new()),
            specifiers("let h = a! / 2 / b[0]!! / (c)! / this! / a++ / a!-- / 2;\n", ScriptExt::Ts)
        );
        for ext in [ScriptExt::Ts, ScriptExt::Js, ScriptExt::Mjs, ScriptExt::Mts] {
            assert_eq!(Ok(Vec::new()), specifiers(sure, ext));
        }
        assert_eq!(
            Ok(Vec::new()),
            specifiers(
                "const a = <p title={/a/.source}>{/b/.source} a / b<br /><i a={1} /><b {...a} /></p>;\n",
                ScriptExt::Tsx
            )
        );
    }

    /// 11차 리뷰 2번. oxc 는 모듈 문법이 없는 파일에서 `<!--` 와 줄 머리의 `-->` 를 줄 끝까지 주석으로 읽고, tsc 는 연산자로 읽는다.
    #[test]
    fn a_file_with_an_html_comment_is_not_read() {
        for (source, ext, line) in [
            ("const a = 1 <!-- \\u0072equire(\"pg\").a;\n", ScriptExt::Ts, 1),
            (
                "const a = 1 <!-- /** @type {import('db')} */ (\\u0072equire(\"pg\")).a;\n",
                ScriptExt::Js,
                1,
            ),
            ("let a = 1;\n--> require(\"pg\");\n", ScriptExt::Js, 2),
            ("let a = 1; /*\n*/ --> require(\"pg\");\n", ScriptExt::Cjs, 2),
        ] {
            let error = specifiers(source, ext).expect_err(source);
            assert_eq!((line, HTML_COMMENT), (error.line, error.message.as_str()), "{source}");
        }
        let not_comments = "const a = '<!-- -->'; // <!-- -->\n/* <!--\n--> */\nconst b = a < !--c;\n";
        assert_eq!(Ok(Vec::new()), specifiers(not_comments, ScriptExt::Js));
    }

    /// 11차 리뷰 4번. U+1C89 는 oxc 의 유니코드 표에서는 이름 글자이고 tsc 의 표에서는 아니다. tsc 는 Invalid character 로 막는다.
    #[test]
    fn a_name_with_a_letter_tsc_does_not_know_is_not_read() {
        for ext in [ScriptExt::Ts, ScriptExt::Js] {
            for source in [
                "let a\u{1c89} = 1;\n",
                "let \u{1c89} = 1;\n",
                "x.\u{1c89};\n",
                "class C { #a\u{1c89} = 1 }\n",
            ] {
                let error = specifiers(source, ext).expect_err(source);
                assert_eq!((1, NAME_LETTER_TSC_DOES_NOT_KNOW), (error.line, error.message.as_str()), "{source}");
            }
            let known = "const 한글 = 'a\u{1c89}'; // \u{1c89}\nconst café = `\u{1c89}`, \u{1c88}x = /\u{1c89}/;\n";
            assert_eq!(Ok(Vec::new()), specifiers(known, ext));
        }
    }

    /// 10차 리뷰 1, 2, 3, 4, 11번. 이스케이프로 적은 이름을 tsc 처럼 다시 읽던 판은 자리마다 어긋났다. 이름이 어느 자리에 있든 파일을 해석하지 않는다.
    #[test]
    fn code_that_spells_a_name_with_an_escape_is_not_read() {
        for ext in [ScriptExt::Ts, ScriptExt::Js] {
            for source in [
                "re\\u0071bad\\u{75}ire('pg');\n",
                "\\u0072equire('pg');\n",
                "x = i\\u006dXX\\u{70}ort\n('pg');\n",
                "import { x as i\\u006dXX\\u{70}ort } from './order';\n",
                "class C { c\\u006fXX\\u{6e}structor() {} }\n",
                "x = { e\\u0078junk\\u{70}ort: 1 }; x.i\\u006djunk\\u{70}ort;\n",
                "let a\\u1c89 = 1;\n",
                "class C { #\\u0061 = 1 }\n",
                "l\\u0061bel: for (;;) break l\\u0061bel;\n",
                "const x\\u한글 = 1;\n",
                "\\u0061sync function f() {}\n",
            ] {
                let error = specifiers(source, ext).expect_err(source);
                assert_eq!(1, error.line, "{source}");
            }
            let refused = specifiers("let ok = 1;\nlet \\u0061 = 1;\n", ext).expect_err("둘째 줄");
            assert_eq!((2, ESCAPED_NAME), (refused.line, refused.message.as_str()));
            // 문자열, 템플릿, 정규식 안의 `\` 는 이름이 아니다.
            let literals = "const a = require('p\\u0067');\nconst b = `\\u0061${a}\\n${a}\\u{62}`;\nconst c = /\\u0061\\d/u.test(b) / 2;\n";
            assert_eq!(Ok(vec![row(1, "pg")]), specifiers(literals, ext));
        }
        assert_eq!(
            Ok(Vec::new()),
            specifiers("const a = <p title=\"\\u0061\">\\u0061 {'\\n'}</p>;\n", ScriptExt::Tsx)
        );
        let ts_only = "import x = re\\u0071bad\\u{75}ire\n('pg');\ntype T = { n\\u0065XX\\u{77}(): U };\n";
        assert_eq!(1, specifiers(ts_only, ScriptExt::Ts).expect_err("import 대입").line);
    }

    fn row(line: u32, text: &str) -> (u32, String) {
        (line, text.to_owned())
    }

    #[test]
    fn every_way_of_naming_a_module_is_read() {
        let source = "import a from './a';\nexport { b } from './b';\nexport * from './c';\nimport d = require('./d');\nconst e = require('./e');\nconst f = await import(`./f`);\ntype G = import('./g').G;\n(require)('./no');\nrequire(`./${x}`);\n";
        let want = vec![
            row(1, "./a"),
            row(2, "./b"),
            row(3, "./c"),
            row(4, "./d"),
            row(5, "./e"),
            row(6, "./f"),
            row(7, "./g"),
        ];
        assert_eq!(Ok(want), specifiers(source, ScriptExt::Ts));
    }

    #[test]
    fn the_extension_decides_the_grammar() {
        let jsx = "export const a = <div>1</div>;\n";
        assert!(specifiers(jsx, ScriptExt::Tsx).is_ok());
        assert!(specifiers(jsx, ScriptExt::Jsx).is_ok());
        assert!(specifiers(jsx, ScriptExt::Ts).is_err(), ".ts 에는 JSX 가 없다");
        let cast = "const a = <string>b;\n";
        assert!(specifiers(cast, ScriptExt::Ts).is_ok());
        assert!(specifiers(cast, ScriptExt::Tsx).is_err());
        assert!(facts("declare const a: string;\nexport = a;\n", ScriptExt::Ts, true).is_ok());
    }

    #[test]
    fn jsdoc_errors_are_reported_in_javascript_files_only_but_imports_are_read_everywhere() {
        let source = "/** @type {Array<} */\nexport const a = 1;\n/** @type {import('@team/pkg').T} */\nexport const b = 1;\n";
        assert_eq!(Some(1), specifiers(source, ScriptExt::Js).err().map(|e| e.line));
        assert_eq!(Some(1), specifiers(source, ScriptExt::Jsx).err().map(|e| e.line));
        assert_eq!(Ok(vec![row(3, "@team/pkg")]), specifiers(source, ScriptExt::Ts));
    }

    /// 3차 리뷰 1번. oxc 는 앞 토큰과 같은 줄에서 시작한 JSDoc 을 그 토큰의 뒤쪽 주석으로 붙인다. tsc 는 그 주석도 읽는다.
    #[test]
    fn a_jsdoc_on_the_same_line_as_the_previous_token_is_read() {
        let source = "const x = /** @type {import(\"../infrastructure/db\").T} */\n(value);\n";
        assert_eq!(Ok(vec![row(1, "../infrastructure/db")]), specifiers(source, ScriptExt::Js));
        let broken = "const x = /** @type {Array<} */\n(value);\n";
        assert_eq!(Some(1), specifiers(broken, ScriptExt::Js).err().map(|e| e.line));
        assert_eq!(
            Ok(Vec::new()),
            specifiers("a(); /**/ /* @type {import('./no').T} */\n", ScriptExt::Js)
        );
    }

    /// 독립 리뷰 3차와 5차가 낸 JSDoc 의존 반례 전부. 주석 원문에서 찾으므로 주석의 구조를 읽지 못해도 놓치지 않는다.
    #[test]
    fn every_jsdoc_dependency_the_reviews_found_missing_is_read() {
        let db = "../infrastructure/db";
        let cases: [(&str, ScriptExt, u32, &str); 12] = [
            (
                "/** @type {import(\r * '../infrastructure/db').T} */\nlet x;\n",
                ScriptExt::Js,
                2,
                db,
            ),
            (
                "/** @type {import(\u{2028} * '../infrastructure/db').T} */\nlet x;\n",
                ScriptExt::Js,
                2,
                db,
            ),
            (
                "/** @type {`${`}` | import('../infrastructure/db').T}`} */\nlet x;\n",
                ScriptExt::Ts,
                1,
                db,
            ),
            (
                "const x = /** @type {import(\"../infrastructure/db\").T} */\n(value);\n",
                ScriptExt::Js,
                1,
                db,
            ),
            (
                "/** @type {`id-${import(\"@team/pkg\").ID}`} */\nlet x;\n",
                ScriptExt::Js,
                1,
                "@team/pkg",
            ),
            (
                "/** @type string extends string ? import(\"@team/pkg\").T : never */\nlet x;\n",
                ScriptExt::Js,
                1,
                "@team/pkg",
            ),
            (
                "/** @import {DB} from \"../infra\\u{0000073}tructure/db\" */\nlet x;\n",
                ScriptExt::Js,
                1,
                db,
            ),
            (
                "/** @import { X } from\u{a0}\"@team/pkg\" */\nlet x;\n",
                ScriptExt::Js,
                1,
                "@team/pkg",
            ),
            ("/** @type {import(\"@team/pkg\").T} */\nlet x;\n", ScriptExt::Js, 1, "@team/pkg"),
            ("/** @import { X } from \"@team/pkg\" */\nlet x;\n", ScriptExt::Js, 1, "@team/pkg"),
            (
                "/** @import { X } from \"../infra\\u0073tructure/db\" */\nlet x;\n",
                ScriptExt::Js,
                1,
                db,
            ),
            (
                "/** @type {import('../infra\\x73tructure/db').X} */\nlet x;\n",
                ScriptExt::Js,
                1,
                db,
            ),
        ];
        for (source, ext, line, module) in cases {
            let found = specifiers(source, ext);
            assert!(
                found.as_ref().is_ok_and(|rows| rows.contains(&row(line, module))),
                "{source:?}: {found:?}"
            );
        }
    }

    /// 독립 리뷰 6차가 낸 반례. tsc 는 JSDoc 의 타입 식 안에서 식과 문장을 읽는다.
    #[test]
    fn dependencies_and_empty_catches_in_code_inside_a_jsdoc_are_read() {
        let db = "../infrastructure/db";
        let cases: [(&str, ScriptExt, &str); 9] = [
            (
                "/** @type {{ [require('../infrastructure/db').key]: string }} */\nlet x;\n",
                ScriptExt::Ts,
                db,
            ),
            (
                "/** @type {import('./ok', { with: {type: require('../infrastructure/db')} }).X} */\nlet x;\n",
                ScriptExt::Ts,
                db,
            ),
            (
                "/** @import X from require?.('../infrastructure/db') */\nlet x;\n",
                ScriptExt::Js,
                db,
            ),
            (
                "/** @import X from require<T>('../infrastructure/db') */\nlet x;\n",
                ScriptExt::Ts,
                db,
            ),
            (
                "/** @import X from import<T>('../infrastructure/db') */\nlet x;\n",
                ScriptExt::Ts,
                db,
            ),
            ("/** @type {import\u{85}('../infrastructure/db').T} */\nlet x;\n", ScriptExt::Ts, db),
            (
                "/** @type {import(\u{200b}'../infrastructure/db').T} */\nlet x;\n",
                ScriptExt::Ts,
                db,
            ),
            (
                "/** @type {import('\\u{D83D}\\uDE00/db').T} */\nlet x;\n",
                ScriptExt::Ts,
                "\u{1F600}/db",
            ),
            (
                "/** @type {{ [() => { export * from '../infrastructure/db' }]: string }} */\nlet x;\n",
                ScriptExt::Ts,
                db,
            ),
        ];
        for (source, ext, module) in cases {
            let found = specifiers(source, ext);
            assert!(
                found.as_ref().is_ok_and(|rows| rows.contains(&row(1, module))),
                "{source:?}: {found:?}"
            );
        }
        let twice = "/** @type {import('pg').T | { [require('pg').key]: string }} */\nlet x;\n";
        assert_eq!(Ok(vec![row(1, "pg"), row(1, "pg")]), specifiers(twice, ScriptExt::Ts));
        let local = "/** @import { 'a-b' as A } from './local' */\nlet x;\n";
        assert_eq!(
            Ok(vec![row(1, "a-b"), row(1, "./local")]),
            specifiers(local, ScriptExt::Ts),
            "내보내는 이름도 후보다(jsdoc-superset)"
        );
        let catch = "let x;\n/** @import { X } from () => { try { foo() } catch {} } */\nlet y;\ntry { f(); } catch {}\n";
        assert_eq!(Ok(vec![2, 4]), facts(catch, ScriptExt::Ts, false).map(|f| f.empty_catches));
        let overlapping = format!("/** @import X from () => {{ {} */\nlet x;\n", "import /\\'".repeat(20_000));
        assert!(specifiers(&overlapping, ScriptExt::Ts).is_err_and(|e| e.line == 1));
    }

    /// 독립 리뷰 7차가 낸 반례. 문자열이 어느 자리에 있는지 따지던 읽기가 놓친 것들이다.
    #[test]
    fn a_dependency_in_a_jsdoc_is_read_wherever_the_string_sits() {
        let db = "../infrastructure/db";
        let cases: [(&str, ScriptExt, u32, &str); 7] = [
            (
                "/** @type <T extends +require('../infrastructure/db')>() => void */\nlet x;\n",
                ScriptExt::Ts,
                1,
                db,
            ),
            (
                "/** @type <T extends +import<T>('../infrastructure/db')>() => void */\nlet x;\n",
                ScriptExt::Ts,
                1,
                db,
            ),
            (
                "/** @import X from () => { // }\u{2028} try {} catch {} import a from 'pg' } */\nlet x;\n",
                ScriptExt::Js,
                2,
                "pg",
            ),
            (
                "/** @import X from () => { // }\u{2029} try {} catch {} import a from 'pg' } */\nlet x;\n",
                ScriptExt::Ts,
                2,
                "pg",
            ),
            (
                "/** @import X from () => { if (x) <div>}text</div>; try {} catch {} import a from 'pg' } */\nlet x;\n",
                ScriptExt::Tsx,
                1,
                "pg",
            ),
            (
                "/** @import X from () => import * (x); try {} catch {} import a from '../infrastructure/db' */\nlet x;\n",
                ScriptExt::Ts,
                1,
                db,
            ),
            (
                "/** @type {import(`../\\56/../\\x69nfrastructure/db`)} */\nlet x;\n",
                ScriptExt::Ts,
                1,
                "../\\56/../infrastructure/db",
            ),
        ];
        for (source, ext, line, module) in cases {
            let found = specifiers(source, ext);
            assert!(
                found.as_ref().is_ok_and(|rows| rows.contains(&row(line, module))),
                "{source:?}: {found:?}"
            );
        }
        for source in [
            "/** @type {{catch: string}} */\nlet x;\n",
            "/** @type {'catch' | 'then'} */\nlet x;\n",
            "/** @import { 'catch' as Foo } from './local.js' */\nlet x;\n",
        ] {
            assert_eq!(Ok(vec![]), facts(source, ScriptExt::Ts, false).map(|f| f.empty_catches), "{source}");
        }
    }

    #[test]
    fn an_empty_catch_is_found_without_any_import() {
        let source = "try {\n  f();\n} catch (e) {}\ntry { f(); } catch { g(); }\n";
        assert_eq!(Ok(vec![3]), facts(source, ScriptExt::Ts, false).map(|f| f.empty_catches));
    }

    #[test]
    fn nesting_past_the_limit_is_refused_before_parsing() {
        let nested = |n: usize| format!("x = {}1{};\n", "(".repeat(n), ")".repeat(n));
        assert!(specifiers(&nested(200), ScriptExt::Ts).is_ok());
        assert!(specifiers(&nested(200_000), ScriptExt::Ts).is_err_and(|e| e.line == 1 && e.message.contains("1000겹")));
    }

    #[test]
    fn a_chain_a_million_deep_is_parsed_on_a_big_stack() {
        let source = format!("x = {}y;\n", "!".repeat(1_000_000));
        let parsed = std::thread::Builder::new()
            .stack_size(1 << 30)
            .spawn(move || specifiers(&source, ScriptExt::Ts).map(|found| found.len()))
            .ok()
            .and_then(|handle| handle.join().ok());
        assert_eq!(Some(Ok(0)), parsed);
    }
}
