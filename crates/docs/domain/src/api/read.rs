//! 명세를 읽는 길. 명세는 밖에서 온 JSON 이라 어느 자리에나 다른 타입이 있을 수 있다. 읽는 자리에서 확인하고, 읽지 않는 자리의 잘못은 따지지 않는다.
//!
//! 오류의 글은 Python 판이 낸 예외의 글이다.

use std::borrow::Cow;
use std::fmt;

use crate::json::{Json, Number, Object, quoted};

/// 명세로 문서를 만들 수 없다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecError {
    NotOpenApi3,
    /// `$ref` 가 돌거나 이 파일 밖을 가리킨다.
    Reference(String),
    /// 있어야 할 값이 없거나 타입이 다르다.
    Malformed(String),
}

impl fmt::Display for SpecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotOpenApi3 => f.write_str("OpenAPI 3 명세가 아니다"),
            Self::Reference(target) => write!(f, "명세의 참조 {target} 를 따라갈 수 없다"),
            Self::Malformed(reason) => write!(f, "명세를 읽을 수 없다({reason})"),
        }
    }
}

fn type_error(message: String) -> SpecError {
    SpecError::Malformed(format!("TypeError: {message}"))
}

fn missing(key: &str) -> SpecError {
    SpecError::Malformed(format!("KeyError: {key}"))
}

pub(super) fn no_attribute(value: &Json, name: &str) -> SpecError {
    SpecError::Malformed(format!("AttributeError: '{}' object has no attribute '{name}'", type_name(value)))
}

fn type_name(value: &Json) -> &'static str {
    match value {
        Json::Null => "NoneType",
        Json::Bool(_) => "bool",
        Json::Number(Number::Integer(_)) => "int",
        Json::Number(Number::Float(_)) => "float",
        Json::Text(_) => "str",
        Json::List(_) => "list",
        Json::Object(_) => "dict",
    }
}

/// 이름으로 값을 묻는 자리.
pub(super) fn object(value: &Json) -> Result<&Object, SpecError> {
    match value {
        Json::Object(object) => Ok(object),
        other => Err(no_attribute(other, "get")),
    }
}

/// 글이어야 하는 자리. `method` 는 Python 판이 그 글에 부르는 메서드다.
pub(super) fn text<'j>(value: &'j Json, method: &str) -> Result<&'j str, SpecError> {
    match value {
        Json::Text(text) => Ok(text),
        other => Err(no_attribute(other, method)),
    }
}

/// `node` 의 `key` 에 든 이름과 값의 쌍들. 비어 있거나 없으면 없는 것이다.
pub(super) fn entries<'j>(node: &'j Object, key: &str) -> Result<&'j [(String, Json)], SpecError> {
    node.filled(key).map_or(Ok(&[]), pairs)
}

pub(super) fn pairs(value: &Json) -> Result<&[(String, Json)], SpecError> {
    match value {
        Json::Object(object) => Ok(object.entries()),
        other => Err(no_attribute(other, "items")),
    }
}

/// `node` 의 `key` 에 든 목록. 비어 있거나 없으면 없는 것이다.
pub(super) fn items<'j>(node: &'j Object, key: &str) -> Result<Vec<Cow<'j, Json>>, SpecError> {
    node.filled(key).map_or(Ok(Vec::new()), each)
}

/// Python 의 `for`. 글은 글자마다, 객체는 이름마다 돈다.
pub(super) fn each(value: &Json) -> Result<Vec<Cow<'_, Json>>, SpecError> {
    let text = |text: String| Cow::Owned(Json::Text(text));
    match value {
        Json::List(items) => Ok(items.iter().map(Cow::Borrowed).collect()),
        Json::Text(value) => Ok(value.chars().map(|c| text(c.to_string())).collect()),
        Json::Object(object) => Ok(object.entries().iter().map(|(name, _)| text(name.clone())).collect()),
        other => Err(type_error(format!("'{}' object is not iterable", type_name(other)))),
    }
}

/// Python 의 `name in value`.
pub(super) fn contains(value: &Json, name: &str) -> Result<bool, SpecError> {
    match value {
        Json::List(items) => Ok(items.iter().any(|item| matches!(item, Json::Text(text) if text == name))),
        Json::Text(text) => Ok(text.contains(name)),
        Json::Object(object) => Ok(object.get(name).is_some()),
        other => Err(type_error(format!(
            "argument of type '{}' is not a container or iterable",
            type_name(other)
        ))),
    }
}

/// Python 의 `value[key]`.
pub(super) fn at<'j>(value: &'j Json, key: &str) -> Result<&'j Json, SpecError> {
    match value {
        Json::Object(object) => object.get(key).ok_or_else(|| missing(&quoted(key))),
        Json::Text(_) => Err(type_error("string indices must be integers, not 'str'".to_owned())),
        Json::List(_) => Err(type_error("list indices must be integers or slices, not str".to_owned())),
        other => Err(type_error(format!("'{}' object is not subscriptable", type_name(other)))),
    }
}

/// Python 의 `value[0]`. 부르는 쪽이 비어 있지 않은 값을 준다.
pub(super) fn first(value: &Json) -> Result<Json, SpecError> {
    let found = match value {
        Json::List(items) => items.first().cloned(),
        Json::Text(text) => text.chars().next().map(|c| Json::Text(c.to_string())),
        Json::Object(_) => None,
        other => return Err(type_error(format!("'{}' object is not subscriptable", type_name(other)))),
    };
    found.ok_or_else(|| missing("0"))
}

/// 묶는 기준으로 쓰는 값. 목록과 객체는 기준이 되지 못한다. `holder` 는 Python 판이 기준으로 쓰는 값의 타입이고, 비어 있으면 이 값 자신이다.
pub(super) fn key<'j>(value: &'j Json, holder: &str) -> Result<&'j Json, SpecError> {
    if !matches!(value, Json::List(_) | Json::Object(_)) {
        return Ok(value);
    }
    let own = type_name(value);
    let holder = if holder.is_empty() { own } else { holder };
    Err(type_error(format!(
        "cannot use '{holder}' as a dict key (unhashable type: '{own}')"
    )))
}

/// 이어 붙일 글. `place` 는 이어 붙이는 조각 가운데 몇째인가다.
pub(super) fn piece(value: &Json, place: usize) -> Result<&str, SpecError> {
    match value {
        Json::Text(text) => Ok(text),
        other => Err(type_error(format!(
            "sequence item {place}: expected str instance, {} found",
            type_name(other)
        ))),
    }
}
