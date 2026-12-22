//! CPython 3.15 의 `ntpath.realpath(path, strict=False)` 와 그것이 부르는 글자 위의 함수들.
//!
//! 운영체제에 묻는 두 가지([`Os`])만 밖에 두고 나머지는 글자 위에서 한다. 그래서 Windows 가 아닌 장비에서도 돌려 볼 수 있다.
//! `ntpath_cases.json` 은 CPython 의 `ntpath` 를 같은 입력으로 돌린 기록이다(`Parity/gen_ntpath_cases.py`). 아래 테스트가 그 기록과 맞춘다.
//!
//! Python 판과 다른 곳은 하나다. 운영체제가 "없다"와 순환 밖의 까닭으로 답하지 못하면 Python 판은 윗 폴더로 넘어가고, 여기서는 오류를 돌려준다.

use std::collections::HashSet;

use crate::FsError;

const SEPS: [char; 2] = ['\\', '/'];
const PREFIX: &str = r"\\?\";
const UNC_PREFIX: &str = r"\\?\UNC\";

/// 운영체제가 경로를 풀지 못한 까닭.
pub(super) enum Unresolved {
    /// 없거나, 링크가 순환한다. Windows 의 오류 번호를 함께 둔다. Python 판은 이때 경로를 뒤에서부터 떼어 가며 다시 묻는다.
    Absent(u32),
    Other(FsError),
}

pub(super) trait Os {
    /// `os.getcwd()`.
    fn cwd(&self) -> Result<String, FsError>;
    /// `nt._getfinalpathname`. 링크와 짧은 이름을 모두 푼 경로. `\\?\` 로 시작한다.
    fn final_path(&self, path: &str) -> Result<String, Unresolved>;
    /// `nt.readlink`. 링크가 아니거나 없으면 `None` 이다.
    fn read_link(&self, path: &str) -> Result<Option<String>, FsError>;
}

/// `ntpath.realpath`. 입력에 `\\?\` 가 있으면 결과에도 둔다. 없으면 떼되, 뗀 경로가 같은 파일로 풀릴 때만 뗀다.
/// 접두사는 끝의 점이나 공백처럼 운영체제가 다듬는 이름을 글자 그대로 가리킨다. 함부로 떼면 다른 폴더가 된다(28차 리뷰 4번).
pub(super) fn realpath(os: &impl Os, path: &str) -> Result<String, FsError> {
    let mut path = normpath(path);
    if normcase(&path) == "nul" {
        return Ok(r"\\.\NUL".to_owned());
    }
    let had_prefix = path.starts_with(PREFIX);
    if !had_prefix && !isabs(&path) {
        path = join(&os.cwd()?, &path);
    }
    let initial = match os.final_path(&path) {
        Ok(found) => {
            path = found;
            0
        }
        Err(Unresolved::Absent(code)) => {
            path = final_path_nonstrict(os, path)?;
            code
        }
        Err(Unresolved::Other(e)) => return Err(e),
    };
    if had_prefix {
        return Ok(path);
    }
    let bare = if let Some(rest) = path.strip_prefix(UNC_PREFIX) {
        format!(r"\\{rest}")
    } else if let Some(rest) = path.strip_prefix(PREFIX) {
        rest.to_owned()
    } else {
        return Ok(path);
    };
    let same = match os.final_path(&bare) {
        Ok(found) => found == path,
        Err(Unresolved::Absent(code)) => code == initial,
        Err(Unresolved::Other(e)) => return Err(e),
    };
    Ok(if same { bare } else { path })
}

/// `ntpath._getfinalpathname_nonstrict`. 풀리는 데까지 풀고 나머지는 글자 그대로 붙인다.
/// 운영체제가 풀지 못한 것이 링크면 그 링크의 대상을 글자로 따라가 돌려준다. 대상 경로의 중간에 있는 링크는 풀지 않는다(28차 리뷰 2번).
fn final_path_nonstrict(os: &impl Os, mut path: String) -> Result<String, FsError> {
    let mut tail = String::new();
    let with_tail = |head: String, tail: &str| if tail.is_empty() { head } else { join(&head, tail) };
    while !path.is_empty() {
        match os.final_path(&path) {
            Ok(found) => return Ok(with_tail(found, &tail)),
            Err(Unresolved::Other(e)) => return Err(e),
            Err(Unresolved::Absent(_)) => {}
        }
        let followed = readlink_deep(os, &path)?;
        if followed != path {
            return Ok(with_tail(followed, &tail));
        }
        let (head, name) = split(&path);
        if !head.is_empty() && name.is_empty() {
            return Ok(format!("{head}{tail}"));
        }
        tail = with_tail(name.to_owned(), &tail);
        path = head;
    }
    Ok(tail)
}

/// `ntpath._readlink_deep`. 마지막 조각이 링크인 동안 그 대상을 따라간다. 본 경로를 다시 만나면 멈춘다.
fn readlink_deep(os: &impl Os, path: &str) -> Result<String, FsError> {
    let mut path = path.to_owned();
    let mut seen = HashSet::new();
    while seen.insert(normcase(&path)) {
        let Some(target) = os.read_link(&path)? else {
            break;
        };
        path = if isabs(&target) {
            target
        } else {
            normpath(&join(&split(&path).0, &target))
        };
    }
    Ok(path)
}

/// `ntpath.splitroot`. 드라이브, 루트, 나머지.
fn splitroot(p: &str) -> (&str, &str, &str) {
    let chars: Vec<char> = p.chars().map(|c| if c == '/' { '\\' } else { c }).collect();
    let offset = |n: usize| p.char_indices().nth(n).map_or(p.len(), |(at, _)| at);
    let cut = |drive: usize, root: usize| {
        let (drive, rest) = p.split_at(offset(drive));
        let (root, rest) = rest.split_at(offset(root) - drive.len());
        (drive, root, rest)
    };
    let find = |from: usize| chars.iter().skip(from).position(|c| *c == '\\').map(|at| at + from);
    if chars.first() == Some(&'\\') {
        if chars.get(1) != Some(&'\\') {
            return cut(0, 1);
        }
        let unc = chars.iter().take(8).collect::<String>().to_uppercase() == UNC_PREFIX;
        let Some(index) = find(if unc { 8 } else { 2 }) else {
            return (p, "", "");
        };
        match find(index + 1) {
            Some(index2) => cut(index2, index2 + 1),
            None => (p, "", ""),
        }
    } else if chars.get(1) == Some(&':') {
        if chars.get(2) == Some(&'\\') { cut(2, 3) } else { cut(2, 2) }
    } else {
        ("", "", p)
    }
}

/// `ntpath.isabs`.
fn isabs(s: &str) -> bool {
    let head: String = s.chars().take(3).map(|c| if c == '/' { '\\' } else { c }).collect();
    let mut after_first = head.chars();
    after_first.next();
    after_first.as_str().starts_with(":\\") || head.starts_with(r"\\")
}

/// `ntpath.join(path, p)`.
fn join(path: &str, p: &str) -> String {
    let (mut drive, mut root, rest) = splitroot(path);
    let mut result = rest.to_owned();
    let (p_drive, p_root, p_path) = splitroot(p);
    if !p_root.is_empty() {
        if !p_drive.is_empty() || drive.is_empty() {
            drive = p_drive;
        }
        root = p_root;
        p_path.clone_into(&mut result);
    } else if !p_drive.is_empty() && p_drive != drive && p_drive.to_lowercase() != drive.to_lowercase() {
        drive = p_drive;
        root = p_root;
        p_path.clone_into(&mut result);
    } else {
        if !p_drive.is_empty() {
            drive = p_drive;
        }
        if !result.is_empty() && !result.ends_with(SEPS) {
            result.push('\\');
        }
        result.push_str(p_path);
    }
    if !result.is_empty() && root.is_empty() && !drive.is_empty() && !drive.ends_with([':', '\\', '/']) {
        return format!("{drive}\\{result}");
    }
    format!("{drive}{root}{result}")
}

/// `ntpath.split`. 마지막 조각과 그 앞.
fn split(p: &str) -> (String, &str) {
    let (drive, root, rest) = splitroot(p);
    let (head, tail) = rest.split_at(rest.rfind(SEPS).map_or(0, |at| at + 1));
    (format!("{drive}{root}{}", head.trim_end_matches(SEPS)), tail)
}

/// `ntpath.normcase`.
fn normcase(s: &str) -> String {
    s.replace('/', "\\").to_lowercase()
}

/// `ntpath.normpath` 의 Python 구현. Windows 의 CPython 은 같은 일을 하는 C 구현을 쓴다.
fn normpath(path: &str) -> String {
    let path = path.replace('/', "\\");
    let (drive, root, rest) = splitroot(&path);
    let mut comps: Vec<&str> = Vec::new();
    for comp in rest.split('\\') {
        match comp {
            "" | "." => {}
            ".." if comps.last().is_some_and(|last| *last != "..") => {
                comps.pop();
            }
            ".." if comps.is_empty() && !root.is_empty() => {}
            other => comps.push(other),
        }
    }
    if drive.is_empty() && root.is_empty() && comps.is_empty() {
        comps.push(".");
    }
    format!("{drive}{root}{}", comps.join("\\"))
}

/// 진짜 Windows. `_getfinalpathname` 은 `fs::canonicalize` 와 같은 호출(`GetFinalPathNameByHandleW`)이다.
#[cfg(windows)]
pub(super) struct Windows;

#[cfg(windows)]
impl Os for Windows {
    fn cwd(&self) -> Result<String, FsError> {
        let here = std::path::Path::new(".");
        let cwd = std::env::current_dir().map_err(|e| FsError::new(here, e))?;
        text_of(cwd)
    }

    fn final_path(&self, path: &str) -> Result<String, Unresolved> {
        /// `ERROR_CANT_RESOLVE_FILENAME`. 링크가 순환한다.
        const CANT_RESOLVE_FILENAME: i32 = 1921;
        let asked = std::path::Path::new(path);
        match std::fs::canonicalize(asked) {
            Ok(found) => text_of(found).map_err(Unresolved::Other),
            Err(e) => match e.raw_os_error() {
                Some(code) if crate::is_absent(&e) || code == CANT_RESOLVE_FILENAME => Err(Unresolved::Absent(code.unsigned_abs())),
                _ => Err(Unresolved::Other(FsError::new(asked, e))),
            },
        }
    }

    fn read_link(&self, path: &str) -> Result<Option<String>, FsError> {
        let asked = std::path::Path::new(path);
        let read = std::fs::symlink_metadata(asked).and_then(|meta| {
            if meta.file_type().is_symlink() {
                std::fs::read_link(asked).map(Some)
            } else {
                Ok(None)
            }
        });
        match read {
            Ok(Some(target)) => text_of(target).map(Some),
            Ok(None) => Ok(None),
            Err(e) if crate::is_absent(&e) => Ok(None),
            Err(e) => Err(FsError::new(asked, e)),
        }
    }
}

/// Python 판은 경로를 글로 다룬다. 글로 옮길 수 없는 경로(짝 없는 대리 문자)는 판정하지 못한다.
#[cfg(windows)]
fn text_of(path: std::path::PathBuf) -> Result<String, FsError> {
    path.into_os_string().into_string().map_err(|raw| {
        let not_text = std::io::Error::new(std::io::ErrorKind::InvalidData, "유니코드로 옮길 수 없는 경로다");
        FsError::new(std::path::Path::new(&raw), not_text)
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use serde::Deserialize;

    use super::*;

    /// CPython 의 `ntpath` 를 돌린 기록(`Parity/gen_ntpath_cases.py`).
    const RECORDED: &str = include_str!("ntpath_cases.json");

    #[derive(Deserialize)]
    struct Recorded {
        strings: Strings,
        realpath: Vec<Resolved>,
    }

    #[derive(Deserialize)]
    struct Strings {
        splitroot: Vec<(String, [String; 3])>,
        isabs: Vec<(String, bool)>,
        split: Vec<(String, [String; 2])>,
        normcase: Vec<(String, String)>,
        normpath: Vec<(String, String)>,
        join: Vec<([String; 2], String)>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "lowercase")]
    enum Answer {
        Ok(String),
        Err(u32),
    }

    /// `realpath` 한 번. 가짜 운영체제가 받은 물음과 준 답이 모두 들어 있다.
    #[derive(Deserialize)]
    struct Resolved {
        name: String,
        cwd: String,
        path: String,
        r#final: HashMap<String, Answer>,
        readlink: HashMap<String, Option<String>>,
        want: String,
    }

    /// 기록에 없는 물음은 Python 판이 묻지 않은 것이다. 다르게 물었다는 뜻이라 실패시킨다.
    impl Os for Resolved {
        fn cwd(&self) -> Result<String, FsError> {
            Ok(self.cwd.clone())
        }

        fn final_path(&self, path: &str) -> Result<String, Unresolved> {
            match self.r#final.get(path) {
                Some(Answer::Ok(found)) => Ok(found.clone()),
                Some(Answer::Err(code)) => Err(Unresolved::Absent(*code)),
                None => Err(Unresolved::Other(unasked(path))),
            }
        }

        fn read_link(&self, path: &str) -> Result<Option<String>, FsError> {
            self.readlink.get(path).cloned().ok_or_else(|| unasked(path))
        }
    }

    fn unasked(path: &str) -> FsError {
        FsError::new(
            std::path::Path::new(path),
            std::io::Error::other("Python 판이 묻지 않은 경로를 물었다"),
        )
    }

    fn recorded() -> Result<Recorded, serde_json::Error> {
        serde_json::from_str(RECORDED)
    }

    #[test]
    fn the_string_functions_give_what_ntpath_gave() -> Result<(), serde_json::Error> {
        let strings = recorded()?.strings;
        for (text, want) in &strings.splitroot {
            let (drive, root, rest) = splitroot(text);
            assert_eq!(want, &[drive.to_owned(), root.to_owned(), rest.to_owned()], "splitroot({text:?})");
        }
        for (text, want) in &strings.isabs {
            assert_eq!(*want, isabs(text), "isabs({text:?})");
        }
        for (text, want) in &strings.split {
            let (head, tail) = split(text);
            assert_eq!(want, &[head, tail.to_owned()], "split({text:?})");
        }
        for (text, want) in &strings.normcase {
            assert_eq!(*want, normcase(text), "normcase({text:?})");
        }
        for (text, want) in &strings.normpath {
            assert_eq!(*want, normpath(text), "normpath({text:?})");
        }
        for ([one, two], want) in &strings.join {
            assert_eq!(*want, join(one, two), "join({one:?}, {two:?})");
        }
        assert!(strings.join.len() > 500 && strings.normpath.len() > 40, "기록이 비어 있지 않다");
        Ok(())
    }

    /// 28차 리뷰 2, 4번이 든 입력을 포함해, 같은 답을 받으면 `ntpath.realpath` 와 같은 경로를 낸다.
    #[test]
    fn realpath_gives_what_ntpath_gave_for_the_same_answers() -> Result<(), Box<dyn std::error::Error>> {
        let cases = recorded()?.realpath;
        for case in &cases {
            assert_eq!(case.want, realpath(case, &case.path)?, "{}", case.name);
        }
        let wanted = |name: &str| cases.iter().find(|case| case.name == name).map(|case| case.want.as_str());
        assert_eq!(
            Some(r"C:\repo\.claude\settings.json"),
            wanted("review-28-2-dangling-link-through-a-linked-folder"),
            "대상 경로의 중간에 있는 링크 이름이 남는다"
        );
        assert_eq!(
            Some(r"\\?\C:\repo.\generated\configuration.toml"),
            wanted("review-28-4-verbatim-short-names-under-a-dotted-folder"),
            "입력의 접두사를 떼지 않는다"
        );
        Ok(())
    }
}
