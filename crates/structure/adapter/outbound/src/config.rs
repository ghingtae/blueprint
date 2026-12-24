//! archcheck.toml 의 글을 타입만 맞춘 값으로 읽는다.

use structure_domain::{RawConfig, RawRoot, RawText};
use toml::{Table, Value};

/// TOML 글을 표로 읽는다. `text` 는 `read_text` 가 BOM 하나를 뗀 글이다.
/// `toml` crate 는 맨 앞의 BOM 을 스스로 떼므로, 남은 BOM 은 여기서 거절한다. Python 판의 tomllib 이 거절하는 파일이다.
pub(crate) fn table(text: &str) -> Result<Table, String> {
    if text.starts_with('\u{feff}') {
        return Err("파일 맨 앞에 BOM 이 두 번 있다".to_owned());
    }
    text.parse().map_err(|e: toml::de::Error| e.message().to_owned())
}

pub(crate) fn parse(text: &str) -> Result<RawConfig, String> {
    let table = table(text)?;
    let generated = match table.get("generated") {
        None => Some(Vec::new()),
        Some(value) => strings(value),
    };
    let contexts = match table.get("contexts") {
        None => Vec::new(),
        Some(value) => strings(value).ok_or("contexts 는 문자열 배열이다")?,
    };
    let roots = match table.get("root") {
        None => Vec::new(),
        Some(Value::Array(items)) => items.iter().map(root).collect::<Result<_, _>>()?,
        Some(_) => return Err("root 는 [[root]] 표 배열로 적는다".to_owned()),
    };
    Ok(RawConfig {
        keys: table.keys().cloned().collect(),
        generated,
        contexts,
        roots,
    })
}

fn strings(value: &Value) -> Option<Vec<String>> {
    value.as_array()?.iter().map(|item| item.as_str().map(str::to_owned)).collect()
}

fn root(value: &Value) -> Result<RawRoot, String> {
    let table = value.as_table().ok_or("root 는 [[root]] 표 배열로 적는다")?;
    let text = |key: &str| table.get(key).and_then(Value::as_str).map(str::to_owned);
    let alias = match table.get("alias") {
        None => Vec::new(),
        Some(Value::Table(pairs)) => pairs
            .iter()
            .map(|(prefix, target)| target.as_str().map(|target| (prefix.clone(), target.to_owned())))
            .collect::<Option<_>>()
            .ok_or("[[root]] alias 는 접두사와 경로를 문자열로 적는 표다")?,
        Some(_) => return Err("[[root]] alias 는 접두사와 경로를 문자열로 적는 표다".to_owned()),
    };
    let written = |key: &str| match table.get(key) {
        None => RawText::Absent,
        Some(Value::String(value)) => RawText::Text(value.clone()),
        Some(_) => RawText::NotText,
    };
    Ok(RawRoot {
        keys: table.keys().cloned().collect(),
        path: text("path"),
        lang: text("lang"),
        alias,
        python: written("python"),
        framework: written("framework"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_read_as_written_without_judging_it() {
        let text = "contexts = [\"ordering\"]\nignore = []\ngenerated = \"one\"\n[[root]]\npath = \"src\"\nlang = \"python\"\npython = 3.10\nframework = \"next\"\nalias = { \"@/\" = \"\" }\n";
        let raw = parse(text).unwrap();
        assert_eq!(vec!["contexts", "generated", "ignore", "root"], raw.keys);
        assert_eq!(None, raw.generated);
        let root = raw.roots.first().unwrap();
        assert_eq!((Some("src"), Some("python")), (root.path.as_deref(), root.lang.as_deref()));
        assert_eq!(
            (RawText::NotText, RawText::Text("next".to_owned())),
            (root.python.clone(), root.framework.clone())
        );
        assert_eq!(vec![("@/".to_owned(), String::new())], root.alias);
    }

    /// 23차 리뷰 8번. 기대값은 Python 판이다(`read_text(encoding="utf-8-sig")` 가 하나만 떼고 tomllib 이 남은 것을 거절한다).
    #[test]
    fn a_byte_order_mark_left_after_reading_is_an_error() {
        assert!(table("\u{feff}contexts = []\n").is_err());
        assert!(parse("\u{feff}contexts = []\n").is_err());
        assert!(table("contexts = []\n").is_ok());
    }

    #[test]
    fn a_broken_file_says_what_is_wrong_in_one_line() {
        let message = parse("contexts = [\n").unwrap_err();
        assert!(!message.is_empty() && !message.contains('\n'), "{message}");
        assert!(parse("contexts = \"ordering\"\n").is_err());
        assert!(parse("root = 1\n").is_err());
    }
}
