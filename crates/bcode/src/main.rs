//! bcode 검사기의 Rust 시제품. 파서 후보를 같은 입력에 돌려 Python 판과 비교할 JSON 을 낸다.
//!
//!     bcode probe-py <ruff|rustpython|treesitter>   stdin: [{"path": "...", "python": "3.10" | null}, ...]
//!     bcode probe-ts                                stdin: ["path", ...]
//!
//! 출력은 `{경로: {error, imports, ...}}` 한 덩어리다. 비교는 parity/compare.py 가 한다.

mod probe;
#[cfg(feature = "py-ruff")]
mod py_ruff;
#[cfg(feature = "py-rustpython")]
mod py_rustpython;
#[cfg(feature = "py-treesitter")]
mod py_treesitter;
#[cfg(feature = "ts-oxc")]
mod ts_oxc;

use std::io::Read;
use std::path::Path;
use std::process::ExitCode;

use serde_json::{Map, Value, json};

use probe::{Parsed, PyImport};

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

fn run(args: &[String]) -> Result<Value, String> {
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
                    Ok(source) => probe::py_json(parse(&source, version)),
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
                    Ok(source) => probe::ts_json(ts_oxc::imports(&source, Path::new(path))),
                    Err(e) => json!({ "unreadable": e }),
                };
                out.insert(path.to_string(), result);
            }
        }
        _ => return Err("사용법: bcode probe-py <ruff|rustpython|treesitter> | bcode probe-ts".into()),
    }
    Ok(Value::Object(out))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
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
