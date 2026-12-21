//! 새 레포의 파일을 만든다. 덮어쓰지 않고, 만들다 실패하면 이번에 만든 것을 지운다.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use same_file::Handle;
use scaffold_application::port::CreateFailure;
use scaffold_domain::{Existing, PlannedFile, RelPath};

/// 조각마다 붙여 운영체제의 구분자로 된 경로를 만든다.
pub(crate) fn path_of(dir: &Path, rel: &RelPath) -> PathBuf {
    rel.parts().fold(dir.to_path_buf(), |path, part| path.join(part))
}

fn is_absent(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory)
}

/// 만들 자리에 이미 있는 것. 읽는 것은 일반 파일뿐이다. FIFO 나 장치를 읽으면 끝나지 않을 수 있다.
pub(crate) fn existing(path: &Path, content: &[u8]) -> Result<Existing, String> {
    let unreadable = |e: io::Error| format!("{}: {e}", path.display());
    // 링크는 따라가지 않고 묻는다. 대상 없는 링크도 그 자리에 "있는" 것이라 새로 만들 수 없다.
    let here = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if is_absent(&e) => return Ok(Existing::Missing),
        Err(e) => return Err(unreadable(e)),
    };
    let is_regular_file = if here.file_type().is_symlink() {
        match fs::metadata(path) {
            Ok(target) => target.is_file(),
            Err(e) if is_absent(&e) => false,
            Err(e) => return Err(unreadable(e)),
        }
    } else {
        here.is_file()
    };
    if !is_regular_file {
        return Ok(Existing::Different);
    }
    match fs::read(path) {
        Ok(found) if found == content => Ok(Existing::Same),
        Ok(_) => Ok(Existing::Different),
        // 방금 있던 것이 그 사이에 사라졌다. 다시 물으면 없다고 답할 자리다.
        Err(e) if is_absent(&e) => Ok(Existing::Missing),
        Err(e) => Err(unreadable(e)),
    }
}

/// 이번 실행이 만든 것. 실패하면 거꾸로 지운다.
#[derive(Default)]
struct Made {
    /// 경로와, 만들 때 연 파일의 신원. 되돌릴 때 그 자리의 파일이 아직 이 파일인지 확인한다.
    files: Vec<(PathBuf, Handle)>,
    dirs: Vec<PathBuf>,
}

pub(crate) fn create(dir: &Path, planned: &[&PlannedFile]) -> Result<Vec<PathBuf>, CreateFailure> {
    let mut made = Made::default();
    for file in planned {
        let path = path_of(dir, &file.path);
        if let Err(e) = create_one(dir, &path, &file.content, &mut made) {
            return Err(CreateFailure {
                cause: format!("{}: {e}", path.display()),
                left_behind: made.undo(),
            });
        }
    }
    Ok(made.files.into_iter().map(|(path, _)| path).collect())
}

/// `dir` 아래의 `path` 에 파일을 새로 만든다. 이미 있는 것(링크 포함)은 덮어쓰지 않는다.
fn create_one(dir: &Path, path: &Path, content: &[u8], made: &mut Made) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        made.create_dirs(dir, parent)?;
    }
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    made.files.push((path.to_path_buf(), Handle::from_file(file.try_clone()?)?));
    file.write_all(content)?;
    file.flush()
}

impl Made {
    /// `dir` 과 그 아래 `parent` 까지의 폴더를 만든다. 새로 만든 폴더만 적어 둔다.
    /// `dir` 자체는 사용자가 준 경로라 링크여도 따라간다. 그 아래의 폴더는 진짜 폴더여야 한다.
    /// 링크를 따라가면 레포 밖에 파일을 만들 수 있다.
    fn create_dirs(&mut self, dir: &Path, parent: &Path) -> io::Result<()> {
        self.create_missing(dir)?;
        let mut here = dir.to_path_buf();
        for part in parent.strip_prefix(dir).unwrap_or(Path::new("")).components() {
            here.push(part);
            match fs::symlink_metadata(&here) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    let message = format!("{} 는 심볼릭 링크다. 링크를 거쳐서는 만들지 않는다", here.display());
                    return Err(io::Error::new(io::ErrorKind::InvalidInput, message));
                }
                Ok(meta) if meta.is_dir() => {}
                Ok(_) => {
                    let message = format!("{} 는 폴더가 아니다", here.display());
                    return Err(io::Error::new(io::ErrorKind::NotADirectory, message));
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    fs::create_dir(&here)?;
                    self.dirs.push(here.clone());
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// `mkdir -p`. 링크를 따라간다.
    fn create_missing(&mut self, dir: &Path) -> io::Result<()> {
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
    /// 그 자리의 파일이 이번 실행이 만든 파일이 아니면(그 사이에 다른 작업자가 바꿔 놓았으면) 건드리지 않는다.
    fn undo(self) -> Vec<PathBuf> {
        let mut left = Vec::new();
        for (file, made) in self.files.into_iter().rev() {
            let still_ours = match Handle::from_path(&file) {
                Ok(now) => now == made,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(_) => {
                    left.push(file);
                    continue;
                }
            };
            // Windows 는 열린 파일이 든 폴더를 지우지 못한다. 지우기 전에 닫는다.
            drop(made);
            if !still_ours {
                continue;
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// 4차 리뷰 12번. 되돌릴 때 경로만 보고 지우면, 그 사이에 다른 작업자가 같은 자리에 둔 파일까지 지운다.
    #[test]
    fn undo_leaves_a_file_that_someone_else_put_in_the_same_place() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let (ours, theirs) = (tmp.path().join("a/ours.md"), tmp.path().join("a/theirs.md"));
        let mut made = Made::default();
        create_one(tmp.path(), &ours, b"ours", &mut made)?;
        create_one(tmp.path(), &theirs, b"first", &mut made)?;
        fs::remove_file(&theirs)?;
        fs::write(&theirs, "다른 작업자의 파일")?;
        let left = made.undo();
        assert!(!ours.exists(), "이번 실행이 만든 파일은 지운다");
        assert_eq!("다른 작업자의 파일", fs::read_to_string(&theirs)?);
        assert_eq!(vec![tmp.path().join("a")], left, "남의 파일이 든 폴더는 지우지 못해 남는다");
        Ok(())
    }
}
