//! I/O 를 하는 공통 절차. 디스크 표기 경로, 보호 판정이 보는 표기들, 심볼릭 링크의 양 끝, archcheck.toml 찾기, 폴더 훑기, 글 읽기. domain 은 이 crate 를 쓰지 않는다.
//!
//! 밖에서 들어온 경로([`RawPath`])와 디스크에 적힌 표기로 바꾼 경로([`DiskDir`], [`DiskFile`])는 타입이 다르다.
//! 비교와 접두사 판정은 디스크 표기 경로끼리만 할 수 있다. 파일시스템 오류는 "없음"으로 바꾸지 않고 [`FsError`] 로 돌려준다.

mod python;
mod resolve;

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::{fs, io};

use core_types::{CONFIG_NAME, ReportPath, Segments};

/// 파일시스템이 "없다" 이외의 이유로 답하지 못했다.
#[derive(Debug, thiserror::Error)]
pub enum FsError {
    #[error("{} 에 접근할 권한이 없다", .path.display())]
    Denied { path: PathBuf },
    #[error("{} 에서 심볼릭 링크가 순환한다", .path.display())]
    Loop { path: PathBuf },
    #[error("{} 를 읽지 못했다: {source}", .path.display())]
    Io { path: PathBuf, source: io::Error },
}

impl FsError {
    fn new(path: &Path, source: io::Error) -> Self {
        let path = path.to_path_buf();
        match source.kind() {
            io::ErrorKind::PermissionDenied => Self::Denied { path },
            _ => Self::Io { path, source },
        }
    }

    pub fn path(&self) -> &Path {
        match self {
            Self::Denied { path } | Self::Loop { path } | Self::Io { path, .. } => path,
        }
    }
}

/// 경로의 중간 요소가 없거나 폴더가 아니면 그 경로는 없는 것이다. 그 밖의 오류는 모르는 것이다.
fn is_absent(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory)
}

/// 있는지 물은 결과. "없다"와 "모른다"([`FsError`])를 타입으로 가른다. 심볼릭 링크는 따라간다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    File,
    Dir,
    Other,
    Absent,
}

fn presence_of(path: &Path) -> Result<Presence, FsError> {
    match fs::metadata(path) {
        Ok(meta) if meta.is_file() => Ok(Presence::File),
        Ok(meta) if meta.is_dir() => Ok(Presence::Dir),
        Ok(_) => Ok(Presence::Other),
        Err(e) if is_absent(&e) => Ok(Presence::Absent),
        Err(e) => Err(FsError::new(path, e)),
    }
}

/// Python 의 `PurePath.as_posix()`. `\` 는 Windows 에서만 구분자다. Unix 에서는 파일 이름에 들 수 있는 글자라 바꾸지 않는다.
/// 바꾸면 `src/\file.ts` 가 `src//file.ts` 가 되어 `src/[!/]file.ts` 같은 패턴이 풀린다(28차 리뷰 1번).
/// 구분자를 한쪽으로 모아 보는 일은 패턴에 대는 쪽이 이 글에 더해서 한다. 이 글을 대신하지 않는다.
pub fn as_posix(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text.into_owned()
    }
}

/// 밖에서 들어온 경로(명령줄 인자, 훅 이벤트, archcheck.toml 의 path, Cargo.toml 의 path).
/// 비교나 접두사 판정 메서드가 없다. 할 수 있는 일은 디스크 표기로 바꾸는 것뿐이다.
#[derive(Debug, Clone)]
pub struct RawPath(PathBuf);

impl RawPath {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    /// 심볼릭 링크를 풀고, 대소문자나 유니코드 정규화를 구분하지 않는 볼륨에서도 디스크에 적힌 표기로 바꾼다.
    /// 없는 경로는 있는 데까지 풀고 나머지를 그대로 붙인다.
    pub fn on_disk(&self) -> Result<DiskDir, FsError> {
        resolve::on_disk(&self.0).map(DiskDir)
    }

    /// 파일 경로의 양 끝. 폴더 부분만 풀고 파일 이름은 링크를 풀지 않은 자리가 `here`, 끝까지 푼 자리가 `there` 다.
    pub fn file_ends(&self) -> Result<FileEnds, FsError> {
        let here = DiskFile(resolve::on_disk_file(&self.0)?);
        let there = match resolve::on_disk(&self.0) {
            Ok(there) if there == here.0 => LinkEnd::Same,
            Ok(there) => LinkEnd::Other(DiskFile(there)),
            Err(FsError::Loop { .. }) => LinkEnd::Unresolved(Unresolved::Loop),
            Err(e) => return Err(e),
        };
        Ok(FileEnds { here, there })
    }

    /// 이 파일을 가리키는 표기 모두. 보호 판정이 쓴다. 표기를 하나라도 얻지 못하면 오류다.
    pub fn spellings(&self) -> Result<Spellings, FsError> {
        let [here, there] = resolve::spellings(&self.0)?.into_here_and_there();
        let wrap = |end: Vec<(PathBuf, bool)>| end.into_iter().map(|(path, python)| Spelling { path, python }).collect();
        Ok(Spellings {
            here: wrap(here),
            there: wrap(there),
        })
    }
}

/// 파일을 가리키는 표기 하나. 절대 경로다. 보호 패턴에 대는 데만 쓴다. 디스크 표기가 아닐 수 있어 구조 검사의 경로와 견주지 않는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spelling {
    path: PathBuf,
    python: bool,
}

impl Spelling {
    pub fn as_path(&self) -> &Path {
        &self.path
    }

    /// Python 판이 판정하던 표기인가(archcheck.py 의 `file_ends`).
    pub fn is_pythons(&self) -> bool {
        self.python
    }

    /// 이 표기의 폴더와 그 위 폴더들에서 가장 가까운 archcheck.toml. 같은 표기로 돌려준다.
    pub fn config_above(&self) -> Result<Option<Self>, FsError> {
        let Some(dir) = self.path.parent() else {
            return Ok(None);
        };
        Ok(config_above(dir)?.map(|path| Self { path, python: self.python }))
    }

    pub fn read_text(&self) -> Result<String, ReadError> {
        read_text_at(&self.path)
    }

    /// 패턴에 댈 글. 전체 경로.
    pub fn as_posix(&self) -> String {
        as_posix(&self.path)
    }

    /// 패턴에 댈 글. `base` 기준 상대 경로이고, `base` 아래가 아니면 전체 경로다.
    pub fn as_posix_below(&self, base: &Path) -> String {
        as_posix(self.path.strip_prefix(base).unwrap_or(&self.path))
    }
}

/// 파일 하나의 표기들. 끝마다 Python 판의 표기가 먼저다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spellings {
    /// 놓인 자리. 비어 있지 않다.
    pub here: Vec<Spelling>,
    /// 링크가 가리키는 자리. Python 판의 두 표기가 같으면(링크가 아니거나 순환한다) 비어 있다. 한 표기는 한 끝에만 든다.
    /// 두 표기가 다르면 링크가 아니어도 차 있다. Windows 에서 파일 이름을 8.3 짧은 이름으로 물으면 Python 판은 놓인 자리에 짧은 이름을,
    /// 이 자리에 긴 이름을 냈다. 그 긴 이름은 놓인 자리의 디스크 표기와 글자가 같아도 여기에만 든다. 보호 판정은 두 끝을 모두 본다.
    pub there: Vec<Spelling>,
}

impl Spellings {
    pub fn each(&self) -> impl Iterator<Item = &Spelling> {
        self.here.iter().chain(&self.there)
    }
}

/// 디스크 표기로 바꾼 절대 폴더 경로. 심볼릭 링크를 풀었다.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DiskDir(PathBuf);

/// 디스크 표기 파일 경로. 폴더 부분은 링크를 풀었고 파일 이름은 놓인 자리 그대로다.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DiskFile(PathBuf);

/// 파일의 양 끝. 구조 검사는 둘 다 본다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEnds {
    pub here: DiskFile,
    pub there: LinkEnd,
}

impl FileEnds {
    /// 검사할 경로들. 놓인 자리가 먼저다.
    pub fn each(&self) -> impl Iterator<Item = &DiskFile> {
        let there = match &self.there {
            LinkEnd::Other(file) => Some(file),
            LinkEnd::Same | LinkEnd::Unresolved(_) => None,
        };
        std::iter::once(&self.here).chain(there)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkEnd {
    /// 링크가 아니거나 같은 경로로 풀린다.
    Same,
    /// 다른 경로로 풀린다. 대상이 아직 없어도 경로는 정해진다(그 링크에 쓰면 대상이 생긴다).
    Other(DiskFile),
    /// 가리키는 경로를 정할 수 없다. 정상 상태이고 오류가 아니다.
    Unresolved(Unresolved),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unresolved {
    /// 링크가 돌고 돌아 자신을 가리킨다. 운영체제도 이 경로를 열지 못한다.
    Loop,
}

/// [`DiskDir::walk`] 의 결과. 읽지 못한 폴더와 알 수 없는 항목은 조용히 빠지지 않고 `failed` 에 남는다.
#[derive(Debug, Default)]
pub struct Walk {
    pub files: Vec<DiskFile>,
    pub failed: Vec<FsError>,
}

impl DiskDir {
    pub fn as_path(&self) -> &Path {
        &self.0
    }

    /// `other` 가 이 폴더이거나 이 폴더 안에 있다.
    pub fn contains_dir(&self, other: &Self) -> bool {
        other.0.starts_with(&self.0)
    }

    pub fn contains_file(&self, file: &DiskFile) -> bool {
        file.0.starts_with(&self.0)
    }

    /// 이 폴더 기준 상대 조각. 이 폴더 밖의 경로면 `None`.
    pub fn segments_of(&self, file: &DiskFile) -> Option<Segments> {
        relative_parts(&self.0, &file.0).map(Segments::new)
    }

    pub fn segments_of_dir(&self, dir: &Self) -> Option<Segments> {
        relative_parts(&self.0, &dir.0).map(Segments::new)
    }

    /// 이 폴더 기준 보고용 경로. 이 폴더 밖이면 전체 경로를 쓴다.
    pub fn report_path(&self, path: &Path) -> ReportPath {
        match relative_parts(&self.0, path) {
            Some(parts) => ReportPath::new(parts.join("/")),
            None => ReportPath::new(as_posix(path)),
        }
    }

    /// 사용자 글자를 붙인 결과는 다시 날것이다. 쓰려면 표기를 다시 확인해야 한다.
    pub fn join_raw(&self, rel: impl AsRef<Path>) -> RawPath {
        RawPath(self.0.join(rel))
    }

    pub fn presence(&self, rel: impl AsRef<Path>) -> Result<Presence, FsError> {
        presence_of(&self.0.join(rel))
    }

    pub fn parent(&self) -> Option<Self> {
        self.0.parent().map(|p| Self(p.to_path_buf()))
    }

    /// 이 폴더와 그 위 폴더들에서 archcheck.toml 을 찾는다. 가장 가까운 것을 돌려준다.
    pub fn find_config_upward(&self) -> Result<Option<DiskFile>, FsError> {
        Ok(config_above(&self.0)?.map(DiskFile))
    }

    /// 이 폴더 아래의 파일을 경로 순으로 돌려준다. 하위 폴더는 `descend` 가 참일 때만 들어간다(인자는 이 폴더 기준 조각).
    /// 심볼릭 링크는 파일을 가리킬 때만 파일로 치고, 폴더를 가리키는 링크는 따라 들어가지 않는다.
    pub fn walk(&self, descend: &mut dyn FnMut(&[String]) -> bool) -> Walk {
        let mut walk = Walk::default();
        let mut pending = vec![(self.0.clone(), Vec::<String>::new())];
        while let Some((dir, rel)) = pending.pop() {
            let entries = match fs::read_dir(&dir).and_then(Iterator::collect::<io::Result<Vec<_>>>) {
                Ok(entries) => entries,
                Err(e) => {
                    walk.failed.push(FsError::new(&dir, e));
                    continue;
                }
            };
            for entry in entries {
                let path = entry.path();
                let kind = match entry.file_type() {
                    Ok(kind) => kind,
                    Err(e) => {
                        walk.failed.push(FsError::new(&path, e));
                        continue;
                    }
                };
                if kind.is_dir() {
                    let mut child = rel.clone();
                    child.push(entry.file_name().to_string_lossy().into_owned());
                    if descend(&child) {
                        pending.push((path, child));
                    }
                } else if kind.is_file() {
                    walk.files.push(DiskFile(path));
                } else if kind.is_symlink() {
                    match resolve::link_target_presence(&path) {
                        Ok(Presence::File) => walk.files.push(DiskFile(path)),
                        Ok(_) => {}
                        Err(e) => walk.failed.push(e),
                    }
                }
            }
        }
        walk.files.sort();
        walk
    }
}

impl DiskFile {
    pub fn as_path(&self) -> &Path {
        &self.0
    }

    pub fn file_name(&self) -> &OsStr {
        self.0.file_name().unwrap_or_default()
    }

    /// 이 파일이 놓인 폴더.
    pub fn parent(&self) -> DiskDir {
        DiskDir(self.0.parent().map(Path::to_path_buf).unwrap_or_default())
    }

    /// 순환하는 링크는 운영체제도 열지 못한다. 오류가 아니라 없는 것이다([`Unresolved::Loop`] 와 같은 판단).
    pub fn presence(&self) -> Result<Presence, FsError> {
        match presence_of(&self.0) {
            Err(_) => resolve::link_target_presence(&self.0),
            found => found,
        }
    }
}

fn config_above(dir: &Path) -> Result<Option<PathBuf>, FsError> {
    for dir in dir.ancestors() {
        let candidate = dir.join(CONFIG_NAME);
        if presence_of(&candidate)? == Presence::File {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

fn relative_parts(base: &Path, path: &Path) -> Option<Vec<String>> {
    let rel = path.strip_prefix(base).ok()?;
    Some(rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect())
}

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error("파일이 없다")]
    Absent,
    #[error("UTF-8 이 아니다({at}번째 바이트)")]
    NotUtf8 { at: usize },
    #[error(transparent)]
    Fs(#[from] FsError),
}

/// 파일의 글. UTF-8 로 읽고 맨 앞의 BOM 을 뗀다.
pub fn read_text(file: &DiskFile) -> Result<String, ReadError> {
    read_text_at(&file.0)
}

fn read_text_at(path: &Path) -> Result<String, ReadError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if is_absent(&e) => return Err(ReadError::Absent),
        Err(e) => return Err(FsError::new(path, e).into()),
    };
    let text = String::from_utf8(bytes).map_err(|e| ReadError::NotUtf8 {
        at: e.utf8_error().valid_up_to(),
    })?;
    Ok(match text.strip_prefix('\u{feff}') {
        Some(rest) => rest.to_owned(),
        None => text,
    })
}
