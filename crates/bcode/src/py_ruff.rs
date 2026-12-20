use ruff_python_ast::statement_visitor::{StatementVisitor, walk_stmt};
use ruff_python_ast::{Mod, PythonVersion, Stmt};
use ruff_python_parser::{Mode, ParseOptions, parse_unchecked};
use ruff_text_size::Ranged;

use crate::probe::{Parsed, PyImport, PyImportKind, line_of};

/// `version` 이 있으면 그 버전에 없는 문법도 오류로 본다(Python 판의 `ast.parse(feature_version=...)`).
pub fn imports(source: &str, version: Option<(u8, u8)>) -> Parsed<Vec<PyImport>> {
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
    if let Some((offset, message)) = syntax.chain(unsupported).min_by_key(|(offset, _)| *offset) {
        return Parsed::SyntaxError {
            line: line_of(source, offset.to_usize()),
            message,
        };
    }
    let mut collector = Collector { source, found: Vec::new() };
    if let Mod::Module(module) = parsed.syntax() {
        collector.visit_body(&module.body);
    }
    Parsed::Ok(collector.found)
}

struct Collector<'s> {
    source: &'s str,
    found: Vec<PyImport>,
}

impl<'a> StatementVisitor<'a> for Collector<'_> {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        match stmt {
            Stmt::Import(node) => {
                let line = line_of(self.source, node.range.start().to_usize());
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
                let line = line_of(self.source, node.range.start().to_usize());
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
