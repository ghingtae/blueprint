//! guard 의 포트. outbound 가 구현하고 infrastructure 가 꽂는다.

use std::io;
use std::path::{Path, PathBuf};

use core_platform::Spelling;

/// archcheck.toml 에서 `generated` 만 읽는다. 나머지 키가 틀려도 읽는다. 깨진 설정에서도 생성 파일을 막아야 하기 때문이다.
pub trait GeneratedPatternsPort {
    fn read(&self, config: &Spelling) -> GeneratedRead;
}

/// 읽지 못한 것과 빈 목록은 다르다. 읽지 못하면 부르는 쪽이 수정을 막는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GeneratedRead {
    Known(Vec<String>),
    Unreadable,
}

/// 병합 확인이 폴더에 묻는 것.
pub trait FoldersPort {
    /// 심볼릭 링크를 푼 절대 경로. 없는 끝부분은 그대로 붙인다.
    fn resolve(&self, path: &Path) -> Result<PathBuf, Unknown>;
    fn is_dir(&self, path: &Path) -> bool;
    /// `folder` 에 `name` 이 있는가.
    fn has(&self, folder: &Path, name: &str) -> Result<bool, Unknown>;
    /// `~` 가 가리키는 폴더. 모르면 `None`.
    fn home(&self) -> Option<PathBuf>;
}

/// 파일시스템이 답하지 못했다. 부르는 쪽은 사람에게 묻는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unknown;

/// 유니코드의 글자 분류. 표준 라이브러리에 Python 의 `\w` 와 같은 것이 없다.
pub trait WordPort {
    fn is_word(&self, c: char) -> bool;
}

/// 리뷰 보고서를 읽는다.
pub trait ReportPort {
    fn read(&self, path: &Path) -> io::Result<Vec<u8>>;
    /// JSON 객체의 `merge_ready` 가 `true` 인가. 읽지 못하는 JSON 은 아니다.
    fn merge_ready(&self, json: &[u8]) -> bool;
}
