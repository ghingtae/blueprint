//! 새 레포의 파일을 만든다. 이번 실행만 쓰는 임시 폴더에 전부 만든 뒤 제자리로 옮긴다. 덮어쓰지 않는다.
//!
//! 제자리(다른 작업자와 같이 쓰는 폴더)에 놓은 것은 다시 지우지 않는다. 그 사이에 누가 고쳤는지 가려낼 길이 없다(설계 부록 Y 1번).
//! 놓기 전의 실패는 임시 폴더만 지우면 끝나고, 놓는 도중의 실패는 놓은 것을 남기고 알린다. 다시 돌리면 남은 것만 만든다.

use std::ffi::OsString;
use std::fs;
use std::io;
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

/// 임시 폴더를 둘 자리. 놓을 자리와 같은 파일시스템이어야 옮기기가 한 번의 이름 바꾸기로 끝난다.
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

/// 이번 실행만 쓰는 폴더를 `base` 에 만든다. 이름이 겹치면(죽은 실행이 남긴 것) 다음 번호로 넘어간다.
fn make_staging(base: &Path) -> io::Result<PathBuf> {
    // 다른 사용자가 이 안을 읽거나 쓰지 못한다. 놓이는 것은 이 안에 평소 권한으로 만든 것이다.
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
        let path = base.join(format!(".bcode-new-service-{}-{attempt}", std::process::id()));
        match builder.create(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => last = e,
            Err(e) => return Err(e),
        }
    }
    Err(last)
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
            fs::rename(&self.staged, &self.dest)
        } else {
            fs::hard_link(&self.staged, &self.dest)
        }
    }
}

/// `dir` 아래의 `rel` 을 놓으려면 무엇을 옮겨야 하는가. 이미 있는 폴더는 지나가고, 처음 만나는 없는 조각이 놓을 것이다.
/// `dir` 아래의 폴더는 진짜 폴더여야 한다. 링크를 따라가면 레포 밖에 파일을 만들 수 있다.
fn unit_under(dir: &Path, staged_dir: &Path, rel: &RelPath) -> io::Result<Unit> {
    let (mut dest, mut staged) = (dir.to_path_buf(), staged_dir.to_path_buf());
    let mut parts = rel.parts().peekable();
    while let Some(part) = parts.next() {
        dest.push(part);
        staged.push(part);
        let is_dir = parts.peek().is_some();
        let message = match fs::symlink_metadata(&dest) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Unit { staged, dest, is_dir }),
            Err(e) => return Err(e),
            Ok(_) if !is_dir => {
                let message = format!("{} 가 이미 있다", dest.display());
                return Err(io::Error::new(io::ErrorKind::AlreadyExists, message));
            }
            Ok(meta) if meta.is_dir() => continue,
            Ok(meta) if meta.file_type().is_symlink() => {
                format!("{} 는 심볼릭 링크다. 링크를 거쳐서는 만들지 않는다", dest.display())
            }
            Ok(_) => return Err(not_a_dir(&dest)),
        };
        return Err(io::Error::new(io::ErrorKind::InvalidInput, message));
    }
    Err(io::Error::new(io::ErrorKind::InvalidInput, "빈 경로"))
}

/// 임시 폴더에 전부 만들고, 놓을 것을 정한다. 제자리는 읽기만 한다.
fn stage(dir: &Path, site: &Site, staging: &Path, planned: &[&PlannedFile]) -> Result<Vec<Unit>, String> {
    let staged_dir = site.missing.iter().fold(staging.to_path_buf(), |path, part| path.join(part));
    let mut units = Vec::new();
    for file in planned {
        let staged = path_of(&staged_dir, &file.path);
        let made = staged
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&staged, &file.content));
        let unit = made.and_then(|()| match site.missing.first() {
            // 만들 폴더가 아직 없으면 그 위의 없는 폴더째로 한 번에 놓는다.
            Some(top) => Ok(Unit {
                staged: staging.join(top),
                dest: site.base.join(top),
                is_dir: true,
            }),
            None => unit_under(dir, &staged_dir, &file.path),
        });
        match unit {
            Ok(unit) if units.contains(&unit) => {}
            Ok(unit) => units.push(unit),
            Err(e) => return Err(format!("{}: {e}", path_of(dir, &file.path).display())),
        }
    }
    Ok(units)
}

pub(crate) fn create(dir: &Path, planned: &[&PlannedFile]) -> Result<Vec<PathBuf>, CreateFailure> {
    if planned.is_empty() {
        return Ok(Vec::new());
    }
    let before_staging = |e: io::Error| CreateFailure {
        cause: format!("{}: {e}", dir.display()),
        placed: Vec::new(),
        staging_left: None,
    };
    let site = site(dir).map_err(before_staging)?;
    let staging = make_staging(&site.base).map_err(before_staging)?;
    let mut placed = Vec::new();
    let done = stage(dir, &site, &staging, planned).and_then(|units| {
        for unit in units {
            unit.place().map_err(|e| format!("{}: {e}", unit.dest.display()))?;
            placed.push(unit.dest);
        }
        Ok(())
    });
    let staging_left = fs::remove_dir_all(&staging).err().map(|e| format!("{}: {e}", staging.display()));
    match (done, staging_left) {
        (Ok(()), None) => Ok(planned.iter().map(|file| path_of(dir, &file.path)).collect()),
        (done, staging_left) => Err(CreateFailure {
            cause: done.err().unwrap_or_else(|| "임시 폴더를 지우지 못했다".to_owned()),
            placed,
            staging_left,
        }),
    }
}
