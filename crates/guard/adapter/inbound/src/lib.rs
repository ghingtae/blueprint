//! 도구 호출 전 보호 판정(A09, A10)의 adapter/inbound. 바깥이 먼저 부르는 쪽. PreToolUse 훅 이벤트 JSON 을 유스케이스 입력으로 옮기고, 결과를 stderr 와 종료 코드로 옮긴다.

use std::io::{self, Write};
use std::path::PathBuf;

use core_platform::RawPath;
use guard_application::{Guard, Request};
use guard_domain::{Access, Dialect};
use serde_json::Value;

/// `bcode hook guard` 의 종료 코드. Claude Code 는 2 를 "이 도구 호출을 막는다"로 읽는다.
pub const ALLOWED: u8 = 0;
pub const BLOCKED: u8 = 2;

/// 판정하지 못한 호출은 막는다. 통과시키면 보호가 조용히 사라진다.
const CANNOT_JUDGE: &str = "보호 파일을 판정할 수 없어 이 도구 호출을 막는다.";

/// stdin 으로 받은 PreToolUse 이벤트를 판정한다.
pub fn guard(event: &[u8], guard: &Guard<'_>, err: &mut dyn Write) -> io::Result<u8> {
    let request = match request_of(event) {
        Ok(Some(request)) => request,
        Ok(None) => return Ok(ALLOWED),
        Err(e) => {
            writeln!(err, "bcode: 훅 이벤트를 읽지 못했다({e}). {CANNOT_JUDGE}")?;
            return Ok(BLOCKED);
        }
    };
    let hits = match guard.judge(&request) {
        Ok(hits) => hits,
        Err(e) => {
            writeln!(err, "bcode: {e}. {CANNOT_JUDGE}")?;
            return Ok(BLOCKED);
        }
    };
    for hit in &hits {
        writeln!(err, "{hit}")?;
    }
    Ok(if hits.is_empty() { ALLOWED } else { BLOCKED })
}

/// 판정할 것이 없는 호출(경로도 명령도 없는 도구)은 `None` 이다.
fn request_of(event: &[u8]) -> Result<Option<Request>, String> {
    let event: Value = serde_json::from_slice(event).map_err(|e| e.to_string())?;
    let input = event.get("tool_input").unwrap_or(&Value::Null);
    let dialect = match event.get("tool_name").and_then(Value::as_str) {
        Some("Bash") => Some(Dialect::Posix),
        Some("PowerShell") => Some(Dialect::PowerShell),
        _ => None,
    };
    if let Some(dialect) = dialect {
        let command = text_of(input, "command")?.unwrap_or_default();
        return Ok(Some(Request::Shell { dialect, command }));
    }
    for key in ["file_path", "notebook_path", "path"] {
        if let Some(path) = text_of(input, key)? {
            let cwd = text_of(&event, "cwd")?.unwrap_or_else(|| ".".to_owned());
            let access = Access::of_tool(event.get("tool_name").and_then(Value::as_str).unwrap_or_default());
            return Ok(Some(Request::File {
                access,
                path: RawPath::new(PathBuf::from(cwd).join(path)),
            }));
        }
    }
    Ok(None)
}

/// 없거나 빈 값은 `None`. 글이 아닌 값은 오류다(무엇을 가리키는지 알 수 없다).
fn text_of(object: &Value, key: &str) -> Result<Option<String>, String> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.is_empty() => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("{key} 가 글이 아니다")),
    }
}
