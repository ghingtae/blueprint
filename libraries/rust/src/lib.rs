//! 빌드할 때 구조를 검사한다. 서비스의 build.rs 에서 [`check`] 를 부른다.
//! 검사는 같은 태그에 든 실행 파일이 한다. cargo 는 git 의존을 받을 때 레포를 통째로 받으므로 `bin/` 이 함께 온다.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

const CONFIG: &str = "archcheck.toml";

/// 위반이 있거나 검사하지 못하면 빌드를 멈춘다.
///
/// # Panics
/// build.rs 밖에서 부르거나, `archcheck.toml` 을 찾지 못하거나, 위반이 있을 때.
pub fn check() {
    let package = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("build.rs 에서 부른다"));
    let Some(repo) = package.ancestors().find(|dir| dir.join(CONFIG).is_file()) else {
        panic!("{} 에서 위로 올라가며 {CONFIG} 를 찾지 못했다", package.display());
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("build.rs 에서 부른다"));
    watch(repo, &out, roots(repo).as_deref());
    let bcode = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../bin")
        .join(if cfg!(windows) { "bcode.exe" } else { "bcode" });
    let run = Command::new(&bcode)
        .args(["check", "--lang", "rust", "--config"])
        .arg(repo.join(CONFIG))
        .current_dir(repo)
        .output()
        .unwrap_or_else(|e| panic!("구조를 검사하지 못했다. {}: {e}", bcode.display()));
    if !run.status.success() {
        eprint!("{}{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
        panic!("구조 검사를 통과하지 못했다");
    }
}

/// 다른 crate 의 파일이 바뀌어도 다시 검사하게 한다. cargo 는 적힌 폴더의 안까지 본다.
/// 빌드가 스스로 쓰는 폴더를 넣으면 바뀐 것이 없어도 빌드할 때마다 다시 돈다. 그래서 그 폴더에 닿을 때까지만 한 단계씩 내려간다.
fn watch(dir: &Path, out: &Path, roots: Option<&[PathBuf]>) {
    // 내려간 단계에 나중에 생긴 폴더는 cargo 가 알지 못한다. 거기가 검사하는 자리일 수 있으면 빌드할 때마다 검사한다.
    if may_be_checked(dir, roots) {
        // 없는 파일을 적으면 cargo 는 늘 바뀐 것으로 본다.
        println!("cargo:rerun-if-changed={}", out.join("always").display());
        return;
    }
    let entries = fs::read_dir(dir).unwrap_or_else(|e| panic!("{} 를 읽지 못했다: {e}", dir.display()));
    for entry in entries {
        let path = entry.unwrap_or_else(|e| panic!("{} 를 읽지 못했다: {e}", dir.display())).path();
        let hidden = path.file_name().is_some_and(|name| name.to_string_lossy().starts_with('.'));
        if hidden || path.ends_with("node_modules") || is_build_dir(&path) {
            continue;
        }
        if out.starts_with(&path) {
            watch(&path, out, roots);
        } else {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
}

/// cargo 의 빌드 폴더인가. 이름은 target 이 아닐 수 있다.
/// cargo 는 폴더를 스스로 만들 때만 CACHEDIR.TAG 를 둔다. 미리 만들어 둔 폴더는 그 안의 잠금 파일로 안다. 뒤의 이름은 `build.build-dir` 을 나눠 쓸 때의 것이다.
fn is_build_dir(path: &Path) -> bool {
    path.join("CACHEDIR.TAG").is_file()
        || fs::read_dir(path).is_ok_and(|entries| {
            entries.flatten().any(|entry| {
                [".cargo-lock", ".cargo-build-lock"]
                    .iter()
                    .any(|lock| entry.path().join(lock).is_file())
            })
        })
}

/// 설정에 적힌 소스 루트. 링크와 대소문자까지 푼 경로다. 확실히 읽지 못하면 `None` 이다.
///
/// 설정의 뜻은 bcode 만 안다. 여기서는 `path = "..."` 한 줄로 적은 흔한 꼴만 읽고, 다른 꼴이 하나라도 있으면 모른다고 한다.
/// 없는 폴더는 뺀다. 서버를 빌드하는 곳에는 웹의 폴더가 없을 수 있고, 없는 폴더 안에는 볼 것이 없다.
fn roots(repo: &Path) -> Option<Vec<PathBuf>> {
    let text = fs::read_to_string(repo.join(CONFIG)).ok()?;
    let found: Vec<PathBuf> = text
        .lines()
        .filter_map(plain_path)
        .filter_map(|path| match fs::canonicalize(repo.join(path)) {
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            found => Some(found.ok()),
        })
        .collect::<Option<_>>()?;
    let all_plain =
        !text.contains('\\') && !found.is_empty() && text.matches("path").count() == text.lines().filter_map(plain_path).count();
    all_plain.then_some(found)
}

fn plain_path(line: &str) -> Option<&str> {
    let value = line.trim().strip_prefix("path")?.trim_start().strip_prefix('=')?.trim_start();
    let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let (path, rest) = value[1..].split_once(quote)?;
    let rest = rest.trim_start();
    (!path.is_empty() && !path.contains("path") && (rest.is_empty() || rest.starts_with('#'))).then_some(path)
}

/// `dir` 이 소스 루트와 같거나 그 안일 수 있는가. 아니라고 확인하지 못하면 그렇다고 한다.
fn may_be_checked(dir: &Path, roots: Option<&[PathBuf]>) -> bool {
    match (roots, fs::canonicalize(dir)) {
        (Some(roots), Ok(dir)) => roots.iter().any(|root| dir.starts_with(root)),
        _ => true,
    }
}
