//! structure 의 조립. outbound 의 구현을 application 의 포트에 꽂고 inbound 에 넘긴다. 업무 판단을 두지 않는다.

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::PathBuf;

use core_platform::{LinkEnd, Presence, RawPath};
use structure_application::Checker;
use structure_inbound::{Hook, HookPorts};
use structure_outbound::{CargoManifests, GitChanges, Parsers, TomlConfig};

/// 구문 해석에 쓰는 스택. 파서는 중첩마다 스택을 쓰고 Rust 는 스택 넘침을 잡지 못한다.
/// 주소 공간만 예약하고 쓴 만큼만 실제 메모리가 든다.
const PARSER_STACK_BYTES: usize = 1 << 30;

/// 실행 파일에서 몇 폴더 위까지 rules/rules.toml 을 찾는가. 설치된 플러그인은 `bin/` 한 단, 개발 빌드는 `target/<대상>/<프로필>/` 세 단이다.
const RULES_SEARCH_DEPTH: usize = 4;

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

    /// `bcode check` 한 번. `args` 는 `check` 다음의 인자다. 구문 해석을 하므로 [`on_parser_stack`] 안에서 부른다.
    pub fn check(&self, args: Vec<OsString>, cwd: PathBuf, out: &mut dyn Write, err: &mut dyn Write) -> io::Result<u8> {
        structure_inbound::check(args, cwd, &self.checker(), out, err)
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
        structure.check(args, cwd, &mut out, &mut err).map_err(written)
    };
    finish(on_parser_stack(run), structure_inbound::FAILED)
}

/// `bcode hook <이름>` 가운데 구조 검사의 훅(`session-start`, `post-edit`, `post-bash`)을 돌린다. `event` 는 stdin 으로 받은 훅 이벤트다.
/// 이 컨텍스트의 훅이 아니면 `None` 이다.
pub fn hook_command(name: &str, event: Vec<u8>) -> Option<u8> {
    let hook = Hook::from_name(name)?;
    let run = move || -> Result<u8, String> {
        let structure = Structure::new()?;
        let ports = HookPorts {
            checker: &structure.checker(),
            changed: &GitChanges,
            rules_source: &rules_source(),
        };
        let (mut out, mut err) = (io::stdout().lock(), io::stderr().lock());
        structure_inbound::hook(hook, &event, &ports, &mut out, &mut err).map_err(written)
    };
    Some(finish(on_parser_stack(run), structure_inbound::REPORTED))
}

fn written(error: io::Error) -> String {
    format!("결과를 쓰지 못했다: {error}")
}

/// 돌리지 못한 실행은 `failed` 로 끝난다. 통과로 치지 않는다.
fn finish(result: Result<Result<u8, String>, String>, failed: u8) -> u8 {
    match result {
        Ok(Ok(code)) => code,
        Ok(Err(e)) | Err(e) => {
            // stderr 에도 쓰지 못하면 알릴 길이 없다. 종료 코드만 남는다.
            if writeln!(io::stderr(), "bcode: {e}").is_err() {
                return failed;
            }
            failed
        }
    }
}

/// 세션을 열 때 알리는 규칙 원천. 실행 파일 위쪽의 `rules/rules.toml`(플러그인 트리의 파일)을 찾는다.
/// 실행 파일만 따로 깔린 자리에는 그 파일이 없다. 규칙 표는 실행 파일 안에 있으므로 그렇게 알린다.
fn rules_source() -> String {
    const EMBEDDED: &str = "bcode 실행 파일에 포함된 규칙 표(bcode version 으로 확인한다)";
    let Ok(exe) = std::env::current_exe() else {
        return EMBEDDED.to_owned();
    };
    // 이 안내는 알림일 뿐이라, 실행 파일의 자리를 풀지 못해도 훅을 실패로 만들지 않는다.
    let Ok(ends) = RawPath::new(exe).file_ends() else {
        return EMBEDDED.to_owned();
    };
    let exe = match ends.there {
        LinkEnd::Other(target) => target,
        LinkEnd::Same | LinkEnd::Unresolved(_) => ends.here,
    };
    let mut dir = Some(exe.parent());
    for _ in 0..RULES_SEARCH_DEPTH {
        let Some(here) = dir else { break };
        if matches!(here.presence("rules/rules.toml"), Ok(Presence::File)) {
            return here.as_path().join("rules").join("rules.toml").display().to_string();
        }
        dir = here.parent();
    }
    EMBEDDED.to_owned()
}
