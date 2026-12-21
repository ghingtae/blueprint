//! 도구 호출 전 보호 판정(A09, A10)의 adapter/outbound. 바깥을 부르는 쪽. archcheck.toml 에서 `generated` 만 읽는다.

use core_platform::{DiskFile, read_text};
use guard_application::port::{GeneratedPatternsPort, GeneratedRead};
use toml::{Table, Value};

/// archcheck.toml 을 `toml` crate 로 읽는다.
pub struct TomlGenerated;

impl GeneratedPatternsPort for TomlGenerated {
    fn read(&self, config: &DiskFile) -> GeneratedRead {
        let Ok(text) = read_text(config) else {
            return GeneratedRead::Unreadable;
        };
        parse(&text)
    }
}

fn parse(text: &str) -> GeneratedRead {
    let Ok(table) = text.parse::<Table>() else {
        return GeneratedRead::Unreadable;
    };
    let patterns = match table.get("generated") {
        None => Some(Vec::new()),
        Some(Value::Array(items)) => items.iter().map(|item| item.as_str().map(str::to_owned)).collect(),
        Some(_) => None,
    };
    patterns.map_or(GeneratedRead::Unreadable, GeneratedRead::Known)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_is_read_even_when_other_keys_are_wrong() {
        let known = |items: &[&str]| GeneratedRead::Known(items.iter().map(|s| (*s).to_owned()).collect());
        assert_eq!(known(&["src/gen/**"]), parse("generated = [\"src/gen/**\"]\nexceptions = [1]\n"));
        assert_eq!(known(&[]), parse("contexts = []\n"));
    }

    #[test]
    fn a_broken_file_or_a_wrong_type_is_unreadable_not_empty() {
        for text in ["generated = \"src/gen/**\"\n", "generated = [1]\n", "generated = [\n"] {
            assert_eq!(GeneratedRead::Unreadable, parse(text), "{text}");
        }
    }
}
