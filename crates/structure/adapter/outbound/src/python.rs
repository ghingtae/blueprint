//! Python 읽기. ruff 의 파서를 쓴다. 파서 타입은 이 파일 밖으로 나가지 않는다.

use ruff_python_ast::statement_visitor::{StatementVisitor, walk_stmt};
use ruff_python_ast::token::TokenKind;
use ruff_python_ast::{Mod, PythonVersion, Stmt};
use ruff_python_parser::{Mode, ParseOptions, lexer, parse_unchecked};
use ruff_text_size::Ranged;
use structure_domain::{PythonMinor, RawImport, SourceFacts, Unparseable};

use crate::text::{LineIndex, Newlines};

/// CPython 토크나이저의 한도와 같다(`too many nested parentheses`, `too many levels of indentation`).
const MAX_BRACKET_DEPTH: usize = 200;
const MAX_INDENT_DEPTH: usize = 100;

/// CPython 이 컴파일 단계에서 거절하는 `from __future__ import <없는 이름>`. ruff 의 파서는 이름을 보지 않는다.
const FUTURE_FEATURES: [&str; 10] = [
    "nested_scopes",
    "generators",
    "division",
    "absolute_import",
    "with_statement",
    "print_function",
    "unicode_literals",
    "barry_as_FLUFL",
    "generator_stop",
    "annotations",
];

/// `version` 이 있으면 그 버전에 없는 문법도 오류로 본다.
pub(crate) fn facts(source: &str, version: Option<PythonMinor>) -> Result<SourceFacts, Unparseable> {
    // CPython 은 NUL 이 든 소스를 줄 번호 없이 거절한다. ruff 는 주석 안의 NUL 을 통과시킨다.
    if source.contains('\0') {
        return Err(unparseable(0, "소스에 NUL 문자가 있다"));
    }
    let lines = LineIndex::new(source, Newlines::Python);
    if let Some((offset, message)) = too_deep(source) {
        return Err(unparseable(lines.line_of(offset), message));
    }
    let mut options = ParseOptions::from(Mode::Module);
    if let Some(version) = version {
        options = options.with_target_version(PythonVersion {
            major: 3,
            minor: version.get(),
        });
    }
    let parsed = parse_unchecked(source, options);
    let syntax = parsed.errors().iter().map(|e| (e.range().start(), e.error.to_string()));
    let unsupported = parsed
        .unsupported_syntax_errors()
        .iter()
        .filter(|_| version.is_some())
        .map(|e| (e.range().start(), e.to_string()));
    if let Some((offset, message)) = syntax.chain(unsupported).min_by_key(|(offset, _)| *offset) {
        return Err(unparseable(lines.line_of(offset.to_usize()), message));
    }
    let mut collector = Collector {
        lines,
        found: Vec::new(),
        bad_future: None,
    };
    if let Mod::Module(module) = parsed.syntax() {
        collector.visit_body(&module.body);
    }
    if let Some((line, name)) = collector.bad_future {
        return Err(unparseable(line, format!("future feature {name} is not defined")));
    }
    Ok(SourceFacts {
        imports: collector.found,
        ..SourceFacts::default()
    })
}

fn unparseable(line: u32, message: impl Into<String>) -> Unparseable {
    Unparseable {
        line,
        message: message.into(),
    }
}

/// 괄호나 들여쓰기가 한도를 넘는 첫 위치. 파서는 중첩마다 스택을 쓰고 Rust 는 스택 넘침을 잡지 못하므로 파서에 넘기기 전에 거절한다.
/// 파서와 같은 렉서의 토큰으로 세므로 문자열, 주석, f-string 안의 글자에 속지 않는다.
fn too_deep(source: &str) -> Option<(usize, String)> {
    let mut tokens = lexer::lex(source, Mode::Module);
    let (mut brackets, mut indents) = (0usize, 0usize);
    loop {
        match tokens.next_token() {
            TokenKind::EndOfFile => return None,
            TokenKind::Lpar | TokenKind::Lsqb | TokenKind::Lbrace => {
                brackets += 1;
                if brackets > MAX_BRACKET_DEPTH {
                    let at = tokens.current_range().start().to_usize();
                    return Some((at, format!("괄호가 {MAX_BRACKET_DEPTH}겹 넘게 중첩돼 해석하지 않는다")));
                }
            }
            TokenKind::Rpar | TokenKind::Rsqb | TokenKind::Rbrace => brackets = brackets.saturating_sub(1),
            TokenKind::Indent => {
                indents += 1;
                // CPython 은 100단째 들여쓰기에서 거절한다. 받는 것은 99단까지다.
                if indents >= MAX_INDENT_DEPTH {
                    let at = tokens.current_range().start().to_usize();
                    return Some((at, format!("들여쓰기가 {MAX_INDENT_DEPTH}단 이상 중첩돼 해석하지 않는다")));
                }
            }
            TokenKind::Dedent => indents = indents.saturating_sub(1),
            _ => {}
        }
    }
}

struct Collector {
    lines: LineIndex,
    found: Vec<RawImport>,
    bad_future: Option<(u32, String)>,
}

fn dotted(name: &str) -> impl Iterator<Item = String> + '_ {
    name.split('.').map(str::to_owned)
}

impl<'a> StatementVisitor<'a> for Collector {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        match stmt {
            Stmt::Import(node) => {
                let line = self.lines.line_of(node.range.start().to_usize());
                for alias in &node.names {
                    self.found.push(RawImport::PythonAbsolute {
                        line,
                        dotted: dotted(alias.name.as_str()).collect(),
                    });
                }
            }
            Stmt::ImportFrom(node) => {
                let line = self.lines.line_of(node.range.start().to_usize());
                let module = node.module.as_ref().map(|m| m.as_str());
                if node.level == 0 && module == Some("__future__") && self.bad_future.is_none() {
                    self.bad_future = node
                        .names
                        .iter()
                        .find(|a| !FUTURE_FEATURES.contains(&a.name.as_str()))
                        .map(|a| (line, a.name.to_string()));
                }
                for alias in &node.names {
                    let dotted = module.into_iter().flat_map(dotted).chain([alias.name.to_string()]).collect();
                    self.found.push(match node.level {
                        0 => RawImport::PythonAbsolute { line, dotted },
                        level => RawImport::PythonRelative { line, level, dotted },
                    });
                }
            }
            _ => walk_stmt(self, stmt),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn imports(source: &str, minor: Option<u8>) -> Result<Vec<RawImport>, Unparseable> {
        facts(source, minor.and_then(PythonMinor::new)).map(|f| f.imports)
    }

    fn names(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|p| (*p).to_owned()).collect()
    }

    #[test]
    fn imports_are_read_from_every_statement() {
        let source = "import a.b, c\nfrom d.e import f\nif x:\n    from . import g\n    from ..h import i\nmatch x:\n    case 1:\n        import j\n";
        let want = vec![
            RawImport::PythonAbsolute {
                line: 1,
                dotted: names(&["a", "b"]),
            },
            RawImport::PythonAbsolute {
                line: 1,
                dotted: names(&["c"]),
            },
            RawImport::PythonAbsolute {
                line: 2,
                dotted: names(&["d", "e", "f"]),
            },
            RawImport::PythonRelative {
                line: 4,
                level: 1,
                dotted: names(&["g"]),
            },
            RawImport::PythonRelative {
                line: 5,
                level: 2,
                dotted: names(&["h", "i"]),
            },
            RawImport::PythonAbsolute {
                line: 8,
                dotted: names(&["j"]),
            },
        ];
        assert_eq!(Ok(want), imports(source, None));
    }

    #[test]
    fn syntax_newer_than_the_target_version_is_an_error() {
        let source = "import os\ntype X = int\n";
        assert!(imports(source, None).is_ok());
        assert!(imports(source, Some(12)).is_ok());
        assert_eq!(Some(2), imports(source, Some(10)).err().map(|e| e.line));
    }

    #[test]
    fn the_supported_version_range_is_the_parser_s() {
        let supported: Vec<u8> = PythonVersion::iter().filter(|v| v.major == 3).map(|v| v.minor).collect();
        assert_eq!(Some(&PythonMinor::MIN), supported.iter().min());
        assert_eq!(Some(&PythonMinor::MAX), supported.iter().max());
    }

    #[test]
    fn what_cpython_rejects_after_parsing_is_rejected_here_too() {
        assert_eq!(
            Some(1),
            imports("from __future__ import annotationss\n", None).err().map(|e| e.line)
        );
        assert!(imports("from __future__ import annotations\n", None).is_ok());
        assert_eq!(Some(0), imports("# a\0b\n", None).err().map(|e| e.line));
    }

    #[test]
    fn nesting_past_cpython_s_limit_is_refused_before_parsing() {
        let nested = |n: usize| format!("x = {}1{}\n", "(".repeat(n), ")".repeat(n));
        assert!(imports(&nested(200), None).is_ok());
        let refused = imports(&nested(201), None).err();
        assert!(refused.is_some_and(|e| e.line == 1 && e.message.contains("200겹")));
        assert!(imports(&nested(200_000), None).is_err());
    }

    /// 3차 리뷰 11번. CPython 은 들여쓰기 100단째에서 거절한다(99단까지 받는다). 기대값은 CPython 3.15.0 의 ast.parse 다.
    #[test]
    fn indentation_past_cpython_s_limit_is_refused() {
        let nested = |n: usize| {
            let mut source: String = (0..n).map(|depth| format!("{}if True:\n", " ".repeat(depth))).collect();
            source.push_str(&format!("{}pass\n", " ".repeat(n)));
            source
        };
        assert!(imports(&nested(99), None).is_ok());
        let refused = imports(&nested(100), None).err();
        assert!(refused.is_some_and(|e| e.line == 101 && e.message.contains("들여쓰기")));
    }

    /// 문자열과 주석 속 닫는 괄호는 깊이를 줄이지 못한다. 실제 중첩은 400겹이다.
    #[test]
    fn brackets_inside_strings_and_comments_do_not_cancel_real_nesting() {
        let source = format!("x = {}1{}\n", "(')' + ".repeat(400), ")".repeat(400));
        assert!(imports(&source, None).is_err_and(|e| e.message.contains("200겹")));
        let with_comments = format!("x = {}1{}\n", "( # )\n".repeat(400), ")".repeat(400));
        assert!(imports(&with_comments, None).is_err_and(|e| e.message.contains("200겹")));
        let only_in_strings = format!("x = '{}'\n", "(".repeat(5000));
        assert!(imports(&only_in_strings, None).is_ok(), "문자열 속 여는 괄호는 중첩이 아니다");
        let in_fstring = format!("x = f\"{{{}1{}}}\"\n", "(".repeat(300), ")".repeat(300));
        assert!(imports(&in_fstring, None).is_err(), "f-string 의 식 안은 실제 중첩이다");
    }

    #[test]
    fn a_chain_a_million_deep_is_parsed_on_a_big_stack() {
        let source = format!("x = {}y\n", "not ".repeat(1_000_000));
        let parsed = std::thread::Builder::new()
            .stack_size(1 << 30)
            .spawn(move || imports(&source, None).map(|found| found.len()))
            .ok()
            .and_then(|handle| handle.join().ok());
        assert_eq!(Some(Ok(0)), parsed);
    }
}
