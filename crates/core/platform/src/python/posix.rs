//! CPython 3.15 의 `posixpath.realpath(filename, strict=False)`.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use crate::{FsError, is_absent};

/// 아직 풀지 않은 것. `posixpath.realpath` 의 `rest` 에 든 것과 같다.
enum Todo {
    Part(Vec<u8>),
    /// 이 링크의 대상을 다 풀었다. 지금의 경로가 그 링크가 풀린 자리다.
    Resolved(Vec<u8>),
}

/// 링크를 푼 절대 경로. 없는 요소는 글자 그대로 붙인다.
/// 푸는 중인 링크를 다시 만나면(순환) 그 링크를 링크가 아닌 이름으로 두고 이어 간다. 링크를 따라가는 횟수에 한도가 없다.
pub(super) fn realpath(filename: &Path) -> Result<PathBuf, FsError> {
    let filename = filename.as_os_str().as_bytes();
    let parts_of = |text: &[u8]| {
        text.split(|byte| *byte == b'/')
            .rev()
            .map(|part| Todo::Part(part.to_vec()))
            .collect::<Vec<_>>()
    };
    let mut written = filename;
    while let Some(shorter) = written.strip_suffix(b"/") {
        written = shorter;
    }
    let mut rest = parts_of(written);
    let mut path = if filename.starts_with(b"/") {
        b"/".to_vec()
    } else {
        let cwd = std::env::current_dir().map_err(|e| FsError::new(Path::new("."), e))?;
        cwd.into_os_string().into_vec()
    };
    // 링크의 경로에서 다 풀린 자리로. 아직 푸는 중이면 `None` 이다.
    let mut seen: HashMap<Vec<u8>, Option<Vec<u8>>> = HashMap::new();
    while let Some(todo) = rest.pop() {
        let name = match todo {
            Todo::Resolved(link) => {
                seen.insert(link, Some(path.clone()));
                continue;
            }
            Todo::Part(name) => name,
        };
        if name.is_empty() || name == b"." {
            continue;
        }
        if name == b".." {
            path.truncate(path.iter().rposition(|byte| *byte == b'/').unwrap_or(0));
            if path.is_empty() {
                path.push(b'/');
            }
            continue;
        }
        let mut newpath = path.clone();
        if path != b"/" {
            newpath.push(b'/');
        }
        newpath.extend_from_slice(&name);
        let Some(target) = link_target(&newpath)? else {
            path = newpath;
            continue;
        };
        match seen.get(&newpath) {
            Some(Some(resolved)) => path.clone_from(resolved),
            Some(None) => path = newpath,
            None => {
                if target.starts_with(b"/") {
                    path = b"/".to_vec();
                }
                seen.insert(newpath.clone(), None);
                rest.push(Todo::Resolved(newpath));
                rest.extend(parts_of(&target));
            }
        }
    }
    Ok(PathBuf::from(OsString::from_vec(path)))
}

/// 링크면 적힌 대상. 링크가 아니거나 없으면 `None` 이다.
fn link_target(path: &[u8]) -> Result<Option<Vec<u8>>, FsError> {
    let path = Path::new(std::ffi::OsStr::from_bytes(path));
    let read = fs::symlink_metadata(path).and_then(|meta| {
        if meta.file_type().is_symlink() {
            fs::read_link(path).map(|target| Some(target.into_os_string().into_vec()))
        } else {
            Ok(None)
        }
    });
    match read {
        Ok(target) => Ok(target),
        Err(e) if is_absent(&e) => Ok(None),
        Err(e) => Err(FsError::new(path, e)),
    }
}
