//! 파서 후보가 내놓는 결과의 공통 모양. Python 판(parity/compare.py)과 같은 JSON 으로 내보낸다.

use serde_json::{Value, json};

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PyImportKind {
    Import,
    From,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PyImport {
    pub line: u32,
    pub kind: PyImportKind,
    pub level: u32,
    pub module: Option<String>,
    pub name: String,
}

pub enum Parsed<T> {
    Ok(T),
    SyntaxError { line: u32, message: String },
}

#[derive(Default)]
pub struct TsFile {
    pub imports: Vec<(u32, String)>,
    pub empty_catches: Vec<u32>,
}

/// CPython 토크나이저와 같이 `\n`, `\r\n`, 홀로 선 `\r` 을 줄 끝으로 센다.
pub fn line_of(source: &str, offset: usize) -> u32 {
    let bytes = &source.as_bytes()[..offset.min(source.len())];
    let mut line = 1;
    for (i, b) in bytes.iter().enumerate() {
        if *b == b'\n' || (*b == b'\r' && bytes.get(i + 1) != Some(&b'\n')) {
            line += 1;
        }
    }
    line
}

pub fn py_json(parsed: Parsed<Vec<PyImport>>) -> Value {
    match parsed {
        Parsed::SyntaxError { line, message } => json!({ "error": line, "message": message, "imports": [] }),
        Parsed::Ok(mut imports) => {
            imports.sort();
            let rows: Vec<Value> = imports
                .into_iter()
                .map(|i| {
                    let kind = match i.kind {
                        PyImportKind::Import => "import",
                        PyImportKind::From => "from",
                    };
                    json!([i.line, kind, i.level, i.module, i.name])
                })
                .collect();
            json!({ "error": null, "imports": rows })
        }
    }
}

pub fn ts_json(parsed: Parsed<TsFile>) -> Value {
    match parsed {
        Parsed::SyntaxError { line, message } => json!({ "error": line, "message": message, "imports": [], "emptyCatches": [] }),
        Parsed::Ok(mut file) => {
            file.imports.sort();
            file.empty_catches.sort();
            json!({ "error": null, "imports": file.imports, "emptyCatches": file.empty_catches })
        }
    }
}
