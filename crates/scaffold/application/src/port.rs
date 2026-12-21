//! scaffold 의 포트. 앞의 둘은 outbound 가 구현한다. 뒤의 둘은 구조 검사의 일이라 app 이 structure 의 유스케이스로 구현해 꽂는다(A04).

use std::path::{Path, PathBuf};

use core_platform::DiskDir;
use scaffold_domain::{Existing, PlannedFile, Templates};

/// 플러그인에 든 템플릿.
pub trait TemplatePort {
    /// 템플릿에 적힌 하네스 버전. `--harness-ref` 를 주지 않았을 때 쓴다.
    fn default_harness_ref(&self) -> Result<String, String>;

    /// 조직과 버전을 채운 글. 두 값은 검증을 거친 것이어야 한다.
    fn render(&self, org: &str, harness_ref: &str) -> Result<Templates, String>;
}

/// 새 레포의 파일들.
pub trait ServiceFilesPort {
    /// 만들 자리에 이미 있는 것. 읽지 못하면 이유를 돌려준다.
    fn existing(&self, dir: &Path, file: &PlannedFile) -> Result<Existing, String>;

    /// 파일을 순서대로 새로 만든다. 이미 있는 파일은 덮어쓰지 않는다.
    /// 하나라도 만들지 못하면 이번에 만든 파일을 지우고 실패를 돌려준다. 성공하면 만든 경로를 돌려준다.
    fn create(&self, dir: &Path, files: &[&PlannedFile]) -> Result<Vec<PathBuf>, CreateFailure>;
}

#[derive(Debug)]
pub struct CreateFailure {
    pub cause: String,
    /// 지우지 못했거나, 그 자리의 것이 이번 실행이 만든 것이 아니어서 건드리지 않은 자리.
    pub left_behind: Vec<PathBuf>,
}

/// 만들 설정의 글이 구조 검사의 설정 규칙에 맞는가. 루트 폴더는 아직 없어도 된다.
pub trait ConfigRulePort {
    fn validate(&self, config_text: &str, dir: &DiskDir) -> Result<(), String>;
}

/// 만든 레포가 구조 검사를 통과하는가.
pub trait StructureCheckPort {
    fn check(&self, config_file: &Path) -> Transcript;
}

/// 구조 검사 한 번의 기록. `bcode check --config` 가 낸 것 그대로다.
#[derive(Debug, Default)]
pub struct Transcript {
    pub exit: u8,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}
