//! 실행 파일 bcode. 명령(check, hook, new-service, version)을 컨텍스트의 조립 결과에 잇고, scaffold 의 포트를 structure 의 유스케이스에 잇는다. 업무 판단을 두지 않는다.

use std::process::ExitCode;

fn main() -> ExitCode {
    eprintln!("bcode: 아직 뼈대뿐이다. 검사는 python3 archcheck/archcheck.py 가 한다.");
    ExitCode::from(2)
}
