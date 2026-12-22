//! 경로를 표기로 바꾸는 절차. 지난 리뷰의 결함이 몰린 곳이라 운영체제의 `canonicalize` 에 맡기지 않고 직접 푼다.
//! `canonicalize` 는 없는 경로에서 실패하고 Windows 에서는 `\\?\` 접두사를 붙인다.
//!
//! 구조 검사는 경로끼리 견주므로 표기 하나(디스크 표기)가 필요하다. 보호 판정은 패턴에 대기만 하므로 표기를 고르지 않고 모두 본다([`spellings`]).

use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};
use std::{fs, io};

use unicode_normalization::UnicodeNormalization;

use crate::{FsError, Presence, is_absent, presence_of};

/// 링크를 이만큼 따라가도 끝나지 않으면 순환으로 본다. Linux 의 한도와 같다.
const MAX_LINK_HOPS: usize = 40;

/// 파일 하나를 가리키는 표기들. 보호 판정이 쓴다. 표기 하나로 줄이지 않는다(설계 부록 AA 1, 2번).
/// 줄이면 그 표기가 Python 판이 판정하던 표기와 다른 경우마다 보호가 풀린다. 얻을 수 있는 표기를 모두 내고, 부르는 쪽이 하나라도 걸리면 막는다.
#[derive(Debug, Default)]
pub(crate) struct Ends {
    /// 놓인 자리. 폴더 부분만 링크를 풀었다. 표기와, Python 판이 판정하던 표기인가.
    pub(crate) here: Vec<(PathBuf, bool)>,
    /// 링크를 끝까지 푼 자리. `here` 에 있는 표기는 다시 담지 않는다. 순환하는 링크면 비어 있다.
    pub(crate) there: Vec<(PathBuf, bool)>,
}

impl Ends {
    fn add(&mut self, there: bool, path: PathBuf, python: bool) {
        if let Some(known) = self.here.iter_mut().chain(&mut self.there).find(|known| known.0 == path) {
            known.1 |= python;
        } else if there {
            self.there.push((path, python));
        } else {
            self.here.push((path, python));
        }
    }
}

/// Python 판의 표기가 끝마다 먼저다. 표기를 얻다가 난 오류는 그 표기만 빼지 않고 돌려준다. 빠진 표기가 막을 표기였을 수 있다.
pub(crate) fn spellings(path: &Path) -> Result<Ends, FsError> {
    let mut ends = Ends::default();
    ends.add(false, Rule::Python.file(path)?, true);
    ends.add(false, typed(path)?, false);
    ends.add(false, Rule::Disk.file(path)?, false);
    for (rule, python) in [(Rule::Python, true), (Rule::Disk, false)] {
        match rule.dir(path) {
            Ok(target) => ends.add(true, target, python),
            Err(FsError::Loop { .. }) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(ends)
}

pub(crate) fn on_disk(path: &Path) -> Result<PathBuf, FsError> {
    Rule::Disk.dir(path)
}

/// 파일 경로의 놓인 자리. 폴더 부분만 링크를 풀고 파일 이름은 표기만 맞춘다.
pub(crate) fn on_disk_file(path: &Path) -> Result<PathBuf, FsError> {
    Rule::Disk.file(path)
}

/// 링크를 풀고 조각마다 이름을 고르는 두 규칙. 절차는 같고 이름을 고르는 법이 다르다.
#[derive(Clone, Copy)]
enum Rule {
    /// 폴더에 적힌 이름. 글자로 닮지 않은 별칭(8.3 짧은 이름, 끝의 점)도 적힌 이름으로 바꾼다. 구조 검사가 경로를 견주는 표기다.
    Disk,
    /// archcheck.py 의 `on_disk`, `on_disk_file`, `disk_name` 이 내던 표기. Python 판은 이 표기로 보호 경로를 판정했다.
    Python,
}

impl Rule {
    fn dir(self, path: &Path) -> Result<PathBuf, FsError> {
        let mut out = PathBuf::new();
        for part in self.resolve(path)?.components() {
            match part {
                Component::Normal(name) => {
                    let name = self.name(&out, name)?;
                    out.push(name);
                }
                other => out.push(other.as_os_str()),
            }
        }
        Ok(out)
    }

    fn file(self, path: &Path) -> Result<PathBuf, FsError> {
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return self.dir(path);
        };
        let mut out = self.dir(if parent.as_os_str().is_empty() { Path::new(".") } else { parent })?;
        let name = self.name(&out, name)?;
        out.push(name);
        Ok(out)
    }

    /// Python 의 `Path.resolve()` 는 Windows 에서 운영체제에 최종 경로를 물어 짧은 이름까지 푼다. Unix 에서는 [`real_path`] 와 같다.
    fn resolve(self, path: &Path) -> Result<PathBuf, FsError> {
        #[cfg(windows)]
        if matches!(self, Self::Python) {
            return final_path(path);
        }
        real_path(path)
    }

    fn name(self, parent: &Path, part: &OsStr) -> Result<OsString, FsError> {
        match self {
            Self::Disk => disk_name(parent, part),
            Self::Python => python_name(parent, part),
        }
    }
}

/// 요청한 글자 그대로의 표기. 링크도 별칭도 풀지 않고 절대 경로로만 만든다.
/// `..` 는 운영체제가 그 경로를 여는 것과 같게 지운다. Unix 는 `..` 앞까지의 링크를 풀고 올라가고, Windows 는 글자로 지운다.
fn typed(path: &Path) -> Result<PathBuf, FsError> {
    let anchored = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().map_err(|e| FsError::new(path, e))?.join(path)
    };
    let parts: Vec<Component<'_>> = anchored.components().collect();
    let cut = parts.iter().rposition(|part| *part == Component::ParentDir).map_or(0, |at| at + 1);
    let (head, tail) = parts.split_at(cut);
    let mut out = if head.is_empty() {
        PathBuf::new()
    } else {
        above(&head.iter().collect::<PathBuf>())?
    };
    out.extend(tail);
    Ok(out)
}

#[cfg(unix)]
fn above(head: &Path) -> Result<PathBuf, FsError> {
    real_path(head)
}

#[cfg(windows)]
#[expect(clippy::unnecessary_wraps, reason = "Unix 쪽과 꼴이 같다")]
fn above(head: &Path) -> Result<PathBuf, FsError> {
    let mut out = PathBuf::new();
    for part in head.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    Ok(out)
}

/// Windows 에서 Python 의 `Path.resolve()` 가 내는 경로. 있는 데까지는 운영체제가 답한 최종 경로(긴 이름, 폴더에 적힌 대소문자)고,
/// 없는 꼬리는 요청한 글자 그대로다. 대상 없는 링크는 운영체제가 답하지 못해 Python 판처럼 링크를 직접 따라간다.
#[cfg(windows)]
fn final_path(path: &Path) -> Result<PathBuf, FsError> {
    let mut head = typed(path)?;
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
                head = real_path(&head)?;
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
    match unlisted(parent, part)? {
        Some((meta, names)) => unlisted_name(parent, part, &meta, names),
        None => Ok(part.to_owned()),
    }
}

/// `part` 가 `parent` 에 있지만 폴더 목록에 그대로 적혀 있지 않을 때, 그 항목과 폴더 목록. 없는 이름과 그대로 적힌 이름은 `None` 이다.
fn unlisted(parent: &Path, part: &OsStr) -> Result<Option<(fs::Metadata, Vec<OsString>)>, FsError> {
    let wanted = parent.join(part);
    let meta = match fs::symlink_metadata(&wanted) {
        Ok(meta) => meta,
        Err(e) if is_absent(&e) => return Ok(None),
        Err(e) => return Err(FsError::new(&wanted, e)),
    };
    let names = match fs::read_dir(parent).and_then(|entries| entries.map(|e| e.map(|e| e.file_name())).collect::<io::Result<Vec<_>>>()) {
        Ok(names) => names,
        Err(e) if is_absent(&e) => return Ok(None),
        Err(e) => return Err(FsError::new(parent, e)),
    };
    Ok(if names.iter().any(|name| name == part) {
        None
    } else {
        Some((meta, names))
    })
}

/// archcheck.py 의 `disk_name` 이 돌려주던 이름. 폴더에 그대로 적혀 있지 않은 이름은, 닮은 이름 가운데 같은 파일을 여는 첫 이름으로 바꾼다.
/// 그런 이름이 없으면 요청한 글자 그대로다. 글자로 닮지 않은 별칭(8.3 짧은 이름)이 그래서 그대로 남는다.
/// 견주다가 한쪽을 열지 못하면(대상 없는 링크, 순환) Python 판은 거기서 멈추고 요청한 글자를 돌려줬다.
/// Python 판은 그 밖의 오류도 요청한 글자로 바꿨다. 여기서는 돌려준다. 부르는 쪽이 막는다.
fn python_name(parent: &Path, part: &OsStr) -> Result<OsString, FsError> {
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

/// 링크를 따라간 두 경로가 같은 파일인가(Python 의 `os.path.samefile`). 한쪽이라도 열 대상이 없으면 `None` 이다.
#[cfg(unix)]
fn same_target(one: &Path, other: &Path) -> Result<Option<bool>, FsError> {
    use std::os::unix::fs::MetadataExt;

    let followed = |path: &Path| match fs::metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(e) if is_absent(&e) => Ok(None),
        Err(e) => match real_path(path) {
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
}
