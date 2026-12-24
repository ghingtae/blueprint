//! 훅이 부르는 유스케이스. 고친 파일 하나, 셸 명령 뒤에 바뀐 파일들, 세션을 연 폴더를 본다.

use core_platform::{DiskFile, FsError, Presence, RawPath};

use crate::check::{Checker, Report};
use crate::port::{Changed, ChangedFilesPort};
use crate::workspace::{Gap, load};
use structure_domain::ConfigError;

/// 훅 한 번이 본 것.
#[derive(Debug)]
pub enum Outcome {
    /// 검사 대상이 아니다. 파일이 없거나 위로 올라가도 archcheck.toml 이 없다.
    Nothing,
    Config(ConfigError),
    Checked(Report),
}

/// 세션을 연 폴더가 구조 검사 대상 레포 안인가.
pub fn in_service(cwd: &RawPath) -> Result<bool, FsError> {
    Ok(cwd.on_disk()?.find_config_upward()?.is_some())
}

impl Checker<'_> {
    /// 방금 고친 파일을 검사한다. 심볼릭 링크는 놓인 자리와 가리키는 대상을 따로 본다. 둘의 설정 파일이 다를 수 있다.
    pub fn check_edited(&self, file: &RawPath) -> Result<Vec<Outcome>, FsError> {
        file.file_ends()?.each().map(|end| self.check_end(end)).collect()
    }

    fn check_end(&self, end: &DiskFile) -> Result<Outcome, FsError> {
        match end.presence() {
            Ok(Presence::File) => {}
            Ok(_) => return Ok(Outcome::Nothing),
            Err(e) => {
                return Ok(Outcome::Checked(Report {
                    gaps: vec![Gap::unknowable(&e)],
                    ..Report::default()
                }));
            }
        }
        let Some(config_file) = end.parent().find_config_upward()? else {
            return Ok(Outcome::Nothing);
        };
        Ok(match load(self.config, &config_file, None) {
            Ok(workspace) => Outcome::Checked(self.check_files(&workspace, std::slice::from_ref(end))),
            Err(e) => Outcome::Config(e),
        })
    }

    /// 셸 명령이 바꾼 파일을 검사한다. 무엇이 바뀌었는지 모르면 레포 전체를 검사한다.
    pub fn check_after_shell(&self, cwd: &RawPath, changed: &dyn ChangedFilesPort) -> Result<Outcome, FsError> {
        let Some(config_file) = cwd.on_disk()?.find_config_upward()? else {
            return Ok(Outcome::Nothing);
        };
        let workspace = match load(self.config, &config_file, None) {
            Ok(workspace) => workspace,
            Err(e) => return Ok(Outcome::Config(e)),
        };
        let raws = match changed.changed(&workspace.config_dir) {
            Changed::Files(raws) => raws,
            Changed::Unknown => return Ok(Outcome::Checked(self.check_repo(&workspace))),
        };
        let mut files = Vec::new();
        let mut gaps = Vec::new();
        for raw in &raws {
            match raw.file_ends() {
                Ok(ends) => files.extend(ends.each().cloned()),
                Err(e) => gaps.push(Gap::unknowable(&e)),
            }
        }
        let mut report = self.check_files(&workspace, &files);
        report.gaps.extend(gaps);
        Ok(Outcome::Checked(report))
    }
}
