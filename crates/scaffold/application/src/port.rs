//! scaffold 의 포트. 앞의 둘은 outbound 가 구현한다. 뒤의 둘은 구조 검사의 일이라 app 이 structure 의 유스케이스로 구현해 꽂는다(A04).

use std::fmt;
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

    /// 파일을 새로 만든다. 이미 있는 파일은 덮어쓰지 않는다. 성공하면 만든 경로를 돌려준다.
    /// 만들기 전에 알 수 있는 실패는 아무것도 남기지 않는다. 만드는 도중에 실패하면 만든 것은 지우지 않고 알린다.
    fn create(&self, dir: &Path, files: &[&PlannedFile]) -> Result<Vec<PathBuf>, CreateFailure>;
}

#[derive(Debug)]
pub struct CreateFailure {
    pub cause: String,
    /// 실패하기 전에 만든 파일과 폴더. 다른 작업자와 같이 쓰는 자리라 다시 지우지 않는다.
    /// 같은 입력으로 다시 돌리면 이것은 그대로 두고 나머지만 만든다.
    pub placed: Vec<PathBuf>,
    /// 새로 만들었지만 내용을 다 쓰지 못하고 남은 파일. 지워야 다시 돌릴 수 있다(내용이 다른 파일로 보인다).
    pub partial: Option<PathBuf>,
}

impl fmt::Display for CreateFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.placed.is_empty() && self.partial.is_none() {
            write!(f, "파일을 만들지 못해 이번에 만든 파일을 지웠다: {}", self.cause)
        } else {
            write!(f, "만들기를 끝내지 못했다: {}", self.cause)
        }
    }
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
