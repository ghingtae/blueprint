//! 새 버전 알림의 adapter/inbound. SessionStart 훅 둘의 결과를 stdout, stderr, 종료 코드로 옮긴다. 이벤트(stdin)는 쓰지 않는다.

use std::io::Write;
use std::path::Path;
use std::time::SystemTime;

use update_application::Updates;
use update_application::port::RecordError;
use update_domain::Update;

/// 두 훅은 어떤 실패에도 세션을 막지 않는다.
pub const DONE: u8 = 0;

const GUIDE: &str = "https://ghingtae.github.io/blueprint-book/harness/install/";

pub fn notice(updates: &Updates<'_>, out: &mut dyn Write) -> u8 {
    if let Some(update) = updates.notice() {
        // 알리지 못한 것 때문에 세션을 실패시키지 않는다.
        drop(writeln!(out, "{{\"systemMessage\": {}}}", ascii_json(&message(&update))));
    }
    DONE
}

pub fn refresh(updates: &Updates<'_>, now: SystemTime, err: &mut dyn Write) -> u8 {
    if let Err(e) = updates.refresh(now) {
        drop(writeln!(err, "bcode: 새 버전을 확인한 결과를 적지 못했다: {}", os_error(&e)));
    }
    DONE
}

fn message(update: &Update) -> String {
    format!(
        "bcode 새 버전 {} 이 있습니다(지금 {}). 터미널에서 claude plugin marketplace update blueprint 를 실행한 뒤 claude plugin update bcode@blueprint 를 실행하세요. 그래도 그대로면 {GUIDE} 의 업데이트 절을 봅니다.",
        update.newer().text(),
        update.current().text(),
    )
}

/// Python 의 `json.dumps` 처럼 ASCII 만으로 적는다.
fn ascii_json(text: &str) -> String {
    let mut out = String::from("\"");
    for unit in text.encode_utf16() {
        match char::from_u32(u32::from(unit)) {
            Some('"') => out.push_str("\\\""),
            Some('\\') => out.push_str("\\\\"),
            Some('\n') => out.push_str("\\n"),
            Some('\r') => out.push_str("\\r"),
            Some('\t') => out.push_str("\\t"),
            Some(c @ ' '..='~') => out.push(c),
            _ => out.push_str(&format!("\\u{unit:04x}")),
        }
    }
    out.push('"');
    out
}

/// Python 의 `str(OSError)`: `[Errno 17] File exists: '/path'`.
fn os_error(error: &RecordError) -> String {
    let path = quoted(&error.path);
    let text = error.source.to_string();
    match error.source.raw_os_error() {
        Some(code) => {
            let reason = text.strip_suffix(&format!(" (os error {code})")).unwrap_or(&text);
            format!("[Errno {code}] {reason}: {path}")
        }
        None => format!("{text}: {path}"),
    }
}

/// Python 의 `repr(str)`. UTF-8 이 아닌 바이트는 Python 이 경로를 읽는 방식(surrogateescape)대로 적는다.
fn quoted(path: &Path) -> String {
    let bytes = path.as_os_str().as_encoded_bytes();
    let quote = if bytes.contains(&b'\'') && !bytes.contains(&b'"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(quote);
    for chunk in bytes.utf8_chunks() {
        for c in chunk.valid().chars() {
            match c {
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if c == quote => out.extend(['\\', c]),
                c if c.is_control() => out.push_str(&format!("\\x{:02x}", u32::from(c))),
                c => out.push(c),
            }
        }
        for byte in chunk.invalid() {
            out.push_str(&format!("\\udc{byte:02x}"));
        }
    }
    out.push(quote);
    out
}
