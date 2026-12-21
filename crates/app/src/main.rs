//! 실행 파일 bcode. 명령(check, hook, new-service, version)을 컨텍스트의 조립 결과에 잇고, scaffold 의 포트를 structure 의 유스케이스에 잇는다. 업무 판단을 두지 않는다.

use std::ffi::OsString;
use std::io::Read;
use std::process::ExitCode;

/// 명령을 알아듣지 못했다. 훅에서는 Claude Code 가 이 값을 "막는다"로 읽는다.
const BAD_USAGE: u8 = 2;

const USAGE: &str = "쓰는 법:
  bcode check [--config PATH] [FILE...]
  bcode hook session-start|guard|post-edit|post-bash    (stdin 으로 훅 이벤트 JSON)
  bcode new-service DIR --name ... --lang ... --root ... --context ...
  bcode version [--json]";

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let command = args.next();
    let code = match command.as_deref().and_then(|c| c.to_str()) {
        Some("check") => structure_infrastructure::check_command(args.collect()),
        Some("hook") => hook(args.next()),
        _ => usage(),
    };
    ExitCode::from(code)
}

fn usage() -> u8 {
    eprintln!("{USAGE}");
    BAD_USAGE
}

fn hook(name: Option<OsString>) -> u8 {
    let Some(name) = name.as_deref().and_then(|n| n.to_str()) else {
        return usage();
    };
    let mut event = Vec::new();
    if let Err(e) = std::io::stdin().lock().read_to_end(&mut event) {
        eprintln!("bcode: 훅 이벤트를 stdin 에서 읽지 못했다: {e}");
        return BAD_USAGE;
    }
    match name {
        "guard" => guard_infrastructure::hook_command(&event),
        other => structure_infrastructure::hook_command(other, event).unwrap_or_else(usage),
    }
}
