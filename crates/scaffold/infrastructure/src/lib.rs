//! 새 서비스 레포 만들기의 infrastructure. outbound 의 구현을 application 의 포트에 꽂고 inbound 에 넘긴다. 업무 판단을 두지 않는다.

use std::ffi::OsString;
use std::io;

use scaffold_application::CreateService;
use scaffold_application::port::{ConfigRulePort, StructureCheckPort};
use scaffold_outbound::{DiskFiles, EmbeddedTemplates};

/// `bcode new-service` 를 돌리고 종료 코드를 돌려준다. `args` 는 `new-service` 다음의 인자다.
/// 구조 검사에 걸린 두 포트는 app 이 structure 의 유스케이스로 구현해 넘긴다.
pub fn new_service_command(args: Vec<OsString>, rules: &dyn ConfigRulePort, check: &dyn StructureCheckPort) -> u8 {
    let usecase = CreateService {
        templates: &EmbeddedTemplates,
        files: &DiskFiles,
        rules,
        check,
    };
    let (mut out, mut err) = (io::stdout().lock(), io::stderr().lock());
    // 결과를 쓰지 못했으면 성공이라고 말할 수 없다.
    scaffold_inbound::new_service(args, &usecase, &mut out, &mut err).unwrap_or(scaffold_inbound::FAILED)
}
