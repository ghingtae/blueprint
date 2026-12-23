//! 도구 호출 전 보호 판정(A09, A10, A13)의 infrastructure. outbound 의 구현을 application 의 포트에 꽂고 inbound 에 넘긴다. 업무 판단을 두지 않는다.

use std::ffi::OsString;
use std::io::{self, Read};

use guard_application::{Guard, MergeGate};
use guard_outbound::{DiskFolders, ReportFile, TomlGenerated, UnicodeWords};

/// `bcode hook guard` 를 돌리고 종료 코드를 돌려준다. `event` 는 stdin 으로 받은 훅 이벤트다.
/// stdout 이나 stderr 에 쓰지 못해도 막는다. 판정 결과를 알리지 못한 호출을 통과시키지 않는다.
pub fn hook_command(event: &[u8]) -> u8 {
    let guard = Guard { generated: &TomlGenerated };
    guard_inbound::guard(event, &guard, &mut io::stdout().lock(), &mut io::stderr().lock()).unwrap_or(guard_inbound::BLOCKED)
}

/// `bcode hook merge-gate` 를 돌리고 종료 코드를 돌려준다. stdin 을 읽지 못해도 물어야 하므로 여기서 읽는다.
pub fn merge_gate_command() -> u8 {
    let mut event = Vec::new();
    let event = io::stdin().lock().read_to_end(&mut event).map(|_| event);
    let gate = MergeGate {
        folders: &DiskFolders,
        words: &UnicodeWords,
    };
    guard_inbound::merge_gate(event, &gate, &mut io::stdout().lock())
}

/// `bcode review-verdict` 를 돌리고 종료 코드를 돌려준다.
pub fn review_verdict_command(args: Vec<OsString>) -> u8 {
    guard_inbound::review_verdict(args, &ReportFile, &mut io::stderr().lock())
}
