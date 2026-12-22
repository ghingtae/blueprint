//! 경로를 디스크 표기로 바꾸는 절차. 지난 리뷰의 결함이 몰린 곳이라 운영체제의 `canonicalize` 에 맡기지 않고 직접 푼다.
//! `canonicalize` 는 없는 경로에서 실패하고 Windows 에서는 `\\?\` 접두사를 붙인다.

use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};
use std::{fs, io};

use unicode_normalization::UnicodeNormalization;

use crate::{FsError, Presence, is_absent, presence_of};

/// 링크를 이만큼 따라가도 끝나지 않으면 순환으로 본다. Linux 의 한도와 같다.
const MAX_LINK_HOPS: usize = 40;

/// 한 경로의 두 표기. 가리키는 것은 같다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Spelled {
    /// 디스크에 적힌 표기.
    pub(crate) disk: PathBuf,
    /// Python 판이 쓰던 표기. 글자로 닮지 않은 별칭(8.3 짧은 이름, 끝의 점)은 요청한 글자 그대로 둔다.
    /// Python 판은 이 표기로 보호 경로를 판정했다. 별칭이 없으면 `disk` 와 같다(26차 리뷰 3번).
    pub(crate) legacy: PathBuf,
}

impl Spelled {
    fn push(&mut self, parent_of: &OsStr, disk: &OsStr) {
        self.legacy.push(legacy_name(parent_of, disk));
        self.disk.push(disk);
    }
}

pub(crate) fn on_disk(path: &Path) -> Result<Spelled, FsError> {
    let real = real_path(path)?;
    let mut out = Spelled {
        disk: PathBuf::new(),
        legacy: PathBuf::new(),
    };
    for part in real.components() {
        match part {
            Component::Normal(name) => {
                let disk = disk_name(&out.disk, name)?;
                out.push(name, &disk);
            }
            other => {
                out.disk.push(other.as_os_str());
                out.legacy.push(other.as_os_str());
            }
        }
    }
    Ok(out)
}

/// 파일 경로의 놓인 자리. 폴더 부분만 링크를 풀고 파일 이름은 표기만 맞춘다.
pub(crate) fn on_disk_file(path: &Path) -> Result<Spelled, FsError> {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return on_disk(path);
    };
    let mut out = on_disk(if parent.as_os_str().is_empty() { Path::new(".") } else { parent })?;
    let disk = disk_name(&out.disk, name)?;
    out.push(name, &disk);
    Ok(out)
}

/// Python 판의 `disk_name` 이 돌려주던 이름. 닮은 이름으로만 바꾸고, 닮지 않은 별칭은 요청한 `part` 그대로 뒀다.
fn legacy_name<'n>(part: &'n OsStr, disk: &'n OsStr) -> &'n OsStr {
    match (part.to_str(), disk.to_str()) {
        (Some(part), Some(disk)) if fold(part) == fold(disk) => OsStr::new(disk),
        _ => part,
    }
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
fn disk_name(parent: &Path, part: &OsStr) -> Result<OsString, FsError> {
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
    unlisted_name(parent, part, &meta, names)
}

/// 폴더에 적힌 이름을 NFC 정규화와 대소문자 접기가 `part` 와 같은 것과 그 밖의 것으로 가른다.
fn alike(part: &OsStr, names: Vec<OsString>) -> (Vec<OsString>, Vec<OsString>) {
    let key = part.to_str().map(fold);
    names.into_iter().partition(|name| key.is_some() && name.to_str().map(fold) == key)
}

/// 있지만 폴더 목록에 그대로 적혀 있지 않은 이름의 디스크 표기. 대소문자나 정규화를 구분하지 않는 볼륨에서 생긴다.
/// 같은 항목(장치와 inode 가 같다)인 이름을 고른다. 항목 자체를 재므로 대상 없는 링크와 FIFO 도 열지 않고 가린다.
#[cfg(unix)]
fn unlisted_name(parent: &Path, part: &OsStr, meta: &fs::Metadata, names: Vec<OsString>) -> Result<OsString, FsError> {
    use std::os::unix::fs::MetadataExt;

    pick(part, names, |name| {
        let candidate = parent.join(name);
        match fs::symlink_metadata(&candidate) {
            Ok(other) => Ok((other.dev(), other.ino()) == (meta.dev(), meta.ino())),
            Err(e) if is_absent(&e) => Ok(false),
            Err(e) => Err(FsError::new(&candidate, e)),
        }
    })?
    .ok_or_else(|| {
        let unknown = io::Error::other("있는 항목인데 폴더에 적힌 이름을 정할 수 없다");
        FsError::new(&parent.join(part), unknown)
    })
}

/// `names` 가운데 `part` 로 열리는 항목의 이름. `same` 은 그 이름이 `part` 와 같은 항목인지 답한다.
/// 닮은 이름을 먼저 본다. 닮지 않은 이름이 하드 링크로 같은 항목이어도 닮은 것이 `part` 가 가리킨 이름이다.
/// 닮은 것이 없으면 글자로는 닮지 않은 별칭이다(VFAT 의 끝의 점 `keystore.properties.` 과 8.3 짧은 이름, 이 코드와 접는 법이 다른 볼륨).
/// 어느 쪽이든 같은 항목인 이름이 하나일 때만 그 이름이고, 없거나 여럿이면 `None` 이다. 요청한 글자 그대로 돌려주면 보호 판정이 별칭에 풀린다.
/// 닮은 이름 여럿이 같은 항목이면(대소문자만 구분하는 볼륨의 하드 링크 `é.rs` 와 `É.rs`) 폴더 목록의 순서로 고르지 않는다(26차 리뷰 10번).
#[cfg(any(unix, test))]
fn pick(part: &OsStr, names: Vec<OsString>, mut same: impl FnMut(&OsStr) -> Result<bool, FsError>) -> Result<Option<OsString>, FsError> {
    let (alike, others) = alike(part, names);
    for group in [alike, others] {
        let mut found = Vec::new();
        for name in group {
            if same(&name)? {
                found.push(name);
            }
        }
        if !found.is_empty() {
            return Ok(if found.len() == 1 { found.pop() } else { None });
        }
    }
    Ok(None)
}

/// 있지만 폴더 목록에 그대로 적혀 있지 않은 이름의 디스크 표기. Windows 에서는 대소문자 외에 8.3 짧은 이름(`SETTIN~1.JSO`)과
/// 끝의 점·공백(`settings.json.`)이 여기에 든다. 긴 이름은 운영체제에 묻는다. `canonicalize` 는 그 항목만 읽기 권한 없이 열어
/// 형제 파일의 권한과 잠금에 기대지 않는다. `parent` 는 이미 디스크 표기라 마지막 요소의 이름만 가져온다.
///
/// `canonicalize` 는 링크를 따라가므로 링크 자체의 이름은 이 길로 얻지 못한다. 링크는 닮은 이름이 하나일 때만 그 이름이고,
/// 그 밖에는 고르지 않고 오류다. 짧은 이름으로 가리킨 링크를 그대로 두면 보호 판정이 풀린다.
#[cfg(windows)]
fn unlisted_name(parent: &Path, part: &OsStr, meta: &fs::Metadata, names: Vec<OsString>) -> Result<OsString, FsError> {
    let wanted = parent.join(part);
    if meta.file_type().is_symlink() {
        return only(alike(part, names).0).ok_or_else(|| {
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

    fn names(listed: &[&str]) -> Vec<OsString> {
        listed.iter().map(OsString::from).collect()
    }

    #[test]
    fn only_names_that_fold_to_the_same_key_are_alike() {
        let listed = || names(&["Readme.md", "readme.md.bak", "STRASSE", ".env"]);
        assert_eq!(names(&["Readme.md"]), alike(OsStr::new("README.MD"), listed()).0);
        assert_eq!(names(&["STRASSE"]), alike(OsStr::new("stra\u{df}e"), listed()).0);
        assert!(
            alike(OsStr::new("ENV~1"), listed()).0.is_empty(),
            "8.3 짧은 이름은 닮은 이름이 없다"
        );
    }

    /// 25차 리뷰 3번. Linux 의 VFAT 는 `keystore.properties.` 로 `keystore.properties` 를 연다. 닮은 이름이 없다고 요청한 글자를
    /// 그대로 돌려주면 보호 판정이 풀린다. 같은 항목인 이름을 찾고, 정하지 못하면 답하지 않는다.
    #[test]
    fn an_alias_that_does_not_look_like_any_listed_name_is_never_passed_through() -> Result<(), FsError> {
        let listed = || names(&["keystore.properties", "notes.md", "backup"]);
        let is = |wanted: &'static [&'static str]| move |name: &OsStr| Ok(wanted.iter().any(|w| name == *w));
        let alias = OsStr::new("keystore.properties.");
        assert_eq!(
            Some(OsString::from("keystore.properties")),
            pick(alias, listed(), is(&["keystore.properties"]))?
        );
        assert_eq!(None, pick(alias, listed(), is(&[]))?, "같은 항목을 찾지 못했다");
        assert_eq!(
            None,
            pick(alias, listed(), is(&["keystore.properties", "backup"]))?,
            "하드 링크라 어느 이름인지 정할 수 없다"
        );
        assert_eq!(
            Some(OsString::from("notes.md")),
            pick(OsStr::new("NOTES.MD"), listed(), is(&["notes.md", "backup"]))?,
            "닮은 이름이 같은 항목이면 닮지 않은 하드 링크가 있어도 그 이름이다"
        );
        Ok(())
    }

    /// 26차 리뷰 10번. 닮은 이름 둘이 같은 항목이면 먼저 적힌 쪽을 골랐다. 요청이 어느 이름을 가리켰는지 알 수 없다.
    #[test]
    fn two_alike_names_for_one_entry_are_not_picked_by_listing_order() -> Result<(), FsError> {
        let decomposed = OsStr::new("e\u{301}.rs");
        let both = |_: &OsStr| Ok(true);
        assert_eq!(None, pick(decomposed, names(&["\u{e9}.rs", "\u{c9}.rs"]), both)?);
        assert_eq!(None, pick(decomposed, names(&["\u{c9}.rs", "\u{e9}.rs"]), both)?);
        let only_upper = |name: &OsStr| Ok(name == "\u{c9}.rs");
        assert_eq!(
            Some(OsString::from("\u{c9}.rs")),
            pick(decomposed, names(&["\u{e9}.rs", "\u{c9}.rs"]), only_upper)?,
            "같은 항목이 하나면 그 이름이다"
        );
        Ok(())
    }

    /// 26차 리뷰 3번. Python 판은 닮지 않은 별칭을 요청한 글자 그대로 두고 그 글자로 보호 경로를 판정했다.
    #[test]
    fn the_legacy_spelling_keeps_an_alias_and_takes_an_alike_name() {
        let legacy = |part: &'static str, disk: &'static str| legacy_name(OsStr::new(part), OsStr::new(disk)).to_owned();
        assert_eq!("CERTIF~1.pem", legacy("CERTIF~1.pem", "certificate.pemdata"));
        assert_eq!("keystore.properties.", legacy("keystore.properties.", "keystore.properties"));
        assert_eq!("Readme.md", legacy("README.MD", "Readme.md"));
        assert_eq!("notes.md", legacy("notes.md", "notes.md"));
    }
}
