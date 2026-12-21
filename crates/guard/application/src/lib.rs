//! 도구 호출 전 보호 판정(A09, A10)의 application. 유스케이스와 포트. domain 과 core 만 쓴다.

pub mod port;

use core_platform::{DiskFile, FsError, RawPath};
use core_types::{PROTECTED_PATHS, Violation};
use guard_domain::{Access, Dialect, Generated, Target, ToolCall, judge};

use crate::port::{GeneratedPatternsPort, GeneratedRead};

/// 판정할 도구 호출. 경로는 밖에서 들어온 그대로다.
#[derive(Debug)]
pub enum Request {
    Shell { dialect: Dialect, command: String },
    File { access: Access, path: RawPath },
}

/// 포트를 꽂은 보호 판정.
pub struct Guard<'p> {
    pub generated: &'p dyn GeneratedPatternsPort,
}

impl Guard<'_> {
    /// 막을 이유를 돌려준다. 경로를 디스크 표기로 바꾸지 못하면 판정할 수 없다. 부르는 쪽은 그때도 막는다.
    pub fn judge(&self, request: &Request) -> Result<Vec<Violation>, FsError> {
        let call = match request {
            Request::Shell { dialect, command } => ToolCall::Shell {
                dialect: *dialect,
                command: command.clone(),
            },
            Request::File { access, path } => {
                let ends = path.file_ends()?;
                let targets = ends.each().map(|end| self.target(end)).collect::<Result<_, _>>()?;
                ToolCall::File { access: *access, targets }
            }
        };
        Ok(judge(&call, PROTECTED_PATHS))
    }

    /// 경로 하나를 가장 가까운 archcheck.toml 기준으로 본다.
    fn target(&self, end: &DiskFile) -> Result<Target, FsError> {
        let config = end.parent().find_config_upward()?;
        let base = config.as_ref().map_or_else(|| end.parent(), DiskFile::parent);
        let generated = match &config {
            None => Generated::NoConfig,
            Some(config) => match self.generated.read(config) {
                GeneratedRead::Known(patterns) => Generated::Known(patterns),
                GeneratedRead::Unreadable => Generated::Unreadable {
                    target_is_the_config: RawPath::new(config.as_path())
                        .file_ends()?
                        .each()
                        .any(|config_end| config_end == end),
                },
            },
        };
        Ok(Target {
            rel: base.report_path(end.as_path()).to_string(),
            full: end.as_path().to_string_lossy().replace('\\', "/"),
            generated,
        })
    }
}
