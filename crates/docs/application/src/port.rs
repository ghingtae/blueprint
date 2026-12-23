//! docs 의 포트. 앞의 둘은 outbound 가 구현한다. [`LayoutPort`] 는 구조 검사의 일이라 app 이 structure 로 구현해 꽂는다(A04).
//!
//! 문서의 경로는 archcheck.toml 이 있는 폴더 기준의 글이다(`/` 구분). 문서 폴더가 링크여도 적힌 이름으로 보고한다.

use std::collections::BTreeSet;

use core_platform::{DiskDir, DiskFile};
use core_types::{ContextName, Lang, Segments};
use docs_domain::Json;

/// 레포의 파일. 커밋되는 것만 본다. 이 컴퓨터에만 있는 파일로 통과하면 CI 에서 실패한다.
///
/// 실패는 이유를 적은 문장이다.
pub trait RepoPort {
    /// 문서 폴더의 이름. 대소문자가 다른 `docs` 가 있으면 그것이고, 없으면 `Docs` 다.
    fn docs_folder(&self) -> Result<String, String>;

    /// `folder` 아래에서 커밋에 들어가는 파일. `folder` 기준 경로를 이름 순으로 돌려준다.
    fn committed(&self, folder: &DiskDir) -> Result<Vec<String>, String>;

    /// `folder` 아래에 있지만 커밋에 들어가지 않는 파일. git 이 무시하는 것은 뺀다. 레포가 아니면 비어 있다.
    fn left_out(&self, folder: &DiskDir) -> Result<Vec<String>, String>;

    /// 문서 폴더 안의 `folder` 아래에 있는 파일의 경로. 폴더가 없으면 비어 있다.
    fn documents(&self, folder: &str) -> Result<Vec<String>, String>;

    /// 문서의 바이트. 파일이 없으면 `None` 이다.
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String>;

    /// 그 자리에 무엇이든 있는가.
    fn exists(&self, path: &str) -> Result<bool, String>;

    fn write(&self, path: &str, text: &str) -> Result<(), String>;

    fn remove(&self, path: &str) -> Result<(), String>;
}

/// API 명세의 글을 다룬다.
pub trait SpecPort {
    /// JSON 글을 읽는다. 키의 순서와 수의 표기를 지킨다.
    fn parse(&self, text: &str) -> Result<Json, String>;

    /// 제목의 링크에 남는 글자인가. 낱자와 숫자, `_` 다. 유니코드의 분류표가 필요해 domain 이 스스로 정하지 못한다.
    fn is_word(&self, c: char) -> bool;
}

/// archcheck.toml 이 선언한 소스의 자리.
pub trait LayoutPort {
    fn load(&self, config_file: &DiskFile) -> Result<Layout, String>;
}

pub struct Layout {
    /// 설정 파일이 있는 폴더.
    pub dir: DiskDir,
    pub contexts: BTreeSet<ContextName>,
    pub roots: Vec<Root>,
}

pub struct Root {
    pub dir: DiskDir,
    /// 설정에 적은 그대로의 경로.
    pub declared: String,
    pub lang: Lang,
    /// 이 루트의 소스인가. 받아 온 코드와 도구가 만든 폴더의 파일은 아니다. 인자는 루트 기준 조각이다.
    pub is_source: Box<dyn Fn(&Segments) -> bool>,
}
