//! parity/compare.py 가 부르는 비교용 실행 파일. 배포하는 bcode 에는 들어가지 않는다.
//!
//! stdin 으로 `[{"path": "...", "lang": "python" | "typescript", "python": "3.10" | null}]` 을 받아
//! 파일마다 구조 검사가 쓰는 구문 읽기(`Parsers`)의 결과를 JSON 으로 낸다.

use std::error::Error;
use std::io::Read;

use core_platform::{RawPath, read_text};
use serde_json::{Value, json};
use structure_application::port::SyntaxPort;
use structure_domain::{PythonMinor, RawImport, RootLang, SourceFile, classify};
use structure_outbound::Parsers;

type Failure = Box<dyn Error + Send + Sync>;

fn main() -> Result<(), Failure> {
    // 구조 검사와 같은 크기의 스택에서 읽는다.
    let worker = std::thread::Builder::new().stack_size(1 << 30).spawn(run)?;
    worker.join().map_err(|_| "구문 읽기가 패닉으로 끝났다")?
}

/// `--identifier-letters`: oxc 가 이름의 글자로 받는 ASCII 밖의 코드 포인트를 `{"start": [[처음, 끝], ...], "part": [...]}` 로 낸다.
/// `scripts/gen_identifier_gap.py` 가 tsc 의 표와 견줘 차이를 만든다.
fn identifier_letters() -> Value {
    let ranges = |accepts: fn(char) -> bool| {
        let mut out: Vec<[u32; 2]> = Vec::new();
        for c in ('\u{80}'..=char::MAX).filter(|c| accepts(*c)) {
            match out.last_mut() {
                Some(last) if last[1] + 1 == u32::from(c) => last[1] = u32::from(c),
                _ => out.push([u32::from(c); 2]),
            }
        }
        out
    };
    json!({ "start": ranges(oxc_syntax::identifier::is_identifier_start), "part": ranges(oxc_syntax::identifier::is_identifier_part) })
}

fn run() -> Result<(), Failure> {
    if std::env::args().nth(1).as_deref() == Some("--identifier-letters") {
        println!("{}", identifier_letters());
        return Ok(());
    }
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input)?;
    let jobs: Vec<Value> = serde_json::from_str(&input)?;
    let parsers = Parsers::new()?;
    let mut out = serde_json::Map::new();
    for job in &jobs {
        let path = job.get("path").and_then(Value::as_str).ok_or("path 가 없다")?;
        out.insert(path.to_owned(), read(&parsers, path, job)?);
    }
    println!("{}", Value::Object(out));
    Ok(())
}

fn read(parsers: &Parsers, path: &str, job: &Value) -> Result<Value, Failure> {
    let root = match job.get("lang").and_then(Value::as_str) {
        Some("python") => {
            let version = match job.get("python").and_then(Value::as_str) {
                Some(text) => {
                    let minor = text.strip_prefix("3.").and_then(|m| m.parse().ok()).and_then(PythonMinor::new);
                    Some(minor.ok_or_else(|| format!("지원하지 않는 python 버전: {text}"))?)
                }
                None => None,
            };
            RootLang::Python { version }
        }
        Some("typescript") => RootLang::TypeScript { alias: Vec::new() },
        other => return Err(format!("lang 은 python 이나 typescript 다: {other:?}").into()),
    };
    let name = std::path::Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let Some(SourceFile::Text(kind)) = classify(&root, name) else {
        return Err(format!("{path} 는 그 언어의 소스 파일이 아니다").into());
    };
    let file = RawPath::new(path).file_ends()?.here;
    let text = match read_text(&file) {
        Ok(text) => text,
        Err(e) => return Ok(json!({ "unreadable": e.to_string() })),
    };
    Ok(match parsers.facts(kind, &text) {
        Err(e) => json!({ "error": e.line, "message": e.message, "imports": [], "emptyCatches": [] }),
        Ok(facts) => {
            let imports: Vec<Value> = facts
                .imports
                .iter()
                .filter_map(|import| match import {
                    RawImport::PythonAbsolute { line, dotted } => Some(json!([line, 0, dotted.join(".")])),
                    RawImport::PythonRelative { line, level, dotted } => Some(json!([line, level, dotted.join(".")])),
                    RawImport::Specifier { line, text } => Some(json!([line, text])),
                    _ => None,
                })
                .collect();
            json!({ "error": null, "imports": imports, "emptyCatches": facts.empty_catches })
        }
    })
}
