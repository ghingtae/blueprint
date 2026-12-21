//! 새 레포의 파일을 만든다. 덮어쓰지 않고, 만들다 실패하면 이번에 만든 것을 지운다.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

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

/// 파일이나 폴더가 같은 것인지 가리는 값. 되돌릴 때 그 자리의 것을 열지 않고 묻는다.
/// 열어서 물으면 남이 둔 링크를 따라가 "같은 파일"이라 답하고, FIFO 에서는 멈춘다.
#[cfg(unix)]
mod identity {
    use std::fs::{self, File, Metadata, OpenOptions};
    use std::io;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    use std::path::Path;

    use super::Kind;

    #[derive(PartialEq)]
    pub(super) struct Identity {
        dev: u64,
        ino: u64,
    }

    /// 이번 실행이 만든 폴더를 열어 쥔 것. 쥐고 있는 동안은 파일시스템이 이 폴더의 번호를 다른 폴더에 다시 쓰지 않는다.
    pub(super) struct HeldDir {
        open: File,
        identity: Identity,
    }

    impl HeldDir {
        pub(super) fn identity(&self) -> &Identity {
            &self.identity
        }

        /// 쥔 폴더가 어느 이름으로도 남아 있지 않다고 확인되는가. 링크 수가 0 일 때만 그렇다.
        /// macOS 는 지워진 폴더에도 2 를 알려(실측) 옮겨진 폴더와 가릴 수 없다. 그때는 남았을 수 있다고 본다.
        pub(super) fn is_deleted(&self) -> bool {
            is_deleted(&self.open)
        }
    }

    /// `path` 의 폴더를 열어 쥔다. 그 자리의 것이 링크나 폴더가 아닌 것으로 바뀌었으면 오류다. 링크를 따라가지 않고 FIFO 에서 멈추지 않는다.
    pub(super) fn hold_dir(path: &Path) -> io::Result<HeldDir> {
        let open = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
            .open(path)?;
        let identity = of_open(&open)?;
        Ok(HeldDir { open, identity })
    }

    fn of(meta: &Metadata) -> Identity {
        Identity {
            dev: meta.dev(),
            ino: meta.ino(),
        }
    }

    pub(super) fn of_open(file: &File) -> io::Result<Identity> {
        Ok(of(&file.metadata()?))
    }

    /// 그 자리에 지금 있는 것이 `kind` 면 그 신원. 링크, FIFO, 다른 종류면 `None`. 경로의 마지막 조각은 링크여도 따라가지 않는다.
    pub(super) fn at(path: &Path, kind: Kind) -> io::Result<Option<Identity>> {
        let meta = fs::symlink_metadata(path)?;
        Ok(kind.is(&meta).then(|| of(&meta)))
    }

    /// 열어 둔 파일이 어느 이름으로도 남아 있지 않은가. 옮겨진 파일은 다른 이름으로 남아 있다.
    pub(super) fn is_deleted(open: &File) -> bool {
        no_name_left(open.metadata().map(|meta| meta.nlink()))
    }

    /// 만든 이름을 지우고, 파일이 어느 이름으로도 남지 않았다고 확인되는가. 남이 걸어 둔 하드 링크가 있으면 파일은 그 이름으로 남아 있다.
    /// 지울 때까지 열어 둔다. 먼저 닫으면 그 사이에 남이 만든 파일이 같은 번호를 받을 수 있다. 지우려는 순간에 그 자리가 비어 있었으면 옮겨졌을 수 있다.
    pub(super) fn remove_file(path: &Path, open: File) -> bool {
        let unlinked = match fs::remove_file(path) {
            Ok(()) => true,
            Err(e) => e.kind() == io::ErrorKind::NotFound,
        };
        unlinked && is_deleted(&open)
    }

    /// 링크 수를 읽지 못했으면 지워졌다고 확인된 것이 아니다. 남았을 수 있다고 본다.
    pub(super) fn no_name_left(links: io::Result<u64>) -> bool {
        links.is_ok_and(|links| links == 0)
    }
}

/// Windows 에는 열지 않고 신원을 묻는 안정된 표준 API 가 없다. 종류를 먼저 묻고(링크를 따라가지 않는다) 그때만 연다.
#[cfg(not(unix))]
mod identity {
    use std::fs::{self, File};
    use std::io;
    use std::path::Path;

    pub(super) use same_file::Handle as Identity;

    use super::Kind;

    /// 이번 실행이 만든 폴더를 열어 쥔 것. `same_file::Handle` 이 폴더를 열어 둔다.
    pub(super) struct HeldDir {
        identity: Identity,
    }

    impl HeldDir {
        pub(super) fn identity(&self) -> &Identity {
            &self.identity
        }

        /// 지워졌는지 옮겨졌는지 가릴 수 없다. 남았을 수 있다고 본다.
        pub(super) fn is_deleted(&self) -> bool {
            false
        }
    }

    /// `path` 의 폴더를 열어 쥔다. 그 자리의 것이 링크나 폴더가 아닌 것으로 바뀌었으면 오류다.
    pub(super) fn hold_dir(path: &Path) -> io::Result<HeldDir> {
        match at(path, Kind::Dir)? {
            Some(identity) => Ok(HeldDir { identity }),
            None => Err(io::Error::new(
                io::ErrorKind::NotADirectory,
                "방금 만든 폴더가 다른 것으로 바뀌었다",
            )),
        }
    }

    pub(super) fn of_open(file: &File) -> io::Result<Identity> {
        Identity::from_file(file.try_clone()?)
    }

    pub(super) fn at(path: &Path, kind: Kind) -> io::Result<Option<Identity>> {
        if !kind.is(&fs::symlink_metadata(path)?) {
            return Ok(None);
        }
        Identity::from_path(path).map(Some)
    }

    /// 지워졌는지 옮겨졌는지 가릴 수 없다. 남았을 수 있다고 본다.
    pub(super) fn is_deleted(_open: &File) -> bool {
        false
    }

    /// 만든 이름을 지우고, 파일이 어느 이름으로도 남지 않았다고 확인되는가. 남이 걸어 둔 하드 링크가 있으면 파일은 그 이름으로 남아 있다.
    /// Windows 는 열린 파일이 든 폴더를 지우지 못해 지우기 전에 닫는다. 링크 수는 닫기 전에만 물을 수 있다.
    /// 이름이 하나뿐이라고 확인된 파일만 지워졌다고 본다. 묻기와 지우기 사이에 걸린 링크는 가리지 못한다(설계 12절).
    pub(super) fn remove_file(path: &Path, open: File) -> bool {
        let one_name = winapi_util::file::information(&open).is_ok_and(|information| information.number_of_links() == 1);
        drop(open);
        fs::remove_file(path).is_ok() && one_name
    }
}

#[derive(Clone, Copy)]
enum Kind {
    File,
    Dir,
}

impl Kind {
    fn is(self, meta: &fs::Metadata) -> bool {
        match self {
            Self::File => meta.is_file(),
            Self::Dir => meta.is_dir(),
        }
    }
}

/// 이번 실행이 만든 파일 하나.
struct MadeFile {
    path: PathBuf,
    /// 만들 때 연 파일의 신원. 얻지 못했으면 `None` 이고, 그런 파일은 되돌릴 때 지우지 않고 남았다고 알린다.
    identity: Option<identity::Identity>,
    /// 만들 때 연 파일. 열어 두는 동안은 파일시스템이 이 파일의 번호를 다른 파일에 다시 쓰지 않는다.
    open: File,
    /// 이번 실행이 쓰기를 마친(또는 쓰다 실패한) 직후의 모습. 얻지 못했으면 `None` 이고, 그런 파일은 지우지 않는다.
    written: Option<Written>,
}

/// 이번 실행이 마지막으로 손댄 직후의 파일. 되돌릴 때 이것과 하나라도 다르면 다른 작업자가 저장한 것이라 지우지 않는다.
struct Written {
    len: u64,
    modified: SystemTime,
    /// 끝까지 쓴 내용. 쓰다 실패했으면 디스크에 얼마나 들어갔는지 모르므로 `None` 이고 크기와 시각만 견준다.
    all: Option<Vec<u8>>,
}

impl Written {
    fn after(open: &File, all: Option<&[u8]>) -> Option<Self> {
        let meta = open.metadata().ok()?;
        Some(Self {
            len: meta.len(),
            modified: meta.modified().ok()?,
            all: all.map(<[u8]>::to_vec),
        })
    }
}

impl MadeFile {
    /// 쓰기의 결과를 받아 그 직후의 모습을 적는다.
    fn record(&mut self, content: &[u8], wrote: io::Result<()>) -> io::Result<()> {
        self.written = Written::after(&self.open, wrote.is_ok().then_some(content));
        wrote
    }

    /// 파일이 이번 실행이 손댄 직후 그대로인가. 크기와 수정 시각이 같고, 끝까지 썼으면 내용도 같아야 한다. 확인하지 못했으면 아니라고 본다.
    /// 같은 길이로 고친 저장이 수정 시각의 눈금 안에 끝나도 내용이 가린다.
    fn is_as_written(&mut self) -> bool {
        let Some(written) = &self.written else {
            return false;
        };
        let same_stamp = self
            .open
            .metadata()
            .is_ok_and(|meta| meta.len() == written.len && meta.modified().is_ok_and(|at| at == written.modified));
        let Some(all) = &written.all else {
            return same_stamp;
        };
        let mut now = Vec::new();
        let read = self.open.seek(SeekFrom::Start(0)).and_then(|_| self.open.read_to_end(&mut now));
        same_stamp && read.is_ok() && now == *all
    }
}

/// 이번 실행이 만든 폴더 하나.
struct MadeDir {
    path: PathBuf,
    /// 만든 직후에 열어 쥔 폴더. 쥐지 못했으면 `None` 이고, 그런 폴더는 되돌릴 때 지우지 않고 남았다고 알린다.
    held: Option<identity::HeldDir>,
}

/// 이번 실행이 만든 것. 실패하면 거꾸로 지운다.
#[derive(Default)]
struct Made {
    files: Vec<MadeFile>,
    dirs: Vec<MadeDir>,
}

pub(crate) fn create(dir: &Path, planned: &[&PlannedFile]) -> Result<Vec<PathBuf>, CreateFailure> {
    let mut made = Made::default();
    for file in planned {
        let path = path_of(dir, &file.path);
        if let Err(e) = create_one(dir, &path, &file.content, &mut made) {
            return Err(CreateFailure {
                cause: format!("{}: {e}", path.display()),
                left_behind: made.undo(),
            });
        }
    }
    Ok(made.files.into_iter().map(|file| file.path).collect())
}

/// `dir` 아래의 `path` 에 파일을 새로 만든다. 이미 있는 것(링크 포함)은 덮어쓰지 않는다.
fn create_one(dir: &Path, path: &Path, content: &[u8], made: &mut Made) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        made.create_dirs(dir, parent)?;
    }
    let open = OpenOptions::new().read(true).write(true).create_new(true).open(path)?;
    // 만든 사실을 먼저 적는다. 그 뒤의 어느 단계가 실패해도 되돌리기가 이 파일을 빠뜨리지 않는다.
    made.files.push(MadeFile {
        path: path.to_path_buf(),
        identity: None,
        open,
        written: None,
    });
    let Some(file) = made.files.last_mut() else {
        return Ok(());
    };
    file.identity = Some(identity::of_open(&file.open)?);
    let wrote = file.open.write_all(content);
    file.record(content, wrote)
}

impl Made {
    /// `dir` 과 그 아래 `parent` 까지의 폴더를 만든다. 새로 만든 폴더만 적어 둔다.
    /// `dir` 자체는 사용자가 준 경로라 링크여도 따라간다. 그 아래의 폴더는 진짜 폴더여야 한다.
    /// 링크를 따라가면 레포 밖에 파일을 만들 수 있다.
    fn create_dirs(&mut self, dir: &Path, parent: &Path) -> io::Result<()> {
        self.create_missing(dir)?;
        let mut here = dir.to_path_buf();
        for part in parent.strip_prefix(dir).unwrap_or(Path::new("")).components() {
            here.push(part);
            match fs::symlink_metadata(&here) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    let message = format!("{} 는 심볼릭 링크다. 링크를 거쳐서는 만들지 않는다", here.display());
                    return Err(io::Error::new(io::ErrorKind::InvalidInput, message));
                }
                Ok(meta) if meta.is_dir() => {}
                Ok(_) => {
                    let message = format!("{} 는 폴더가 아니다", here.display());
                    return Err(io::Error::new(io::ErrorKind::NotADirectory, message));
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    self.create_dir(&here)?;
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// `mkdir -p`. 링크를 따라간다.
    fn create_missing(&mut self, dir: &Path) -> io::Result<()> {
        let mut missing = Vec::new();
        let mut cursor = Some(dir);
        while let Some(here) = cursor.filter(|here| !here.as_os_str().is_empty()) {
            match fs::metadata(here) {
                Ok(_) => break,
                Err(e) if e.kind() == io::ErrorKind::NotFound => missing.push(here),
                Err(e) => return Err(e),
            }
            cursor = here.parent();
        }
        for here in missing.into_iter().rev() {
            self.create_dir(here)?;
        }
        Ok(())
    }

    fn create_dir(&mut self, path: &Path) -> io::Result<()> {
        fs::create_dir(path)?;
        self.hold_made_dir(path)
    }

    /// 방금 만든 폴더를 적고 열어 쥔다. 쥐지 못했으면 만들기를 그만둔다. 그 자리의 것이 이번 실행이 만든 폴더인지 알 수 없기 때문이다.
    /// 만들기와 열기 사이에 다른 작업자가 폴더를 바꿔 놓는 것은 가리지 못한다. 만들면서 여는 호출이 운영체제에 없다.
    fn hold_made_dir(&mut self, path: &Path) -> io::Result<()> {
        // 끝의 구분자를 뗀 표기로 적는다. `repo/` 로 물으면 운영체제가 마지막 조각의 링크를 따라가,
        // 링크로 바뀐 자리를 방금 만든 폴더로 쥐고 되돌릴 때 그 대상을 지운다.
        let path: PathBuf = path.components().collect();
        // 만든 사실을 먼저 적는다. 쥐지 못해도 되돌리기가 이 폴더를 빠뜨리지 않는다.
        self.dirs.push(MadeDir {
            path: path.clone(),
            held: None,
        });
        let held = identity::hold_dir(&path)?;
        if let Some(dir) = self.dirs.last_mut() {
            dir.held = Some(held);
        }
        Ok(())
    }

    /// 만든 것을 거꾸로 지우고, 남았거나 남았을 수 있는 것의 자리를 돌려준다.
    /// 그 자리의 것이 이번 실행이 만든 것이 아니면(그 사이에 다른 작업자가 바꿔 놓았으면) 건드리지 않고 그 자리를 알린다.
    /// 만든 것이 다른 이름으로 옮겨져 남아 있기 때문이다. 만든 파일이라도 다른 작업자가 제자리에서 고쳐 저장했으면 지우지 않고 알린다.
    /// 확인한 뒤 지우기 전에 저장된 것은 가리지 못한다. 확인과 지우기를 한 번에 하는 호출이 운영체제에 없다.
    fn undo(self) -> Vec<PathBuf> {
        let mut left = Vec::new();
        for mut file in self.files.into_iter().rev() {
            let unchanged = file.is_as_written();
            let MadeFile { path, identity, open, .. } = file;
            // 만들 때의 신원은 여기서 놓는다. Windows 에서는 그것도 파일을 열어 두고 있다.
            let still_ours = match (identity::at(&path, Kind::File), identity) {
                (Ok(now), Some(made)) => now.is_some_and(|now| now == made),
                (Err(e), _) if e.kind() == io::ErrorKind::NotFound && identity::is_deleted(&open) => continue,
                (Ok(_) | Err(_), _) => false,
            };
            if !(still_ours && unchanged && identity::remove_file(&path, open)) {
                left.push(path);
            }
        }
        for MadeDir { path, held } in self.dirs.into_iter().rev() {
            let Some(held) = held else {
                left.push(path);
                continue;
            };
            // 경로 중간의 폴더가 링크로 바뀌었으면 이 경로는 남의 폴더를 가리킨다. 신원이 같을 때만 지운다.
            let still_ours = match identity::at(&path, Kind::Dir) {
                Ok(now) => now.is_some_and(|now| now == *held.identity()),
                Err(e) if e.kind() == io::ErrorKind::NotFound && held.is_deleted() => continue,
                Err(_) => false,
            };
            let mut held = Some(held);
            if cfg!(windows) {
                held = None;
            }
            let is_deleted = || held.as_ref().is_some_and(identity::HeldDir::is_deleted);
            if !(still_ours && removed(fs::remove_dir(&path), is_deleted)) {
                left.push(path);
            }
        }
        left
    }
}

/// 지우기의 결과로 보아 만든 것이 사라졌는가. 지우려는 순간에 그 자리가 비어 있었으면 지워진 것과 옮겨진 것을 가린다.
/// 옮겨진 것은 다른 이름으로 남아 있다.
fn removed(result: io::Result<()>, is_deleted: impl FnOnce() -> bool) -> bool {
    match result {
        Ok(()) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => is_deleted(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 9차 리뷰 4번. 이름을 지운 뒤 링크 수를 읽지 못했는데 지워졌다고 쳤다. 확인하지 못한 것은 남았을 수 있는 것이다.
    #[cfg(unix)]
    #[test]
    fn a_file_whose_link_count_cannot_be_read_is_not_counted_as_removed() {
        assert!(identity::no_name_left(Ok(0)));
        assert!(!identity::no_name_left(Ok(1)), "남이 건 하드 링크가 있다");
        assert!(!identity::no_name_left(Err(io::Error::from(io::ErrorKind::PermissionDenied))));
    }

    /// 4차 리뷰 12번. 되돌릴 때 경로만 보고 지우면, 그 사이에 다른 작업자가 같은 자리에 둔 파일까지 지운다.
    #[test]
    fn undo_leaves_a_file_that_someone_else_put_in_the_same_place() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let (ours, theirs) = (tmp.path().join("a/ours.md"), tmp.path().join("a/theirs.md"));
        let mut made = Made::default();
        create_one(tmp.path(), &ours, b"ours", &mut made)?;
        create_one(tmp.path(), &theirs, b"first", &mut made)?;
        // 지우지 않고 옮긴다. Windows 는 열린 파일을 지운 이름을 곧바로 다시 쓰지 못할 수 있다.
        fs::rename(&theirs, tmp.path().join("moved.md"))?;
        fs::write(&theirs, "다른 작업자의 파일")?;
        let left = made.undo();
        assert!(!ours.exists(), "이번 실행이 만든 파일은 지운다");
        assert_eq!("다른 작업자의 파일", fs::read_to_string(&theirs)?);
        assert_eq!(
            vec![theirs.clone(), tmp.path().join("a")],
            left,
            "옮겨진 파일의 자리와, 남의 파일이 들어 지우지 못한 폴더를 알린다"
        );
        Ok(())
    }

    /// 23차 리뷰 9번. 만든 파일을 다른 작업자가 제자리에서 고쳐 저장하면 파일의 신원은 그대로다. 내용이 바뀐 파일은 지우지 않는다.
    #[test]
    fn undo_leaves_a_file_that_someone_else_saved_over_in_place() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let (edited, appended, untouched) = (
            tmp.path().join("edited.md"),
            tmp.path().join("appended.md"),
            tmp.path().join("untouched.md"),
        );
        let mut made = Made::default();
        for path in [&edited, &appended, &untouched] {
            create_one(tmp.path(), path, b"ours", &mut made)?;
        }
        fs::write(&edited, "다른 작업자의 저장")?;
        OpenOptions::new().append(true).open(&appended)?.write_all(b" and theirs")?;
        let left = made.undo();
        assert_eq!("다른 작업자의 저장", fs::read_to_string(&edited)?);
        assert_eq!("ours and theirs", fs::read_to_string(&appended)?);
        assert!(!untouched.exists(), "만든 그대로인 파일은 지운다");
        assert_eq!(vec![appended, edited], left, "남긴 파일의 자리를 알린다");
        Ok(())
    }

    /// 24차 리뷰 1번. 다 쓴 파일을 다른 작업자가 줄이거나 비워 저장했다. 쓰려던 내용의 앞부분과 같다고 지우지 않는다.
    #[test]
    fn undo_leaves_a_file_that_someone_else_cut_short_or_emptied() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let (cut, emptied, rewritten) = (
            tmp.path().join("cut.md"),
            tmp.path().join("emptied.md"),
            tmp.path().join("rewritten.md"),
        );
        let mut made = Made::default();
        for path in [&cut, &emptied, &rewritten] {
            create_one(tmp.path(), path, b"ours", &mut made)?;
        }
        OpenOptions::new().write(true).open(&cut)?.set_len(2)?;
        fs::write(&emptied, "")?;
        fs::write(&rewritten, "mine")?;
        assert_eq!(vec![rewritten.clone(), emptied.clone(), cut.clone()], made.undo());
        assert_eq!("ou", fs::read_to_string(&cut)?);
        assert_eq!("", fs::read_to_string(&emptied)?);
        assert_eq!("mine", fs::read_to_string(&rewritten)?, "길이가 같아도 내용이 다르면 남긴다");
        Ok(())
    }

    /// 쓰다가 실패한 파일은 디스크에 든 만큼이 이번 실행이 쓴 것이다. 그 뒤로 손대지 않았으면 지우고, 누가 저장했으면 남긴다.
    #[test]
    fn undo_removes_a_half_written_file_unless_someone_saved_it_since() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let (ours, theirs) = (tmp.path().join("ours.md"), tmp.path().join("theirs.md"));
        let mut made = Made::default();
        for path in [&ours, &theirs] {
            let mut open = OpenOptions::new().read(true).write(true).create_new(true).open(path)?;
            open.write_all(b"ou")?;
            let mut file = MadeFile {
                path: path.clone(),
                identity: Some(identity::of_open(&open)?),
                open,
                written: None,
            };
            assert!(file.record(b"ours", Err(io::Error::from(io::ErrorKind::StorageFull))).is_err());
            made.files.push(file);
        }
        fs::write(&theirs, "")?;
        assert_eq!(vec![theirs.clone()], made.undo());
        assert!(!ours.exists() && theirs.exists());
        Ok(())
    }

    /// 5차 리뷰 11번. 다른 작업자가 만든 파일을 옮기고 그 자리에 옮긴 파일을 가리키는 링크를 두었다. 링크를 따라가 "같은 파일"이라고 보고 링크를 지웠다.
    #[cfg(unix)]
    #[test]
    fn undo_does_not_follow_a_link_someone_put_where_the_file_was() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let (made_at, moved_to) = (tmp.path().join("a.md"), tmp.path().join("moved.md"));
        let mut made = Made::default();
        create_one(tmp.path(), &made_at, b"ours", &mut made)?;
        fs::rename(&made_at, &moved_to)?;
        std::os::unix::fs::symlink(&moved_to, &made_at)?;
        let left = made.undo();
        assert!(fs::symlink_metadata(&made_at)?.file_type().is_symlink(), "남이 둔 링크는 그대로다");
        assert_eq!("ours", fs::read_to_string(&moved_to)?);
        assert_eq!(vec![made_at], left, "6차 리뷰 7번. 만든 파일이 옮겨져 남았으므로 그 자리를 알린다");
        Ok(())
    }

    /// 6차 리뷰 7번. 만든 파일을 누가 옮겨 갔으면 그 파일은 어딘가에 남아 있다. 지워진 것과 가려 알린다.
    #[cfg(unix)]
    #[test]
    fn undo_reports_a_file_that_was_moved_away_but_not_one_that_was_deleted() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let (moved, deleted) = (tmp.path().join("moved.md"), tmp.path().join("deleted.md"));
        let mut made = Made::default();
        create_one(tmp.path(), &moved, b"ours", &mut made)?;
        create_one(tmp.path(), &deleted, b"ours", &mut made)?;
        fs::rename(&moved, tmp.path().join("elsewhere.md"))?;
        fs::remove_file(&deleted)?;
        assert_eq!(vec![moved], made.undo());
        Ok(())
    }

    /// 6차 리뷰 6번. 만든 폴더를 누가 옮기고 그 자리에 다른 폴더를 가리키는 링크를 두었다. 링크 너머의 폴더는 이번 실행이 만든 것이 아니다.
    #[cfg(unix)]
    #[test]
    fn undo_does_not_remove_a_folder_reached_through_a_link_someone_put_in_the_path() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let (repo, outside) = (tmp.path().join("repo"), tmp.path().join("outside"));
        fs::create_dir(&repo)?;
        let mut made = Made::default();
        create_one(&repo, &repo.join(".github/workflows/ci.yml"), b"ours", &mut made)?;
        fs::rename(repo.join(".github"), tmp.path().join("moved"))?;
        fs::create_dir_all(outside.join("workflows"))?;
        std::os::unix::fs::symlink(&outside, repo.join(".github"))?;
        let left = made.undo();
        assert!(outside.join("workflows").is_dir(), "다른 작업자의 폴더는 그대로다");
        assert!(fs::symlink_metadata(repo.join(".github"))?.file_type().is_symlink());
        assert_eq!(
            vec![
                repo.join(".github/workflows/ci.yml"),
                repo.join(".github/workflows"),
                repo.join(".github")
            ],
            left
        );
        Ok(())
    }

    /// 만든 폴더 자리에 남이 같은 이름의 빈 폴더를 다시 만들었으면 그것도 이번 실행이 만든 폴더가 아니다.
    #[cfg(unix)]
    #[test]
    fn undo_does_not_remove_a_folder_someone_else_made_in_the_same_place() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut made = Made::default();
        made.create_dirs(tmp.path(), &tmp.path().join("a"))?;
        fs::rename(tmp.path().join("a"), tmp.path().join("moved"))?;
        fs::create_dir(tmp.path().join("a"))?;
        assert_eq!(vec![tmp.path().join("a")], made.undo());
        assert!(tmp.path().join("a").is_dir());
        Ok(())
    }

    /// 7차 리뷰 6번. 방금 만든 폴더를 쥐지 못하면 만들기를 그만두고, 그 폴더를 남았다고 알린다. 조회 실패를 삼키고 파일을 만들지 않는다.
    #[cfg(unix)]
    #[test]
    fn a_new_folder_that_cannot_be_held_stops_the_creation_and_is_reported() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let (elsewhere, link, fifo) = (tmp.path().join("elsewhere"), tmp.path().join("a"), tmp.path().join("b"));
        fs::create_dir(&elsewhere)?;
        // 만든 직후에 다른 작업자가 폴더를 치우고 그 자리에 링크나 FIFO 를 둔 상태다.
        std::os::unix::fs::symlink(&elsewhere, &link)?;
        assert!(std::process::Command::new("mkfifo").arg(&fifo).status()?.success());
        let mut made = Made::default();
        assert!(made.hold_made_dir(&link).is_err(), "링크를 따라가 남의 폴더를 쥐지 않는다");
        assert!(made.hold_made_dir(&fifo).is_err(), "FIFO 를 열고 멈추지 않는다");
        assert!(made.hold_made_dir(&tmp.path().join("gone")).is_err(), "조회 실패는 오류다");
        assert_eq!(vec![tmp.path().join("gone"), fifo, link], made.undo());
        assert!(elsewhere.is_dir());
        Ok(())
    }

    /// 8차 리뷰 7번. `new-service repo/` 처럼 끝에 구분자를 붙여 준 경로는 운영체제가 마지막 조각의 링크를 따라간다.
    /// 만든 직후에 링크로 바뀐 폴더를 쥐지도, 되돌리며 그 링크의 대상을 지우지도 않는다.
    #[cfg(unix)]
    #[test]
    fn a_trailing_separator_does_not_make_a_swapped_link_pass_as_the_new_folder() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let (elsewhere, link) = (tmp.path().join("elsewhere"), tmp.path().join("repo"));
        fs::create_dir(&elsewhere)?;
        std::os::unix::fs::symlink(&elsewhere, &link)?;
        let mut spelled = link.clone().into_os_string();
        spelled.push("/");
        let mut made = Made::default();
        assert!(
            made.hold_made_dir(Path::new(&spelled)).is_err(),
            "링크를 따라가 남의 폴더를 쥐지 않는다"
        );
        assert_eq!(vec![link], made.undo());
        assert!(elsewhere.is_dir(), "링크의 대상은 그대로다");
        Ok(())
    }

    /// 8차 리뷰 8번. 만든 파일에 다른 작업자가 하드 링크를 걸어 두었으면 이름 하나를 지워도 파일은 남는다.
    #[cfg(unix)]
    #[test]
    fn undo_reports_a_file_that_lives_on_under_a_hard_link() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let (linked, plain, backup) = (tmp.path().join("linked.md"), tmp.path().join("plain.md"), tmp.path().join("backup"));
        let mut made = Made::default();
        create_one(tmp.path(), &linked, b"ours", &mut made)?;
        create_one(tmp.path(), &plain, b"ours", &mut made)?;
        fs::hard_link(&linked, &backup)?;
        assert_eq!(vec![linked.clone()], made.undo(), "다른 이름으로 남은 파일의 자리를 알린다");
        assert!(!linked.exists() && !plain.exists(), "이번 실행이 만든 이름은 지운다");
        assert_eq!("ours", fs::read_to_string(&backup)?);
        Ok(())
    }

    /// 7차 리뷰 8번. 만든 폴더가 지워진 뒤 같은 자리에 남이 만든 폴더는 이번 실행의 것이 아니다. 폴더를 쥐고 있어 번호가 다시 쓰이지 않는다.
    #[cfg(unix)]
    #[test]
    fn undo_does_not_remove_a_folder_made_after_ours_was_deleted() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("a");
        for _ in 0..200 {
            let mut made = Made::default();
            made.create_dirs(tmp.path(), &path)?;
            fs::remove_dir(&path)?;
            fs::create_dir(&path)?;
            assert_eq!(vec![path.clone()], made.undo());
            assert!(path.is_dir(), "남이 만든 폴더는 그대로다");
            fs::remove_dir(&path)?;
        }
        Ok(())
    }

    /// 7차 리뷰 10번. 만든 폴더를 누가 옮겨 갔으면 그 폴더는 어딘가에 남아 있다. 지워진 것과 가려 알린다.
    #[cfg(unix)]
    #[test]
    fn undo_reports_a_folder_that_was_moved_away_but_not_one_that_was_deleted() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let (moved, deleted) = (tmp.path().join("moved"), tmp.path().join("deleted"));
        let mut made = Made::default();
        made.create_dirs(tmp.path(), &moved)?;
        made.create_dirs(tmp.path(), &deleted)?;
        fs::rename(&moved, tmp.path().join("elsewhere"))?;
        fs::remove_dir(&deleted)?;
        let left = made.undo();
        // 지워진 폴더는 운영체제가 지워졌다고 알릴 때만 뺀다. macOS 는 알리지 않아 지워진 폴더도 남았을 수 있다고 알린다.
        assert!(left.contains(&moved), "{left:?}");
        Ok(())
    }

    /// 7차 리뷰 9번. 신원을 확인한 뒤 지우려는 순간에 그 자리가 비어 있으면, 지워진 것인지 옮겨진 것인지 열어 둔 파일에 묻는다.
    #[cfg(unix)]
    #[test]
    fn a_file_that_vanished_just_before_its_removal_is_gone_only_if_it_was_deleted() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let (moved, deleted) = (tmp.path().join("moved.md"), tmp.path().join("deleted.md"));
        let (moved_open, deleted_open) = (File::create(&moved)?, File::create(&deleted)?);
        fs::rename(&moved, tmp.path().join("elsewhere.md"))?;
        fs::remove_file(&deleted)?;
        assert!(!removed(fs::remove_file(&moved), || identity::is_deleted(&moved_open)));
        assert!(removed(fs::remove_file(&deleted), || identity::is_deleted(&deleted_open)));
        assert!(!removed(fs::remove_dir(tmp.path()), || true), "지우지 못한 것은 남았다");
        Ok(())
    }

    /// 5차 리뷰 11번. 그 자리에 FIFO 가 놓였으면 열어 보는 것만으로 멈춘다. 열지 않고 묻는다.
    #[cfg(unix)]
    #[test]
    fn undo_does_not_open_a_fifo_someone_put_where_the_file_was() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let made_at = tmp.path().join("a.md");
        let mut made = Made::default();
        create_one(tmp.path(), &made_at, b"ours", &mut made)?;
        fs::remove_file(&made_at)?;
        assert!(std::process::Command::new("mkfifo").arg(&made_at).status()?.success());
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || done.send(made.undo()));
        let left = finished.recv_timeout(std::time::Duration::from_secs(10));
        assert!(left.is_ok(), "되돌리기가 FIFO 를 열고 멈췄다");
        assert!(fs::symlink_metadata(&made_at).is_ok(), "남이 둔 FIFO 는 그대로다");
        Ok(())
    }

    /// 5차 리뷰 10번. 만든 직후에 신원을 얻지 못한 파일도 되돌리기 목록에 있다. 확인할 수 없어 지우지는 않고, 남았다고 알린다.
    #[test]
    fn undo_reports_a_file_whose_identity_was_never_learned() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("a.md");
        let made = Made {
            files: vec![MadeFile {
                path: path.clone(),
                identity: None,
                open: File::create(&path)?,
                written: None,
            }],
            dirs: Vec::new(),
        };
        assert_eq!(vec![path.clone()], made.undo());
        assert!(path.exists());
        Ok(())
    }
}
