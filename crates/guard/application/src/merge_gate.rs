//! AI 가 `evidence.sh merge` 를 거치지 않고 PR 을 합치려 하면 사람에게 묻는다.
//! 기록은 `evidence.sh merge` 가 본다. 여기서는 병합 명령인지와, bcode 를 쓰는 레포의 일인지만 본다.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use core_types::CONFIG_NAME;
use guard_domain::{Destination, MergeCommand, merge_command};

use crate::port::{FoldersPort, Unknown, WordPort};

pub struct MergeGate<'p> {
    pub folders: &'p dyn FoldersPort,
    pub words: &'p dyn WordPort,
}

impl MergeGate<'_> {
    /// 사람에게 물을 명령인가. `cwd` 가 `None` 이면 명령을 부른 폴더를 읽지 못한 것이다.
    pub fn asks(&self, command: &str, cwd: Option<&Path>) -> bool {
        let is_word = |c| self.words.is_word(c);
        let Some(merge) = merge_command(command, &is_word) else {
            return false;
        };
        cwd.is_none_or(|cwd| self.concerns_bcode(&merge, cwd).unwrap_or(true))
    }

    /// 어느 레포인지 모르면 그렇다고 본다.
    fn concerns_bcode(&self, merge: &MergeCommand, cwd: &Path) -> Result<bool, Unknown> {
        let cwd = self.folders.resolve(cwd)?;
        if self.uses_bcode(&cwd)? || merge.names_another_repo(&|c| self.words.is_word(c)) {
            return Ok(true);
        }
        let mut here = cwd;
        // 같은 폴더로 여러 번 옮기는 긴 명령에서 한 번만 묻는다.
        let mut left_alone = HashSet::new();
        for destination in merge.destinations() {
            let Destination::Folder(target) = destination else {
                return Ok(true);
            };
            // `.` 을 버려야 `cd .` 를 되풀이해도 경로가 길어지지 않는다.
            here = here.join(self.expanded(&target)?).components().collect();
            if left_alone.contains(&here) {
                continue;
            }
            if !self.folders.is_dir(&here) || self.uses_bcode(&self.folders.resolve(&here)?)? {
                return Ok(true);
            }
            left_alone.insert(here.clone());
        }
        Ok(false)
    }

    /// 가장 가까운 git 레포가 archcheck.toml 을 두었는가.
    fn uses_bcode(&self, folder: &Path) -> Result<bool, Unknown> {
        for parent in folder.ancestors() {
            if self.folders.has(parent, ".git")? {
                return self.folders.has(parent, CONFIG_NAME);
            }
        }
        Ok(false)
    }

    /// 앞의 `~` 를 집 폴더로 바꾼다. 다른 사용자의 집(`~name`)은 알 수 없는 것으로 본다.
    fn expanded(&self, target: &str) -> Result<PathBuf, Unknown> {
        let path = Path::new(target);
        let mut parts = path.components().skip_while(|part| *part == Component::CurDir);
        match parts.next() {
            Some(Component::Normal(first)) if first.as_encoded_bytes().starts_with(b"~") => {
                let home = self.folders.home().filter(|_| first == "~").ok_or(Unknown)?;
                Ok(home.join(parts.collect::<PathBuf>()))
            }
            _ => Ok(path.to_path_buf()),
        }
    }
}
