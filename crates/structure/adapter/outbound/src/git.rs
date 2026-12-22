//! 바뀐 파일을 git 에 묻는다. git 이 없거나, 레포가 아니거나, 커밋이 하나도 없거나, git 이 경고를 남기면 모른다고 답한다.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::{Command, Stdio};

use core_platform::{DiskDir, RawPath};
use structure_application::port::Changed;

pub(crate) fn changed(repo: &DiskDir) -> Changed {
    names(repo).map_or(Changed::Unknown, Changed::Files)
}

fn names(repo: &DiskDir) -> Option<Vec<RawPath>> {
    // git 최상위에서 `repo` 까지의 경로(`services/api/`). 최상위면 비어 있다.
    let prefix = git(repo.as_path(), &["rev-parse", "--show-prefix"])?;
    let prefix = prefix.trim_end_matches(['\n', '\r']);
    let up = "../".repeat(prefix.split('/').filter(|part| !part.is_empty()).count());
    // `-z` 는 한글 같은 이름을 따옴표로 감싸지 않게 한다. 이름은 최상위 기준이어야 한다.
    // diff 는 사용자 설정 `diff.relative` 가 켜져 있으면 하위 폴더 기준 이름을 주므로 `--no-relative` 로 끄고, ls-files 는 `--full-name` 으로 맞춘다.
    let tracked = git(repo.as_path(), &["diff", "--no-relative", "--name-only", "-z", "HEAD"])?;
    let untracked = git(repo.as_path(), &["ls-files", "--others", "--exclude-standard", "--full-name", "-z"])?;
    let names: BTreeSet<&str> = tracked
        .split('\0')
        .chain(untracked.split('\0'))
        .filter(|name| !name.is_empty())
        .collect();
    // git 이 말하는 최상위의 절대 경로는 쓰지 않는다. 같은 폴더를 다른 표기로 적을 수 있다(Windows 의 짧은 이름, 링크를 거친 경로).
    // 이름을 `repo` 기준으로 바꿔 붙이면 표기가 `repo` 와 같아진다.
    let from_repo = |name: &str| match name.strip_prefix(prefix) {
        Some(inside) => repo.join_raw(inside),
        None => repo.join_raw(format!("{up}{name}")),
    };
    Some(names.into_iter().map(from_repo).collect())
}

/// 실패한 실행, UTF-8 이 아닌 출력, stderr 에 무엇이든 남긴 실행은 `None` 이다. 부르는 쪽이 레포 전체를 검사하므로 놓치는 파일이 없다.
/// git 은 폴더를 열지 못하면(권한, 파일 디스크립터 부족) 경고만 남기고 그 안의 파일을 뺀 목록을 성공으로 돌려준다.
fn git(repo: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() || !output.stderr.is_empty() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}
