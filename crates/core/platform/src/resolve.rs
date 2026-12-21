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
/// 링크는 따라가지 않는다. 폴더의 다른 항목은 열지 않는다. 쓰는 쪽이 없는 FIFO 는 열면 끝나지 않고, 남이 잠근 파일은 열리지 않는다.
pub(crate) fn disk_name(parent: &Path, part: &OsStr) -> Result<OsString, FsError> {
    let wanted = parent.join(part);
    let meta = match fs::symlink_metadata(&wanted) {
        Ok(meta) => meta,
        Err(e) if is_absent(&e) => return Ok(part.to_owned()),
        Err(e) => return Err(FsError::new(&wanted, e)),
    };
    let names = match fs::read_dir(parent).and_then(|entries| entries.map(|e| e.map(|e| e.file_name())).collect::<io::Result<Vec<_>>>()) {
        Ok(names) => names,
        Err(e) if is_absent(&e) => return Ok(part.to_owned()),
        Err(e) => return Err(FsError::new(parent, e)),
    };
    if names.iter().any(|name| name == part) {
        return Ok(part.to_owned());
    }
    unlisted_name(parent, part, &meta, alike(part, names))
}

/// 폴더에 적힌 이름 가운데 NFC 정규화와 대소문자 접기가 `part` 와 같은 것.
fn alike(part: &OsStr, names: Vec<OsString>) -> Vec<OsString> {
    let Some(key) = part.to_str().map(fold) else {
        return Vec::new();
    };
    names
        .into_iter()
        .filter(|name| name.to_str().map(fold).as_ref() == Some(&key))
        .collect()
}

/// 있지만 폴더 목록에 그대로 적혀 있지 않은 이름의 디스크 표기. 대소문자나 정규화를 구분하지 않는 볼륨에서 생긴다.
/// 닮은 이름 가운데 같은 항목(장치와 inode 가 같다)을 고른다. 항목 자체를 재므로 대상 없는 링크와 FIFO 도 열지 않고 가린다.
#[cfg(unix)]
fn unlisted_name(parent: &Path, part: &OsStr, meta: &fs::Metadata, alike: Vec<OsString>) -> Result<OsString, FsError> {
    use std::os::unix::fs::MetadataExt;

    for name in alike {
        let candidate = parent.join(&name);
        match fs::symlink_metadata(&candidate) {
            Ok(other) if (other.dev(), other.ino()) == (meta.dev(), meta.ino()) => return Ok(name),
            Ok(_) => {}
            Err(e) if is_absent(&e) => {}
            Err(e) => return Err(FsError::new(&candidate, e)),
        }
    }
    Ok(part.to_owned())
}

/// 있지만 폴더 목록에 그대로 적혀 있지 않은 이름의 디스크 표기. Windows 에서는 대소문자 외에 8.3 짧은 이름(`SETTIN~1.JSO`)과
/// 끝의 점·공백(`settings.json.`)이 여기에 든다. 긴 이름은 운영체제에 묻는다. `canonicalize` 는 그 항목만 읽기 권한 없이 열어
/// 형제 파일의 권한과 잠금에 기대지 않는다. `parent` 는 이미 디스크 표기라 마지막 요소의 이름만 가져온다.
///
/// `canonicalize` 는 링크를 따라가므로 링크 자체의 이름은 이 길로 얻지 못한다. 링크는 닮은 이름이 하나일 때만 그 이름이고,
/// 그 밖에는 고르지 않고 오류다. 짧은 이름으로 가리킨 링크를 그대로 두면 보호 판정이 풀린다.
#[cfg(windows)]
fn unlisted_name(parent: &Path, part: &OsStr, meta: &fs::Metadata, alike: Vec<OsString>) -> Result<OsString, FsError> {
    let wanted = parent.join(part);
    if meta.file_type().is_symlink() {
        return only(alike).ok_or_else(|| {
            FsError::new(
                &wanted,
                io::Error::other("링크를 폴더에 적히지 않은 이름으로 가리켜 디스크에 적힌 이름을 정할 수 없다"),
            )
        });
    }
    let long = fs::canonicalize(&wanted).map_err(|e| FsError::new(&wanted, e))?;
    long.file_name()
        .map(OsStr::to_owned)
        .ok_or_else(|| FsError::new(&wanted, io::Error::other("운영체제가 돌려준 경로에 이름이 없다")))
}

#[cfg(windows)]
fn only(mut names: Vec<OsString>) -> Option<OsString> {
    if names.len() == 1 { names.pop() } else { None }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_names_that_fold_to_the_same_key_are_alike() {
        let names = ["Readme.md", "readme.md.bak", "STRASSE", ".env"].map(OsString::from).to_vec();
        assert_eq!(vec![OsString::from("Readme.md")], alike(OsStr::new("README.MD"), names.clone()));
        assert_eq!(vec![OsString::from("STRASSE")], alike(OsStr::new("stra\u{df}e"), names.clone()));
        assert!(alike(OsStr::new("ENV~1"), names).is_empty(), "8.3 짧은 이름은 닮은 이름이 없다");
    }
}
