//! bcode 검사기의 Rust 시제품. 파서 후보를 같은 입력에 돌려 Python 판과 비교할 JSON 을 낸다.
//!
//!     bcode probe-py <ruff|rustpython|treesitter>   stdin: [{"path": "...", "python": "3.10" | null}, ...]
//!     bcode probe-ts                                stdin: ["path", ...]
//!
//! 출력은 `{경로: {error, imports, ...}}` 한 덩어리다. 비교는 parity/compare.py 가 한다.
//!
//! 명령 앞에 `--stack-mb N`(구문 해석 스레드의 스택, 기본 256)과 `--max-depth N`(괄호 중첩 한도, 기본 1000, 0 이면 끔)을 줄 수 있다.
//! 한도를 넘는 파일은 파서에 넘기지 않고 구문 오류로 돌려준다.

mod probe;
#[cfg(feature = "py-ruff")]
mod py_ruff;
#[cfg(feature = "py-rustpython")]
mod py_rustpython;
#[cfg(feature = "py-treesitter")]
mod py_treesitter;
#[cfg(feature = "ts-oxc")]
mod jsdoc;
#[cfg(feature = "ts-oxc")]
mod ts_oxc;

use std::io::Read;
#[cfg(feature = "ts-oxc")]
use std::path::Path;
use std::process::ExitCode;

use serde_json::{Map, Value, json};

use probe::{LineIndex, Newlines, Parsed, PyImport};

type PyParser = fn(&str, Option<(u8, u8)>) -> Parsed<Vec<PyImport>>;

fn py_parser(name: &str) -> Result<PyParser, String> {
    match name {
        #[cfg(feature = "py-ruff")]
        "ruff" => Ok(py_ruff::imports),
        #[cfg(feature = "py-rustpython")]
        "rustpython" => Ok(py_rustpython::imports),
        #[cfg(feature = "py-treesitter")]
        "treesitter" => Ok(py_treesitter::imports),
        other => Err(format!("이 빌드에 없는 Python 파서다: {other}")),
    }
}

/// Python 판의 `read_text(encoding="utf-8-sig")` 와 같다. UTF-8 이 아니면 읽지 못한 것으로 본다.
fn read_source(path: &str) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    Ok(text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(text))
}

fn python_version(value: &Value) -> Result<Option<(u8, u8)>, String> {
    let Some(text) = value.as_str() else { return Ok(None) };
    let minor = text
        .strip_prefix("3.")
        .and_then(|m| m.parse().ok())
        .ok_or_else(|| format!("python 버전 형식이 아니다: {text}"))?;
    Ok(Some((3, minor)))
}

/// 괄호가 한도보다 깊으면 파서 대신 답한다. 깊이 거절은 구문 오류와 같은 모양이라 A12 가 된다.
fn too_deep<T>(source: &str, max_depth: usize, newlines: Newlines) -> Option<Parsed<T>> {
    let at = probe::too_deep(source, max_depth)?;
    Some(Parsed::SyntaxError {
        line: LineIndex::new(source, newlines).line_of(at),
        message: format!("괄호가 {max_depth}겹 넘게 중첩돼 해석하지 않는다"),
    })
}

fn run(args: &[String], max_depth: usize) -> Result<Value, String> {
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .map_err(|e| format!("stdin 을 읽지 못했다: {e}"))?;
    let jobs: Vec<Value> = serde_json::from_str(&input).map_err(|e| format!("stdin 이 JSON 배열이 아니다: {e}"))?;
    let mut out = Map::new();
    match args {
        [command, parser] if command == "probe-py" => {
            let parse = py_parser(parser)?;
            for job in &jobs {
                let path = job["path"].as_str().ok_or("path 가 없다")?;
                let version = python_version(&job["python"])?;
                let result = match read_source(path) {
                    Ok(source) => probe::py_json(too_deep(&source, max_depth, Newlines::Python).unwrap_or_else(|| parse(&source, version))),
                    Err(e) => json!({ "unreadable": e }),
                };
                out.insert(path.to_string(), result);
            }
        }
        #[cfg(feature = "ts-oxc")]
        [command] if command == "probe-ts" => {
            for job in &jobs {
                let path = job.as_str().ok_or("경로가 문자열이 아니다")?;
                let result = match read_source(path) {
                    Ok(source) => probe::ts_json(
                        too_deep(&source, max_depth, Newlines::EcmaScript).unwrap_or_else(|| ts_oxc::imports(&source, Path::new(path))),
                    ),
                    Err(e) => json!({ "unreadable": e }),
                };
                out.insert(path.to_string(), result);
            }
        }
        _ => return Err("사용법: bcode probe-py <ruff|rustpython|treesitter> | bcode probe-ts".into()),
    }
    Ok(Value::Object(out))
}

fn take_number(args: &mut Vec<String>, flag: &str, default: usize) -> Result<usize, String> {
    let Some(at) = args.iter().position(|a| a == flag) else { return Ok(default) };
    let value = args.get(at + 1).and_then(|v| v.parse().ok()).ok_or_else(|| format!("{flag} 다음에 숫자가 온다"))?;
    args.drain(at..at + 2);
    Ok(value)
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let limits = take_number(&mut args, "--stack-mb", 256).and_then(|stack| Ok((stack, take_number(&mut args, "--max-depth", 1000)?)));
    // 파서는 중첩마다 스택을 쓴다. 주 스레드의 스택은 운영체제가 정하므로(대개 8 MiB) 크기를 정한 스레드에서 돌린다.
    let result = limits.and_then(|(stack_mb, max_depth)| {
        let max_depth = if max_depth == 0 { usize::MAX } else { max_depth };
        std::thread::Builder::new()
            .stack_size(stack_mb * 1024 * 1024)
            .spawn(move || run(&args, max_depth))
            .map_err(|e| format!("구문 해석 스레드를 만들지 못했다: {e}"))?
            .join()
            .map_err(|_| "구문 해석 스레드가 패닉으로 끝났다".to_string())?
    });
    match result {
        Ok(value) => {
            println!("{value}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("bcode: {message}");
            ExitCode::from(2)
        }
    }
}
