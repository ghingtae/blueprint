//! TypeScript, JavaScript 읽기. `node` 로 TypeScript 컴파일러를 돌린다. 스크립트(`ts_reader.js`)는 Python 판이 읽는 그 파일이다.
//! 의존, 빈 catch, 문법 오류는 컴파일러가 읽은 그대로다. 여기서는 결과를 옮기기만 한다.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::{self, Write};
use std::marker::PhantomData;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use core_platform::DiskFile;
use serde::de::value::MapAccessDeserializer;
use serde::de::{self, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use structure_application::port::ScriptToolError;
use structure_domain::{RawImport, SourceFacts, Unparseable};

const READER: &str = include_str!("ts_reader.js");

/// `ts_reader.js` 의 출력 꼴. 꼴은 그 스크립트 머리 주석에 적었고, Python 판도 같은 꼴로 검사한다.
/// 객체 자리는 `Object` 로 읽는다. derive 한 struct 는 같은 키가 두 번 나오면 거절한다.
#[derive(Deserialize)]
#[serde(tag = "error", rename_all = "lowercase", deny_unknown_fields)]
enum Failure {
    Missing {},
    Load { message: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    version: String,
    files: Files,
}

/// 파일마다의 결과. `BTreeMap` 은 같은 경로가 두 번 나오면 앞의 값을 버리므로 직접 읽는다.
struct Files(BTreeMap<String, FileResult>);

#[derive(Deserialize)]
#[serde(try_from = "FileFields")]
enum FileResult {
    Unreadable {
        error: Text,
    },
    Read {
        imports: Vec<(u32, Text)>,
        diagnostics: Vec<(u32, Text)>,
        empty_catches: Vec<u32>,
    },
}

/// 파일 결과의 키. `error` 하나이거나 나머지 셋이다. 있는 키의 null 은 꼴이 아니다.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileFields {
    #[serde(default, deserialize_with = "present")]
    error: Option<Text>,
    #[serde(default, deserialize_with = "present")]
    imports: Option<Vec<(u32, Text)>>,
    #[serde(default, deserialize_with = "present")]
    diagnostics: Option<Vec<(u32, Text)>>,
    #[serde(default, deserialize_with = "present", rename = "emptyCatches")]
    empty_catches: Option<Vec<u32>>,
}

/// 파일 결과 안의 글. Rust 의 문자열은 짝 없는 서로게이트를 담지 못한다. 그런 글은 `None` 으로 두고,
/// 응답 전체의 꼴을 본 뒤에 그 파일만 읽지 못한 것으로 둔다. 바이트로 읽으면 serde_json 이 서로게이트를 WTF-8 로 넘긴다.
struct Text(Option<String>);

/// serde 는 struct 를 JSON 배열로도 받는다. 약속한 꼴의 struct 자리는 객체뿐이라 객체로만 읽는다.
struct Object<T>(T);

fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(deserializer: D) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

impl TryFrom<FileFields> for FileResult {
    type Error = &'static str;

    fn try_from(fields: FileFields) -> Result<Self, Self::Error> {
        match fields {
            FileFields {
                error: Some(error),
                imports: None,
                diagnostics: None,
                empty_catches: None,
            } => Ok(FileResult::Unreadable { error }),
            FileFields {
                error: None,
                imports: Some(imports),
                diagnostics: Some(diagnostics),
                empty_catches: Some(empty_catches),
            } => Ok(FileResult::Read {
                imports,
                diagnostics,
                empty_catches,
            }),
            _ => Err("파일 결과의 키는 error 하나이거나 imports, diagnostics, emptyCatches 셋이다"),
        }
    }
}

impl<'de> Deserialize<'de> for Files {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Entries;
        impl<'de> Visitor<'de> for Entries {
            type Value = Files;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("경로마다의 결과를 담은 객체")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Files, A::Error> {
                let mut files = BTreeMap::new();
                while let Some((name, Object(result))) = map.next_entry::<String, Object<FileResult>>()? {
                    if files.insert(name, result).is_some() {
                        return Err(de::Error::custom("같은 경로가 두 번 나온다"));
                    }
                }
                Ok(Files(files))
            }
        }
        deserializer.deserialize_map(Entries)
    }
}

impl<'de> Deserialize<'de> for Text {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Bytes;
        impl Visitor<'_> for Bytes {
            type Value = Text;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("글")
            }
            // 응답 전체가 UTF-8 인지는 먼저 봤다. 여기서 UTF-8 이 아니면 짝 없는 서로게이트다.
            fn visit_bytes<E: de::Error>(self, bytes: &[u8]) -> Result<Text, E> {
                Ok(Text(String::from_utf8(bytes.to_vec()).ok()))
            }
        }
        deserializer.deserialize_bytes(Bytes)
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Map<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Map<T> {
            type Value = Object<T>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("객체")
            }
            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Object<T>, A::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(Object)
            }
        }
        deserializer.deserialize_map(Map(PhantomData))
    }
}

/// `bases` 는 typescript 패키지를 찾을 폴더다. 앞의 것부터 찾는다.
pub(crate) fn read(bases: &[&Path], files: &[DiskFile]) -> Result<Vec<Result<SourceFacts, Unparseable>>, ScriptToolError> {
    // 파일 목록은 JSON 으로 넘긴다. UTF-8 로 적을 수 없는 경로는 넘기지 못한다.
    let names: Vec<Option<&str>> = files.iter().map(|file| file.as_path().to_str()).collect();
    let sent: BTreeSet<&str> = names.iter().flatten().copied().collect();
    let read = if sent.is_empty() {
        BTreeMap::new()
    } else {
        reply(&compile(bases, &sent)?, &sent)?
    };
    names
        .into_iter()
        .map(|name| match name {
            Some(name) => read.get(name).cloned().ok_or_else(garbled),
            None => Ok(Err(unparseable(
                "파일을 읽을 수 없다: 경로를 UTF-8 로 적을 수 없어 TypeScript 컴파일러에 넘기지 못한다".into(),
            ))),
        })
        .collect()
}

fn unparseable(message: String) -> Unparseable {
    Unparseable { line: 0, message }
}

/// 꼴이 어떻게 다르든 같은 말이다. Python 판도 이 말을 낸다.
fn garbled() -> ScriptToolError {
    ScriptToolError::Failed("TypeScript 컴파일러의 출력이 약속한 꼴이 아니다".into())
}

/// node 를 돌려 정상 종료했을 때의 stdout.
fn compile(bases: &[&Path], files: &BTreeSet<&str>) -> Result<Vec<u8>, ScriptToolError> {
    let output = run(bases, &Value::from_iter(files.iter().copied()).to_string())?;
    if !output.status.success() {
        return Err(ScriptToolError::Failed(format!(
            "TypeScript import 를 읽지 못했다: {}",
            said(&output.stderr)
        )));
    }
    Ok(output.stdout)
}

/// 넘긴 파일마다의 결과. 응답 전체를 읽은 뒤에 돌려준다. 어느 한 곳이라도 꼴이 다르면 아무 결과도 돌려주지 않는다.
fn reply(stdout: &[u8], sent: &BTreeSet<&str>) -> Result<BTreeMap<String, Result<SourceFacts, Unparseable>>, ScriptToolError> {
    // `Text` 는 글을 바이트로 읽어 잘못된 바이트와 서로게이트를 가리지 못한다. 잘못된 바이트는 여기서 거절한다.
    let stdout = std::str::from_utf8(stdout).map_err(|_| garbled())?;
    // 바이트로 읽는 글은 이스케이프 안 된 제어 문자를 거르지 않는다. 버리며 읽으면 거르고, 서로게이트는 따지지 않는다.
    serde_json::from_str::<de::IgnoredAny>(stdout).map_err(|_| garbled())?;
    if let Ok(Object(failure)) = serde_json::from_str::<Object<Failure>>(stdout) {
        return Err(ScriptToolError::Unavailable(match failure {
            Failure::Missing {} => "typescript 패키지를 찾지 못해 TypeScript 파일을 검사할 수 없다. 서비스에서 npm install 을 하거나 blueprint 에서 npm ci 를 한다".into(),
            Failure::Load { message } => format!("typescript 패키지를 불러오지 못해 TypeScript 파일을 검사할 수 없다: {message}"),
        }));
    }
    let Object(Reply {
        version,
        files: Files(files),
    }) = serde_json::from_str(stdout).map_err(|_| garbled())?;
    if !files.keys().map(String::as_str).eq(sent.iter().copied()) {
        return Err(garbled());
    }
    Ok(files.into_iter().map(|(name, result)| (name, facts(result, &version))).collect())
}

/// 비정상 종료한 node 가 stderr 에 남긴 말. Python 판의 `r.stderr.strip()[:300]` 과 같은 글이 되게 자르고, 줄바꿈을 " | " 로 접어 한 줄로 낸다.
fn said(stderr: &[u8]) -> String {
    let stderr = String::from_utf8_lossy(stderr).replace("\r\n", "\n").replace('\r', "\n");
    // Python 의 `str.strip()` 은 U+001C~U+001F 도 공백으로 본다.
    let cut: String = stderr
        .trim_matches(|c: char| c.is_whitespace() || ('\x1c'..='\x1f').contains(&c))
        .chars()
        .take(300)
        .collect();
    cut.replace('\n', " | ")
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

/// 꼴에 맞는 파일 하나의 결과.
fn facts(result: FileResult, version: &str) -> Result<SourceFacts, Unparseable> {
    let lone = || unparseable("TypeScript 컴파일러의 결과를 옮기지 못했다. 문자열에 짝 없는 서로게이트가 있으면 옮기지 못한다".into());
    let texts = |pairs: Vec<(u32, Text)>| {
        pairs
            .into_iter()
            .map(|(line, Text(text))| Some((line, text?)))
            .collect::<Option<Vec<_>>>()
    };
    match result {
        FileResult::Unreadable { error: Text(error) } => {
            Err(error.map_or_else(lone, |error| unparseable(format!("파일을 읽을 수 없다: {error}"))))
        }
        FileResult::Read {
            imports,
            diagnostics,
            empty_catches,
        } => {
            let (Some(imports), Some(diagnostics)) = (texts(imports), texts(diagnostics)) else {
                return Err(lone());
            };
            match diagnostics.into_iter().next() {
                Some((line, message)) => Err(Unparseable {
                    line,
                    message: format!("{message} (TypeScript {version})"),
                }),
                None => Ok(SourceFacts {
                    imports: imports
                        .into_iter()
                        .map(|(line, text)| RawImport::Specifier { line, text })
                        .collect(),
                    empty_catches,
                    package: None,
                }),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GARBLED: &str = "TypeScript 컴파일러의 출력이 약속한 꼴이 아니다";

    fn specifier(line: u32, text: &str) -> RawImport {
        RawImport::Specifier {
            line,
            text: text.to_owned(),
        }
    }

    /// 파일 `a.ts` 하나를 넘기고 그 결과로 `raw` 를 받았을 때.
    fn one(raw: &str) -> Result<Result<SourceFacts, Unparseable>, ScriptToolError> {
        let stdout = format!(r#"{{"version":"6.0.3","files":{{"a.ts":{raw}}}}}"#);
        reply(stdout.as_bytes(), &BTreeSet::from(["a.ts"])).map(|mut got| got.remove("a.ts").unwrap())
    }

    #[test]
    fn a_file_result_becomes_imports_and_empty_catches() {
        let raw = r#"{"imports":[[1,"pg"],[3,"./order"]],"diagnostics":[],"emptyCatches":[2,5]}"#;
        let want = SourceFacts {
            imports: vec![specifier(1, "pg"), specifier(3, "./order")],
            empty_catches: vec![2, 5],
            package: None,
        };
        assert_eq!(Ok(Ok(want)), one(raw));
    }

    #[test]
    fn the_first_diagnostic_is_the_syntax_error_and_names_the_compiler_version() {
        let raw = r#"{"imports":[[1,"pg"]],"diagnostics":[[7,"';' expected."],[9,"x"]],"emptyCatches":[]}"#;
        let want = Unparseable {
            line: 7,
            message: "';' expected. (TypeScript 6.0.3)".to_owned(),
        };
        assert_eq!(Ok(Err(want)), one(raw));
    }

    #[test]
    fn a_file_node_could_not_read_is_unparseable() {
        let want = unparseable("파일을 읽을 수 없다: EACCES: permission denied".to_owned());
        assert_eq!(Ok(Err(want)), one(r#"{"error":"EACCES: permission denied"}"#));
    }

    /// 8차 리뷰 11번. 짝 없는 서로게이트를 다른 글자로 바꿔 읽으면 다른 모듈 이름과 같아진다. 그 파일만 읽지 못한 것으로 둔다.
    #[test]
    fn an_unpaired_surrogate_fails_that_file_and_leaves_the_others() {
        let stdout = r#"{"version":"6.0.3","files":{"a.ts":{"imports":[[1,"pg/\ud800/x"]],"diagnostics":[],"emptyCatches":[]},"b.ts":{"imports":[],"diagnostics":[],"emptyCatches":[]}}}"#;
        let got = reply(stdout.as_bytes(), &BTreeSet::from(["a.ts", "b.ts"])).unwrap();
        assert!(
            matches!(got.get("a.ts"), Some(Err(Unparseable { message, .. })) if message.contains("서로게이트")),
            "{got:?}"
        );
        assert_eq!(Some(&Ok(SourceFacts::default())), got.get("b.ts"));
    }

    /// 17차 리뷰 2번. 서로게이트가 든 결과에 다른 꼴 오류가 함께 있으면 그 파일만 A12 로 두지 않고 응답 전체가 꼴 오류다. 부르는 쪽이 파일마다 다시 묻는다.
    #[test]
    fn a_surrogate_does_not_excuse_another_shape_error_in_a_batch() {
        let stdout = r#"{"version":"6.0.3","files":{"a.ts":{"imports":[[-0,"\ud800"]],"diagnostics":[],"emptyCatches":[]},"b.ts":{"imports":[],"diagnostics":[],"emptyCatches":[]}}}"#;
        let got = reply(stdout.as_bytes(), &BTreeSet::from(["a.ts", "b.ts"]));
        assert!(matches!(&got, Err(ScriptToolError::Failed(why)) if why == GARBLED), "{got:?}");
    }

    #[test]
    fn every_kind_of_unpaired_surrogate_fails_only_that_file() {
        for name in [r"\ud800", r"\udc00", r"\ud800\u0041", r"\ud800\udbff"] {
            let raw = format!(r#"{{"imports":[[1,"{name}"]],"diagnostics":[],"emptyCatches":[]}}"#);
            assert!(matches!(one(&raw), Ok(Err(_))), "{name}: {:?}", one(&raw));
        }
    }

    /// 18차 리뷰 1번. 문자열 안의 U+0000~U+001F 원문은 Python 의 `json.loads` 처럼 응답 전체의 꼴 오류다.
    /// 글을 바이트로 읽는 자리도, 서로게이트와 함께 있어도 같다. 이스케이프한 제어 문자는 꼴에 맞다.
    #[test]
    fn a_raw_control_character_in_any_string_is_a_tool_failure() {
        for control in ['\0', '\t', '\n', '\r', '\x1f'] {
            for raw in [
                format!(r#"{{"imports":[[1,"./ok{control}x"]],"diagnostics":[],"emptyCatches":[]}}"#),
                format!(r#"{{"imports":[[1,"\ud800{control}"]],"diagnostics":[],"emptyCatches":[]}}"#),
                format!(r#"{{"imports":[],"diagnostics":[[1,"x{control}"]],"emptyCatches":[]}}"#),
                format!(r#"{{"error":"x{control}"}}"#),
            ] {
                let got = one(&raw);
                assert!(
                    matches!(&got, Err(ScriptToolError::Failed(why)) if why == GARBLED),
                    "{raw:?}: {got:?}"
                );
            }
        }
        let escaped = r#"{"imports":[[1,"./ok\tx\u0000"]],"diagnostics":[],"emptyCatches":[]}"#;
        assert!(matches!(one(escaped), Ok(Ok(_))), "{:?}", one(escaped));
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
            assert!(matches!(one(raw), Err(ScriptToolError::Failed(_))), "{raw}: {:?}", one(raw));
        }
    }

    /// 14차 리뷰 5번. Python 판처럼 CRLF 와 CR 을 LF 로 바꾼 뒤 300자를 자른다.
    /// 17차 리뷰 3, 6번. 자른 글의 줄바꿈은 " | " 로 접어 한 줄로 낸다. 비교 도구가 그 줄만 덤프로 본다.
    #[test]
    fn stderr_is_cut_after_line_endings_become_lf_and_folded_into_one_line() {
        let stderr = format!("{}END\r\n", "1234\r\n".repeat(55));
        let want = format!("{}END", "1234 | ".repeat(55));
        assert_eq!(want, said(stderr.as_bytes()));
        assert_eq!("가 | ".repeat(150), said("가\r\n".repeat(200).as_bytes()));
        assert_eq!("a | b", said(b"\r\na\rb\r\n"));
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

    /// `main` 을 `index.js` 로 둔 typescript 패키지를 가진 폴더.
    fn a_package_whose_index_is(index: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let package = dir.path().join("node_modules").join("typescript");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(package.join("package.json"), r#"{"name":"typescript","main":"index.js"}"#).unwrap();
        std::fs::write(package.join("index.js"), index).unwrap();
        dir
    }

    fn load_failure(dir: &Path, base: &Path) -> String {
        let file = a_ts_file(dir);
        match read(&[base, &harness()], std::slice::from_ref(&file)) {
            Err(ScriptToolError::Unavailable(why)) => why,
            got => panic!("{got:?}"),
        }
    }

    /// 16차 리뷰 5번. 패키지가 짝 없는 서로게이트가 든 오류를 던져도 불러오지 못한 것이고, 원인이 남는다.
    #[test]
    fn a_load_error_with_an_unpaired_surrogate_keeps_its_cause() {
        let broken = a_package_whose_index_is("throw new Error('oops\\ud800');\n");
        let why = load_failure(broken.path(), broken.path());
        assert!(why.contains("불러오지 못해") && why.contains("oops\u{fffd}"), "{why}");
    }

    /// 18차 리뷰 5번. 첫 줄은 CR, LF, CRLF, U+2028, U+2029 어느 것에서든 끝난다.
    #[test]
    fn a_load_error_is_cut_at_any_line_ending() {
        for ending in ["\\r", "\\n", "\\r\\n", "\\u2028", "\\u2029"] {
            let broken = a_package_whose_index_is(&format!("throw new Error('oops{ending}second');\n"));
            let why = load_failure(broken.path(), broken.path());
            assert!(why.ends_with("oops"), "{ending}: {why}");
        }
    }

    /// 16차 리뷰 6번. 문자열로 바꿀 수 없는 값을 던져도 불러오지 못한 것으로 알린다.
    #[test]
    fn a_thrown_value_that_cannot_become_text_is_still_a_load_failure() {
        let broken = a_package_whose_index_is("throw Object.create(null);\n");
        let why = load_failure(broken.path(), broken.path());
        assert!(why.contains("불러오지 못해"), "{why}");
    }

    /// 16차 리뷰 4번, 17차 리뷰 5번. 찾다가 실패하면 node 의 말 앞에 고정 표기를 붙인다. 찾기 시작한 폴더(두 판이 다르다)나
    /// `e.path` 로 짐작한 자리를 적지 않는다. 패키지의 자리는 node 의 말에 있다.
    #[test]
    fn a_package_that_fails_to_resolve_is_reported_the_same_from_any_base() {
        for manifest in [
            r#"{"name":"typescript","main":"./missing_entry.js"}"#,
            r#"{"name":"typescript","exports":"./missing.js"}"#,
            r#"{"name":"typescript","exports":{"./other":"./other.js"}}"#,
        ] {
            let broken = a_package_whose_index_is("");
            let package = broken.path().join("node_modules").join("typescript");
            std::fs::write(package.join("package.json"), manifest).unwrap();
            std::fs::remove_file(package.join("index.js")).unwrap();
            let below = broken.path().join("below");
            std::fs::create_dir(&below).unwrap();
            let why = load_failure(broken.path(), &below);
            assert!(
                why.starts_with("typescript 패키지를 불러오지 못해 TypeScript 파일을 검사할 수 없다: require.resolve('typescript'): ")
                    && why.contains(&package.display().to_string())
                    && !why.contains(&below.display().to_string()),
                "{manifest}: {why}"
            );
        }
    }

    const OK: &str = r#"{"imports":[[1,"pg"]],"diagnostics":[],"emptyCatches":[2]}"#;

    /// 15차 리뷰 2, 3, 4, 7, 8, 9번. 응답 전체가 약속한 꼴이어야 한다. 아니면 어느 경우든 같은 말의 도구 오류다.
    #[test]
    fn any_reply_of_another_shape_is_one_tool_failure() {
        let files = |inner: &str| format!(r#"{{"version":"6.0.3","files":{{{inner}}}}}"#);
        let mut replies: Vec<Vec<u8>> = [
            files(r#""a.ts":{"imports":[],"diagnostics":[[2,"x"],false],"emptyCatches":[]}"#),
            files(r#""a.ts":{"diagnostics":[[2,"x"]]}"#),
            files(r#""a.ts":{"imports":{},"diagnostics":[],"emptyCatches":[]}"#),
            files(r#""a.ts":{"imports":[],"diagnostics":"","emptyCatches":[]}"#),
            files(r#""a.ts":{"imports":[],"diagnostics":[],"emptyCatches":[true]}"#),
            files(r#""a.ts":{"imports":[[1,"pg",3]],"diagnostics":[],"emptyCatches":[]}"#),
            files(r#""a.ts":{"imports":[],"diagnostics":[],"emptyCatches":[],"more":[]}"#),
            files(r#""a.ts":{"error":"x","imports":[]}"#),
            files(r#""a.ts":{"error":null}"#),
            files(&format!(r#""a.ts":{OK},"b.ts":{OK}"#)),
            files(""),
            format!(r#"{{"version":"6.0.3","files":{{"a.ts":{OK}}},"more":1}}"#),
            format!(r#"{{"version":null,"files":{{"a.ts":{OK}}}}}"#),
            r#"{"error":"missing","message":null}"#.into(),
            r#"{"error":"missing","message":"x"}"#.into(),
            r#"{"error":"load"}"#.into(),
            r#"{"error":"other"}"#.into(),
            "[]".into(),
            String::new(),
            // 16차 리뷰 1번. serde 는 struct 를 JSON 배열로도 받는다. 약속한 꼴은 객체뿐이다.
            format!(r#"["6.0.3",{{"a.ts":{OK}}}]"#),
            r#"["missing"]"#.into(),
            r#"["load","boom"]"#.into(),
            files(r#""a.ts":[[[1,"pg"]],[],[2]]"#),
            files(r#""a.ts":["x"]"#),
            // 16차 리뷰 7번. -0 은 줄 번호가 아니다. Python 판도 거절한다.
            files(r#""a.ts":{"imports":[[-0,"pg"]],"diagnostics":[],"emptyCatches":[]}"#),
            // 16차 리뷰 3번. 깊이 중첩된 값. Python 판도 같은 말로 거절한다.
            format!("{}{}", "[".repeat(200_000), "]".repeat(200_000)),
            // 17차 리뷰 1, 4번. 같은 객체에 같은 키가 두 번 나오면 어느 자리든 꼴이 아니다. Python 판도 거절한다.
            files(&format!(r#""a.ts":{{"imports":[]}},"a.ts":{OK}"#)),
            files(&format!(r#""a.ts":{{"error":"EACCES"}},"a.ts":{OK}"#)),
            files(r#""a.ts":{"imports":[[1,"pg"]],"imports":[],"diagnostics":[],"emptyCatches":[]}"#),
            files(r#""a.ts":{"error":"x","error":"y"}"#),
            format!(r#"{{"version":"6.0.3","version":"6.0.3","files":{{"a.ts":{OK}}}}}"#),
            r#"{"error":"load","message":"a","message":"b"}"#.into(),
            r#"{"error":"missing","error":"missing"}"#.into(),
            // 17차 리뷰 2번. 짝 없는 서로게이트가 있어도 그 밖의 꼴 오류가 있으면 꼴 오류다.
            files(r#""a.ts":{"imports":[[-0,"\ud800"]],"diagnostics":[],"emptyCatches":[]}"#),
            files(r#""a.ts":{"imports":[[1,"\ud800"]],"diagnostics":[[2,"x"],false],"emptyCatches":[]}"#),
            files(r#""a.ts":{"error":"\ud800","imports":[]}"#),
            files(r#""a.ts":{"imports":[[1,"\ud800"]],"imports":[],"diagnostics":[],"emptyCatches":[]}"#),
        ]
        .into_iter()
        .map(String::into_bytes)
        .collect();
        // 16차 리뷰 8번. 잘못된 바이트(`~` 자리의 0xFF)는 JSON 문자열 안에 있어야 한다. 손실 디코딩으로 바꾸면 이 둘이 통과한다.
        let ff = |json: String| json.bytes().map(|b| if b == b'~' { 0xff } else { b }).collect();
        replies.push(ff(format!(r#"{{"version":"6.0.3~","files":{{"a.ts":{OK}}}}}"#)));
        replies.push(ff(files(r#""a.ts":{"imports":[[1,"pg~"]],"diagnostics":[],"emptyCatches":[]}"#)));
        replies.push(b"{\"version\":\"6.0.3\",\"files\":{\"a.ts\":\xff}}".to_vec());
        let accepted: Vec<String> = replies
            .iter()
            .filter_map(|stdout| {
                let got = reply(stdout, &BTreeSet::from(["a.ts"]));
                let garbled = matches!(&got, Err(ScriptToolError::Failed(why)) if why == GARBLED);
                (!garbled).then(|| format!("{}: {got:?}", String::from_utf8_lossy(&stdout[..stdout.len().min(200)])))
            })
            .collect();
        assert!(accepted.is_empty(), "{accepted:#?}");
    }

    #[test]
    fn a_reply_that_the_package_is_missing_or_broken_makes_typescript_unavailable() {
        let sent = BTreeSet::from(["a.ts"]);
        let missing = reply(br#"{"error":"missing"}"#, &sent);
        assert!(
            matches!(&missing, Err(ScriptToolError::Unavailable(why)) if why.contains("찾지 못해")),
            "{missing:?}"
        );
        let load = reply(br#"{"error":"load","message":"boom"}"#, &sent);
        assert!(
            matches!(&load, Err(ScriptToolError::Unavailable(why)) if why.ends_with("불러오지 못해 TypeScript 파일을 검사할 수 없다: boom")),
            "{load:?}"
        );
    }

    #[test]
    fn a_reply_with_exactly_the_requested_files_is_read() {
        let stdout = format!(r#"{{"version":"6.0.3","files":{{"a.ts":{OK},"b.ts":{{"error":"EACCES"}}}}}}"#);
        let got = reply(stdout.as_bytes(), &BTreeSet::from(["a.ts", "b.ts"])).unwrap();
        let want = SourceFacts {
            imports: vec![specifier(1, "pg")],
            empty_catches: vec![2],
            package: None,
        };
        assert_eq!(Some(&Ok(want)), got.get("a.ts"));
        assert_eq!(Some(&Err(unparseable("파일을 읽을 수 없다: EACCES".into()))), got.get("b.ts"));
    }

    const TYPESCRIPT_7: &str = "module.exports = { version: '7.1.2', versionMajorMinor: '7.1' };\n";

    /// TypeScript 7 은 파서를 내보내지 않는다. 서비스에 함께 깐 6 으로 읽는다.
    #[test]
    fn typescript_7_is_read_through_the_compatibility_package() {
        let compiler = harness().join("node_modules/typescript").canonicalize().unwrap();
        for name in ["typescript6", "@typescript/typescript6"] {
            let service = a_package_whose_index_is(TYPESCRIPT_7);
            let package = service.path().join("node_modules").join(name);
            std::fs::create_dir_all(&package).unwrap();
            std::fs::write(package.join("index.js"), format!("module.exports = require({compiler:?});\n")).unwrap();
            let file = a_ts_file(service.path());
            let got = read(&[service.path()], std::slice::from_ref(&file));
            assert!(matches!(&got, Ok(read) if read.len() == 1 && read[0].is_ok()), "{name}: {got:?}");
        }
    }

    #[test]
    fn typescript_7_alone_tells_what_to_install() {
        let service = a_package_whose_index_is(TYPESCRIPT_7);
        let file = a_ts_file(service.path());
        let got = read(&[service.path()], std::slice::from_ref(&file));
        let guide = "npm install -D typescript6@npm:typescript@6 을 하고 이어서 npm rebuild typescript 를 한다";
        assert!(
            matches!(&got, Err(ScriptToolError::Unavailable(why)) if why.contains(guide)),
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
