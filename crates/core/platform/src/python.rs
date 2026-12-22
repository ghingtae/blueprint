//! archcheck.py 의 `file_ends` 가 내던 두 표기. Python 판은 이 표기로 보호 경로를 판정했다.
//!
//! Python 판의 절차를 줄마다 옮긴다. 더 나은 표기로 "고치지" 않는다. 고친 표기는 다른 후보로 따로 더한다([`crate::resolve::spellings`]).
//! 옮긴 대상은 `archcheck.py` 의 `on_disk`, `on_disk_file`, `disk_name` 과 그것이 부르는 CPython 3.15 의
//! `pathlib.Path.resolve`(`posixpath.realpath`, `ntpath.realpath`), `os.path.samefile` 이다.
//!
//! Python 판과 다른 곳은 하나다. Python 판이 삼키던 파일시스템 오류(권한, 그 밖의 I/O)를 돌려준다. 부르는 쪽이 호출을 막는다.
//! "없다"와 순환은 Python 판처럼 다룬다.

#[cfg(unix)]
mod posix;

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::resolve::{alike, unlisted};
use crate::{FsError, is_absent};

/// `file_ends` 의 결과. 링크가 아니면 둘이 같다. Python 판은 그때 하나만 돌려줬다.
#[derive(Debug)]
pub(crate) struct FileEnds {
    /// `on_disk_file(path)`. 놓인 자리.
    pub(crate) here: PathBuf,
    /// `on_disk(path)`. 링크가 가리키는 자리. 순환하는 링크도 Python 3.13 부터는 경로가 나온다.
    pub(crate) there: PathBuf,
}

pub(crate) fn file_ends(path: &Path) -> Result<FileEnds, FsError> {
    Ok(FileEnds {
        here: on_disk_file(path)?,
        there: on_disk(path)?,
    })
}

fn on_disk(path: &Path) -> Result<PathBuf, FsError> {
    let mut out = PathBuf::new();
    for part in resolve(path)?.components() {
        match part {
            Component::Normal(name) => {
                let name = disk_name(&out, name)?;
                out.push(name);
            }
            other => out.push(other.as_os_str()),
        }
    }
    Ok(out)
}

/// `path.parent` 와 `path.name` 은 pathlib 이 글자로 가른다. 마지막 조각이 `..` 이면 그것이 이름이다.
fn on_disk_file(path: &Path) -> Result<PathBuf, FsError> {
    let name = match path.components().next_back() {
        Some(Component::Normal(name)) => name,
        Some(Component::ParentDir) => OsStr::new(".."),
        _ => return on_disk(path),
    };
    let parent = path.parent().filter(|parent| !parent.as_os_str().is_empty());
    let mut out = on_disk(parent.unwrap_or(Path::new(".")))?;
    let name = disk_name(&out, name)?;
    out.push(name);
    Ok(out)
}

#[cfg(unix)]
fn resolve(path: &Path) -> Result<PathBuf, FsError> {
    posix::realpath(path)
}

#[cfg(windows)]
fn resolve(path: &Path) -> Result<PathBuf, FsError> {
    final_path(path)
}

/// archcheck.py 의 `disk_name`. 폴더에 그대로 적혀 있지 않은 이름은, 닮은 이름 가운데 같은 파일을 여는 첫 이름으로 바꾼다.
/// 그런 이름이 없으면 요청한 글자 그대로다. 글자로 닮지 않은 별칭(8.3 짧은 이름)이 그래서 그대로 남는다.
/// 견주다가 한쪽을 열지 못하면(대상 없는 링크, 순환) Python 판은 거기서 멈추고 요청한 글자를 돌려줬다.
fn disk_name(parent: &Path, part: &OsStr) -> Result<OsString, FsError> {
    let Some((_, names)) = unlisted(parent, part)? else {
        return Ok(part.to_owned());
    };
    let wanted = parent.join(part);
    for name in alike(part, names).0 {
        match same_target(&parent.join(&name), &wanted)? {
            Some(true) => return Ok(name),
            Some(false) => {}
            None => break,
        }
    }
    Ok(part.to_owned())
}

/// 링크를 따라간 두 경로가 같은 파일인가(`os.path.samefile`). 한쪽이라도 열 대상이 없거나 순환하면 `None` 이다.
#[cfg(unix)]
fn same_target(one: &Path, other: &Path) -> Result<Option<bool>, FsError> {
    use std::os::unix::fs::MetadataExt;

    let followed = |path: &Path| match fs::metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(e) if is_absent(&e) => Ok(None),
        Err(e) => match crate::resolve::real_path(path) {
            Err(FsError::Loop { .. }) => Ok(None),
            _ => Err(FsError::new(path, e)),
        },
    };
    let (Some(one), Some(other)) = (followed(one)?, followed(other)?) else {
        return Ok(None);
    };
    Ok(Some((one.dev(), one.ino()) == (other.dev(), other.ino())))
}

/// Windows 에는 표준 라이브러리로 파일 번호를 얻을 길이 없어 운영체제가 답한 최종 경로를 견준다.
#[cfg(windows)]
fn same_target(one: &Path, other: &Path) -> Result<Option<bool>, FsError> {
    let followed = |path: &Path| match fs::canonicalize(path) {
        Ok(found) => Ok(Some(found)),
        Err(e) if is_absent(&e) => Ok(None),
        Err(e) => Err(FsError::new(path, e)),
    };
    let (Some(one), Some(other)) = (followed(one)?, followed(other)?) else {
        return Ok(None);
    };
    Ok(Some(one == other))
}

/// Windows 에서 Python 의 `Path.resolve()` 가 내는 경로. 있는 데까지는 운영체제가 답한 최종 경로(긴 이름, 폴더에 적힌 대소문자)고,
/// 없는 꼬리는 요청한 글자 그대로다. 대상 없는 링크는 운영체제가 답하지 못해 Python 판처럼 링크를 직접 따라간다.
#[cfg(windows)]
fn final_path(path: &Path) -> Result<PathBuf, FsError> {
    let mut head = crate::resolve::typed(path)?;
    let mut tail = Vec::new();
    loop {
        match fs::canonicalize(&head) {
            Ok(found) => {
                head = unprefixed(found);
                break;
            }
            Err(e) if is_absent(&e) => {}
            Err(e) => return Err(FsError::new(&head, e)),
        }
        match fs::symlink_metadata(&head) {
            Ok(meta) if meta.file_type().is_symlink() => {
                head = crate::resolve::real_path(&head)?;
                break;
            }
            Ok(_) => {}
            Err(e) if is_absent(&e) => {}
            Err(e) => return Err(FsError::new(&head, e)),
        }
        let (Some(parent), Some(name)) = (head.parent().map(Path::to_path_buf), head.file_name().map(OsStr::to_owned)) else {
            break;
        };
        tail.push(name);
        head = parent;
    }
    head.extend(tail.into_iter().rev());
    Ok(head)
}

/// `canonicalize` 가 붙인 `\\?\` 를 뗀다. Python 판도 뗀다.
#[cfg(windows)]
fn unprefixed(path: PathBuf) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path;
    };
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path
    }
}
