//! Kotlin 과 Swift 읽기. 구문 트리를 만들지 않고 줄 처음의 `import` 와 `package` 만 본다.
//!
//! import 는 줄 처음에서 시작할 때만 인정하므로 한 줄 주석 안의 import 는 저절로 무시된다.
//! 줄 중간에서 시작한 블록 주석 안의 import 줄은 실제 import 로 보고 막는다(놓치는 것보다 낫다).

use regex::Regex;
use structure_domain::{RawImport, SourceFacts};

use crate::text::{line_by_newlines, splitlines, universal_newlines};

pub(crate) struct LineRules {
    line_start_block_comment: Regex,
    kotlin_string: Regex,
    kotlin_block_comment: Regex,
    kotlin_line_comment: Regex,
    kotlin_package: Regex,
    kotlin_import: Regex,
    swift_import: Regex,
}

impl LineRules {
    pub(crate) fn new() -> Result<Self, regex::Error> {
        Ok(Self {
            line_start_block_comment: Regex::new(r"(?ms)^[ \t]*/\*.*?\*/")?,
            kotlin_string: Regex::new(r#""(?:\\.|[^"\\])*""#)?,
            kotlin_block_comment: Regex::new(r"/\*.*?\*/")?,
            kotlin_line_comment: Regex::new(r"//.*$")?,
            kotlin_package: Regex::new(r"^package\s+([\w.`]+)")?,
            kotlin_import: Regex::new(r"(?m)^\s*import\s+([\w.`]+)")?,
            swift_import: Regex::new(
                r"(?m)^\s*(?:@\w+\s+)*import\s+(?:(?:struct|class|enum|protocol|func|var|let|typealias)\s+)?([\w.]+)",
            )?,
        })
    }

    /// 줄 처음에서 시작하는 블록 주석만 같은 길이의 공백으로 바꾼다. 줄 번호가 그대로 남는다.
    /// 줄 끝은 먼저 `\n` 으로 바꾼다. 아래의 정규식과 줄 번호는 `\n` 만 줄 끝으로 본다.
    fn blank_block_comments(&self, text: &str) -> String {
        self.line_start_block_comment
            .replace_all(&universal_newlines(text), |found: &regex::Captures<'_>| {
                let comment = found.get(0).map_or("", |m| m.as_str());
                comment.chars().map(|c| if c == '\n' { '\n' } else { ' ' }).collect::<String>()
            })
            .into_owned()
    }

    pub(crate) fn kotlin(&self, text: &str) -> SourceFacts {
        let code = self.blank_block_comments(text);
        let imports = self
            .kotlin_import
            .captures_iter(&code)
            .filter_map(|found| found.get(1))
            .map(|name| RawImport::KotlinName {
                line: line_by_newlines(&code, name.start()),
                dotted: name.as_str().replace('`', "").split('.').map(str::to_owned).collect(),
            })
            .collect();
        SourceFacts {
            imports,
            package: self.kotlin_package(&code),
            ..SourceFacts::default()
        }
    }

    /// 파일의 package 선언. `@file:` 주석(여러 줄일 수 있다)과 빈 줄, 한 줄 주석을 건너뛴 첫 줄이 package 가 아니면 선언이 없는 것이다.
    fn kotlin_package(&self, code: &str) -> Option<Vec<String>> {
        let mut open_parens = 0usize;
        for line in splitlines(code) {
            let stripped = line.trim();
            let without_strings = self.kotlin_string.replace_all(stripped, "\"\"");
            let without_blocks = self.kotlin_block_comment.replace_all(&without_strings, "");
            let bare = self.kotlin_line_comment.replace(&without_blocks, "");
            let balance = |open: usize| (open + bare.matches('(').count()).saturating_sub(bare.matches(')').count());
            if open_parens > 0 {
                open_parens = balance(open_parens);
                continue;
            }
            if stripped.is_empty() || stripped.starts_with("//") {
                continue;
            }
            if stripped.starts_with("@file:") {
                open_parens = balance(0);
                continue;
            }
            let name = self.kotlin_package.captures(stripped)?.get(1)?;
            return Some(name.as_str().split('.').map(|part| part.trim_matches('`').to_owned()).collect());
        }
        None
    }

    pub(crate) fn swift(&self, text: &str) -> SourceFacts {
        let code = self.blank_block_comments(text);
        let imports = self
            .swift_import
            .captures_iter(&code)
            .filter_map(|found| found.get(1))
            .map(|module| RawImport::SwiftModule {
                line: line_by_newlines(&code, module.start()),
                raw: module.as_str().to_owned(),
            })
            .collect();
        SourceFacts {
            imports,
            ..SourceFacts::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> LineRules {
        LineRules::new().unwrap()
    }

    fn names(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|p| (*p).to_owned()).collect()
    }

    #[test]
    fn kotlin_reads_the_package_and_line_start_imports() {
        let source = "@file:Suppress(\n  \"x\")\n// 주석\npackage com.team.`shop`.ordering.domain\n\nimport com.team.shop.`ordering`.application.Place\n/* 주석\nimport hidden.One\n*/\nval x = 1 /* 줄 중간\nimport caught.Two\n*/\n// import commented.Three\n";
        let facts = rules().kotlin(source);
        assert_eq!(Some(names(&["com", "team", "shop", "ordering", "domain"])), facts.package);
        let want = vec![
            RawImport::KotlinName {
                line: 6,
                dotted: names(&["com", "team", "shop", "ordering", "application", "Place"]),
            },
            RawImport::KotlinName {
                line: 11,
                dotted: names(&["caught", "Two"]),
            },
        ];
        assert_eq!(want, facts.imports);
    }

    #[test]
    fn kotlin_without_a_package_line_has_no_package() {
        assert_eq!(None, rules().kotlin("import a.B\npackage late.one\n").package);
        assert_eq!(None, rules().kotlin("// 주석뿐\n").package);
    }

    /// 3차 리뷰 8번. Python 판은 글을 읽을 때 `\r` 과 `\r\n` 을 `\n` 으로 바꿨다. 홀로 선 `\r` 뒤의 import 가 사라졌다.
    #[test]
    fn a_lone_carriage_return_ends_a_line() {
        let swift: Vec<RawImport> = rules().swift("import Foundation\rimport OrderingInfrastructure\r").imports;
        let module = |line, raw: &str| RawImport::SwiftModule { line, raw: raw.to_owned() };
        assert_eq!(vec![module(1, "Foundation"), module(2, "OrderingInfrastructure")], swift);

        let kotlin = rules().kotlin("package com.team.ordering.domain\rimport com.team.ordering.infrastructure.Db\r\nimport a.B\r");
        assert_eq!(Some(names(&["com", "team", "ordering", "domain"])), kotlin.package);
        let want = vec![
            RawImport::KotlinName {
                line: 2,
                dotted: names(&["com", "team", "ordering", "infrastructure", "Db"]),
            },
            RawImport::KotlinName {
                line: 3,
                dotted: names(&["a", "B"]),
            },
        ];
        assert_eq!(want, kotlin.imports);
    }

    #[test]
    fn swift_reads_modules_with_attributes_and_kinds() {
        let source =
            "import Foundation\n@testable import OrderingDomain\nimport struct OrderingApplication.PlaceOrder\n  import SharedUI\n";
        let got: Vec<(u32, String)> = rules()
            .swift(source)
            .imports
            .into_iter()
            .filter_map(|i| match i {
                RawImport::SwiftModule { line, raw } => Some((line, raw)),
                _ => None,
            })
            .collect();
        let want = [
            (1, "Foundation"),
            (2, "OrderingDomain"),
            (3, "OrderingApplication.PlaceOrder"),
            (4, "SharedUI"),
        ];
        assert_eq!(want.map(|(l, r)| (l, r.to_owned())).as_slice(), got.as_slice());
    }
}
