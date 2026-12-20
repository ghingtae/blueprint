use rustpython_ast::Visitor;
use rustpython_ast::{MatchCase, Mod, StmtImport, StmtImportFrom};
use rustpython_parser::{Mode, parse};

use crate::probe::{LineIndex, Newlines, Parsed, PyImport, PyImportKind};

/// rustpython-parser 에는 대상 버전 개념이 없다. `_version` 은 쓰지 못한다.
pub fn imports(source: &str, _version: Option<(u8, u8)>) -> Parsed<Vec<PyImport>> {
    let lines = LineIndex::new(source, Newlines::Python);
    let module = match parse(source, Mode::Module, "<source>") {
        Ok(Mod::Module(module)) => module,
        Ok(_) => return Parsed::Ok(Vec::new()),
        Err(e) => {
            return Parsed::SyntaxError {
                line: lines.line_of(e.offset.to_usize()),
                message: e.error.to_string(),
            };
        }
    };
    let mut collector = Collector { lines, found: Vec::new() };
    for stmt in module.body {
        collector.visit_stmt(stmt);
    }
    Parsed::Ok(collector.found)
}

struct Collector {
    lines: LineIndex,
    found: Vec<PyImport>,
}

impl Visitor for Collector {
    /// rustpython-ast 0.4.0 의 `generic_visit_match_case` 는 빈 함수라 case 본문을 돌지 않는다. 직접 돈다.
    fn visit_match_case(&mut self, node: MatchCase) {
        for stmt in node.body {
            self.visit_stmt(stmt);
        }
    }

    fn visit_stmt_import(&mut self, node: StmtImport) {
        let line = self.lines.line_of(node.range.start().to_usize());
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
        let line = self.lines.line_of(node.range.start().to_usize());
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
