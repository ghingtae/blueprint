//! git 을 부른다.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Stdio};

pub(crate) struct Git {
    index: Option<OsString>,
}

impl Git {
    pub(crate) fn new(index: Option<OsString>) -> Self {
        Self { index }
    }

    pub(crate) fn reads_an_index(&self) -> bool {
        self.index.is_some()
    }

    /// 표준 출력. git 이 실패하면 `None` 이다(레포가 아니거나, 물은 것이 없다). git 을 돌리지 못한 것은 오류다.
    pub(crate) fn run(&self, folder: &Path, args: &[&str]) -> Result<Option<Vec<u8>>, String> {
        let mut command = Command::new("git");
        command.arg("-C").arg(folder).args(args).stdin(Stdio::null());
        if let Some(index) = &self.index {
            command.env("GIT_INDEX_FILE", index);
        }
        let output = command.output().map_err(|e| format!("git 을 돌리지 못했다: {e}"))?;
        Ok(output.status.success().then_some(output.stdout))
    }

    /// `folder` 아래에서 커밋에 들어가는 이름. ls-files 는 `git add -N` 으로 이름만 올린 파일도 내므로, 인덱스를 빈 tree 와 견준다.
    pub(crate) fn committed(&self, folder: &Path) -> Result<Option<BTreeSet<String>>, String> {
        // 빈 tree 의 이름은 레포의 해시 방식에 따라 다르다.
        let Some(nothing) = self.run(folder, &["hash-object", "-t", "tree", "--stdin"])? else {
            return Ok(None);
        };
        let nothing = String::from_utf8_lossy(&nothing);
        let args = [
            "diff-index",
            "--cached",
            "--ita-invisible-in-index",
            "--ignore-submodules=none",
            "--relative",
            "--name-only",
            nothing.trim_end(),
            "-z",
        ];
        Ok(self.run(folder, &args)?.as_deref().map(names))
    }

    /// `folder` 아래에서 git 이 아는 이름과, 모르지만 무시하지도 않는 이름.
    pub(crate) fn named(&self, folder: &Path) -> Result<Option<BTreeSet<String>>, String> {
        let found = self.run(folder, &["ls-files", "--cached", "--others", "--exclude-standard", "-z"])?;
        Ok(found.as_deref().map(names))
    }
}

/// git 이 준 이름을 그대로 쓴다. macOS 는 디스크의 한글 이름을 풀어 적기도 한다.
fn names(output: &[u8]) -> BTreeSet<String> {
    let text = String::from_utf8_lossy(output);
    text.split('\0').filter(|name| !name.is_empty()).map(str::to_owned).collect()
}
