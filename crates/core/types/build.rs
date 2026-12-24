//! rules/rules.toml 에서 규칙 표를 생성한다. 규칙에 문구가 빠지거나 언어별 허용 목록이 빠지면 빌드가 실패한다.

use std::error::Error;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::{env, fs};

use sha2::{Digest, Sha256};
use toml::{Table, Value};

const TEXT_KEYS: [&str; 5] = ["title", "rule", "doc", "fix", "enforced_by"];
const LANGS: [(&str, &str); 6] = [
    ("python", "PYTHON"),
    ("typescript", "TYPESCRIPT"),
    ("rust", "RUST"),
    ("java", "JAVA"),
    ("kotlin", "KOTLIN"),
    ("swift", "SWIFT"),
];

fn main() -> Result<(), Box<dyn Error>> {
    let rules_file = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?).join("../../../rules/rules.toml");
    println!("cargo:rerun-if-changed={}", rules_file.display());
    let rules_text = fs::read_to_string(&rules_file)?;
    let data: Table = rules_text.parse()?;

    let rules = data.get("rule").and_then(Value::as_array).ok_or("rules.toml 에 [[rule]] 이 없다")?;
    let mut ids = Vec::new();
    let mut names = String::new();
    let mut texts = String::new();
    for rule in rules {
        let id = text_of(rule, "id", "?")?;
        if !id.chars().all(|c| c.is_ascii_alphanumeric()) || !id.starts_with(|c: char| c.is_ascii_uppercase()) {
            return Err(format!("규칙 번호 {id:?} 를 Rust 식별자로 쓸 수 없다").into());
        }
        writeln!(names, "            Self::{id} => {id:?},")?;
        writeln!(texts, "            Self::{id} => &RuleText {{")?;
        for key in TEXT_KEYS {
            writeln!(texts, "                {key}: {:?},", text_of(rule, key, id)?)?;
        }
        writeln!(texts, "            }},")?;
        ids.push(id);
    }

    let mut out = String::new();
    writeln!(out, "/// 규칙 번호. rules/rules.toml 의 `[[rule]]` 순서 그대로다.")?;
    writeln!(out, "#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]")?;
    writeln!(out, "pub enum RuleId {{ {} }}", ids.join(", "))?;
    writeln!(out, "impl RuleId {{")?;
    let all: Vec<String> = ids.iter().map(|id| format!("Self::{id}")).collect();
    writeln!(out, "    pub const ALL: &'static [Self] = &[{}];", all.join(", "))?;
    writeln!(
        out,
        "    pub const fn as_str(self) -> &'static str {{\n        match self {{\n{names}        }}\n    }}"
    )?;
    writeln!(
        out,
        "    pub const fn text(self) -> &'static RuleText {{\n        match self {{\n{texts}        }}\n    }}"
    )?;
    writeln!(out, "}}")?;

    let allowed = data
        .get("domain_allowed")
        .and_then(Value::as_table)
        .ok_or("rules.toml 에 [domain_allowed] 가 없다")?;
    for (lang, constant) in LANGS {
        let list = strings(allowed.get(lang), &format!("domain_allowed.{lang}"))?;
        writeln!(out, "pub(crate) const DOMAIN_ALLOWED_{constant}: &[&str] = &{list:?};")?;
    }
    let protected = data.get("protected").and_then(Value::as_table).and_then(|t| t.get("paths"));
    writeln!(out, "/// A10 이 막는 경로 패턴.")?;
    writeln!(
        out,
        "pub const PROTECTED_PATHS: &[&str] = &{:?};",
        strings(protected, "protected.paths")?
    )?;
    let locked = data.get("locked").and_then(Value::as_table).and_then(|t| t.get("paths"));
    writeln!(out, "/// A13 이 사람에게 묻는 경로 패턴.")?;
    writeln!(out, "pub const LOCKED_PATHS: &[&str] = &{:?};", strings(locked, "locked.paths")?)?;

    let digest: String = Sha256::digest(rules_text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    writeln!(out, "/// 이 규칙 표를 만든 rules/rules.toml 의 sha256. `bcode version` 이 말한다.")?;
    writeln!(out, "pub const RULES_SHA256: &str = {digest:?};")?;

    fs::write(PathBuf::from(env::var("OUT_DIR")?).join("rules.rs"), out)?;
    Ok(())
}

fn text_of<'a>(rule: &'a Value, key: &str, id: &str) -> Result<&'a str, Box<dyn Error>> {
    rule.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("규칙 {id} 에 {key} 가 없다").into())
}

fn strings<'a>(value: Option<&'a Value>, name: &str) -> Result<Vec<&'a str>, Box<dyn Error>> {
    let items = value
        .and_then(Value::as_array)
        .ok_or_else(|| format!("rules.toml 에 {name} 배열이 없다"))?;
    items
        .iter()
        .map(|v| v.as_str().ok_or_else(|| format!("{name} 에 문자열이 아닌 값이 있다").into()))
        .collect()
}
