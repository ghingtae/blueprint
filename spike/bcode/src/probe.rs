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

/// 어떤 글자를 줄 끝으로 세는가. 언어마다 다르다.
#[derive(Clone, Copy)]
pub enum Newlines {
    /// CPython 토크나이저: `\n`, `\r\n`, 홀로 선 `\r`.
    Python,
    /// ECMAScript LineTerminator: 위 셋과 U+2028, U+2029.
    EcmaScript,
}

/// 줄이 시작하는 바이트 위치의 표. 파일마다 한 번 만들고 위치마다 이분 탐색한다.
pub struct LineIndex {
    starts: Vec<usize>,
}

impl LineIndex {
    pub fn new(source: &str, newlines: Newlines) -> Self {
        let bytes = source.as_bytes();
        let mut starts = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            let width = match bytes[i] {
                b'\n' => 1,
                b'\r' if bytes.get(i + 1) == Some(&b'\n') => 2,
                b'\r' => 1,
                0xE2 if matches!(newlines, Newlines::EcmaScript) && bytes.get(i + 1) == Some(&0x80) && matches!(bytes.get(i + 2), Some(0xA8 | 0xA9)) => 3,
                _ => 0,
            };
            if width > 0 {
                starts.push(i + width);
            }
            i += width.max(1);
        }
        Self { starts }
    }

    /// 1부터 세는 줄 번호. 줄 끝 글자 자체는 그 글자가 끝내는 줄에 속한다.
    pub fn line_of(&self, offset: usize) -> u32 {
        self.starts.partition_point(|start| *start <= offset) as u32 + 1
    }
}

/// 여는 괄호가 `limit` 겹을 넘는 첫 위치. 문자열과 주석을 가리지 않고 세므로 실제 중첩보다 크게 나올 수 있다.
/// 파서는 중첩마다 스택을 쓰고 Rust 는 스택 넘침을 잡지 못하므로, 파서에 넘기기 전에 거절한다.
pub fn too_deep(source: &str, limit: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, b) in source.bytes().enumerate() {
        match b {
            b'(' | b'[' | b'{' => {
                depth += 1;
                if depth > limit {
                    return Some(i);
                }
            }
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    None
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
