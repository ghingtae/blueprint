//! build.rs 가 다시 돌 조건. 커밋이 바뀌었는데 다시 돌지 않으면 `bcode version` 이 낡은 커밋을 말한다.

use std::fs;

#[path = "../build/watch.rs"]
mod watch;

type Check = Result<(), Box<dyn std::error::Error>>;

#[test]
fn head_packed_refs_and_the_branch_file_are_watched() -> Check {
    let git = tempfile::tempdir()?;
    fs::create_dir_all(git.path().join("refs/heads"))?;
    for file in ["HEAD", "packed-refs", "refs/heads/main"] {
        fs::write(git.path().join(file), "")?;
    }
    let want: Vec<_> = ["HEAD", "packed-refs", "refs/heads/main"].map(|file| git.path().join(file)).into();
    assert_eq!(want, watch::watched(git.path(), git.path(), Some("refs/heads/main")));
    Ok(())
}

/// 4차 리뷰 19번. 브랜치가 packed-refs 에만 있으면 브랜치 파일이 없다. 새 커밋은 그 파일을 새로 만들 뿐
/// HEAD 도 packed-refs 도 바꾸지 않는다. 파일이 생길 폴더를 지켜봐야 한다.
#[test]
fn a_branch_that_lives_only_in_packed_refs_is_watched_through_the_folder_its_file_will_appear_in() -> Check {
    let git = tempfile::tempdir()?;
    fs::create_dir_all(git.path().join("refs/heads"))?;
    fs::write(git.path().join("HEAD"), "ref: refs/heads/feature/x\n")?;
    fs::write(git.path().join("packed-refs"), "")?;
    let watched = watch::watched(git.path(), git.path(), Some("refs/heads/feature/x"));
    assert!(watched.contains(&git.path().join("refs/heads")), "{watched:?}");
    assert!(
        watched.iter().all(|path| path.exists()),
        "없는 경로를 적으면 매번 다시 빌드한다: {watched:?}"
    );
    Ok(())
}
