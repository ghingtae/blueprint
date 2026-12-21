//! structure 의 유스케이스와 포트. 설정을 디스크에 놓고, 검사할 파일을 고르고, domain 의 판정을 모아 보고한다.

mod check;
pub mod port;
mod workspace;

pub use check::{CheckError, CheckRequest, Checker, Report};
pub use workspace::{Gap, GapKind, Workspace, load, validate_config_text};
