//! Python 읽기. ruff 의 파서를 쓴다. 파서 타입은 이 파일 밖으로 나가지 않는다.

use ruff_python_ast::statement_visitor::{StatementVisitor, walk_stmt};
use ruff_python_ast::token::{TokenKind, Tokens};
use ruff_python_ast::{Mod, PythonVersion, Stmt};
use ruff_python_parser::{Mode, ParseOptions, UnsupportedSyntaxErrorKind, lexer, parse_unchecked};
use ruff_text_size::{Ranged, TextSize};
use structure_domain::{PythonMinor, RawImport, SourceFacts, Unparseable};

use crate::text::LineIndex;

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

/// `version` 의 문법으로 읽는다. 그 버전에 없는 문법은 오류다.
/// 버전이 없으면 해석기가 아는 가장 새 문법으로 읽는다. Python 판이 `ast.parse` 를 버전 없이 부르는 것과 같다(기준 CPython 3.15).
pub(crate) fn facts(source: &str, version: Option<PythonMinor>) -> Result<SourceFacts, Unparseable> {
    // CPython 은 NUL 이 든 소스를 줄 번호 없이 거절한다. ruff 는 주석 안의 NUL 을 통과시킨다.
    if source.contains('\0') {
        return Err(unparseable(0, "소스에 NUL 문자가 있다"));
    }
    // `source` 는 `read_text` 가 BOM 하나를 뗀 글이다. ruff 는 남은 BOM 을 스스로 떼고, CPython 은 거절한다.
    if source.starts_with('\u{feff}') {
        return Err(unparseable(1, "파일 맨 앞에 BOM 이 두 번 있다"));
    }
    let lines = LineIndex::new(source);
    if let Some((offset, message)) = too_deep(source) {
        return Err(unparseable(lines.line_of(offset), message));
    }
    let minor = version.map_or(PythonMinor::MAX, PythonMinor::get);
    let options = |minor| ParseOptions::from(Mode::Module).with_target_version(PythonVersion { major: 3, minor });
    let parsed = parse_unchecked(source, options(minor));
    // 3.8 에 없어진 문법(`f((a)=1)`)은 대상이 3.7 이어도 오류다. CPython 은 `feature_version` 이 무엇이든 지금 문법에 없는 것을 읽지 않는다.
    let removed: Vec<_> = if minor < 8 {
        parse_unchecked(source, options(PythonMinor::MAX))
            .unsupported_syntax_errors()
            .iter()
            .filter(|e| e.kind == UnsupportedSyntaxErrorKind::ParenthesizedKeywordArgumentName)
            .map(|e| (e.range().start(), e.to_string()))
            .collect()
    } else {
        Vec::new()
    };
    let syntax = parsed.errors().iter().map(|e| (e.range().start(), e.error.to_string()));
    let unsupported = parsed
        .unsupported_syntax_errors()
        .iter()
        .map(|e| (e.range().start(), e.to_string()));
    if let Some((offset, message)) = syntax.chain(unsupported).chain(removed).min_by_key(|(offset, _)| *offset) {
        return Err(unparseable(lines.line_of(offset.to_usize()), message));
    }
    let mut collector = Collector {
        lines,
        found: Vec::new(),
        bad_future: None,
        minor,
        tokens: parsed.tokens(),
        missed: None,
    };
    if let Mod::Module(module) = parsed.syntax() {
        collector.visit_body(&module.body);
    }
    if let Some((offset, message)) = collector.missed {
        return Err(unparseable(collector.lines.line_of(offset.to_usize()), message));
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

struct Collector<'a> {
    lines: LineIndex,
    found: Vec<RawImport>,
    bad_future: Option<(u32, String)>,
    minor: u8,
    tokens: &'a Tokens,
    /// CPython 은 거절하는데 ruff 의 해석기가 오류로 내지 않는 문법 가운데 가장 앞의 것.
    missed: Option<(TextSize, &'static str)>,
}

impl Collector<'_> {
    fn miss(&mut self, at: TextSize, message: &'static str) {
        if self.missed.is_none_or(|(first, _)| at < first) {
            self.missed = Some((at, message));
        }
    }

    /// ruff_python_parser 0.0.25 가 받아들이는 것을 CPython 3.15.0 의 `ast.parse` 와 맞춘다.
    /// 해석기의 시험 자료(resources/)를 두 판에 넣어 Python 판만 거절한 파일에서 나온 목록이다(설계 부록 W).
    fn check_what_the_parser_misses(&mut self, stmt: &Stmt) {
        let type_params = match stmt {
            Stmt::Try(node) if node.handlers.is_empty() && !node.orelse.is_empty() => {
                let body_end = node.body.last().map_or(node.range.start(), Ranged::end);
                // 토큰은 자리 순이다. 본문 끝에서부터 찾는다. 처음부터 훑으면 이런 try 가 되풀이된 파일에서 시간이 제곱으로 든다.
                let from = self.tokens.partition_point(|t| t.start() < body_end);
                let at_else = self.tokens.iter().skip(from).find(|t| t.kind() == TokenKind::Else);
                self.miss(at_else.map_or(body_end, Ranged::start), "except 가 없는 try 에 else 가 있다");
                None
            }
            // 앞 줄이 `;` 로 끝나면 해석기가 그 뒤의 match 문을 버전과 견주지 않는다.
            Stmt::Match(node) if self.minor < 10 => {
                self.miss(node.range.start(), "match 문은 Python 3.10 부터 쓸 수 있다");
                None
            }
            Stmt::ImportFrom(node)
                if node.is_lazy && node.level == 0 && node.module.as_ref().is_some_and(|m| m.as_str() == "__future__") =>
            {
                self.miss(node.range.start(), "__future__ 는 lazy 로 import 할 수 없다");
                None
            }
            Stmt::FunctionDef(node) => node.type_params.as_deref(),
            Stmt::ClassDef(node) => node.type_params.as_deref(),
            Stmt::TypeAlias(node) => node.type_params.as_deref(),
            _ => None,
        };
        // 해석기는 `T = int` 의 기본값만 버전과 견주고 `*Ts = int`, `**P = int` 는 견주지 않는다.
        if self.minor < 13
            && let Some(param) = type_params.and_then(|params| params.iter().find(|p| p.default().is_some()))
        {
            self.miss(param.range().start(), "타입 매개변수의 기본값은 Python 3.13 부터 쓸 수 있다");
        }
    }
}

fn dotted(name: &str) -> impl Iterator<Item = String> + '_ {
    name.split('.').map(str::to_owned)
}

impl<'a> StatementVisitor<'a> for Collector<'_> {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        self.check_what_the_parser_misses(stmt);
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
        // 23차 리뷰 8번과 같은 꼴. 읽을 때 하나를 뗀 뒤에도 남은 BOM 을 ruff 는 한 번 더 뗀다.
        assert_eq!(Some(1), imports("\u{feff}import os\n", None).err().map(|e| e.line));
    }

    /// 23차 리뷰 7번. 기대값은 CPython 3.15.0 의 ast.parse 다(45행의 else 에서 expected 'except' or 'finally' block).
    #[test]
    fn a_try_with_else_needs_an_except() {
        let source = "try:\n    pass\n\n# c\nelse:\n    pass\nfinally:\n    pass\n";
        for minor in [None, Some(11), Some(15)] {
            assert_eq!(Some(5), imports(source, minor).err().map(|e| e.line), "{minor:?}");
        }
        assert!(imports("try:\n    pass\nexcept E:\n    pass\nelse:\n    pass\nfinally:\n    pass\n", None).is_ok());
        assert!(imports("try:\n    pass\nfinally:\n    pass\n", None).is_ok());
        assert_eq!(
            Some(4),
            imports(
                "def f():\n    try:\n        pass\n    else:\n        pass\n    finally:\n        pass\n",
                None
            )
            .err()
            .map(|e| e.line)
        );
    }

    /// 23차 리뷰 6번. Python 판은 버전을 적지 않으면 실행 중인 Python(기준 3.15)의 문법으로 읽는다. 3.8 에 없어진 문법은 오류다.
    #[test]
    fn without_a_target_version_the_newest_grammar_is_used() {
        assert_eq!(Some(1), imports("f((a)=1)\n", None).err().map(|e| e.line));
        assert_eq!(Some(1), imports("f((a)=1)\n", Some(15)).err().map(|e| e.line));
        assert_eq!(Some(1), imports("f((a)=1)\n", Some(7)).err().map(|e| e.line));
        assert!(imports("lazy import os\ntype X[T = int] = int\n", None).is_ok());
    }

    /// ruff 의 해석기가 대상 버전을 주어도 놓치는 문법. 기대값은 CPython 3.15.0 의 ast.parse(feature_version=...) 다.
    #[test]
    fn version_gated_syntax_the_parser_misses_is_an_error() {
        let after_semicolon = "first();\nmatch (value):\n    case _: pass\n";
        assert!(imports(after_semicolon, Some(9)).is_err());
        assert!(imports(after_semicolon, Some(10)).is_ok());
        for source in [
            "type X[**P = int] = int\n",
            "type X[*Ts = int] = int\n",
            "def f[**P = int](): pass\n",
            "class C[*Ts = int]: pass\n",
        ] {
            assert_eq!(Some(1), imports(source, Some(12)).err().map(|e| e.line), "{source}");
            assert!(imports(source, Some(13)).is_ok(), "{source}");
        }
        let lazy_future = "import os\nlazy from __future__ import annotations\n";
        assert_eq!(Some(2), imports(lazy_future, None).err().map(|e| e.line));
        assert_eq!(Some(2), imports(lazy_future, Some(15)).err().map(|e| e.line));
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
