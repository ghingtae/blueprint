//! 새 레포의 파일을 만든다. 만들 자리에 바로 만든다. 덮어쓰지 않는다.
//!
//! 임시 폴더를 거치지 않는다(설계 부록 AA 3, 4, 7번). 파일이 폴더에서 물려받는 것(그룹, ACL)은 만든 자리에서 정해지고,
//! 다른 폴더에서 만들어 옮기면 그 폴더에 바로 만든 파일과 달라진다. 한 세대만 물려주는 ACL 이 그렇다.
//!
//! 만든 것은 다시 지우지 않는다. 다른 작업자와 같이 쓰는 폴더라 그 사이에 누가 고쳤는지 가려낼 길이 없다(설계 부록 Y 1번).
//! 만들기 전에 알 수 있는 실패(거칠 자리에 파일이나 링크가 있다, 만들 자리에 무엇이 있다)는 아무것도 만들기 전에 알린다.
//! 만드는 도중의 실패는 만든 것을 남기고 알린다. 다시 돌리면 남은 것만 만든다.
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

/// 파일 하나를 만들 자리.
struct Placement<'p> {
    /// 이미 있는 폴더 가운데 가장 깊은 것.
    parent: PathBuf,
    /// `parent` 에 아직 없는 첫 조각.
    top: &'p OsStr,
    /// 그 아래의 조각. 비어 있으면 `top` 이 파일이다.
    below: Vec<&'p OsStr>,
}

/// `site` 아래의 `rel` 을 만들려면 어느 폴더에 무엇을 만들어야 하는가. 이미 있는 폴더는 지나간다.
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

/// 이번 실행이 만든 것.
#[derive(Default)]
struct Made {
    /// 만든 파일과 폴더. 폴더 안에 만든 것은 따로 적지 않는다.
    placed: Vec<PathBuf>,
    /// 새로 만들었지만 내용을 다 쓰지 못한 파일.
    partial: Option<PathBuf>,
}

impl Made {
    /// 없는 폴더를 위에서부터 하나씩 만들고 파일을 새로 연다. 그 자리에 무엇이 있으면 실패한다.
    /// `fill` 이 실패하면 덜 찬 파일이 남는다. 지우지 않고 적어 둔다.
    fn file(&mut self, at: &Placement<'_>, fill: impl FnOnce(&mut fs::File) -> io::Result<()>) -> io::Result<()> {
        let mut path = at.parent.join(at.top);
        for part in &at.below {
            fs::create_dir(&path)?;
            self.note(&path);
            path.push(part);
        }
        let mut file = fs::File::create_new(&path)?;
        if let Err(e) = fill(&mut file) {
            self.partial = Some(path);
            return Err(e);
        }
        self.note(&path);
        Ok(())
    }

    fn note(&mut self, path: &Path) {
        if !self.placed.iter().any(|placed| path.starts_with(placed)) {
            self.placed.push(path.to_path_buf());
        }
    }
}

/// 닫을 때에야 알려지는 쓰기 오류(NFS 의 공간·할당량 부족)를 `sync_all` 로 받는다.
fn write_all(content: &[u8]) -> impl FnOnce(&mut fs::File) -> io::Result<()> {
    move |file| {
        file.write_all(content)?;
        file.sync_all()
    }
}

pub(crate) fn create(dir: &Path, planned: &[&PlannedFile]) -> Result<Vec<PathBuf>, CreateFailure> {
    if planned.is_empty() {
        return Ok(Vec::new());
    }
    let mut made = Made::default();
    let failed = |made: Made, at: &Path, e: &io::Error| CreateFailure {
        cause: format!("{}: {e}", at.display()),
        placed: made.placed,
        partial: made.partial,
    };
    let site = match site(dir) {
        Ok(site) => site,
        Err(e) => return Err(failed(made, dir, &e)),
    };
    // 만들기 전에 알 수 있는 실패는 여기서 끝난다. 아무것도 만들지 않았다.
    for file in planned {
        if let Err(e) = placement(&site, &file.path) {
            return Err(failed(made, &path_of(dir, &file.path), &e));
        }
    }
    for file in planned {
        let done = placement(&site, &file.path).and_then(|at| made.file(&at, write_all(&file.content)));
        if let Err(e) = done {
            return Err(failed(made, &path_of(dir, &file.path), &e));
        }
    }
    Ok(planned.iter().map(|file| path_of(dir, &file.path)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 27차 리뷰 7번. 파일을 새로 연 뒤 쓰다가 실패하면 덜 찬 파일이 남는다. 지우지 않고, 남았다고 알린다.
    /// 앞서 만든 것은 만든 것으로 따로 알린다.
    #[test]
    fn a_file_that_could_not_be_filled_is_reported_as_left_partial() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let at = |top: &'static str, below: &'static [&'static str]| Placement {
            parent: dir.path().to_path_buf(),
            top: OsStr::new(top),
            below: below.iter().map(OsStr::new).collect(),
        };
        let mut made = Made::default();
        made.file(&at("a", &["b.txt"]), write_all(b"b"))?;
        let full = |file: &mut fs::File| {
            file.write_all(b"half")?;
            Err(io::Error::from(io::ErrorKind::StorageFull))
        };
        let failed = made.file(&at("c.txt", &[]), full);
        assert_eq!(Some(io::ErrorKind::StorageFull), failed.err().map(|e| e.kind()));
        assert_eq!(vec![dir.path().join("a")], made.placed, "폴더 안에 만든 것은 폴더로 알린다");
        assert_eq!(Some(dir.path().join("c.txt")), made.partial);
        assert_eq!("half", fs::read_to_string(dir.path().join("c.txt"))?);
        Ok(())
    }
}
