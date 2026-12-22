//! 실행 파일을 띄우는 테스트가 함께 쓰는 것.
#![allow(dead_code, reason = "테스트 파일마다 쓰는 함수가 다르다")]

use std::error::Error;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

pub type Check = Result<(), Box<dyn Error>>;

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn fixture(name: &str) -> PathBuf {
    repo().join("tests/fixtures").join(name)
}

pub fn bcode() -> Command {
    Command::new(env!("CARGO_BIN_EXE_bcode"))
}

pub fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

pub fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// `bcode hook <name>` 에 이벤트를 stdin 으로 넣는다.
pub fn hook(name: &str, event: &serde_json::Value) -> std::io::Result<Output> {
    hook_with(bcode(), name, event.to_string().as_bytes())
}

pub fn hook_with(mut command: Command, name: &str, stdin: &[u8]) -> std::io::Result<Output> {
    let mut child = command
        .args(["hook", name])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut pipe = child.stdin.take().ok_or_else(|| std::io::Error::other("stdin 을 열지 못했다"))?;
    pipe.write_all(stdin)?;
    drop(pipe);
    child.wait_with_output()
}

/// 파일 하나를 다루는 도구 호출의 훅 이벤트.
pub fn file_event(tool: &str, file: &Path, cwd: &Path) -> serde_json::Value {
    serde_json::json!({ "tool_name": tool, "cwd": cwd, "tool_input": { "file_path": file } })
}

pub fn shell_event(tool: &str, command: &str, cwd: &Path) -> serde_json::Value {
    serde_json::json!({ "tool_name": tool, "cwd": cwd, "tool_input": { "command": command } })
}

/// fixture 를 임시 폴더에 복사한다. 돌려준 경로가 복사본이다.
pub fn copy_fixture(name: &str) -> Result<(tempfile::TempDir, PathBuf), Box<dyn Error>> {
    let tmp = tempfile::tempdir()?;
    let dst = tmp.path().join(name);
    copy_dir(&fixture(name), &dst)?;
    Ok((tmp, dst))
}

pub fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let to = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), &to)?;
        }
    }
    Ok(())
}

/// 임시 레포에서 git 을 돌린다. 개발 장비의 서명 설정과 사용자 정보에 기대지 않는다.
pub fn git(repo: &Path, args: &[&str]) -> Check {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["-c", "user.email=t@t", "-c", "user.name=t", "-c", "commit.gpgsign=false"])
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err(format!("git {args:?}: {}", stderr(&output)).into());
    }
    Ok(())
}

/// 커밋 하나가 있는 깨끗한 서비스 레포.
pub fn committed_clean_repo() -> Result<(tempfile::TempDir, PathBuf), Box<dyn Error>> {
    let (tmp, repo) = copy_fixture("clean")?;
    git(&repo, &["init", "-q"])?;
    git(&repo, &["add", "-A"])?;
    git(&repo, &["commit", "-qm", "init"])?;
    Ok((tmp, repo))
}

/// 폴더 안의 모든 파일(폴더 제외). 기준 폴더에 대한 상대 경로, `/` 구분, 정렬.
pub fn files_under(dir: &Path) -> std::io::Result<Vec<String>> {
    fn walk(top: &Path, dir: &Path, out: &mut Vec<String>) -> std::io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir() {
                walk(top, &path, out)?;
            } else {
                let rel = path.strip_prefix(top).unwrap_or(&path);
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out)?;
    out.sort();
    Ok(out)
}
