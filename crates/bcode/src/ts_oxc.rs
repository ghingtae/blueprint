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

use crate::probe::{Parsed, TsFile, line_of};

pub fn imports(source: &str, path: &Path) -> Parsed<TsFile> {
    let Ok(source_type) = SourceType::from_path(path) else {
        return Parsed::SyntaxError {
            line: 0,
            message: "알 수 없는 확장자".into(),
        };
    };
    let allocator = Allocator::default();
    let ret = Parser::new(&allocator, source, source_type).parse();
    if let Some(first) = ret.diagnostics.iter().min_by_key(|d| offset_of(d)) {
        return Parsed::SyntaxError {
            line: line_of(source, offset_of(first)),
            message: first.to_string(),
        };
    }
    let mut collector = Collector {
        source,
        file: TsFile::default(),
    };
    collector.visit_program(&ret.program);
    for comment in ret.program.comments.iter().filter(|c| c.is_jsdoc()) {
        let span = comment.content_span();
        if let Err(line) = jsdoc_imports(source, span.start as usize, span.end as usize, &mut collector.file) {
            return Parsed::SyntaxError {
                line,
                message: "JSDoc @import 의 문자열이 닫히지 않았다".into(),
            };
        }
    }
    Parsed::Ok(collector.file)
}

fn offset_of(diagnostic: &oxc_diagnostics::OxcDiagnostic) -> usize {
    diagnostic.labels.iter().map(|l| l.offset() as usize).min().unwrap_or(0)
}

struct Collector<'s> {
    source: &'s str,
    file: TsFile,
}

impl Collector<'_> {
    fn add(&mut self, offset: u32, specifier: JSStr) {
        self.file
            .imports
            .push((line_of(self.source, offset as usize), specifier.display().to_string()));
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
        if it.callee.get_identifier_reference().is_some_and(|id| id.name == "require")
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
            self.file.empty_catches.push(line_of(self.source, it.span.start as usize));
        }
        walk::walk_catch_clause(self, it);
    }
}

/// oxc 는 JSDoc 안의 타입 식을 구문 트리로 만들지 않는다. tsc 가 읽던 두 형태만 글자로 찾는다:
/// `import("x")` 타입과 `@import ... from "x"` 태그. 닫히지 않은 `@import` 문자열은 그 줄을 오류로 돌려준다.
fn jsdoc_imports(source: &str, start: usize, end: usize, file: &mut TsFile) -> Result<(), u32> {
    let body = &source[start..end];
    let mut at = 0;
    while let Some(found) = body[at..].find("import") {
        let keyword = at + found;
        at = keyword + "import".len();
        let rest = body[at..].trim_start();
        let rest_at = end - start - rest.len();
        let is_tag = body[..keyword].ends_with('@');
        let quote_at = if is_tag {
            let tag_end = rest.find(['@', '\n']).unwrap_or(rest.len());
            let Some(from) = rest[..tag_end].rfind("from") else { continue };
            let after = rest[from + 4..tag_end].trim_start();
            rest_at + tag_end - after.len()
        } else if let Some(inner) = rest.strip_prefix('(') {
            end - start - inner.trim_start().len()
        } else {
            continue;
        };
        let Some(quote) = body[quote_at..].chars().next().filter(|c| matches!(c, '"' | '\'' | '`')) else {
            continue;
        };
        let text = &body[quote_at + 1..];
        let line_end = text.find('\n').unwrap_or(text.len());
        match text[..line_end].find(quote) {
            Some(close) => file.imports.push((line_of(source, start + quote_at), text[..close].to_string())),
            None if is_tag => return Err(line_of(source, start + keyword)),
            None => {}
        }
    }
    Ok(())
}
