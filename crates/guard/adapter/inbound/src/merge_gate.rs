//! `bcode hook merge-gate`. PreToolUse 훅. 물을 때만 stdout 에 JSON 한 줄을 쓰고 언제나 0 으로 끝난다.

use std::io::{self, Write};
use std::path::Path;

use guard_application::MergeGate;
use serde_json::Value;

/// Python 판의 출력과 바이트까지 같다.
const ASK: &str = concat!(
    r#"{"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "ask", "permissionDecisionReason": ""#,
    "PR 을 확인한 기록을 보지 않고 바로 합치려 한다. 실행해서 확인한 기록과 통과한 독립 리뷰가 있으면 ",
    "bcode 의 scripts/evidence.sh merge 로 합치고, 그때는 묻지 않는다. 그대로 합칠지는 사람이 정한다.",
    r#""}}"#,
);

/// `event` 가 오류면 stdin 을 읽지 못한 것이다.
pub fn merge_gate(event: io::Result<Vec<u8>>, gate: &MergeGate<'_>, out: &mut dyn Write) -> u8 {
    if event.map_or(true, |event| asks(&event, gate)) {
        // 쓰지 못하면 알릴 길이 없다. 0 이 아닌 값은 훅의 약속에 없다.
        drop(writeln!(out, "{ASK}"));
    }
    0
}

fn asks(event: &[u8], gate: &MergeGate<'_>) -> bool {
    // `gh` 라는 글자가 없는 이벤트는 읽지도 않는다(evidence.sh 의 gate 가 하던 거르기).
    if !event.windows(2).any(|pair| pair == b"gh") {
        return false;
    }
    let Ok(event) = serde_json::from_slice::<Value>(event) else {
        return true;
    };
    let Some(command) = event.pointer("/tool_input/command").and_then(Value::as_str) else {
        return true;
    };
    // Python 의 `event.get("cwd") or "."`. 거짓인 값은 지금 폴더이고, 그 밖의 글이 아닌 값은 읽지 못한 것이다.
    let cwd = match event.get("cwd") {
        None | Some(Value::Null | Value::Bool(false)) => Some("."),
        Some(Value::String(text)) => Some(if text.is_empty() { "." } else { text }),
        Some(Value::Number(number)) => (number.as_f64() == Some(0.0)).then_some("."),
        Some(Value::Array(items)) => items.is_empty().then_some("."),
        Some(Value::Object(fields)) => fields.is_empty().then_some("."),
        Some(Value::Bool(true)) => None,
    };
    gate.asks(command, cwd.map(Path::new))
}
