//! 경로를 디스크 표기로 바꾸는 절차. 지난 리뷰의 결함이 몰린 곳이라 운영체제의 `canonicalize` 에 맡기지 않고 직접 푼다.
//! `canonicalize` 는 없는 경로에서 실패하고 Windows 에서는 `\\?\` 접두사를 붙인다.

use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};
use std::{fs, io};

use unicode_normalization::UnicodeNormalization;

use crate::{FsError, Presence, is_absent, presence_of};

/// 링크를 이만큼 따라가도 끝나지 않으면 순환으로 본다. Linux 의 한도와 같다.
const MAX_LINK_HOPS: usize = 40;

pub(crate) fn on_disk(path: &Path) -> Result<PathBuf, FsError> {
    let real = real_path(path)?;
    let mut out = PathBuf::new();
    for part in real.components() {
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

/// 심볼릭 링크를 푼 절대 경로. 없는 요소는 글자 그대로 붙인다(Python 의 `Path.resolve()` 와 같다).
fn real_path(path: &Path) -> Result<PathBuf, FsError> {
    let absolute = std::path::absolute(path).map_err(|e| FsError::new(path, e))?;
    let mut pending: Vec<OsString> = absolute.components().rev().map(|c| c.as_os_str().to_owned()).collect();
    let mut out = PathBuf::new();
    let mut hops = 0;
    while let Some(part) = pending.pop() {
        match Path::new(&part).components().next() {
            Some(Component::CurDir) | None => {}
            Some(Component::ParentDir) => {
                out.pop();
            }
            Some(Component::Prefix(_) | Component::RootDir) => out.push(&part),
            Some(Component::Normal(_)) => {
                let candidate = out.join(&part);
                match fs::symlink_metadata(&candidate) {
                    Ok(meta) if meta.file_type().is_symlink() => {
                        hops += 1;
                        if hops > MAX_LINK_HOPS {
                            return Err(FsError::Loop { path: path.to_path_buf() });
                        }
                        let target = fs::read_link(&candidate).map_err(|e| FsError::new(&candidate, e))?;
                        pending.extend(target.components().rev().map(|c| c.as_os_str().to_owned()));
                    }
                    Ok(_) => out = candidate,
                    Err(e) if is_absent(&e) => out = candidate,
                    Err(e) => return Err(FsError::new(&candidate, e)),
                }
            }
        }
    }
    Ok(out)
}

/// `parent` 안에서 `part` 의 디스크 표기. 아직 없는 이름은 그대로 돌려준다(새로 만들 파일은 정상이다).
/// 이름이 그대로 있으면 그 이름을, 없으면 NFC 정규화와 대소문자 접기가 같으면서 같은 파일인 항목을 고른다.
pub(crate) fn disk_name(parent: &Path, part: &OsStr) -> Result<OsString, FsError> {
    let wanted = parent.join(part);
    match fs::symlink_metadata(&wanted) {
        Ok(_) => {}
        Err(e) if is_absent(&e) => return Ok(part.to_owned()),
        Err(e) => return Err(FsError::new(&wanted, e)),
    }
    let names = match fs::read_dir(parent).and_then(|entries| entries.map(|e| e.map(|e| e.file_name())).collect::<io::Result<Vec<_>>>()) {
        Ok(names) => names,
        Err(e) if is_absent(&e) => return Ok(part.to_owned()),
        Err(e) => return Err(FsError::new(parent, e)),
    };
    if names.iter().any(|name| name == part) {
        return Ok(part.to_owned());
    }
    let Some(key) = part.to_str().map(fold) else {
        return Ok(part.to_owned());
    };
    for name in names {
        if name.to_str().map(fold).as_ref() != Some(&key) {
            continue;
        }
        let candidate = parent.join(&name);
        match same_file::is_same_file(&candidate, &wanted) {
            Ok(true) => return Ok(name),
            Ok(false) => {}
            // 대상 없는 링크는 어느 것과도 같은 파일이 아니다.
            Err(e) if is_absent(&e) => {}
            Err(e) => return Err(FsError::new(&candidate, e)),
        }
    }
    Ok(part.to_owned())
}

/// Python 의 `unicodedata.normalize("NFC", s).casefold()` 와 같은 키. `to_lowercase` 는 `ß` 를 접지 않는다.
fn fold(name: &str) -> String {
    caseless::default_case_fold_str(&name.nfc().collect::<String>())
}

/// 폴더 안에서 만난 심볼릭 링크가 무엇을 가리키는가. 대상이 없거나 순환하는 링크는 `Absent` 다.
pub(crate) fn link_target_presence(link: &Path) -> Result<Presence, FsError> {
    match real_path(link) {
        Ok(target) => presence_of(&target),
        Err(FsError::Loop { .. }) => Ok(Presence::Absent),
        Err(e) => Err(e),
    }
}
