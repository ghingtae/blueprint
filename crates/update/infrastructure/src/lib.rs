//! 새 버전 알림의 infrastructure. 환경 변수와 실행 파일의 자리를 읽어 outbound 의 구현을 application 의 포트에 꽂는다. 업무 판단을 두지 않는다.

use std::env;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use update_application::Updates;
use update_outbound::{CURL_TIMEOUT, CurlPublished, DiskPlugin, DiskRecord, curl_program};

/// `bcode hook update-notice` 를 돌리고 종료 코드를 돌려준다.
pub fn notice_command() -> u8 {
    with_updates(|updates| update_inbound::notice(updates, &mut io::stdout().lock()))
}

/// `bcode hook update-refresh` 를 돌리고 종료 코드를 돌려준다.
pub fn refresh_command() -> u8 {
    with_updates(|updates| update_inbound::refresh(updates, SystemTime::now(), &mut io::stderr().lock()))
}

/// 기록할 자리를 모르거나, 사용자가 부가 통신을 껐거나, 자기 플러그인 폴더를 모르면 아무것도 하지 않는다.
/// 두 환경 변수는 Claude Code 가 훅에 주는 값과 Claude Code 의 설정이다.
fn with_updates(run: impl FnOnce(&Updates<'_>) -> u8) -> u8 {
    let set = |name| env::var_os(name).filter(|value| !value.is_empty());
    let Some(data) = set("CLAUDE_PLUGIN_DATA") else {
        return update_inbound::DONE;
    };
    if set("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC").is_some() {
        return update_inbound::DONE;
    }
    let Some(root) = plugin_root() else {
        return update_inbound::DONE;
    };
    let updates = Updates {
        plugin: &DiskPlugin { root },
        record: &DiskRecord::new(Path::new(&data)),
        published: &CurlPublished {
            program: curl_program(cfg!(windows), env::var_os("SystemRoot")),
            timeout: CURL_TIMEOUT,
        },
    };
    run(&updates)
}

/// 실행 파일은 `<플러그인>/bin/` 아래에 놓인다(설계 8.3절). 링크는 Python 판처럼 풀고 본다.
fn plugin_root() -> Option<PathBuf> {
    let program = env::current_exe().and_then(|path| path.canonicalize()).ok()?;
    Some(program.parent()?.parent()?.to_path_buf())
}
