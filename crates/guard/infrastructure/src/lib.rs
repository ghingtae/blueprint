//! 도구 호출 전 보호 판정(A09, A10, A13)의 infrastructure. outbound 의 구현을 application 의 포트에 꽂고 inbound 에 넘긴다. 업무 판단을 두지 않는다.

use std::io;

use guard_application::Guard;
use guard_outbound::TomlGenerated;

/// `bcode hook guard` 를 돌리고 종료 코드를 돌려준다. `event` 는 stdin 으로 받은 훅 이벤트다.
/// stdout 이나 stderr 에 쓰지 못해도 막는다. 판정 결과를 알리지 못한 호출을 통과시키지 않는다.
pub fn hook_command(event: &[u8]) -> u8 {
    let guard = Guard { generated: &TomlGenerated };
    guard_inbound::guard(event, &guard, &mut io::stdout().lock(), &mut io::stderr().lock()).unwrap_or(guard_inbound::BLOCKED)
}
