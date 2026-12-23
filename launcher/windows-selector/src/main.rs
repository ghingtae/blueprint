//! Windows 에서 이 장비에 맞는 bcode 실행 파일을 골라 그대로 넘긴다. 32비트 x86 으로 빌드해 x64 와 ARM64 장비 모두에서 돈다.

use std::env;
use std::process::{Command, exit};

const CANNOT_RUN: i32 = 2;

fn main() {
    exit(run().unwrap_or_else(|reason| {
        eprintln!("bcode: {reason}");
        CANNOT_RUN
    }));
}

fn run() -> Result<i32, String> {
    // 64비트 Windows 는 32비트 프로세스에게 장비의 아키텍처를 이 변수로 알린다. 32비트 Windows 에는 없다.
    let name = match env::var("PROCESSOR_ARCHITEW6432").as_deref() {
        Ok("AMD64") => "bcode-Windows-x64.exe",
        Ok("ARM64") => "bcode-Windows-arm64.exe",
        other => return Err(format!("이 장비용 실행 파일이 없다: {}", other.unwrap_or("32비트 Windows"))),
    };
    let here = env::current_exe().map_err(|e| format!("실행 파일의 자리를 알 수 없다: {e}"))?;
    let chosen = here.with_file_name(name);
    let status = Command::new(&chosen)
        .args(env::args_os().skip(1))
        .status()
        .map_err(|e| format!("{} 를 실행하지 못했다: {e}", chosen.display()))?;
    status.code().ok_or_else(|| format!("{name} 가 종료 코드 없이 끝났다"))
}
