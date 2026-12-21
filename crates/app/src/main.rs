//! 실행 파일 bcode. 명령(check, hook, new-service, version)을 컨텍스트의 조립 결과에 잇고, scaffold 의 포트를 structure 의 유스케이스에 잇는다. 업무 판단을 두지 않는다.

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let command = args.next();
    match command.as_deref().and_then(|c| c.to_str()) {
        Some("check") => ExitCode::from(structure_infrastructure::check_command(args.collect())),
        _ => {
            eprintln!("bcode: 지금 쓸 수 있는 명령은 check 뿐이다. hook, new-service, version 은 아직 Python 판이 한다.");
            ExitCode::from(2)
        }
    }
}
