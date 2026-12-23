//! JSON 글을 domain 의 값으로 읽는다. 키의 순서와 정수의 자릿수를 지킨다(serde_json 의 preserve_order, arbitrary_precision).

use docs_domain::{Json, Number};
use serde_json::Value;

pub(crate) fn parse(text: &str) -> Result<Json, String> {
    let value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    convert(value)
}

fn convert(value: Value) -> Result<Json, String> {
    Ok(match value {
        Value::Null => Json::Null,
        Value::Bool(value) => Json::Bool(value),
        Value::Number(number) => {
            let literal = number.to_string();
            Json::Number(Number::from_literal(&literal).ok_or_else(|| format!("읽을 수 없는 수다: {literal}"))?)
        }
        Value::String(text) => Json::Text(text),
        Value::Array(items) => Json::List(items.into_iter().map(convert).collect::<Result<_, _>>()?),
        Value::Object(entries) => {
            let entries = entries.into_iter().map(|(key, value)| Ok((key, convert(value)?)));
            Json::Object(entries.collect::<Result<_, String>>()?)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_and_digits_are_kept_and_the_last_of_a_repeated_key_wins() {
        let number = |literal: &str| Json::Number(Number::from_literal(literal).unwrap());
        let parsed = parse("{\"b\": 123456789012345678901234567890, \"a\": -0, \"c\": 1e999, \"b\": 2.50}").unwrap();
        let expected = [("b", number("2.5")), ("a", number("0")), ("c", number("1e999"))];
        assert_eq!(
            Json::Object(expected.map(|(key, value)| (key.to_owned(), value)).into_iter().collect()),
            parsed
        );
        assert_eq!(
            number("123456789012345678901234567890"),
            parse("123456789012345678901234567890").unwrap()
        );
        assert!(parse("{").is_err());
        assert!(parse("NaN").is_err());
    }
}
