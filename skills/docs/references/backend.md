# 서버의 API 문서

원천은 서버 코드다. 코드에서 명세를 내보내고, 화면(Swagger UI, Redoc)과 `Docs/api/` 의 문서가 모두 그 명세를 쓴다.

| 무엇 | 자리 | 쓰는 때 |
|---|---|---|
| Swagger UI | `/docs` | API 를 눌러 직접 불러 본다 |
| Redoc | `/redoc` | 읽기 좋게 본다 |
| 명세 | `/openapi.json`, `Docs/api/openapi.json` | 도구가 읽는다 |

## 지킬 것

- **운영에서는 끈다.** 세 주소 모두다. 화면만 끄고 `/openapi.json` 을 남기면 전체 API 가 그대로 보인다. 켜는 설정을 따로 두고, 설정이 없으면 꺼지게 한다. 운영에서도 보여야 하면 로그인 뒤에 두고, 사람에게 확인받는다.
- **오류도 적는다.** 엔드포인트마다 나올 수 있는 오류의 상태와 모양을 코드에 적는다. 하나도 적지 않은 것은 `errors.md` 의 "오류를 적지 않은 엔드포인트"에 나온다. FastAPI 가 스스로 넣는 422 만 있는 것도 거기에 나온다.
- 화면을 붙이는 코드는 조립하는 곳(`infrastructure/` 나 `app/`)에 둔다. 요청과 응답의 타입은 `adapter/inbound/` 에 둔다. domain 의 타입에 명세용 표시를 붙이지 않는다.
- 패키지를 더하기 전에 지금 버전의 문서를 보고 아래 예제와 다른 곳을 맞춘다.

## 명세와 코드를 비교하는 시험

명세를 내보내는 명령과 비교하는 시험을 하나로 만든다. 시험은 커밋할 때와 PR 에서 저절로 돌므로, 명세를 다시 내보내지 않은 커밋이 막힌다. 앱을 만드는 함수가 DB 나 네트워크에 붙지 않고 명세를 돌려줄 수 있어야 한다. 붙는다면 조립을 나눠 가짜를 넣는다.

내보내는 명령을 `Docs/run.md` 나 README 에 적는다.

## Python (FastAPI)

두 화면이 이미 들어 있다. 끄는 설정만 만든다. `create_app` 은 이 레포가 앱을 조립하는 함수다.

```python
def create_app(show_api_docs: bool = False) -> FastAPI:
    return FastAPI(
        title="주문 API",
        docs_url="/docs" if show_api_docs else None,
        redoc_url="/redoc" if show_api_docs else None,
        openapi_url="/openapi.json" if show_api_docs else None,
    )
```

오류는 라우터에 적는다: `@router.get("/orders/{id}", responses={404: {"model": ErrorBody, "description": "주문이 없다"}})`.

```python
"""tests/test_openapi.py. 다시 내보내기: UPDATE_OPENAPI=1 pytest tests/test_openapi.py"""
import json
import os
from pathlib import Path

SPEC = Path(__file__).resolve().parent.parent / "Docs" / "api" / "openapi.json"


def test_커밋한_명세가_코드와_같다():
    now = json.dumps(create_app().openapi(), ensure_ascii=False, indent=2) + "\n"
    if os.environ.get("UPDATE_OPENAPI"):
        SPEC.parent.mkdir(parents=True, exist_ok=True)
        SPEC.write_text(now, encoding="utf-8", newline="\n")
    assert SPEC.read_text(encoding="utf-8") == now, "UPDATE_OPENAPI=1 로 다시 내보낸다"
```

FastAPI 버전이 다르면 같은 코드에서도 명세가 달라진다. 버전을 고정한다. FastAPI 의 화면은 CDN 에서 스크립트를 받으므로 인터넷이 막힌 곳에서는 비어 보인다.

## Rust (axum, utoipa)

아래 예제는 라이브러리의 문서를 보고 썼고 bcode 에서 돌려 보지 않았다. 처음 붙일 때 빌드해 확인하고, 다른 곳이 있으면 맞춘다.

`utoipa` 로 명세를 만들고, `utoipa-swagger-ui` 와 `utoipa-redoc` 을 `axum` 기능을 켜서 붙인다. 셋의 버전을 서로 맞는 것으로 고른다. `utoipa-swagger-ui` 는 빌드할 때 화면 파일을 내려받는다. 빌드하는 곳에 인터넷이 없으면 `vendored` 기능을 켠다.

- 핸들러에 `#[utoipa::path(...)]` 를, 요청과 응답 타입에 `#[derive(ToSchema)]` 를 붙인다. 오류는 `responses((status = 404, description = "주문이 없다", body = ErrorBody))` 처럼 적는다.
- `#[derive(OpenApi)]` 타입 하나에 `paths(...)` 를 모은다. 여기에 넣지 않은 핸들러는 명세에 나오지 않으므로, 라우터에 더할 때 함께 더한다.

```rust
if show_api_docs {
    router = router
        .merge(SwaggerUi::new("/docs").url("/openapi.json", ApiDoc::openapi()))
        .merge(Redoc::with_url("/redoc", ApiDoc::openapi()));
}
```

```rust
// 다시 내보내기: UPDATE_OPENAPI=1 cargo test --test openapi
#[test]
fn 커밋한_명세가_코드와_같다() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/<레포 최상위까지의 ..>/Docs/api/openapi.json");
    let now = ApiDoc::openapi().to_pretty_json().unwrap() + "\n";
    if std::env::var_os("UPDATE_OPENAPI").is_some() {
        std::fs::create_dir_all(std::path::Path::new(path).parent().unwrap()).unwrap();
        std::fs::write(path, &now).unwrap();
    }
    assert_eq!(std::fs::read_to_string(path).unwrap(), now, "UPDATE_OPENAPI=1 로 다시 내보낸다");
}
```

Windows 에서도 돌리면 `.gitattributes` 에 `Docs/api/openapi.json text eol=lf` 를 적는다. 다른 언어도 같다.

## Java, Node.js

bcode 에서 돌려 본 예제가 아직 없다. 아래는 각 라이브러리의 문서에서 확인한 것이다. "지킬 것"과 "명세와 코드를 비교하는 시험"은 그대로 지키고, 처음 붙일 때 켜서 확인한다.

| 쓰는 것 | 명세를 만드는 것 | 주소를 맞추고 끄는 법 |
|---|---|---|
| Spring Boot | `springdoc-openapi-starter-webmvc-ui` | `application.properties` 의 `springdoc.api-docs.path` 와 `springdoc.swagger-ui.path`, 끌 때는 `springdoc.api-docs.enabled=false` 와 `springdoc.swagger-ui.enabled=false` |
| NestJS | `@nestjs/swagger` | 켜는 설정이 있을 때만 `SwaggerModule.setup("docs", app, document, { jsonDocumentUrl: "openapi.json" })` 을 부른다 |
| Fastify | `@fastify/swagger`. 화면은 `@fastify/swagger-ui` | 켜는 설정이 있을 때만 화면을 등록한다 |
| Express | 코드에서 저절로 나오지 않는다. 요청과 응답을 스키마로 적고 거기서 명세를 만드는 라이브러리를 고른다 | 켜는 설정이 있을 때만 붙인다 |

Redoc 은 따로 붙인다. 명세 주소를 읽는 HTML 한 장을 `/redoc` 에 둔다.
