//! guard 의 포트. outbound 가 구현하고 infrastructure 가 꽂는다.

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
