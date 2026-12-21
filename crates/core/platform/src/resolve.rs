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
/// 이름이 그대로 있으면 그 이름을, 없으면 같은 파일인 항목을 고른다([`pick`]).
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
    pick(part, names, |name| {
        let candidate = parent.join(name);
        match same_file::is_same_file(&candidate, &wanted) {
            Ok(same) => Ok(same),
            // 대상 없는 링크는 어느 것과도 같은 파일이 아니다.
            Err(e) if is_absent(&e) => Ok(false),
            Err(e) => Err(FsError::new(&candidate, e)),
        }
    })
    .map_err(|ambiguous| FsError::new(&wanted, ambiguous))
    .and_then(|picked| picked)
}

/// 폴더에 적힌 이름들(`names`) 가운데 `part` 로 열리는 것. `part` 는 그 폴더에 있다고 확인된 이름이고, `same` 은 그 이름이 `part` 와 같은 파일인지 답한다.
/// - 그대로 적혀 있으면 그 이름.
/// - NFC 정규화와 대소문자 접기가 같으면서 같은 파일인 이름(대소문자나 정규화를 구분하지 않는 볼륨).
/// - 글자로는 닮지 않았지만 같은 파일인 이름. Windows 의 8.3 짧은 이름(`SETTIN~1.JSO`), 끝의 점과 공백(`settings.json.`)이 여기에 든다.
///   그런 이름이 여럿이면(하드 링크) 어느 것인지 정할 수 없다. 바깥 `Err` 로 알린다. 고르면 보호 판정이 고른 이름에 달라진다.
/// - 같은 파일이 하나도 없으면 `part` 그대로(대상 없는 링크).
fn pick(
    part: &OsStr,
    names: Vec<OsString>,
    mut same: impl FnMut(&OsStr) -> Result<bool, FsError>,
) -> Result<Result<OsString, FsError>, io::Error> {
    if names.iter().any(|name| name == part) {
        return Ok(Ok(part.to_owned()));
    }
    let key = part.to_str().map(fold);
    let (alike, others): (Vec<_>, Vec<_>) = names.into_iter().partition(|name| key.is_some() && name.to_str().map(fold) == key);
    let mut aliases = Vec::new();
    for (name, is_alike) in alike.into_iter().map(|n| (n, true)).chain(others.into_iter().map(|n| (n, false))) {
        match same(&name) {
            Ok(true) if is_alike => return Ok(Ok(name)),
            Ok(true) => aliases.push(name),
            Ok(false) => {}
            Err(e) => return Ok(Err(e)),
        }
    }
    match aliases.len() {
        0 => Ok(Ok(part.to_owned())),
        1 => Ok(Ok(aliases.swap_remove(0))),
        _ => Err(io::Error::other(
            "같은 파일을 가리키는 이름이 여럿이라 디스크에 적힌 이름을 정할 수 없다",
        )),
    }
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

    fn picked(part: &str, names: &[&str], same: &[&str]) -> Option<String> {
        let names = names.iter().map(OsString::from).collect();
        let found = pick(OsStr::new(part), names, |name| Ok(same.iter().any(|s| OsStr::new(s) == name)));
        found.ok().and_then(Result::ok).map(|name| name.to_string_lossy().into_owned())
    }

    /// 23차 리뷰 1번. Windows 의 8.3 짧은 이름은 폴더 목록에 없고 긴 이름과 글자로 닮지도 않았다. 같은 파일인 항목의 이름이 디스크의 이름이다.
    #[test]
    fn a_name_the_folder_does_not_list_is_the_listed_name_of_the_same_file() {
        let names = ["settings.json", "settings.local.json", "notes.md"];
        assert_eq!(Some("settings.json".to_owned()), picked("SETTIN~1.JSO", &names, &["settings.json"]));
        assert_eq!(
            Some("settings.json".to_owned()),
            picked("settings.json.", &names, &["settings.json"])
        );
        assert_eq!(
            Some("notes.md".to_owned()),
            picked("notes.md", &names, &[]),
            "적힌 그대로면 묻지 않는다"
        );
        assert_eq!(
            Some("Notes.MD".to_owned()),
            picked("Notes.MD", &names, &[]),
            "같은 파일이 없으면 그대로다(대상 없는 링크)"
        );
    }

    #[test]
    fn a_name_alike_in_case_wins_and_two_unlike_names_for_one_file_are_not_guessed() {
        let names = ["a.txt", ".env", "Readme.md"];
        assert_eq!(Some("Readme.md".to_owned()), picked("README.MD", &names, &["Readme.md", "a.txt"]));
        assert_eq!(
            None,
            picked("ENV~1", &names, &["a.txt", ".env"]),
            "하드 링크 둘 가운데 고르지 않는다"
        );
    }
}
