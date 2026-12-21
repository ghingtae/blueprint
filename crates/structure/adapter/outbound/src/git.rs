//! 바뀐 파일을 git 에 묻는다. git 이 없거나, 레포가 아니거나, 커밋이 하나도 없으면 모른다고 답한다.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use core_platform::{DiskDir, RawPath};
use structure_application::port::Changed;

pub(crate) fn changed(repo: &DiskDir) -> Changed {
    names(repo.as_path()).map_or(Changed::Unknown, Changed::Files)
}

fn names(repo: &Path) -> Option<Vec<RawPath>> {
    let top = git(repo, &["rev-parse", "--show-toplevel"])?;
    let top = PathBuf::from(top.trim_end_matches(['\n', '\r']));
    if top.as_os_str().is_empty() {
        return None;
    }
    // `-z` 는 한글 같은 이름을 따옴표로 감싸지 않게 하고, `--full-name` 은 하위 폴더에서 불러도 최상위 기준 이름을 준다.
    let tracked = git(repo, &["diff", "--name-only", "-z", "HEAD"])?;
    let untracked = git(repo, &["ls-files", "--others", "--exclude-standard", "--full-name", "-z"])?;
    let names: BTreeSet<&str> = tracked
        .split('\0')
        .chain(untracked.split('\0'))
        .filter(|name| !name.is_empty())
        .collect();
    Some(names.into_iter().map(|name| RawPath::new(top.join(name))).collect())
}

/// 실패한 실행과 UTF-8 이 아닌 출력은 `None` 이다. 부르는 쪽이 레포 전체를 검사하므로 놓치는 파일이 없다.
fn git(repo: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}
