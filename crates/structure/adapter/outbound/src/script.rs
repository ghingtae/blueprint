//! TypeScript, JavaScript 읽기. oxc 의 파서를 쓰고 JSDoc 은 직접 읽는다. 파서 타입은 이 파일 밖으로 나가지 않는다.
//!
//! 의존과 빈 catch 는 oxc 의 구문 트리에서 읽은 것과 파일 원문에서 찾은 것(`raw_scan`)의 합집합이다.
//! oxc 와 tsc 가 같은 글을 다르게 읽는 자리에서도 tsc 가 읽는 의존은 원문에 낱말과 문자열로 적혀 있다(설계 7.3절).

use std::collections::BTreeSet;

use oxc_allocator::Allocator;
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
use crate::{identifier_gap, js_depth, jsdoc, raw_scan};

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
    // 이름을 tsc 와 oxc 가 다르게 읽는 꼴이다. 어느 쪽의 읽기도 흉내 내지 않고 파일을 해석하지 않는다.
    // tsc 는 `\u{...}` 앞의 글자를 버리고, 풀어 낸 이름이 키워드면 키워드로 읽는다. 이름의 글자 표도 두 쪽이 다르다.
    for (offset, raw) in name_tokens(&parsed.tokens, source) {
        if raw.is_none_or(|raw| raw.contains('\\')) {
            errors.push((offset, ESCAPED_NAME.into()));
        } else if raw.is_some_and(has_a_letter_tsc_does_not_know) {
            errors.push((offset, NAME_LETTER_TSC_DOES_NOT_KNOW.into()));
        }
    }
    let mut collector = Collector {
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
    let found = raw_scan::read(source);
    if let Some((offset, why)) = found.refused {
        let message = match why {
            raw_scan::Refused::Overlapping => "문자열이 서로 겹쳐 의존을 해석하지 않는다",
            raw_scan::Refused::UnpairedSurrogate => UNPAIRED_SURROGATE,
        };
        errors.push((offset, message.into()));
    }
    // tsc 는 JSDoc 진단을 JavaScript 파일에서만 낸다.
    // oxc 의 `is_jsdoc()` 은 뒤따르는 토큰에 붙은 주석만 참이다. 앞 토큰과 같은 줄에서 시작한 `/** */` 는 빠진다.
    // tsc 는 그런 주석도 읽으므로(괄호 식, 매개변수, 변수 선언 앞) `/**` 로 시작하는 블록 주석을 모두 읽는다.
    if source_type.is_javascript() {
        for comment in parsed.program.comments.iter().filter(|c| c.is_block()) {
            let span = comment.content_span();
            let (start, end) = (span.start as usize, span.end as usize);
            if let Some(content) = source.get(start..end).filter(|content| content.starts_with('*')) {
                errors.extend(jsdoc::read(content, start).errors);
            }
        }
    }
    if let Some((offset, message)) = errors.into_iter().min_by_key(|(offset, _)| *offset) {
        return Err(fail(offset, message));
    }
    let in_the_tree: BTreeSet<&(usize, String)> = collector.specifiers.iter().collect();
    let only_in_the_text: Vec<(usize, String)> = found.modules.into_iter().filter(|module| !in_the_tree.contains(module)).collect();
    let empty_catches: BTreeSet<usize> = collector.empty_catches.into_iter().chain(found.empty_catches).collect();
    Ok(SourceFacts {
        imports: collector
            .specifiers
            .into_iter()
            .chain(only_in_the_text)
            .map(|(offset, text)| RawImport::Specifier {
                line: lines.line_of(offset),
                text,
            })
            .collect(),
        empty_catches: empty_catches.into_iter().map(|offset| lines.line_of(offset)).collect(),
        package: None,
    })
}

fn offset_of(diagnostic: &oxc_diagnostics::OxcDiagnostic) -> usize {
    diagnostic.labels.iter().map(|l| l.offset() as usize).min().unwrap_or(0)
}

/// tsc 는 짝 없는 서로게이트가 든 값을 그대로 모듈 이름으로 쓴다. Rust 의 문자열에는 담지 못하고, 다른 글자로 바꾸면 다른 이름과 같아진다.
const UNPAIRED_SURROGATE: &str = "모듈 이름일 수 있는 문자열에 짝 없는 서로게이트가 있어 의존을 해석하지 않는다";

const ESCAPED_NAME: &str = "이름을 이스케이프로 적은 코드는 읽지 않는다";

pub(crate) const NAME_LETTER_TSC_DOES_NOT_KNOW: &str = "TypeScript 컴파일러가 이름의 글자로 받지 않는 글자가 이름에 있어 읽지 않는다";

/// 문자열, 템플릿, 정규식, JSX 글이 아닌 토큰의 위치와 원문. 이름은 이 토큰들에만 있다.
pub(crate) fn name_tokens<'s>(tokens: &[Token], source: &'s str) -> impl Iterator<Item = (usize, Option<&'s str>)> {
    let may_hold_a_name = |token: &&Token| {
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
    };
    tokens
        .iter()
        .filter(may_hold_a_name)
        .map(|token| (token.start() as usize, source.get(token.start() as usize..token.end() as usize)))
}

pub(crate) fn has_a_letter_tsc_does_not_know(text: &str) -> bool {
    text.chars().any(tsc_does_not_know)
}

/// oxc 는 이름의 글자로 받고 tsc 는 받지 않는 글자인가. 표는 두 파서에 물어 만든 차이다(`scripts/gen_identifier_gap.py`).
fn tsc_does_not_know(c: char) -> bool {
    let c = u32::from(c);
    let after = identifier_gap::RANGES.partition_point(|(first, _)| *first <= c);
    after
        .checked_sub(1)
        .and_then(|i| identifier_gap::RANGES.get(i))
        .is_some_and(|(_, last)| c <= *last)
}

struct Collector {
    /// (문자열이 시작하는 위치, 모듈 이름).
    specifiers: Vec<(usize, String)>,
    /// `catch` 낱말의 위치.
    empty_catches: Vec<usize>,
    /// 짝 없는 서로게이트가 든 모듈 이름의 위치. 처음 것 하나다.
    unpaired_surrogate: Option<u32>,
}

impl Collector {
    fn add(&mut self, offset: u32, specifier: JSStr<'_>) {
        if specifier.has_lone_surrogate() {
            self.unpaired_surrogate.get_or_insert(offset);
        } else {
            self.specifiers.push((offset as usize, specifier.display().to_string()));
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

impl<'a> Visit<'a> for Collector {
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
            self.empty_catches.push(it.span.start as usize);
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

    /// 11차 리뷰 1, 2번과 12차 리뷰 1, 2, 3번. oxc 와 tsc 가 `/`, JSX 의 글, 타입 인자, HTML 주석 표시를 다르게 읽어 구문 트리에 없는 의존이다.
    /// 어느 쪽의 읽기도 따라 적지 않고 원문에서 찾는다. 기대값은 모두 TypeScript 6.0.3 이 진단 없이 읽은 것이다.
    #[test]
    fn a_dependency_the_two_parsers_read_differently_is_read_from_the_text() {
        let cases: [(&str, ScriptExt, u32); 17] = [
            ("if (x) let\ny\n/'/ + require(\"pg\") + /'/g;\n", ScriptExt::Js, 3),
            ("if (x) let\ny!\n/'/ + require(\"pg\") + /'/g;\n", ScriptExt::Ts, 3),
            ("if (x) let\ny: (T)\n/'/ + require(\"pg\") + /'/g;\n", ScriptExt::Ts, 3),
            ("while(a) let\nx\n/ ' / + require(\"pg\") + / '/g;\n", ScriptExt::Js, 3),
            ("await 0; await <X> /require(\"pg\")/g // </X>\n", ScriptExt::Tsx, 1),
            ("await 0; await <X> x++ /require(\"pg\")/g // </X>\n", ScriptExt::Tsx, 1),
            ("await 0; await <X> x-- /require(\"pg\")/g // </X>\n", ScriptExt::Tsx, 1),
            ("require<await[T]>(\"pg\") / 2;\n", ScriptExt::Mts, 1),
            ("require<await[T]>(\"pg\");\n", ScriptExt::Mts, 1),
            ("a<b>/require(\"pg\")/g;\n", ScriptExt::Ts, 1),
            ("await /require(\"pg\")/g;\n", ScriptExt::Mjs, 1),
            ("await /require(\"pg\")/g;\n", ScriptExt::Js, 1),
            ("await /\\u0072equire(\"pg\")/g;\n", ScriptExt::Mts, 1),
            ("await !/require(\"pg\")/g;\n", ScriptExt::Mjs, 1),
            ("await /require(// (1,\n\"pg\")/g;\n", ScriptExt::Mjs, 2),
            ("await /`/ + `+ require(\"pg\") +`+ /`/g;\n", ScriptExt::Mjs, 1),
            ("const a = 1 <!-- require(\"pg\").a;\n", ScriptExt::Ts, 1),
        ];
        for (source, ext, line) in cases {
            assert_eq!(Ok(vec![row(line, "pg")]), specifiers(source, ext), "{source}");
        }
        // 빈 catch 도 같다. 본문에 주석만 있는 것까지 원문에서 읽는다.
        for (source, ext, line) in [
            ("if (x) let\ny\n/'/ + (() => { try {} catch {} })() + /'/g;\n", ScriptExt::Js, 3),
            (
                "await /x/ + (() => { try { f() } catch (e) { /* 무시 */ } })() + /x/g;\n",
                ScriptExt::Mjs,
                1,
            ),
        ] {
            assert_eq!(Ok(vec![line]), facts(source, ext, false).map(|f| f.empty_catches), "{source}");
        }
    }

    /// 구문 트리와 원문이 같은 자리에서 읽은 의존과 빈 catch 는 하나다.
    #[test]
    fn what_the_tree_and_the_text_both_read_is_reported_once() {
        let source = "import a from './a';\nconst b = require('./b'), c = await import(`./c`);\ntry { f() } catch {}\ntry { f() } catch (e) { /* 무시 */ }\n";
        let read = facts(source, ScriptExt::Ts, false).expect("읽힌다");
        assert_eq!(3, read.imports.len());
        assert_eq!(vec![3, 4], read.empty_catches);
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
        // 12차 리뷰 4번. JavaScript 파일의 JSDoc 타입 이름도 같다. tsc 는 TypeScript 파일의 JSDoc 진단을 내지 않는다.
        for source in ["/** @type {A\u{1c89}} */\nlet x;\n", "/** @type {?A\u{1c89}} */\nlet x;\n"] {
            let error = specifiers(source, ScriptExt::Js).expect_err(source);
            assert_eq!((1, NAME_LETTER_TSC_DOES_NOT_KNOW), (error.line, error.message.as_str()), "{source}");
            assert_eq!(Ok(Vec::new()), specifiers(source, ScriptExt::Ts), "{source}");
        }
        assert_eq!(
            Ok(Vec::new()),
            specifiers("/** @type {'\u{1c89}'} 설명 \u{1c89} */\nlet x;\n", ScriptExt::Js)
        );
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
        // 줄 처음이 아닌 주석은 코드일 수도 있어 원문에서 읽는다. 줄 처음의 `/*` 주석과 `//` 주석은 읽지 않는다.
        assert_eq!(
            Ok(vec![row(1, "./no")]),
            specifiers("a(); /**/ /* @type {import('./no').T} */\n", ScriptExt::Js)
        );
        let commented =
            "// import a from 'axios'\n// const c = require('pg')\n/* import { y } from 'zod' */\n/*\n * import z from 'zod'\n */\n";
        assert_eq!(Ok(Vec::new()), specifiers(commented, ScriptExt::Js));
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
