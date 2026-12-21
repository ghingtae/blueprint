//! structure 의 조립. outbound 의 구현을 application 의 포트에 꽂고 inbound 에 넘긴다. 업무 판단을 두지 않는다.

use std::ffi::OsString;
use std::io::{self, Write};

use structure_application::Checker;
use structure_outbound::{CargoManifests, Parsers, TomlConfig};

/// 구문 해석에 쓰는 스택. 파서는 중첩마다 스택을 쓰고 Rust 는 스택 넘침을 잡지 못한다.
/// 주소 공간만 예약하고 쓴 만큼만 실제 메모리가 든다.
const PARSER_STACK_BYTES: usize = 1 << 30;

/// 포트 구현을 한데 모은 것.
pub struct Structure {
    config: TomlConfig,
    parsers: Parsers,
    manifests: CargoManifests,
}

impl Structure {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            config: TomlConfig,
            parsers: Parsers::new()?,
            manifests: CargoManifests,
        })
    }

    pub fn checker(&self) -> Checker<'_> {
        Checker {
            config: &self.config,
            syntax: &self.parsers,
            manifest: &self.manifests,
        }
    }
}

/// 큰 스택을 가진 스레드에서 `work` 를 돌린다. 스레드를 만들지 못하면 실패다(통과로 치지 않는다).
pub fn on_parser_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    let worker = std::thread::Builder::new()
        .stack_size(PARSER_STACK_BYTES)
        .spawn(work)
        .map_err(|e| format!("구문 해석용 스레드를 만들지 못했다: {e}"))?;
    worker.join().map_err(|_| "검사가 패닉으로 끝났다. bcode 의 결함이다".to_owned())
}

/// `bcode check` 를 돌리고 종료 코드를 돌려준다. `args` 는 `check` 다음의 인자다.
pub fn check_command(args: Vec<OsString>) -> u8 {
    let run = move || -> Result<u8, String> {
        let structure = Structure::new()?;
        let cwd = std::env::current_dir().map_err(|e| format!("현재 폴더를 알 수 없다: {e}"))?;
        let (mut out, mut err) = (io::stdout().lock(), io::stderr().lock());
        structure_inbound::check(args, cwd, &structure.checker(), &mut out, &mut err).map_err(|e| format!("결과를 쓰지 못했다: {e}"))
    };
    match on_parser_stack(run) {
        Ok(Ok(code)) => code,
        Ok(Err(e)) | Err(e) => {
            // stderr 에도 쓰지 못하면 알릴 길이 없다. 종료 코드만 남는다.
            if writeln!(io::stderr(), "bcode: {e}").is_err() {
                return structure_inbound::FAILED;
            }
            structure_inbound::FAILED
        }
    }
}
