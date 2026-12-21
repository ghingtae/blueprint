//! 빌드한 커밋과 대상을 실행 파일에 담는다. `bcode version` 이 말한다. 배포 검증이 이 값을 소스 태그와 대조한다.

#[path = "build/watch.rs"]
mod watch;

use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let target = std::env::var("TARGET").unwrap_or_else(|_| "unknown".to_owned());
    println!("cargo:rustc-env=BCODE_TARGET={target}");
    // git 이 없거나 git 저장소 밖(소스 묶음)에서 빌드하면 커밋을 모른다. 모르는 것을 지어내지 않는다.
    let commit = git(&["rev-parse", "HEAD"]).unwrap_or_else(|| "unknown".to_owned());
    println!("cargo:rustc-env=BCODE_COMMIT={commit}");

    let git_dir = git(&["rev-parse", "--absolute-git-dir"]);
    let common = git(&["rev-parse", "--path-format=absolute", "--git-common-dir"]);
    if let (Some(git_dir), Some(common)) = (git_dir, common) {
        let branch = git(&["symbolic-ref", "-q", "HEAD"]);
        for path in watch::watched(Path::new(&git_dir), Path::new(&common), branch.as_deref()) {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
}

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    Some(text.trim().to_owned()).filter(|text| !text.is_empty())
}
