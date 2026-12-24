//! 만들 파일의 글.

use std::fmt::Write as _;

use core_types::Lang;

use crate::NewService;

/// 언어별 빌드, 테스트 명령.
const fn commands(lang: Lang) -> (&'static str, &'static str) {
    match lang {
        Lang::Rust => ("cargo build --workspace", "cargo test --workspace"),
        Lang::Python => ("python -m build", "python -m pytest"),
        Lang::TypeScript => ("npm run build", "npm test"),
        Lang::Java | Lang::Kotlin => ("./gradlew assemble", "./gradlew test"),
        Lang::Swift => ("swift build", "swift test"),
    }
}

/// JSON 문자열. TOML 의 기본 문자열과 이스케이프가 같다. `ascii_only` 면 ASCII 밖의 글자를 `\uXXXX` 로 적는다.
fn quoted(text: &str, ascii_only: bool) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if u32::from(c) < 0x20 || (ascii_only && u32::from(c) > 0x7e) => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    // String 에 쓰는 일은 실패하지 않는다.
                    if write!(out, "\\u{unit:04x}").is_err() {
                        break;
                    }
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn list(items: impl Iterator<Item = impl AsRef<str>>) -> String {
    let quoted: Vec<String> = items.map(|item| quoted(item.as_ref(), false)).collect();
    format!("[{}]", quoted.join(", "))
}

pub(crate) fn config(service: &NewService) -> String {
    let mut lines = vec![format!("contexts = {}", list(service.contexts.iter().map(|(name, _)| name)))];
    if !service.generated.is_empty() {
        lines.push(format!("generated = {}", list(service.generated.iter())));
    }
    lines.extend([
        String::new(),
        "[[root]]".to_owned(),
        format!("path = \"{}\"", service.root),
        format!("lang = \"{}\"", service.lang.name()),
    ]);
    for (key, value) in [("framework", &service.framework), ("python", &service.python)] {
        if let Some(value) = value {
            lines.push(format!("{key} = {}", quoted(value, false)));
        }
    }
    if !service.alias.is_empty() {
        let pairs: Vec<String> = service
            .alias
            .iter()
            .map(|(prefix, target)| format!("{} = {}", quoted(prefix, true), quoted(target, true)))
            .collect();
        lines.push(format!("alias = {{ {} }}", pairs.join(", ")));
    }
    lines.join("\n") + "\n"
}

/// 레포의 CLAUDE.md. `folder_names` 는 템플릿의 `## 폴더 이름` 절이다.
pub(crate) fn guide(service: &NewService, folder_names: &str) -> String {
    let (build, test) = commands(service.lang);
    let contexts: Vec<String> = service
        .contexts
        .iter()
        .map(|(name, what)| {
            if what.is_empty() {
                format!("- `{name}`")
            } else {
                format!("- `{name}`: {what}")
            }
        })
        .collect();
    format!(
        "# {name}

{summary}

이 레포는 팀 공통 아키텍처를 쓴다. 코드를 만들거나 고치는 일은 bcode 의 mode 스킬로 시작한다.
규칙은 서비스 크기와 관계없이 같고, 예외를 두지 않는다.

## 컨텍스트

소스 루트는 `{root}` 다. 컨텍스트를 더하면 `archcheck.toml` 에도 더한다.

{contexts}

{folder_names}

## 명령

- 빌드: `{build}`
- 테스트: `{test}`
- 구조 검사: `<blueprint>/bin/bcode check`
",
        name = service.name,
        summary = service.summary,
        root = service.root,
        contexts = contexts.join("\n"),
    )
}

#[cfg(test)]
mod tests {
    use super::quoted;

    /// 기대값은 Python 의 `json.dumps(s, ensure_ascii=...)` 가 같은 입력에 내는 글이다.
    #[test]
    fn strings_are_quoted_the_way_json_dumps_does() {
        assert_eq!(r#""a\"b\\c\n\t\u0001""#, quoted("a\"b\\c\n\t\u{1}", false));
        assert_eq!("\"주문\u{7f}\"", quoted("주문\u{7f}", false));
        let escaped = ["uc8fc", "ubb38", "u007f", "ud83d", "ude00"]
            .map(|unit| format!("{}{unit}", '\\'))
            .concat();
        assert_eq!(format!("\"{escaped}@/\""), quoted("주문\u{7f}😀@/", true));
    }
}
