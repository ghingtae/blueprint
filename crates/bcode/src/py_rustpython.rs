use rustpython_ast::Visitor;
use rustpython_ast::{Mod, StmtImport, StmtImportFrom};
use rustpython_parser::{Mode, parse};

use crate::probe::{Parsed, PyImport, PyImportKind, line_of};

/// rustpython-parser 에는 대상 버전 개념이 없다. `_version` 은 쓰지 못한다.
pub fn imports(source: &str, _version: Option<(u8, u8)>) -> Parsed<Vec<PyImport>> {
    let module = match parse(source, Mode::Module, "<source>") {
        Ok(Mod::Module(module)) => module,
        Ok(_) => return Parsed::Ok(Vec::new()),
        Err(e) => {
            return Parsed::SyntaxError {
                line: line_of(source, e.offset.to_usize()),
                message: e.error.to_string(),
            };
        }
    };
    let mut collector = Collector { source, found: Vec::new() };
    for stmt in module.body {
        collector.visit_stmt(stmt);
    }
    Parsed::Ok(collector.found)
}

struct Collector<'s> {
    source: &'s str,
    found: Vec<PyImport>,
}

impl Visitor for Collector<'_> {
    fn visit_stmt_import(&mut self, node: StmtImport) {
        let line = line_of(self.source, node.range.start().to_usize());
        for alias in node.names {
            self.found.push(PyImport {
                line,
                kind: PyImportKind::Import,
                level: 0,
                module: None,
                name: alias.name.to_string(),
            });
        }
    }

    fn visit_stmt_import_from(&mut self, node: StmtImportFrom) {
        let line = line_of(self.source, node.range.start().to_usize());
        let level = node.level.map_or(0, |l| l.to_u32());
        for alias in node.names {
            self.found.push(PyImport {
                line,
                kind: PyImportKind::From,
                level,
                module: node.module.as_ref().map(ToString::to_string),
                name: alias.name.to_string(),
            });
        }
    }
}
