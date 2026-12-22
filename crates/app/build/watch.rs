//! 커밋이 바뀌면 build.rs 를 다시 돌리게 할 경로. build.rs 와 그 테스트가 함께 쓴다.

use std::path::{Path, PathBuf};

/// `git_dir` 은 이 작업 폴더의 git 폴더, `common` 은 여러 작업 폴더가 함께 쓰는 git 폴더, `branch` 는 HEAD 가 가리키는 브랜치(`refs/heads/main`)다.
/// 없는 경로는 돌려주지 않는다. 없는 경로를 적으면 cargo 가 매번 다시 빌드한다.
///
/// 브랜치가 packed-refs 에만 있으면 브랜치 파일이 없다. 새 커밋은 그 파일을 새로 만들 뿐 HEAD 도 packed-refs 도 바꾸지 않는다.
/// 그때는 그 파일이 생길 폴더(있는 가장 가까운 위 폴더)를 본다. cargo 는 폴더를 적으면 그 안의 변화를 본다.
pub fn watched(git_dir: &Path, common: &Path, branch: Option<&str>) -> Vec<PathBuf> {
    let fixed = [git_dir.join("HEAD"), common.join("packed-refs")];
    let branch_file = branch.map(|branch| common.join(branch));
    let branch_watch = branch_file.as_deref().and_then(|file| {
        file.ancestors()
            .take_while(|path| path.starts_with(common))
            .find(|path| path.exists())
    });
    fixed
        .into_iter()
        .filter(|path| path.exists())
        .chain(branch_watch.map(Path::to_path_buf))
        .collect()
}
