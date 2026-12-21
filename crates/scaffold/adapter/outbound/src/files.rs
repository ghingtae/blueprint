//! 새 레포의 파일을 만든다. 덮어쓰지 않고, 만들다 실패하면 이번에 만든 것을 지운다.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use scaffold_application::port::CreateFailure;
use scaffold_domain::{Existing, PlannedFile, RelPath};

/// 조각마다 붙여 운영체제의 구분자로 된 경로를 만든다.
pub(crate) fn path_of(dir: &Path, rel: &RelPath) -> PathBuf {
    rel.parts().fold(dir.to_path_buf(), |path, part| path.join(part))
}

fn is_absent(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory)
}

pub(crate) fn existing(path: &Path, content: &[u8]) -> Result<Existing, String> {
    let unreadable = |e: io::Error| format!("{}: {e}", path.display());
    // 링크는 따라가지 않고 묻는다. 대상 없는 링크도 그 자리에 "있는" 것이라 새로 만들 수 없다.
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if is_absent(&e) => return Ok(Existing::Missing),
        Err(e) => return Err(unreadable(e)),
    };
    if meta.is_dir() {
        return Ok(Existing::Different);
    }
    match fs::read(path) {
        Ok(found) if found == content => Ok(Existing::Same),
        Ok(_) => Ok(Existing::Different),
        Err(e) if is_absent(&e) || meta.file_type().is_symlink() => Ok(Existing::Different),
        Err(e) => Err(unreadable(e)),
    }
}

/// 이번 실행이 만든 것. 실패하면 거꾸로 지운다.
#[derive(Default)]
struct Made {
    files: Vec<PathBuf>,
    dirs: Vec<PathBuf>,
}

pub(crate) fn create(dir: &Path, planned: &[&PlannedFile]) -> Result<Vec<PathBuf>, CreateFailure> {
    let mut made = Made::default();
    for file in planned {
        let path = path_of(dir, &file.path);
        if let Err(e) = create_one(&path, &file.content, &mut made) {
            return Err(CreateFailure {
                cause: format!("{}: {e}", path.display()),
                left_behind: made.undo(),
            });
        }
    }
    Ok(made.files)
}

fn create_one(path: &Path, content: &[u8], made: &mut Made) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        made.create_dirs(parent)?;
    }
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    made.files.push(path.to_path_buf());
    file.write_all(content)?;
    file.flush()
}

impl Made {
    /// `mkdir -p`. 새로 만든 폴더만 적어 둔다.
    fn create_dirs(&mut self, dir: &Path) -> io::Result<()> {
        let mut missing = Vec::new();
        let mut cursor = Some(dir);
        while let Some(here) = cursor.filter(|here| !here.as_os_str().is_empty()) {
            match fs::metadata(here) {
                Ok(_) => break,
                Err(e) if e.kind() == io::ErrorKind::NotFound => missing.push(here),
                Err(e) => return Err(e),
            }
            cursor = here.parent();
        }
        for here in missing.into_iter().rev() {
            fs::create_dir(here)?;
            self.dirs.push(here.to_path_buf());
        }
        Ok(())
    }

    /// 만든 것을 거꾸로 지우고, 지우지 못한 것을 돌려준다.
    fn undo(self) -> Vec<PathBuf> {
        let mut left = Vec::new();
        for file in self.files.into_iter().rev() {
            match fs::remove_file(&file) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(_) => left.push(file),
            }
        }
        for dir in self.dirs.into_iter().rev() {
            match fs::remove_dir(&dir) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(_) => left.push(dir),
            }
        }
        left
    }
}
