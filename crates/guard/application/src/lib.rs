//! 도구 호출 전 보호 판정(A09, A10, A13)의 application. 병합 확인, 리뷰 판정의 유스케이스와 포트. domain 과 core 만 쓴다.

mod merge_gate;
pub mod port;
mod review;

pub use merge_gate::MergeGate;
pub use review::review_passed;

use std::path::{Path, PathBuf};

use core_platform::{FsError, RawPath, Spelling, Spellings};
use core_types::{CONFIG_NAME, LOCKED_PATHS, PROTECTED_PATHS, Violation};
use guard_domain::{Access, Dialect, Generated, Target, ToolCall, judge, locked_files, locked_words};

use crate::port::{GeneratedPatternsPort, GeneratedRead};

/// 판정할 도구 호출. 경로는 밖에서 들어온 그대로다.
#[derive(Debug)]
pub enum Request {
    Shell { dialect: Dialect, command: String, cwd: PathBuf },
    File { access: Access, path: RawPath },
}

/// 판정. 막을 이유가 하나라도 있으면 묻지 않고 막는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    /// 사람이 승인해야 간다.
    Ask(Vec<Violation>),
    Block(Vec<Violation>),
}

/// 포트를 꽂은 보호 판정.
pub struct Guard<'p> {
    pub generated: &'p dyn GeneratedPatternsPort,
}

impl Guard<'_> {
    /// 경로의 표기를 얻지 못하면 판정할 수 없다. 부르는 쪽은 그때도 막는다.
    pub fn judge(&self, request: &Request) -> Result<Verdict, FsError> {
        let call = match request {
            Request::Shell { dialect, command, .. } => ToolCall::Shell {
                dialect: *dialect,
                command: command.clone(),
            },
            Request::File { access, path } => {
                let file = path.spellings()?;
                let end = |end: &[Spelling]| -> Result<Target, FsError> {
                    let spellings = end.iter().map(|at| self.spelling(&file, at)).collect::<Result<_, _>>()?;
                    Ok(Target { spellings })
                };
                let targets = [&file.here, &file.there]
                    .into_iter()
                    .filter(|spelled| !spelled.is_empty())
                    .map(|spelled| end(spelled))
                    .collect::<Result<_, _>>()?;
                ToolCall::File { access: *access, targets }
            }
        };
        let blocked = judge(&call, PROTECTED_PATHS);
        if !blocked.is_empty() {
            return Ok(Verdict::Block(blocked));
        }
        let asked = match (request, &call) {
            (_, ToolCall::File { access, targets }) => locked_files(*access, targets, LOCKED_PATHS),
            (Request::Shell { command, cwd, .. }, _) => {
                let mut asked = locked_words(command, LOCKED_PATHS);
                asked.retain(|hit| governed(cwd, &hit.file.to_string()));
                asked
            }
            (Request::File { .. }, ToolCall::Shell { .. }) => Vec::new(),
        };
        Ok(if asked.is_empty() { Verdict::Allow } else { Verdict::Ask(asked) })
    }

    /// 표기 하나를 그 표기의 위에서 가장 가까운 archcheck.toml 기준으로 본다(guard.py 의 `check_path`).
    fn spelling(&self, file: &Spellings, at: &Spelling) -> Result<guard_domain::Spelling, FsError> {
        let config = at.config_above()?;
        let base = config.as_ref().unwrap_or(at).as_path().parent().unwrap_or(Path::new(""));
        let generated = match &config {
            None => Generated::NoConfig,
            Some(config) => match self.generated.read(config) {
                GeneratedRead::Known(patterns) => Generated::Known(patterns),
                GeneratedRead::Unreadable => Generated::Unreadable {
                    target_is_the_config: names(file, at, &RawPath::new(config.as_path()).spellings()?),
                },
            },
        };
        Ok(guard_domain::Spelling {
            rel: at.as_posix_below(base),
            full: at.as_posix(),
            generated,
        })
    }
}

/// 명령을 부른 폴더나 명령이 가리키는 파일이 archcheck.toml 이 있는 레포에 드는가. 볼 수 없는 자리는 들지 않는다고 본다.
fn governed(cwd: &Path, name: &str) -> bool {
    let inside = |file: PathBuf| -> Result<bool, FsError> {
        for at in RawPath::new(file).spellings()?.each() {
            if at.config_above()?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    };
    [cwd.join(CONFIG_NAME), cwd.join(name)]
        .into_iter()
        .any(|file| inside(file).unwrap_or(false))
}

/// `file` 의 표기 `at` 이 설정 파일 `config` 를 가리키는가. 깨진 설정 파일 자신은 고칠 수 있어야 한다.
/// Python 판의 표기는 Python 판처럼 설정 파일의 Python 판 표기와 글자로 견준다. 별칭으로 가리킨 설정 파일은 그래서 설정 파일로 보지 않는다.
/// 그 밖의 표기는 두 파일의 표기 가운데 겹치는 것이 있으면 같은 파일이다. 링크인 폴더를 거친 경로로 설정 파일을 고칠 때가 그렇다.
fn names(file: &Spellings, at: &Spelling, config: &Spellings) -> bool {
    if at.is_pythons() {
        config.each().any(|own| own.is_pythons() && own.as_path() == at.as_path())
    } else {
        file.each().any(|any| config.each().any(|own| own.as_path() == any.as_path()))
    }
}
