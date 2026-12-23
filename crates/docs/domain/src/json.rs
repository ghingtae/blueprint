//! JSON 값과, 그 값을 글에 넣을 때의 표기. 표기는 Python 의 `str` 과 `json.dumps(ensure_ascii=False)` 다.

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(Number),
    Text(String),
    List(Vec<Json>),
    Object(Object),
}

/// 정수는 크기에 한도가 없어 적힌 글로 둔다.
#[derive(Debug, Clone, PartialEq)]
pub enum Number {
    Integer(String),
    Float(f64),
}

/// 키는 적힌 순서다. 같은 키가 두 번 나오지 않는다.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Object(Vec<(String, Json)>);

impl FromIterator<(String, Json)> for Object {
    /// 키가 겹치면 자리는 처음 것, 값은 나중 것이다.
    fn from_iter<I: IntoIterator<Item = (String, Json)>>(entries: I) -> Self {
        let mut out: Vec<(String, Json)> = Vec::new();
        let mut places = std::collections::HashMap::new();
        for (key, value) in entries {
            let place = *places.entry(key.clone()).or_insert(out.len());
            match out.get_mut(place) {
                Some(slot) => slot.1 = value,
                None => out.push((key, value)),
            }
        }
        Self(out)
    }
}

impl Object {
    pub(crate) fn entries(&self) -> &[(String, Json)] {
        &self.0
    }

    pub(crate) fn get(&self, key: &str) -> Option<&Json> {
        self.0.iter().find(|(name, _)| name == key).map(|(_, value)| value)
    }

    /// 있고 비어 있지 않은 값.
    pub(crate) fn filled(&self, key: &str) -> Option<&Json> {
        self.get(key).filter(|value| value.is_filled())
    }
}

impl Number {
    /// JSON 에 적힌 수.
    pub fn from_literal(literal: &str) -> Option<Self> {
        if literal.contains(['.', 'e', 'E']) {
            return literal.parse().ok().map(Self::Float);
        }
        Some(Self::Integer(if literal == "-0" { "0" } else { literal }.to_owned()))
    }

    /// 소수점 아래가 없는 소수를 정수로 바꾼다. 3.0 의 도구는 `minLength` 를 `1.0` 으로도 적는다.
    fn whole(&self) -> Self {
        match self {
            Self::Float(value) if value.fract() == 0.0 => Self::Integer(if *value == 0.0 { "0".to_owned() } else { format!("{value:.0}") }),
            other => other.clone(),
        }
    }

    /// 무한대의 표기가 `str` 과 `json.dumps` 에서 다르다.
    fn write(&self, out: &mut String, infinity: &str) {
        match self {
            Self::Integer(digits) => out.push_str(digits),
            Self::Float(value) if value.is_infinite() => {
                out.push_str(if *value < 0.0 { "-" } else { "" });
                out.push_str(infinity);
            }
            Self::Float(value) => out.push_str(&float(*value)),
        }
    }
}

/// Python 의 `repr(float)`. 자릿수는 Rust 와 같고(가장 짧은 것) 지수 표기로 넘어가는 자리와 지수의 꼴이 다르다.
fn float(value: f64) -> String {
    let scientific = shortest(value);
    let Some((digits, Ok(exponent))) = scientific
        .split_once('e')
        .map(|(digits, exponent)| (digits, exponent.parse::<i32>()))
    else {
        return scientific;
    };
    if !(-4..16).contains(&exponent) {
        let sign = if exponent < 0 { '-' } else { '+' };
        return format!("{digits}e{sign}{:02}", exponent.abs());
    }
    let decimals = digits.split_once('.').map_or(0, |(_, decimals)| decimals.len());
    let places = usize::try_from(exponent).map_or_else(|_| decimals + exponent.unsigned_abs() as usize, |up| decimals.saturating_sub(up));
    // 소수는 정수처럼 보이지 않게 적는다.
    format!("{value:.*}", places.max(1))
}

/// 되읽으면 같은 수가 되는 가장 짧은 지수 표기. 같은 길이의 두 글이 똑같이 가까우면 Rust 는 큰 쪽을, Python 은 끝자리가 짝수인 쪽을 고른다.
fn shortest(value: f64) -> String {
    let found = format!("{value:e}");
    let digits = found.split('e').next().unwrap_or_default();
    let decimals = digits.split_once('.').map_or(0, |(_, decimals)| decimals.len());
    let even = format!("{value:.decimals$e}");
    if even.parse() == Ok(value) { even } else { found }
}

impl Json {
    /// Python 이 참으로 보는 값인가.
    pub(crate) fn is_filled(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Bool(value) => *value,
            Self::Number(Number::Integer(digits)) => digits != "0",
            Self::Number(Number::Float(value)) => *value != 0.0,
            Self::Text(text) => !text.is_empty(),
            Self::List(items) => !items.is_empty(),
            Self::Object(object) => !object.0.is_empty(),
        }
    }

    /// 수이면 [`Number::whole`], 아니면 그대로.
    pub(crate) fn whole(&self) -> Self {
        match self {
            Self::Number(number) => Self::Number(number.whole()),
            other => other.clone(),
        }
    }

    /// `str(value)`.
    pub(crate) fn shown(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            other => {
                let mut out = String::new();
                other.write(&mut out, &PYTHON);
                out
            }
        }
    }

    /// `json.dumps(value, ensure_ascii=False)`.
    pub(crate) fn dumped(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, &DUMPS);
        out
    }

    fn write(&self, out: &mut String, style: &Style) {
        match self {
            Self::Null => out.push_str(style.null),
            Self::Bool(value) => out.push_str(if *value { style.yes } else { style.no }),
            Self::Number(number) => number.write(out, style.infinity),
            Self::Text(text) => (style.quote)(out, text),
            Self::List(items) => {
                out.push('[');
                for (at, item) in items.iter().enumerate() {
                    out.push_str(if at == 0 { "" } else { ", " });
                    item.write(out, style);
                }
                out.push(']');
            }
            Self::Object(object) => {
                out.push('{');
                for (at, (key, value)) in object.0.iter().enumerate() {
                    out.push_str(if at == 0 { "" } else { ", " });
                    (style.quote)(out, key);
                    out.push_str(": ");
                    value.write(out, style);
                }
                out.push('}');
            }
        }
    }
}

struct Style {
    null: &'static str,
    yes: &'static str,
    no: &'static str,
    infinity: &'static str,
    quote: fn(&mut String, &str),
}

const PYTHON: Style = Style {
    null: "None",
    yes: "True",
    no: "False",
    infinity: "inf",
    quote: |out, text| out.push_str(&quoted(text)),
};

const DUMPS: Style = Style {
    null: "null",
    yes: "true",
    no: "false",
    infinity: "Infinity",
    quote: dumped_text,
};

/// Python 의 `repr(str)`.
pub(crate) fn quoted(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') { '"' } else { '\'' };
    let mut out = String::from(quote);
    for c in text.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\\' => out.push_str("\\\\"),
            _ if c == quote => out.extend(['\\', c]),
            _ if u32::from(c) < 0x100 && c.is_control() => push_hex(&mut out, "\\x", 2, c),
            _ => out.push(c),
        }
    }
    out.push(quote);
    out
}

fn dumped_text(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            _ if c < ' ' => push_hex(out, "\\u", 4, c),
            _ => out.push(c),
        }
    }
    out.push('"');
}

fn push_hex(out: &mut String, head: &str, width: usize, c: char) {
    out.push_str(&format!("{head}{:0width$x}", u32::from(c)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(literal: &str) -> Json {
        Json::Number(Number::from_literal(literal).unwrap())
    }

    /// 기대값은 CPython 3.15 의 `str(json.loads(x))` 다.
    #[test]
    fn numbers_read_as_python_writes_them() {
        for (literal, shown) in [
            ("-0", "0"),
            ("123456789012345678901234567890", "123456789012345678901234567890"),
            ("1.0", "1.0"),
            ("-0.0", "-0.0"),
            ("0.0001", "0.0001"),
            ("0.00001", "1e-05"),
            ("1.5E-7", "1.5e-07"),
            ("1e15", "1000000000000000.0"),
            ("1e16", "1e+16"),
            ("123456789012345678.0", "1.2345678901234568e+17"),
            ("1608882928643910.25", "1608882928643910.2"),
            ("5e-324", "5e-324"),
            ("1e999", "inf"),
        ] {
            assert_eq!(shown, number(literal).shown(), "{literal}");
        }
        assert_eq!("-Infinity", number("-1e999").dumped());
    }

    #[test]
    fn a_whole_float_is_shown_as_an_integer_with_every_digit() {
        assert_eq!("0", number("-0.0").whole().shown());
        assert_eq!("99999999999999991611392", number("1e23").whole().shown());
        assert_eq!("0.5", number("0.5").whole().shown());
        assert_eq!("inf", number("1e999").whole().shown());
    }

    #[test]
    fn nested_values_are_spaced_and_quoted_like_python() {
        let text = |t: &str| Json::Text(t.to_owned());
        let object: Object = [
            ("a".to_owned(), Json::Null),
            ("b".to_owned(), text("it's")),
            ("a".to_owned(), Json::Bool(true)),
        ]
        .into_iter()
        .collect();
        let value = Json::List(vec![Json::Object(object), text("\"\u{1}\u{7f}가\n")]);
        assert_eq!("[{\"a\": true, \"b\": \"it's\"}, \"\\\"\\u0001\u{7f}가\\n\"]", value.dumped());
        assert_eq!("[{'a': True, 'b': \"it's\"}, '\"\\x01\\x7f가\\n']", value.shown());
    }
}
