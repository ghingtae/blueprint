use std::path::Path;

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    Argument, CallExpression, CatchClause, ExportAllDeclaration, ExportFromDeclaration, Expression, ImportDeclaration, ImportExpression,
    TSImportEqualsDeclaration, TSImportType, TSModuleReference,
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_span::SourceType;
use oxc_str::JSStr;

use crate::jsdoc;
use crate::probe::{LineIndex, Newlines, Parsed, TsFile};

pub fn imports(source: &str, path: &Path) -> Parsed<TsFile> {
    let Ok(source_type) = SourceType::from_path(path) else {
        return Parsed::SyntaxError {
            line: 0,
            message: "알 수 없는 확장자".into(),
        };
    };
    let allocator = Allocator::default();
    let ret = Parser::new(&allocator, source, source_type).parse();
    let lines = LineIndex::new(source, Newlines::EcmaScript);
    let mut errors: Vec<(usize, String)> = ret.diagnostics.iter().map(|d| (offset_of(d), d.to_string())).collect();
    let mut collector = Collector {
        lines: &lines,
        file: TsFile::default(),
    };
    collector.visit_program(&ret.program);
    // tsc 는 JSDoc 을 모든 파일에서 읽지만 JSDoc 진단은 JavaScript 파일에서만 낸다.
    let report_jsdoc_errors = source_type.is_javascript();
    for comment in ret.program.comments.iter().filter(|c| c.is_jsdoc()) {
        let span = comment.content_span();
        let doc = jsdoc::read(&source[span.start as usize..span.end as usize], span.start as usize);
        for (offset, specifier) in doc.imports {
            collector.file.imports.push((lines.line_of(offset), specifier));
        }
        if report_jsdoc_errors {
            errors.extend(doc.errors);
        }
    }
    if let Some((offset, message)) = errors.into_iter().min_by_key(|(offset, _)| *offset) {
        return Parsed::SyntaxError {
            line: lines.line_of(offset),
            message,
        };
    }
    Parsed::Ok(collector.file)
}

fn offset_of(diagnostic: &oxc_diagnostics::OxcDiagnostic) -> usize {
    diagnostic.labels.iter().map(|l| l.offset() as usize).min().unwrap_or(0)
}

struct Collector<'s> {
    lines: &'s LineIndex,
    file: TsFile,
}

impl Collector<'_> {
    fn add(&mut self, offset: u32, specifier: JSStr) {
        self.file
            .imports
            .push((self.lines.line_of(offset as usize), specifier.display().to_string()));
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
            self.file.empty_catches.push(self.lines.line_of(it.span.start as usize));
        }
        walk::walk_catch_clause(self, it);
    }
}
