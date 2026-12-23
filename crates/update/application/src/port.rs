//! update 의 포트. outbound 가 구현한다.

use std::io;
use std::path::PathBuf;
use std::time::SystemTime;

use update_domain::{Repository, Version};

/// 설치된 플러그인의 plugin.json 에서 읽은 것. 없거나 글이 아닌 값은 `None` 이다.
#[derive(Debug, Default)]
pub struct Manifest {
    pub version: Option<String>,
    pub repository: Option<String>,
}

pub trait PluginPort {
    /// 파일을 읽지 못하면 오류다.
    fn manifest(&self) -> io::Result<Manifest>;
}

/// 확인한 결과를 적지 못했다.
#[derive(Debug)]
pub struct RecordError {
    pub path: PathBuf,
    pub source: io::Error,
}

/// 레포마다 남기는 기록. 언제 물었고 어떤 버전을 받았는가.
pub trait RecordPort {
    /// 마지막으로 물은 때. 물은 적이 없으면 `NotFound` 다.
    fn asked_at(&self, repository: &Repository) -> io::Result<SystemTime>;

    /// 지금 묻는다고 적는다.
    fn mark_asked(&self, repository: &Repository) -> Result<(), RecordError>;

    /// 남겨 둔 이름들. 버전이 아닌 이름도 섞여 있다.
    fn names(&self, repository: &Repository) -> io::Result<Vec<String>>;

    fn add(&self, repository: &Repository, version: &Version) -> Result<(), RecordError>;
}

/// 레포의 stable 이 지금 내는 버전.
pub trait PublishedPort {
    /// 받지 못하면 오류, 받은 글에 버전이 없으면 `None` 이다.
    fn version(&self, repository: &Repository) -> io::Result<Option<String>>;
}
