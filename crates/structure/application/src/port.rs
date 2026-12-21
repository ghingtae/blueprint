//! structure 의 포트. outbound 가 구현하고 infrastructure 가 꽂는다. outbound 는 application 에서 이 모듈만 쓴다(A06).
//!
//! 경로를 다루는 일(디스크 표기, 있는지 묻기, 폴더 훑기, 글 읽기)은 포트가 아니다. core-platform 의 타입이
//! 디스크를 만져야만 만들어지므로 가짜로 바꿀 수 없고, 그 절차는 여러 컨텍스트가 그대로 함께 쓴다.

use core_platform::{DiskDir, DiskFile, RawPath};
use structure_domain::{RawConfig, RawImport, SourceFacts, SourceKind, Unparseable};

/// archcheck.toml 의 글을 타입만 맞춘 값으로 읽는다. 뜻의 검증은 domain 이 한다.
pub trait ConfigPort {
    /// 실패하면 무엇이 틀렸는지 적은 문장을 돌려준다.
    fn parse(&self, text: &str) -> Result<RawConfig, String>;
}

/// 소스의 글에서 import 와 그 밖의 사실을 읽는다.
pub trait SyntaxPort {
    fn facts(&self, kind: SourceKind, text: &str) -> Result<SourceFacts, Unparseable>;
}

/// TypeScript, JavaScript 파일을 TypeScript 컴파일러로 읽는다. 컴파일러는 바깥 프로그램이라 한 번에 여러 파일을 넘긴다.
pub trait ScriptPort {
    /// `files` 와 같은 순서, 같은 길이로 돌려준다. typescript 패키지는 `config_dir` 과 `root` 에서도 찾는다.
    fn read(
        &self,
        config_dir: &DiskDir,
        root: &DiskDir,
        files: &[DiskFile],
    ) -> Result<Vec<Result<SourceFacts, Unparseable>>, ScriptToolError>;
}

/// 컴파일러를 돌리지 못했다. 넘긴 파일은 하나도 읽지 못했다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptToolError {
    /// node 나 typescript 패키지가 없다. 같은 루트에서는 다시 물어도 같다.
    Unavailable(String),
    /// 이번 실행이 실패했다. 다른 파일로 물으면 될 수 있다.
    Failed(String),
}

/// Cargo.toml 과 workspace 상속을 읽어 의존 목록으로 바꾼다.
pub trait ManifestPort {
    /// `rust_roots` 는 path 의존이 어느 루트 안을 가리키는지 정하는 데 쓴다. 실패하면 이유를 적은 문장을 돌려준다.
    fn dependencies(&self, manifest: &DiskFile, rust_roots: &[DiskDir]) -> Result<Vec<RawImport>, String>;
}

/// 셸 명령 뒤에 바뀐 파일을 버전 관리 도구에 묻는다.
pub trait ChangedFilesPort {
    /// `repo` 는 설정 파일이 있는 폴더다.
    fn changed(&self, repo: &DiskDir) -> Changed;
}

/// 바뀐 파일을 모르는 것과 바뀐 파일이 없는 것은 다르다. 모르면 부르는 쪽이 레포 전체를 검사한다.
#[derive(Debug)]
pub enum Changed {
    Files(Vec<RawPath>),
    Unknown,
}
