//! 도구 호출 전 보호 판정(A09, A10)의 application. 유스케이스와 포트. domain 과 core 만 쓴다.

pub mod port;

use std::path::{Path, PathBuf};

use core_platform::{DiskFile, FsError, RawPath};
use core_types::{PROTECTED_PATHS, Violation};
use guard_domain::{Access, Dialect, Generated, Spelling, Target, ToolCall, judge};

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
                let targets = ends
                    .each()
                    .map(|end| self.target(end, ends.legacy_spelling(end)))
                    .collect::<Result<_, _>>()?;
                ToolCall::File { access: *access, targets }
            }
        };
        Ok(judge(&call, PROTECTED_PATHS))
    }

    /// 경로 하나를 가장 가까운 archcheck.toml 기준으로 본다. `legacy` 는 같은 파일을 Python 판이 적던 표기다.
    fn target(&self, end: &DiskFile, legacy: Option<&Path>) -> Result<Target, FsError> {
        let config = end.parent().find_config_upward()?;
        let base = config.as_ref().map_or_else(|| end.parent(), DiskFile::parent);
        let generated = match &config {
            None => Generated::NoConfig,
            Some(config) => match self.generated.read(config) {
                GeneratedRead::Known(patterns) => Generated::Known(patterns),
                GeneratedRead::Unreadable => Generated::Unreadable {
                    // Python 판은 표기를 견줬다. 설정 파일을 별칭으로 가리키면 그 파일로 보지 않고 막았다.
                    target_is_the_config: legacy.is_none_or(|legacy| legacy.file_name() == Some(end.file_name()))
                        && RawPath::new(config.as_path())
                            .file_ends()?
                            .each()
                            .any(|config_end| config_end == end),
                },
            },
        };
        let disk = Spelling {
            rel: base.report_path(end.as_path()).to_string(),
            full: slashed(end.as_path()),
        };
        // 두 표기는 조각의 수가 같다. 설정 폴더 아래의 조각만큼을 뒤에서 뗀 것이 그 표기의 상대 경로다.
        let legacy = legacy.map(|legacy| {
            let depth = disk.rel.split('/').count();
            let mut tail: Vec<_> = legacy.components().rev().take(depth).collect();
            tail.reverse();
            Spelling {
                rel: slashed(&tail.iter().collect::<PathBuf>()),
                full: slashed(legacy),
            }
        });
        Ok(Target { disk, legacy, generated })
    }
}

fn slashed(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    struct Unreadable;

    impl GeneratedPatternsPort for Unreadable {
        fn read(&self, _: &DiskFile) -> GeneratedRead {
            GeneratedRead::Unreadable
        }
    }

    /// 26차 리뷰 3번. 별칭으로 가리킨 파일은 Python 판이 적던 표기도 설정 폴더 기준으로 함께 낸다.
    /// 별칭을 받아 주는 볼륨이 시험 장비에 없어 그 표기는 직접 넣는다.
    #[test]
    fn the_legacy_spelling_is_made_relative_to_the_same_config_folder() -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        fs::create_dir_all(tmp.path().join("certs"))?;
        fs::write(tmp.path().join("archcheck.toml"), "generated = [")?;
        fs::write(tmp.path().join("certs/certificate.pemdata"), "")?;
        let guard = Guard { generated: &Unreadable };
        let target = |rel: &str, legacy: Option<&str>| -> Result<Target, FsError> {
            let end = RawPath::new(tmp.path().join(rel)).file_ends()?.here;
            let legacy = legacy.map(|legacy| end.parent().parent().unwrap_or_else(|| end.parent()).as_path().join(legacy));
            guard.target(&end, legacy.as_deref())
        };
        let aliased = target("certs/certificate.pemdata", Some("CERTS~1/CERTIF~1.pem"))?;
        assert_eq!("certs/certificate.pemdata", aliased.disk.rel);
        let legacy = aliased.legacy.ok_or("Python 판의 표기가 없다")?;
        assert_eq!("CERTS~1/CERTIF~1.pem", legacy.rel);
        assert!(legacy.full.ends_with("/CERTS~1/CERTIF~1.pem"), "{}", legacy.full);
        assert_eq!(None, target("certs/certificate.pemdata", None)?.legacy);

        let is_the_config = |target: Target| {
            target.generated
                == Generated::Unreadable {
                    target_is_the_config: true,
                }
        };
        assert!(is_the_config(target("archcheck.toml", None)?));
        assert!(
            !is_the_config(target("archcheck.toml", Some("ARCHCH~1.TOM"))?),
            "Python 판은 별칭으로 가리킨 설정 파일을 그 파일로 보지 않았다"
        );
        Ok(())
    }
}
