//! TypeScript, JavaScript 읽기. `node` 로 TypeScript 컴파일러를 돌린다. 스크립트(`ts_reader.js`)는 Python 판이 읽는 그 파일이다.
//! 의존, 빈 catch, 문법 오류는 컴파일러가 읽은 그대로다. 여기서는 결과를 옮기기만 한다.

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Output, Stdio};

use core_platform::DiskFile;
use serde_json::Value;
use serde_json::value::RawValue;
use structure_application::port::ScriptToolError;
use structure_domain::{RawImport, SourceFacts, Unparseable};

const READER: &str = include_str!("ts_reader.js");

/// JSON 객체를 값은 읽지 않은 채로 가른다. 한 파일의 결과를 옮기지 못해도 다른 파일의 결과는 남는다.
type Unread = BTreeMap<String, Box<RawValue>>;

/// `bases` 는 typescript 패키지를 찾을 폴더다. 앞의 것부터 찾는다.
pub(crate) fn read(bases: &[&Path], files: &[DiskFile]) -> Result<Vec<Result<SourceFacts, Unparseable>>, ScriptToolError> {
    // 파일 목록은 JSON 으로 넘긴다. UTF-8 로 적을 수 없는 경로는 넘기지 못한다.
    let names: Vec<Option<&str>> = files.iter().map(|file| file.as_path().to_str()).collect();
    let sent: Vec<&str> = names.iter().flatten().copied().collect();
    let (version, mut read) = if sent.is_empty() {
        (String::new(), Unread::new())
    } else {
        compile(bases, &sent)?
    };
    let mut out = Vec::new();
    for name in names {
        let Some(name) = name else {
            out.push(Err(unparseable(
                "파일을 읽을 수 없다: 경로를 UTF-8 로 적을 수 없어 TypeScript 컴파일러에 넘기지 못한다".into(),
            )));
            continue;
        };
        let raw = read.remove(name).ok_or_else(|| garbled(&format!("{name} 의 결과가 없다")))?;
        out.push(facts(raw.get(), &version)?);
    }
    Ok(out)
}

fn unparseable(message: String) -> Unparseable {
    Unparseable { line: 0, message }
}

fn garbled(why: &dyn std::fmt::Display) -> ScriptToolError {
    ScriptToolError::Failed(format!("TypeScript 컴파일러의 출력을 읽지 못했다: {why}"))
}

/// 컴파일러의 버전과 파일마다의 결과.
fn compile(bases: &[&Path], files: &[&str]) -> Result<(String, Unread), ScriptToolError> {
    let output = run(bases, &Value::from(files).to_string())?;
    if !output.status.success() {
        return Err(ScriptToolError::Failed(format!(
            "TypeScript import 를 읽지 못했다: {}",
            said(&output.stderr)
        )));
    }
    let mut top: Unread = serde_json::from_slice(&output.stdout).map_err(|e| garbled(&e))?;
    if let Some(error) = top.get("error") {
        let error: Value = serde_json::from_str(error.get()).map_err(|e| garbled(&e))?;
        let message = top.get("message").map(|raw| serde_json::from_str::<String>(raw.get()));
        return Err(match (error.as_str(), message) {
            (Some("missing"), None) => ScriptToolError::Unavailable(
                "typescript 패키지를 찾지 못해 TypeScript 파일을 검사할 수 없다. 서비스에서 npm install 을 하거나 blueprint 에서 npm ci 를 한다".into(),
            ),
            (Some("load"), Some(Ok(message))) => {
                ScriptToolError::Unavailable(format!("typescript 패키지를 불러오지 못해 TypeScript 파일을 검사할 수 없다: {message}"))
            }
            _ => garbled(&"error 의 꼴이 약속과 다르다"),
        });
    }
    let mut part = |key: &str| top.remove(key).ok_or_else(|| garbled(&format!("{key} 가 없다")));
    let (version, read) = (part("version")?, part("files")?);
    Ok((
        serde_json::from_str(version.get()).map_err(|e| garbled(&e))?,
        serde_json::from_str(read.get()).map_err(|e| garbled(&e))?,
    ))
}

/// 비정상 종료한 node 가 stderr 에 남긴 말. Python 판의 `r.stderr.strip()[:300]` 과 같은 글이 되게 자른다.
fn said(stderr: &[u8]) -> String {
    let stderr = String::from_utf8_lossy(stderr).replace("\r\n", "\n").replace('\r', "\n");
    // Python 의 `str.strip()` 은 U+001C~U+001F 도 공백으로 본다.
    stderr
        .trim_matches(|c: char| c.is_whitespace() || ('\x1c'..='\x1f').contains(&c))
        .chars()
        .take(300)
        .collect()
}

/// `node -e <스크립트> <bases...>` 를 돌리고 stdin 으로 파일 목록을 넘긴다. Python 판과 같은 호출이다.
fn run(bases: &[&Path], file_list: &str) -> Result<Output, ScriptToolError> {
    let mut command = Command::new("node");
    command.arg("-e").arg(READER).args(bases);
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| {
        ScriptToolError::Unavailable(match e.kind() {
            io::ErrorKind::NotFound => "node 를 찾지 못해 TypeScript 파일을 검사할 수 없다. Node.js 를 설치한다".into(),
            _ => format!("node 를 실행하지 못해 TypeScript 파일을 검사할 수 없다: {e}"),
        })
    })?;
    let failed = |what: &str, why: &dyn std::fmt::Display| ScriptToolError::Failed(format!("node {what}: {why}"));
    let mut stdin = child.stdin.take();
    // 목록을 쓰는 동안 node 의 출력을 함께 읽는다. 한쪽만 하면 파이프가 차서 둘 다 멈출 수 있다.
    let (written, output) = std::thread::scope(|scope| {
        let writer = scope.spawn(move || stdin.as_mut().map_or(Ok(()), |pipe| pipe.write_all(file_list.as_bytes())));
        let output = child.wait_with_output();
        (writer.join(), output)
    });
    match written {
        Ok(Ok(())) => {}
        // typescript 를 찾지 못한 node 는 목록을 읽지 않고 끝난다. 그 사정은 node 의 출력과 종료 코드가 말한다.
        Ok(Err(e)) if e.kind() == io::ErrorKind::BrokenPipe => {}
        Ok(Err(e)) => return Err(failed("에 파일 목록을 넘기지 못했다", &e)),
        Err(_) => return Err(failed("에 파일 목록을 넘기지 못했다", &"쓰는 스레드가 패닉으로 끝났다")),
    }
    output.map_err(|e| failed("의 출력을 받지 못했다", &e))
}

/// 파일 하나의 결과. 결과가 약속한 꼴이 아니면 컴파일러 출력의 오류다(그 파일의 문법 오류가 아니다).
fn facts(raw: &str, version: &str) -> Result<Result<SourceFacts, Unparseable>, ScriptToolError> {
    let result: Value = match serde_json::from_str(raw) {
        Ok(result) => result,
        // Rust 의 문자열은 짝 없는 서로게이트를 담지 못한다. 모듈 이름에 그런 값이 든 파일만 읽지 못한 것으로 둔다.
        Err(e) if e.to_string().contains("surrogate") || e.to_string().contains("hex escape") => {
            return Ok(Err(unparseable(
                "TypeScript 컴파일러의 결과를 옮기지 못했다. 문자열에 짝 없는 서로게이트가 있으면 옮기지 못한다".into(),
            )));
        }
        Err(e) => return Err(garbled(&e)),
    };
    let shape = || garbled(&"한 파일의 결과가 약속한 꼴이 아니다");
    if let Some(error) = result.get("error") {
        let error = error.as_str().ok_or_else(shape)?;
        return Ok(Err(unparseable(format!("파일을 읽을 수 없다: {error}"))));
    }
    let list = |key: &str| result.get(key).and_then(Value::as_array).ok_or_else(shape);
    let line = |value: &Value| value.as_u64().and_then(|line| u32::try_from(line).ok()).ok_or_else(shape);
    let line_and_text = |pair: &Value| -> Result<(u32, String), ScriptToolError> {
        match pair.as_array().map(Vec::as_slice) {
            Some([at, Value::String(text)]) => Ok((line(at)?, text.clone())),
            _ => Err(shape()),
        }
    };
    if let Some(first) = list("diagnostics")?.first() {
        let (line, message) = line_and_text(first)?;
        return Ok(Err(Unparseable {
            line,
            message: format!("{message} (TypeScript {version})"),
        }));
    }
    let mut imports = Vec::new();
    for pair in list("imports")? {
        let (line, text) = line_and_text(pair)?;
        imports.push(RawImport::Specifier { line, text });
    }
    Ok(Ok(SourceFacts {
        imports,
        empty_catches: list("emptyCatches")?.iter().map(line).collect::<Result<_, _>>()?,
        package: None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn specifier(line: u32, text: &str) -> RawImport {
        RawImport::Specifier {
            line,
            text: text.to_owned(),
        }
    }

    #[test]
    fn a_file_result_becomes_imports_and_empty_catches() {
        let raw = r#"{"imports":[[1,"pg"],[3,"./order"]],"diagnostics":[],"emptyCatches":[2,5]}"#;
        let want = SourceFacts {
            imports: vec![specifier(1, "pg"), specifier(3, "./order")],
            empty_catches: vec![2, 5],
            package: None,
        };
        assert_eq!(Ok(Ok(want)), facts(raw, "6.0.3"));
    }

    #[test]
    fn the_first_diagnostic_is_the_syntax_error_and_names_the_compiler_version() {
        let raw = r#"{"imports":[[1,"pg"]],"diagnostics":[[7,"';' expected."],[9,"x"]],"emptyCatches":[]}"#;
        let want = Unparseable {
            line: 7,
            message: "';' expected. (TypeScript 6.0.3)".to_owned(),
        };
        assert_eq!(Ok(Err(want)), facts(raw, "6.0.3"));
    }

    #[test]
    fn a_file_node_could_not_read_is_unparseable() {
        let want = unparseable("파일을 읽을 수 없다: EACCES: permission denied".to_owned());
        assert_eq!(Ok(Err(want)), facts(r#"{"error":"EACCES: permission denied"}"#, "6.0.3"));
    }

    /// 8차 리뷰 11번. 짝 없는 서로게이트를 다른 글자로 바꿔 읽으면 다른 모듈 이름과 같아진다. 그 파일만 읽지 못한 것으로 둔다.
    #[test]
    fn an_unpaired_surrogate_fails_that_file_and_leaves_the_others() {
        let output = r#"{"a.ts":{"imports":[[1,"pg/\ud800/x"]],"diagnostics":[],"emptyCatches":[]},"b.ts":{"imports":[],"diagnostics":[],"emptyCatches":[]}}"#;
        let files: Result<Unread, _> = serde_json::from_str(output);
        let read = |name: &str| {
            files
                .as_ref()
                .ok()
                .and_then(|files| files.get(name))
                .map(|raw| facts(raw.get(), "6.0.3"))
        };
        assert!(
            matches!(read("a.ts"), Some(Ok(Err(Unparseable { message, .. }))) if message.contains("서로게이트")),
            "{:?}",
            read("a.ts")
        );
        assert_eq!(Some(Ok(Ok(SourceFacts::default()))), read("b.ts"));
    }

    #[test]
    fn every_kind_of_unpaired_surrogate_fails_only_that_file() {
        for name in [r"\ud800", r"\udc00", r"\ud800\u0041", r"\ud800\udbff"] {
            let raw = format!(r#"{{"imports":[[1,"{name}"]],"diagnostics":[],"emptyCatches":[]}}"#);
            assert!(matches!(facts(&raw, "6.0.3"), Ok(Err(_))), "{name}: {:?}", facts(&raw, "6.0.3"));
        }
    }

    /// 14차 리뷰 4번. 형식이 틀린 결과는 그 파일의 문법 오류(A12)가 아니라 컴파일러 출력의 오류다. 부르는 쪽이 파일마다 다시 묻는다.
    #[test]
    fn a_result_of_another_shape_is_a_tool_failure_not_a_syntax_error() {
        for raw in [
            r#"{"imports":[]}"#,
            r#"{"imports":[["1","pg"]],"diagnostics":[],"emptyCatches":[]}"#,
            r#"{"error":3}"#,
            "[]",
        ] {
            assert!(
                matches!(facts(raw, "6.0.3"), Err(ScriptToolError::Failed(_))),
                "{raw}: {:?}",
                facts(raw, "6.0.3")
            );
        }
    }

    /// 14차 리뷰 5번. Python 의 `text=True` 는 CRLF 와 CR 을 LF 로 바꾼 뒤 300자를 자른다.
    #[test]
    fn stderr_is_cut_after_line_endings_become_lf() {
        let stderr = format!("{}END\r\n", "1234\r\n".repeat(55));
        let want = format!("{}END", "1234\n".repeat(55));
        assert_eq!(want, said(stderr.as_bytes()));
        assert_eq!(300, said("가\r\n".repeat(200).as_bytes()).chars().count());
        assert_eq!("a\nb", said(b"\r\na\rb\r\n"));
    }

    fn harness() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..")
    }

    fn a_ts_file(dir: &Path) -> DiskFile {
        let path = dir.join("a.ts");
        std::fs::write(&path, "import x from 'pg';\n").unwrap();
        core_platform::RawPath::new(path).file_ends().unwrap().here
    }

    /// 14차 리뷰 1번. 먼저 찾은 typescript 패키지를 불러오지 못하면 다음 자리의 것으로 넘어가지 않고 알린다.
    #[test]
    fn a_typescript_package_that_fails_to_load_is_reported_not_skipped() {
        let broken = tempfile::tempdir().unwrap();
        let package = broken.path().join("node_modules").join("typescript");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(package.join("package.json"), r#"{"name":"typescript","main":"index.js"}"#).unwrap();
        std::fs::write(package.join("index.js"), "throw new Error('boom');\n").unwrap();
        let file = a_ts_file(broken.path());
        let got = read(&[broken.path(), &harness()], std::slice::from_ref(&file));
        assert!(
            matches!(&got, Err(ScriptToolError::Unavailable(why)) if why.contains("불러오지 못해") && why.contains("boom")),
            "{got:?}"
        );
    }

    /// 15차 리뷰 5번. node 가 보지 않는 node_modules/node_modules 를 읽지 못해도 다음 자리에서 찾는다.
    #[cfg(unix)]
    #[test]
    fn a_folder_node_does_not_search_does_not_block_the_next_place() {
        use std::os::unix::fs::PermissionsExt;
        let plugin = tempfile::tempdir().unwrap();
        let base = plugin.path().join("node_modules").join("tool").join("bin");
        let nested = plugin.path().join("node_modules").join("node_modules");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::create_dir_all(nested.join("typescript")).unwrap();
        std::fs::set_permissions(&nested, std::fs::Permissions::from_mode(0o000)).unwrap();
        let file = a_ts_file(plugin.path());
        let got = read(&[base.as_path(), &harness()], std::slice::from_ref(&file));
        std::fs::set_permissions(&nested, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(matches!(&got, Ok(read) if read.len() == 1 && read[0].is_ok()), "{got:?}");
    }

    /// 15차 리뷰 10번. 찾은 패키지가 객체가 아닌 값을 내보내면 없는 것이 아니라 불러오지 못한 것이다.
    #[test]
    fn a_package_that_exports_no_object_is_reported_as_a_load_failure() {
        let broken = tempfile::tempdir().unwrap();
        let package = broken.path().join("node_modules").join("typescript");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(package.join("package.json"), r#"{"name":"typescript","main":"index.js"}"#).unwrap();
        std::fs::write(package.join("index.js"), "module.exports = null;\n").unwrap();
        let file = a_ts_file(broken.path());
        let got = read(&[broken.path(), &harness()], std::slice::from_ref(&file));
        assert!(
            matches!(&got, Err(ScriptToolError::Unavailable(why)) if why.contains("불러오지 못해")),
            "{got:?}"
        );
    }

    /// 패키지가 없는 자리는 건너뛰고 다음 자리에서 찾는다.
    #[test]
    fn a_place_without_the_package_is_skipped() {
        let empty = tempfile::tempdir().unwrap();
        let file = a_ts_file(empty.path());
        let got = read(&[empty.path(), &harness()], std::slice::from_ref(&file));
        assert!(matches!(&got, Ok(read) if read.len() == 1 && read[0].is_ok()), "{got:?}");
    }
}
