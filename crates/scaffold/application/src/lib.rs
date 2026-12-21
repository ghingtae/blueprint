//! 새 서비스 레포 만들기의 application. 유스케이스와 포트. domain 과 core 만 쓴다.

pub mod port;

use std::path::PathBuf;

use core_platform::{FsError, RawPath};
use core_types::CONFIG_NAME;
use scaffold_domain::{InputError, Inputs, NewService, plan, to_create};

use crate::port::{ConfigRulePort, CreateFailure, ServiceFilesPort, StructureCheckPort, TemplatePort, Transcript};

#[derive(Debug)]
pub struct Request {
    /// 레포를 만들 폴더. 밖에서 들어온 그대로다.
    pub dir: PathBuf,
    pub inputs: Inputs,
}

/// 만든 결과. 같은 입력으로 다시 돌리면 `files` 가 비어 있다.
#[derive(Debug)]
pub struct Created {
    pub files: Vec<PathBuf>,
    /// 권한 파일(`.claude/settings.json`)을 만들지 않았다. 사람이 만들어야 한다.
    pub settings_left_to_a_person: bool,
    /// 만든 뒤에 돌린 구조 검사. 위반이 나와도 만든 파일은 남긴다. 그때 고칠 것은 기존 소스이고 그것을 보여 주는 것이 방금 만든 설정이다.
    pub check: Transcript,
}

/// 아무것도 만들지 않았거나, 만들다 실패해 이번에 만든 것을 지웠다.
#[derive(Debug, thiserror::Error)]
pub enum CreateError {
    #[error("{0}")]
    Input(#[from] InputError),
    #[error("템플릿을 읽지 못했다. bcode 의 결함이다: {0}")]
    Template(String),
    #[error("만들 폴더를 확인하지 못해 아무것도 만들지 않았다: {0}")]
    Dir(#[from] FsError),
    #[error("설정이 규칙에 맞지 않는다: {0}")]
    Rule(String),
    #[error("이미 있는 파일을 읽지 못해 아무것도 만들지 않았다: {0}")]
    Unreadable(String),
    #[error("내용이 다른 파일이 이미 있어 아무것도 만들지 않았다: {}", .0.join(", "))]
    Different(Vec<String>),
    #[error("파일을 만들지 못해 이번에 만든 파일을 지웠다: {}", .0.cause)]
    Failed(CreateFailure),
}

/// 포트를 꽂은 유스케이스.
pub struct CreateService<'p> {
    pub templates: &'p dyn TemplatePort,
    pub files: &'p dyn ServiceFilesPort,
    pub rules: &'p dyn ConfigRulePort,
    pub check: &'p dyn StructureCheckPort,
}

impl CreateService<'_> {
    /// 설정, 안내 문서, CI 파일을 만들고 구조 검사를 돌린다. 이미 있는 파일은 덮어쓰지 않는다.
    pub fn create(&self, request: Request) -> Result<Created, CreateError> {
        let default_ref = self.templates.default_harness_ref().map_err(CreateError::Template)?;
        let service = NewService::new(request.inputs, &default_ref)?;
        let templates = self
            .templates
            .render(service.org(), service.harness_ref())
            .map_err(CreateError::Template)?;
        let plan = plan(&service, &templates);
        let dir = RawPath::new(&request.dir).on_disk()?;
        self.rules.validate(&service.config_text(), &dir).map_err(CreateError::Rule)?;

        let mut existing = Vec::new();
        for file in plan.files() {
            existing.push(self.files.existing(&request.dir, file).map_err(CreateError::Unreadable)?);
        }
        let missing =
            to_create(&plan, &existing).map_err(|differing| CreateError::Different(differing.iter().map(ToString::to_string).collect()))?;
        let files = self.files.create(&request.dir, &missing).map_err(CreateError::Failed)?;
        Ok(Created {
            files,
            settings_left_to_a_person: !service.with_claude_settings(),
            check: self.check.check(&request.dir.join(CONFIG_NAME)),
        })
    }
}
