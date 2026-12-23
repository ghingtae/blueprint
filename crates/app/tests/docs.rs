//! `bcode docs` 를 실행 파일로 돌려 종료 코드, 출력, 만든 문서를 확인한다. 글이 Python 판과 바이트까지 같은지는 `Parity/diff_cli.py` 의 `docs:` 시나리오와 `Parity/fuzz_docs.py` 가 본다.

mod common;

use std::error::Error;
use std::fs;
use std::path::Path;
use std::process::Output;

use common::{Check, bcode, git, stderr, stdout};
use serde_json::{Value, json};

const CONFIG: &str = "contexts = [\"ordering\", \"payment\"]\n[[root]]\npath = \"src\"\nlang = \"python\"\n";

/// `주문` 을 CP949 로 적은 글. UTF-8 이 아니다.
const OTHER_ENCODING: &[u8] = b"# \xc1\xd6\xb9\xae\n";

/// 문서를 아직 켜지 않은 서비스 레포.
struct Service(tempfile::TempDir);

impl Service {
    fn new() -> Result<Self, Box<dyn Error>> {
        let service = Self(tempfile::tempdir()?);
        git(service.top(), &["init", "-q"])?;
        service.put("archcheck.toml", CONFIG)?;
        service.put("src/ordering/domain/order.py", "x = 1\n")?;
        service.put("Docs/domains/ordering.md", "# 주문\n")?;
        service.add()?;
        Ok(service)
    }

    /// 문서를 만들어 커밋에 넣은 레포.
    fn documented(spec: Option<&Value>) -> Result<Self, Box<dyn Error>> {
        let service = Self::new()?;
        if let Some(spec) = spec {
            service.put("Docs/api/openapi.json", spec.to_string())?;
            service.add()?;
        }
        let written = service.docs("write")?;
        assert_eq!(Some(0), written.status.code(), "{}", stderr(&written));
        service.add()?;
        Ok(service)
    }

    fn top(&self) -> &Path {
        self.0.path()
    }

    fn put(&self, name: &str, data: impl AsRef<[u8]>) -> Check {
        let path = self.top().join(name);
        fs::create_dir_all(path.parent().ok_or("폴더가 없다")?)?;
        Ok(fs::write(path, data)?)
    }

    fn read(&self, name: &str) -> std::io::Result<String> {
        fs::read_to_string(self.top().join("Docs").join(name))
    }

    fn add(&self) -> Check {
        git(self.top(), &["add", "-A"])
    }

    fn docs(&self, action: &str) -> std::io::Result<Output> {
        bcode()
            .args(["docs", action])
            .current_dir(self.top())
            .env_remove("BCODE_INDEX")
            .output()
    }

    fn check_the_index(&self) -> std::io::Result<Output> {
        let index = self.top().join(".git").join("index");
        bcode()
            .args(["docs", "check"])
            .current_dir(self.top())
            .env("BCODE_INDEX", index)
            .output()
    }
}

fn spec() -> Value {
    json!({
        "openapi": "3.1.0",
        "info": { "title": "주문 API" },
        "paths": { "/orders/{id}": { "get": { "responses": {
            "404": { "description": "주문이 없다", "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Error" } } } }
        } } } },
        "components": { "schemas": { "Error": { "type": "object", "required": ["code"], "properties": { "code": { "type": "string" } } } } }
    })
}

#[test]
fn a_made_page_passes_until_the_code_changes() -> Check {
    let service = Service::documented(Some(&spec()))?;
    let same = service.docs("check")?;
    assert_eq!(
        (Some(0), "docs: 문서가 코드와 같다\n"),
        (same.status.code(), stdout(&same).as_str())
    );
    assert!(service.read("api/dtos.md")?.contains("| `code` | string | 예 |  |  |"));
    assert!(
        service
            .read("api/errors.md")?
            .contains("| `GET /orders/{id}` | 404 | [Error](dtos.md#error) (`application/json`) | 주문이 없다 |")
    );
    service.put("src/payment/domain/card.py", "x = 1\n")?;
    service.add()?;
    let changed = service.docs("check")?;
    assert_eq!(Some(1), changed.status.code());
    let told = stderr(&changed);
    assert!(told.contains("docs: Docs/structure.md 이 코드와 다르다\n"), "{told}");
    assert!(told.contains("Docs/domains/payment.md 가 없거나 비었다"), "{told}");
    Ok(())
}

#[test]
fn a_repo_that_did_not_turn_it_on_is_left_alone() -> Check {
    let service = Service::new()?;
    for page in [&b"# \xea\xb5\xac\xec\xa1\xb0\n"[..], OTHER_ENCODING] {
        service.put("Docs/structure.md", page)?;
        service.put("Docs/api/errors.md", page)?;
        let checked = service.docs("check")?;
        assert_eq!(
            (Some(0), String::new(), String::new()),
            (checked.status.code(), stdout(&checked), stderr(&checked))
        );
        let written = service.docs("write")?;
        assert_eq!(Some(1), written.status.code());
        assert!(stderr(&written).contains("Docs/structure.md 은 사람이 쓴 문서라 덮어쓰지 않았다"));
        assert_eq!(page, fs::read(service.top().join("Docs/structure.md"))?);
        assert_eq!(page, fs::read(service.top().join("Docs/api/errors.md"))?);
    }
    Ok(())
}

#[test]
fn a_made_page_that_broke_later_does_not_turn_it_off() -> Check {
    let service = Service::documented(None)?;
    let page = service.read("structure.md")?;
    service.put("Docs/structure.md", [page.as_bytes(), b"\xff"].concat())?;
    let checked = service.docs("check")?;
    assert_eq!(Some(1), checked.status.code());
    assert_eq!("docs: Docs/structure.md 이 UTF-8 이 아니다\n", stderr(&checked));
    assert_eq!(Some(0), service.docs("write")?.status.code());
    assert_eq!(page, service.read("structure.md")?);
    Ok(())
}

#[test]
fn a_true_schema_means_any_value() -> Check {
    let schema = json!({ "type": "object", "properties": {
        "any": { "anyOf": [true, { "type": "string", "maxLength": 3 }] },
        "all": { "allOf": [true] },
        "list": { "type": "array", "items": true }
    } });
    let service = Service::documented(Some(
        &json!({ "openapi": "3.1.0", "components": { "schemas": { "Loose": schema } } }),
    ))?;
    let page = service.read("api/dtos.md")?;
    for line in [
        "| `any` | 아무 값 또는 string |  | 3자 이하 |  |",
        "| `all` | 아무 값 |  |  |  |",
        "| `list` | 아무 값 목록 |  |  |  |",
    ] {
        assert!(page.contains(line), "{line}\n{page}");
    }
    Ok(())
}

#[test]
fn a_file_whose_name_alone_was_added_is_not_in_the_commit() -> Check {
    let service = Service::documented(None)?;
    service.put("src/payment/domain/card.py", "x = 1\n")?;
    git(service.top(), &["add", "-N", "src"])?;
    let written = service.docs("write")?;
    assert_eq!(Some(0), written.status.code(), "{}", stderr(&written));
    assert!(stderr(&written).contains("git add 하지 않은 payment/domain/card.py 은 문서에 넣지 않았다"));
    assert!(!service.read("structure.md")?.contains("payment"));
    assert_eq!(Some(0), service.check_the_index()?.status.code());
    Ok(())
}

#[test]
fn the_index_of_the_commit_being_made_decides_and_not_the_folder() -> Check {
    let service = Service::documented(None)?;
    service.put("src/ordering/application/pay.py", "x = 1\n")?;
    git(service.top(), &["add", "src"])?;
    assert_eq!(Some(0), service.docs("write")?.status.code());
    assert_eq!(Some(0), service.docs("check")?.status.code());
    let checked = service.check_the_index()?;
    assert_eq!(Some(1), checked.status.code(), "다시 만들었지만 커밋에 넣지 않았다");
    assert!(stderr(&checked).contains("git add"));
    service.add()?;
    assert_eq!(Some(0), service.check_the_index()?.status.code());
    Ok(())
}

#[test]
fn a_broken_spec_is_an_error_and_makes_nothing() -> Check {
    let service = Service::new()?;
    for (text, reason) in [
        ("{", "명세를 읽을 수 없다(JSONDecodeError: "),
        ("[]", "명세를 읽을 수 없다(AttributeError: 'list' object has no attribute 'get')"),
        ("{\"swagger\": \"2.0\"}", "OpenAPI 3 명세가 아니다"),
        (
            "{\"openapi\": \"3.0.0\", \"paths\": {\"/a\": {\"$ref\": \"#/paths/~1a\"}}}",
            "명세의 참조 #/paths/~1a 를 따라갈 수 없다",
        ),
    ] {
        service.put("Docs/api/openapi.json", text)?;
        let written = service.docs("write")?;
        assert_eq!(Some(1), written.status.code(), "{text}");
        assert!(
            stderr(&written).starts_with(&format!("docs: openapi.json: {reason}")),
            "{}",
            stderr(&written)
        );
        assert!(!service.top().join("Docs/structure.md").exists());
    }
    Ok(())
}

#[test]
fn without_a_config_or_an_action_it_says_so() -> Check {
    let service = Service::new()?;
    for args in [&["docs"][..], &["docs", "wirte"], &["docs", "check", "write"]] {
        let output = bcode().args(args).current_dir(service.top()).output()?;
        assert_eq!(Some(2), output.status.code(), "{args:?}");
        assert!(stderr(&output).contains("bcode docs write|check"));
    }
    fs::remove_file(service.top().join("archcheck.toml"))?;
    let output = service.docs("check")?;
    assert_eq!(Some(3), output.status.code());
    assert!(stderr(&output).contains("archcheck.toml 을 찾지 못했다"));
    Ok(())
}
