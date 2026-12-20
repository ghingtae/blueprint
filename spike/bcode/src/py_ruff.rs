use ruff_python_ast::statement_visitor::{StatementVisitor, walk_stmt};
use ruff_python_ast::{Mod, PythonVersion, Stmt};
use ruff_python_parser::{Mode, ParseOptions, parse_unchecked};
use ruff_text_size::Ranged;

use crate::probe::{LineIndex, Newlines, Parsed, PyImport, PyImportKind};

/// `version` 이 있으면 그 버전에 없는 문법도 오류로 본다(Python 판의 `ast.parse(feature_version=...)`).
pub fn imports(source: &str, version: Option<(u8, u8)>) -> Parsed<Vec<PyImport>> {
    // CPython 은 NUL 이 든 소스를 줄 번호 없이 거절한다. ruff 는 주석 안의 NUL 을 통과시킨다.
    if source.contains('\0') {
        return Parsed::SyntaxError {
            line: 0,
            message: "소스에 NUL 문자가 있다".into(),
        };
    }
    let mut options = ParseOptions::from(Mode::Module);
    if let Some((major, minor)) = version {
        options = options.with_target_version(PythonVersion { major, minor });
    }
    let parsed = parse_unchecked(source, options);
    let syntax = parsed.errors().iter().map(|e| (e.range().start(), e.error.to_string()));
    let unsupported = parsed
        .unsupported_syntax_errors()
        .iter()
        .filter(|_| version.is_some())
        .map(|e| (e.range().start(), e.to_string()));
    let lines = LineIndex::new(source, Newlines::Python);
    if let Some((offset, message)) = syntax.chain(unsupported).min_by_key(|(offset, _)| *offset) {
        return Parsed::SyntaxError {
            line: lines.line_of(offset.to_usize()),
            message,
        };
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
        return Parsed::SyntaxError {
            line,
            message: format!("future feature {name} is not defined"),
        };
    }
    Parsed::Ok(collector.found)
}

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

struct Collector {
    lines: LineIndex,
    found: Vec<PyImport>,
    bad_future: Option<(u32, String)>,
}

impl<'a> StatementVisitor<'a> for Collector {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        match stmt {
            Stmt::Import(node) => {
                let line = self.lines.line_of(node.range.start().to_usize());
                for alias in &node.names {
                    self.found.push(PyImport {
                        line,
                        kind: PyImportKind::Import,
                        level: 0,
                        module: None,
                        name: alias.name.to_string(),
                    });
                }
            }
            Stmt::ImportFrom(node) => {
                let line = self.lines.line_of(node.range.start().to_usize());
                if node.level == 0 && node.module.as_ref().is_some_and(|m| m.as_str() == "__future__") && self.bad_future.is_none() {
                    self.bad_future = node
                        .names
                        .iter()
                        .find(|a| !FUTURE_FEATURES.contains(&a.name.as_str()))
                        .map(|a| (line, a.name.to_string()));
                }
                for alias in &node.names {
                    self.found.push(PyImport {
                        line,
                        kind: PyImportKind::From,
                        level: node.level,
                        module: node.module.as_ref().map(ToString::to_string),
                        name: alias.name.to_string(),
                    });
                }
            }
            _ => walk_stmt(self, stmt),
        }
    }
}
