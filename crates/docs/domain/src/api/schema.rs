//! 스키마 하나를 글로 옮긴다. 타입, 조건, 필드다.

use super::read::{SpecError, contains, each, entries, items, piece, text};
use super::{Api, code_of, distinct};
use crate::json::{Json, Object};
use crate::text::{cell, code};

const ANY: &str = "아무 값";
const OR: &str = " 또는 ";
const AND: &str = " 그리고 ";

/// 필드, 타입, 필수, 조건, 설명.
pub(super) type FieldRow = [String; 5];

impl Api<'_> {
    /// 3.1 은 스키마 자리에 참과 거짓도 적는다. 객체가 아닌 스키마는 아무 값이다.
    pub(super) fn type_of(&self, schema: &Json) -> Result<String, SpecError> {
        let Json::Object(schema) = schema else {
            return Ok(ANY.to_owned());
        };
        if let Some(target) = schema.get("$ref") {
            let target = text(target, "rsplit")?;
            let name = target.rsplit('/').next().unwrap_or_default();
            return Ok(match self.anchors.get(name) {
                Some(anchor) => format!("[{}](dtos.md#{anchor})", cell(name)),
                None => code(target),
            });
        }
        if let Some(value) = schema.get("const") {
            return Ok(code_of(value));
        }
        if let Some(values) = schema.get("enum") {
            return Ok(each(values)?.iter().map(|value| code_of(value)).collect::<Vec<_>>().join(", "));
        }
        let nullable = schema.filled("nullable").is_some();
        for (key, word) in [("oneOf", OR), ("anyOf", OR), ("allOf", AND)] {
            if let Some(parts) = schema.filled(key) {
                let shapes = each(parts)?.iter().map(|part| self.type_of(part)).collect::<Result<_, _>>()?;
                return Ok(distinct(shapes).join(word) + if nullable { " 또는 null" } else { "" });
            }
        }
        let mut kinds: Vec<&Json> = match schema.get("type") {
            Some(Json::List(kinds)) => kinds.iter().collect(),
            Some(kind) => vec![kind],
            None => vec![&Json::Null],
        };
        let null = Json::Text("null".to_owned());
        if nullable {
            kinds.push(&null);
        }
        let shown = kinds.into_iter().enumerate().map(|(place, kind)| self.kind(schema, kind, place));
        Ok(shown.collect::<Result<Vec<_>, _>>()?.join(OR))
    }

    fn kind(&self, schema: &Object, kind: &Json, place: usize) -> Result<String, SpecError> {
        let name = match kind {
            Json::Null => None,
            Json::Text(name) => Some(name.as_str()),
            // 타입 자리에 글이 아닌 것이 있다. 꼴을 덧붙일 때는 그대로 적히고, 아니면 이어 붙이지 못한다.
            other => return with_format(schema, &other.shown()).map_or_else(|| piece(other, place).map(str::to_owned), Ok),
        };
        if name == Some("array") {
            if let Some(parts) = schema.filled("prefixItems") {
                let shapes = each(parts)?.iter().map(|part| self.type_of(part)).collect::<Result<Vec<_>, _>>()?;
                return Ok(format!("[{}] 순서", shapes.join(", ")));
            }
            let item = schema.get("items").map_or(Ok(ANY.to_owned()), |item| self.type_of(item))?;
            let several = [OR, AND, ", "].iter().any(|word| item.contains(word));
            return Ok(if several {
                format!("({item}) 목록")
            } else {
                format!("{item} 목록")
            });
        }
        let extra = schema.get("additionalProperties");
        if name == Some("object") || (name.is_none() && (schema.get("properties").is_some() || extra.is_some())) {
            return match extra {
                Some(extra @ Json::Object(_)) if extra.is_filled() => Ok(format!("객체(값은 {})", self.type_of(extra)?)),
                _ => Ok("객체".to_owned()),
            };
        }
        let Some(name) = name else {
            return Ok(ANY.to_owned());
        };
        let formatted = if name == "null" { None } else { with_format(schema, name) };
        Ok(formatted.unwrap_or_else(|| name.to_owned()))
    }

    pub(super) fn limits(&self, schema: &Json) -> Result<String, SpecError> {
        let Json::Object(schema) = schema else {
            return Ok(String::new());
        };
        let mut out = Vec::new();
        // 3.0 은 초과와 미만을 참, 거짓으로 적고 3.1 은 값으로 적는다.
        let strict = |key: &str| schema.get(key) == Some(&Json::Bool(true));
        let over = if strict("exclusiveMinimum") { " 초과" } else { " 이상" };
        let under = if strict("exclusiveMaximum") { " 미만" } else { " 이하" };
        for (key, words) in [
            ("minLength", "자 이상"),
            ("maxLength", "자 이하"),
            ("minimum", over),
            ("maximum", under),
            ("multipleOf", "의 배수"),
            ("minItems", "개 이상"),
            ("maxItems", "개 이하"),
        ] {
            out.extend(schema.get(key).map(|value| value.whole().shown() + words));
        }
        for (key, words) in [("exclusiveMinimum", " 초과"), ("exclusiveMaximum", " 미만")] {
            let value = schema.get(key).filter(|value| !matches!(value, Json::Bool(_)));
            out.extend(value.map(|value| value.whole().shown() + words));
        }
        if schema.filled("uniqueItems").is_some() {
            out.push("겹치지 않음".to_owned());
        }
        out.extend(schema.get("pattern").map(|pattern| format!("꼴 {}", code_of(pattern))));
        let default = schema.get("default").filter(|value| **value != Json::Null);
        out.extend(default.map(|value| format!("기본값 {}", code_of(value))));
        if let Some(item) = schema.get("items") {
            out.extend(self.own_limits(item)?.map(|limits| format!("항목은 {limits}")));
        }
        for key in ["anyOf", "oneOf", "allOf"] {
            for part in items(schema, key)? {
                out.extend(self.own_limits(&part)?);
            }
        }
        Ok(out.join(", "))
    }

    /// 이름 있는 타입의 조건은 그 타입의 자리에 적는다.
    fn own_limits(&self, schema: &Json) -> Result<Option<String>, SpecError> {
        if matches!(schema, Json::Object(object) if object.get("$ref").is_some()) {
            return Ok(None);
        }
        Ok(Some(self.limits(schema)?).filter(|limits| !limits.is_empty()))
    }

    /// 이름 없는 객체는 안쪽 필드까지 펼친다. 이름 있는 것은 링크로 잇고 들어가지 않는다.
    ///
    /// 여러 모양 가운데 하나면 (1), (2) 로 나눠 적는다. 합치면 모두 있어야 하는 것처럼 읽힌다.
    pub(super) fn fields(&self, schema: &Json, prefix: &str) -> Result<Vec<FieldRow>, SpecError> {
        let Json::Object(schema) = schema else {
            return Ok(Vec::new());
        };
        if schema.get("$ref").is_some() {
            return Ok(Vec::new());
        }
        let mut rows = Vec::new();
        for (name, value) in entries(schema, "properties")? {
            rows.push(self.field(schema, prefix, name, value)?);
            rows.extend(self.fields(value, &format!("{prefix}{name}."))?);
        }
        let outer = prefix.trim_end_matches('.');
        if let Some(item) = schema.get("items") {
            rows.extend(self.fields(item, &format!("{outer}[]."))?);
        }
        if let Some(extra) = schema.get("additionalProperties") {
            rows.extend(self.fields(extra, &format!("{outer}{{이름}}."))?);
        }
        for part in items(schema, "allOf")? {
            rows.extend(self.fields(&part, prefix)?);
        }
        let null: Object = [("type".to_owned(), Json::Text("null".to_owned()))].into_iter().collect();
        let null = Json::Object(null);
        for key in ["anyOf", "oneOf"] {
            let shapes: Vec<_> = items(schema, key)?.into_iter().filter(|shape| **shape != null).collect();
            if let [only] = shapes.as_slice() {
                rows.extend(self.fields(only, prefix)?);
                continue;
            }
            let mut split = Vec::new();
            for (at, shape) in shapes.iter().enumerate() {
                let name = format!("{outer}({})", at + 1);
                let found = self.fields(shape, &format!("{name}."))?;
                split.push((name, shape, found));
            }
            if split.iter().all(|(_, _, found)| found.is_empty()) {
                continue;
            }
            for (name, shape, found) in split {
                let about = match shape.as_ref() {
                    Json::Object(shape) => shape.filled("description").map(Json::shown).unwrap_or_default(),
                    _ => String::new(),
                };
                rows.push([
                    code(&name),
                    self.type_of(shape)?,
                    String::new(),
                    self.limits(shape)?,
                    cell(&format!("가운데 하나. {about}")),
                ]);
                rows.extend(found);
            }
        }
        Ok(rows)
    }

    fn field(&self, owner: &Object, prefix: &str, name: &str, value: &Json) -> Result<FieldRow, SpecError> {
        let mut notes = Vec::new();
        if let Json::Object(about) = value {
            let marks = [
                ("deprecated", "쓰지 않는다."),
                ("readOnly", "응답에만 있다."),
                ("writeOnly", "요청에만 있다."),
            ];
            notes.extend(
                marks
                    .into_iter()
                    .filter(|(key, _)| about.filled(key).is_some())
                    .map(|(_, words)| words),
            );
            if let Some(description) = about.filled("description") {
                notes.push(piece(description, notes.len())?);
            }
        }
        let shown = self.type_of(value)?;
        let required = owner.filled("required").map_or(Ok(false), |required| contains(required, name))?;
        Ok([
            code(&format!("{prefix}{name}")),
            shown,
            if required { "예" } else { "" }.to_owned(),
            self.limits(value)?,
            cell(&notes.join(" ")),
        ])
    }
}

fn with_format(schema: &Object, name: &str) -> Option<String> {
    schema.filled("format").map(|format| format!("{name}({})", cell(&format.shown())))
}
