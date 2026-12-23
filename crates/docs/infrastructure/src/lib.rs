//! docs 의 조립. outbound 의 구현을 application 의 포트에 꽂고 inbound 에 넘긴다. 업무 판단을 두지 않는다.

use std::ffi::OsString;
use std::io;

use core_platform::{DiskFile, RawPath};
use docs_application::port::LayoutPort;
use docs_application::{Docs, find_config};
use docs_inbound::{Action, FAILED};
use docs_outbound::{GitRepo, SpecReader};

/// 커밋 전 훅(`.githooks/run.sh`)이 만들고 있는 커밋의 인덱스를 주는 환경 변수.
const INDEX: &str = "BCODE_INDEX";

/// `bcode docs` 를 돌리고 종료 코드를 돌려준다. `args` 는 `docs` 다음의 인자다.
/// 설정을 읽는 포트는 app 이 structure 로 구현해 넘긴다.
pub fn docs_command(args: &[OsString], layout: &dyn LayoutPort) -> u8 {
    // 결과를 쓰지 못했으면 성공이라고 말할 수 없다.
    run(args, layout).unwrap_or(FAILED)
}

fn run(args: &[OsString], layout: &dyn LayoutPort) -> io::Result<u8> {
    let (mut out, mut err) = (io::stdout().lock(), io::stderr().lock());
    let Some(action) = Action::from_args(args) else {
        return docs_inbound::bad_usage(&mut err);
    };
    let (spec, config_file) = match started() {
        Ok((spec, Some(config_file))) => (spec, config_file),
        Ok((_, None)) => return docs_inbound::no_config(&mut err),
        Err(e) => return docs_inbound::could_not_start(&e, &mut err),
    };
    let repo = GitRepo::new(config_file.parent(), std::env::var_os(INDEX));
    let usecase = Docs {
        repo: &repo,
        spec: &spec,
        layout,
    };
    docs_inbound::docs(action, &usecase, &config_file, &mut out, &mut err)
}

fn started() -> Result<(SpecReader, Option<DiskFile>), String> {
    let cwd = std::env::current_dir().map_err(|e| format!("현재 폴더를 알 수 없다: {e}"))?;
    let config_file = find_config(&RawPath::new(cwd)).map_err(|e| e.to_string())?;
    Ok((SpecReader::new()?, config_file))
}
