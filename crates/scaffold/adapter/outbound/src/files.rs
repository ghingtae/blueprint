//! 새 레포의 파일을 만든다. 이번 실행만 쓰는 임시 폴더에 전부 만든 뒤 제자리로 옮긴다. 덮어쓰지 않는다.
//!
//! 제자리(다른 작업자와 같이 쓰는 폴더)에 놓은 것은 다시 지우지 않는다. 그 사이에 누가 고쳤는지 가려낼 길이 없다(설계 부록 Y 1번).
//! 놓기 전의 실패는 임시 폴더만 지우면 끝나고, 놓는 도중의 실패는 놓은 것을 남기고 알린다. 다시 돌리면 남은 것만 만든다.
//!
//! 임시 폴더는 놓을 자리(이미 있는 폴더)마다 그 안에 만든다(설계 부록 Z 6, 8번). 놓을 자리와 같은 파일시스템이라 옮기기가
//! 이름 바꾸기나 하드 링크로 끝나고, 그 폴더가 새 파일에 물려주는 것(그룹, 기본 ACL)이 임시 폴더를 거쳐 그대로 내려온다.
//!
//! 같은 대상 경로를 다른 프로세스가 동시에 바꾸는 상황은 지원하지 않는다(설계 12절).

use std::ffi::{OsStr, OsString};
use std::fs;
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

/// 만들 폴더가 디스크의 어디까지 있는가.
struct Site {
    /// 이미 있는 폴더 중 만들 폴더에 가장 가까운 것. 만들 폴더가 있으면 그 폴더다.
    base: PathBuf,
    /// `base` 아래에 아직 없는, 만들 폴더까지의 조각. 위에서부터다. 만들 폴더가 있으면 비어 있다.
    missing: Vec<OsString>,
}

/// 사용자가 준 경로라 링크여도 따라간다.
fn site(dir: &Path) -> io::Result<Site> {
    let mut missing = Vec::new();
    let mut here = dir;
    loop {
        let asked = if here.as_os_str().is_empty() { Path::new(".") } else { here };
        match fs::metadata(asked) {
            Ok(meta) if meta.is_dir() => {
                missing.reverse();
                let base = asked.to_path_buf();
                return Ok(Site { base, missing });
            }
            Ok(_) => return Err(not_a_dir(asked)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let (Some(name), Some(parent)) = (here.file_name(), here.parent()) else {
            let message = format!("{} 는 없는 폴더를 거치는 경로다", dir.display());
            return Err(io::Error::new(io::ErrorKind::InvalidInput, message));
        };
        missing.push(name.to_owned());
        here = parent;
    }
}

fn not_a_dir(path: &Path) -> io::Error {
    io::Error::new(io::ErrorKind::NotADirectory, format!("{} 는 폴더가 아니다", path.display()))
}

/// 이번 실행만 쓰는 폴더를 `parent` 에 만든다. 이름이 겹치면(죽은 실행이 남긴 것) 다음 번호로 넘어간다.
fn make_staging(parent: &Path) -> io::Result<PathBuf> {
    // 다른 사용자가 이 안을 읽거나 쓰지 못한다. 놓이는 것은 이 안에 평소 권한으로 만든 것이다.
    // Windows 에는 표준 라이브러리로 접근 권한을 정할 길이 없어 `parent` 의 것을 물려받는다(설계 부록 Z 5번).
    #[cfg(unix)]
    let builder = {
        let mut builder = fs::DirBuilder::new();
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder
    };
    #[cfg(not(unix))]
    let builder = fs::DirBuilder::new();
    let mut last = io::Error::from(io::ErrorKind::AlreadyExists);
    for attempt in 0..100 {
        let path = parent.join(format!(".bcode-new-service-{}-{attempt}", std::process::id()));
        match builder.create(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => last = e,
            Err(e) => return Err(e),
        }
    }
    Err(last)
}

/// 이번 실행이 만든 임시 폴더들. 놓을 자리마다 하나다.
#[derive(Default)]
struct Staging {
    /// 놓을 자리와 그 안의 임시 폴더.
    made: Vec<(PathBuf, PathBuf)>,
}

impl Staging {
    fn under(&mut self, parent: &Path) -> io::Result<PathBuf> {
        if let Some((_, staging)) = self.made.iter().find(|(of, _)| of == parent) {
            return Ok(staging.clone());
        }
        let staging = make_staging(parent)?;
        self.made.push((parent.to_path_buf(), staging.clone()));
        Ok(staging)
    }

    /// 지우지 못한 임시 폴더와 그 이유.
    fn remove(self) -> Option<String> {
        let left: Vec<String> = self
            .made
            .iter()
            .filter_map(|(_, staging)| fs::remove_dir_all(staging).err().map(|e| format!("{}: {e}", staging.display())))
            .collect();
        if left.is_empty() { None } else { Some(left.join(", ")) }
    }
}

/// 제자리에 한 번에 놓는 것 하나. 폴더는 그 안의 것까지 함께 놓인다.
#[derive(Debug, PartialEq)]
struct Unit {
    staged: PathBuf,
    dest: PathBuf,
    is_dir: bool,
}

impl Unit {
    /// 그 자리에 이미 무엇이 있으면 실패한다. 파일은 하드 링크로 놓는다. 이름 바꾸기는 Unix 에서 있던 파일을 말없이 덮어쓴다.
    /// 폴더의 이름 바꾸기는 그 자리에 빈 폴더가 있을 때만 그것을 갈아 치우고(Unix), 그 밖에는 실패한다.
    fn place(&self) -> io::Result<()> {
        if self.is_dir {
            return fs::rename(&self.staged, &self.dest);
        }
        match fs::hard_link(&self.staged, &self.dest) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => copy_new(&self.staged, &self.dest),
            done => done,
        }
    }
}

/// 하드 링크가 없는 파일시스템(FAT, exFAT, 일부 네트워크 드라이브)에서 파일을 놓는다. 있던 파일은 덮어쓰지 않는다.
/// 하드 링크가 다른 까닭으로 실패했다면 여기서도 만들지 못하고 그 까닭이 나온다.
fn copy_new(staged: &Path, dest: &Path) -> io::Result<()> {
    let mut to = fs::File::create_new(dest)?;
    let copied = fs::File::open(staged).and_then(|mut from| io::copy(&mut from, &mut to));
    copied.and_then(|_| to.sync_all()).map_err(|e| {
        let message = format!("쓰다가 실패해 덜 찬 파일이 남았다. 그 파일을 지우고 다시 돌린다: {e}");
        io::Error::new(e.kind(), message)
    })
}

/// 닫을 때에야 알려지는 쓰기 오류(NFS 의 공간·할당량 부족)를 `sync_all` 로 받는다. 놓치면 덜 찬 파일을 제자리에 놓는다.
fn write_new(path: &Path, content: &[u8]) -> io::Result<()> {
    let mut file = fs::File::create_new(path)?;
    file.write_all(content)?;
    file.sync_all()
}

/// 파일 하나를 놓을 자리.
struct Placement<'p> {
    /// 이미 있는 폴더 가운데 가장 깊은 것. 임시 폴더를 여기에 만든다.
    parent: PathBuf,
    /// `parent` 에 아직 없는 첫 조각. 이것이 제자리에 놓인다.
    top: &'p OsStr,
    /// 그 아래의 조각. 비어 있으면 `top` 이 파일이다.
    below: Vec<&'p OsStr>,
}

/// `site` 아래의 `rel` 을 놓으려면 어느 폴더에 무엇을 놓아야 하는가. 이미 있는 폴더는 지나간다.
/// 지나가는 폴더는 진짜 폴더여야 한다. 링크를 따라가면 레포 밖에 파일을 만들 수 있다.
fn placement<'p>(site: &'p Site, rel: &'p RelPath) -> io::Result<Placement<'p>> {
    let mut parts = site
        .missing
        .iter()
        .map(OsString::as_os_str)
        .chain(rel.parts().map(OsStr::new))
        .peekable();
    let mut parent = site.base.clone();
    while let Some(top) = parts.next() {
        let here = parent.join(top);
        let message = match fs::symlink_metadata(&here) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let below = parts.collect();
                return Ok(Placement { parent, top, below });
            }
            Err(e) => return Err(e),
            Ok(_) if parts.peek().is_none() => {
                let message = format!("{} 가 이미 있다", here.display());
                return Err(io::Error::new(io::ErrorKind::AlreadyExists, message));
            }
            Ok(meta) if meta.is_dir() => {
                parent = here;
                continue;
            }
            Ok(meta) if meta.file_type().is_symlink() => {
                format!("{} 는 심볼릭 링크다. 링크를 거쳐서는 만들지 않는다", here.display())
            }
            Ok(_) => return Err(not_a_dir(&here)),
        };
        return Err(io::Error::new(io::ErrorKind::InvalidInput, message));
    }
    Err(io::Error::new(io::ErrorKind::InvalidInput, "빈 경로"))
}

/// 임시 폴더에 전부 만들고, 놓을 것을 정한다. 제자리에는 임시 폴더만 만든다.
fn stage(dir: &Path, site: &Site, staging: &mut Staging, planned: &[&PlannedFile]) -> Result<Vec<Unit>, String> {
    let mut units = Vec::new();
    for file in planned {
        let unit = placement(site, &file.path).and_then(|at| {
            let top = staging.under(&at.parent)?.join(at.top);
            let staged = at.below.iter().fold(top.clone(), |path, part| path.join(part));
            staged.parent().map_or(Ok(()), fs::create_dir_all)?;
            write_new(&staged, &file.content)?;
            Ok(Unit {
                staged: top,
                dest: at.parent.join(at.top),
                is_dir: !at.below.is_empty(),
            })
        });
        match unit {
            Ok(unit) if units.contains(&unit) => {}
            Ok(unit) => units.push(unit),
            Err(e) => return Err(format!("{}: {e}", path_of(dir, &file.path).display())),
        }
    }
    Ok(units)
}

/// 차례로 놓는다. 실패하면 멈추고, 그때까지 놓은 것은 그대로 둔 채 알린다.
fn place_all(units: Vec<Unit>) -> (Vec<PathBuf>, Result<(), String>) {
    let mut placed = Vec::new();
    for unit in units {
        if let Err(e) = unit.place() {
            return (placed, Err(format!("{}: {e}", unit.dest.display())));
        }
        placed.push(unit.dest);
    }
    (placed, Ok(()))
}

pub(crate) fn create(dir: &Path, planned: &[&PlannedFile]) -> Result<Vec<PathBuf>, CreateFailure> {
    if planned.is_empty() {
        return Ok(Vec::new());
    }
    let site = site(dir).map_err(|e| CreateFailure {
        cause: format!("{}: {e}", dir.display()),
        placed: Vec::new(),
        staging_left: None,
    })?;
    let mut staging = Staging::default();
    let (placed, done) = match stage(dir, &site, &mut staging, planned) {
        Ok(units) => place_all(units),
        Err(e) => (Vec::new(), Err(e)),
    };
    match (done, staging.remove()) {
        (Ok(()), None) => Ok(planned.iter().map(|file| path_of(dir, &file.path)).collect()),
        (done, staging_left) => Err(CreateFailure {
            cause: done.err().unwrap_or_else(|| "임시 폴더를 지우지 못했다".to_owned()),
            placed,
            staging_left,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file_unit(staging: &Path, dir: &Path, name: &str) -> io::Result<Unit> {
        write_new(&staging.join(name), name.as_bytes())?;
        Ok(Unit {
            staged: staging.join(name),
            dest: dir.join(name),
            is_dir: false,
        })
    }

    /// 25차 리뷰 1번. 놓는 도중에 실패하면 이미 놓은 것을 지우지 않는다. 그 사이에 다른 작업자가 고쳤는지 가려낼 길이 없다.
    /// 여기서는 임시 폴더에 만든 뒤 놓기 전에 같은 이름의 파일이 생겼다.
    #[test]
    fn a_failure_while_placing_keeps_what_was_placed_and_overwrites_nothing() -> io::Result<()> {
        let (staging, dir) = (tempfile::tempdir()?, tempfile::tempdir()?);
        let units = ["a", "b", "c"]
            .iter()
            .map(|name| file_unit(staging.path(), dir.path(), name))
            .collect::<io::Result<Vec<_>>>()?;
        fs::write(dir.path().join("b"), "남의 것")?;
        let (placed, done) = place_all(units);
        assert_eq!(vec![dir.path().join("a")], placed);
        assert!(done.is_err_and(|e| e.contains('b')));
        assert_eq!("a", fs::read_to_string(dir.path().join("a"))?);
        assert_eq!("남의 것", fs::read_to_string(dir.path().join("b"))?);
        assert!(!dir.path().join("c").exists());
        Ok(())
    }

    /// 하드 링크가 없는 파일시스템에서 쓰는 길. 내용이 같고, 있던 파일은 덮어쓰지 않는다.
    #[test]
    fn a_file_is_copied_into_place_without_overwriting() -> io::Result<()> {
        let (staging, dir) = (tempfile::tempdir()?, tempfile::tempdir()?);
        let unit = file_unit(staging.path(), dir.path(), "a")?;
        copy_new(&unit.staged, &unit.dest)?;
        assert_eq!("a", fs::read_to_string(&unit.dest)?);
        fs::write(&unit.dest, "남의 것")?;
        let again = copy_new(&unit.staged, &unit.dest);
        assert_eq!(Some(io::ErrorKind::AlreadyExists), again.err().map(|e| e.kind()));
        assert_eq!("남의 것", fs::read_to_string(&unit.dest)?);
        Ok(())
    }
}
