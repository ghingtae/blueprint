//! 계층에 속하지 않는 기본 타입. 규칙 번호와 문구, 위반, 언어, 컨텍스트 이름, 소스 루트 기준 경로 조각, 보고용 경로, fnmatch 식 패턴 일치. I/O 를 하지 않는다.

mod pattern;

use std::fmt;
use std::num::NonZeroU32;

pub use pattern::Pattern;

include!(concat!(env!("OUT_DIR"), "/rules.rs"));

/// 설정 파일 이름. 이 파일이 있는 폴더가 검사 대상 레포의 기준 폴더다.
pub const CONFIG_NAME: &str = "archcheck.toml";

/// 규칙 하나의 문구. rules/rules.toml 에서 온다.
#[derive(Debug)]
pub struct RuleText {
    pub title: &'static str,
    pub rule: &'static str,
    pub doc: &'static str,
    pub fix: &'static str,
    pub enforced_by: &'static str,
}

impl fmt::Display for RuleId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Lang {
    Python,
    TypeScript,
    Rust,
    Java,
    Kotlin,
    Swift,
}

impl Lang {
    pub const ALL: [Self; 6] = [Self::Python, Self::TypeScript, Self::Rust, Self::Java, Self::Kotlin, Self::Swift];

    /// archcheck.toml 의 `lang` 값.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Python => "python",
            Self::TypeScript => "typescript",
            Self::Rust => "rust",
            Self::Java => "java",
            Self::Kotlin => "kotlin",
            Self::Swift => "swift",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|lang| lang.name() == name)
    }

    /// domain 이 import 해도 되는 외부 이름(A08). `.` 으로 끝나면 접두사다.
    pub const fn domain_allowed(self) -> &'static [&'static str] {
        match self {
            Self::Python => DOMAIN_ALLOWED_PYTHON,
            Self::TypeScript => DOMAIN_ALLOWED_TYPESCRIPT,
            Self::Rust => DOMAIN_ALLOWED_RUST,
            Self::Java => DOMAIN_ALLOWED_JAVA,
            Self::Kotlin => DOMAIN_ALLOWED_KOTLIN,
            Self::Swift => DOMAIN_ALLOWED_SWIFT,
        }
    }
}

/// 컨텍스트 이름. `^[a-z][a-z0-9]*(_[a-z0-9]+)*$` 이고 `app`, `core`, `shared` 가 아니다.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContextName(String);

impl ContextName {
    pub fn new(name: &str) -> Option<Self> {
        let words_ok = name
            .split('_')
            .all(|word| !word.is_empty() && word.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()));
        let ok = words_ok && name.starts_with(|c: char| c.is_ascii_lowercase()) && !matches!(name, "app" | "core" | "shared");
        ok.then(|| Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::borrow::Borrow<str> for ContextName {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ContextName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// 소스 루트 기준 상대 조각. 자리 판정의 입력이다.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Segments(Vec<String>);

impl Segments {
    pub fn new(parts: Vec<String>) -> Self {
        Self(parts)
    }

    pub fn as_slice(&self) -> &[String] {
        &self.0
    }

    pub fn get(&self, index: usize) -> Option<&str> {
        self.0.get(index).map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// 마지막 조각(파일 이름)을 뺀 폴더 조각.
    pub fn dirs(&self) -> &[String] {
        self.0.split_last().map_or(&[], |(_, dirs)| dirs)
    }

    pub fn joined(&self) -> String {
        self.0.join("/")
    }

    pub fn into_vec(self) -> Vec<String> {
        self.0
    }
}

impl<S: Into<String>> FromIterator<S> for Segments {
    fn from_iter<I: IntoIterator<Item = S>>(iter: I) -> Self {
        Self(iter.into_iter().map(Into::into).collect())
    }
}

/// 설정 폴더 기준 상대 경로, `/` 구분. 위반 보고와 패턴 일치에만 쓴다.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ReportPath(String);

impl ReportPath {
    pub fn new(path: impl Into<String>) -> Self {
        Self(path.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ReportPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub rule: RuleId,
    pub file: ReportPath,
    /// 줄을 특정할 수 없는 위반(자리, 설정)은 `None` 이다.
    pub line: Option<NonZeroU32>,
    pub detail: String,
}

impl Violation {
    pub fn new(rule: RuleId, file: ReportPath, line: u32, detail: impl Into<String>) -> Self {
        Self {
            rule,
            file,
            line: NonZeroU32::new(line),
            detail: detail.into(),
        }
    }

    pub fn line_number(&self) -> u32 {
        self.line.map_or(0, NonZeroU32::get)
    }

    /// 보고 순서. 파일, 줄, 규칙 번호 순이다.
    pub fn sort_key(&self) -> (&str, u32, &'static str) {
        (self.file.as_str(), self.line_number(), self.rule.as_str())
    }
}

/// 위반 하나를 세 줄로 적는다. 무엇을 어겼고, 규칙이 무엇이고, 어떻게 고치는지다.
impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = self.rule.text();
        write!(f, "위반 [{}] {}: {}", self.rule, text.title, self.file)?;
        if let Some(line) = self.line {
            write!(f, ":{line}")?;
        }
        write!(
            f,
            " {}\n  규칙: {} (근거: {})\n  고치는 법: {}",
            self.detail, text.rule, text.doc, text.fix
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rule_has_its_text() {
        for rule in RuleId::ALL {
            let text = rule.text();
            assert!(
                !text.title.is_empty() && !text.rule.is_empty() && !text.doc.is_empty() && !text.fix.is_empty(),
                "{rule}"
            );
        }
        assert_eq!("A01", RuleId::A01.as_str());
        assert!(RuleId::L01.text().enforced_by.contains("archcheck"));
    }

    #[test]
    fn rules_file_tables_are_generated() {
        assert!(PROTECTED_PATHS.contains(&"**/.env"));
        assert!(Lang::Rust.domain_allowed().contains(&"thiserror"));
        assert_eq!(&["Foundation"], Lang::Swift.domain_allowed());
    }

    #[test]
    fn context_name_follows_the_naming_rule() {
        for ok in ["ordering", "learning_report", "a1", "node_modules"] {
            assert!(ContextName::new(ok).is_some(), "{ok}");
        }
        for bad in ["", "Ordering", "1a", "a__b", "_a", "a_", "app", "core", "shared", "a-b", "주문"] {
            assert!(ContextName::new(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn violation_reads_as_what_rule_and_fix() {
        let with_line = Violation::new(RuleId::A08, ReportPath::new("src/a.py"), 3, "x 를 import 한다");
        let shown = with_line.to_string();
        assert!(
            shown.starts_with("위반 [A08] domain 은 프레임워크, DB, HTTP 를 모른다: src/a.py:3 x 를 import 한다\n  규칙: "),
            "{shown}"
        );
        assert!(shown.contains("(근거: 1편 6.2절 표 4)\n  고치는 법: "));
        let without_line = Violation::new(RuleId::A01, ReportPath::new("src/a.py"), 0, "d");
        assert!(without_line.to_string().contains(": src/a.py d\n"));
    }
}
