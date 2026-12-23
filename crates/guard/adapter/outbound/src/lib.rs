//! 도구 호출 전 보호 판정(A09, A10), 병합 확인, 리뷰 판정의 adapter/outbound. 바깥을 부르는 쪽. archcheck.toml 의 `generated`, 폴더, 리뷰 보고서를 읽는다.

mod folders;
mod report;
mod words;

use core_platform::Spelling;
use guard_application::port::{GeneratedPatternsPort, GeneratedRead};
use toml::{Table, Value};

pub use folders::DiskFolders;
pub use report::ReportFile;
pub use words::UnicodeWords;

/// archcheck.toml 을 `toml` crate 로 읽는다.
pub struct TomlGenerated;

impl GeneratedPatternsPort for TomlGenerated {
    fn read(&self, config: &Spelling) -> GeneratedRead {
        let Ok(text) = config.read_text() else {
            return GeneratedRead::Unreadable;
        };
        parse(&text)
    }
}

/// `text` 는 `read_text` 가 BOM 하나를 뗀 글이다. `toml` crate 는 남은 BOM 을 스스로 떼므로 여기서 거절한다(Python 판의 tomllib 과 같다).
fn parse(text: &str) -> GeneratedRead {
    if text.starts_with('\u{feff}') {
        return GeneratedRead::Unreadable;
    }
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
        // 마지막은 23차 리뷰 8번. 읽을 때 BOM 하나를 뗀 뒤에도 BOM 이 남은 파일은 Python 판의 tomllib 이 거절한다.
        for text in [
            "generated = \"src/gen/**\"\n",
            "generated = [1]\n",
            "generated = [\n",
            "\u{feff}generated = []\n",
        ] {
            assert_eq!(GeneratedRead::Unreadable, parse(text), "{text}");
        }
    }
}
