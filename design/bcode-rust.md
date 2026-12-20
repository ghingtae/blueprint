# bcode 를 Rust 실행 파일 하나로 옮기는 설계

작성일 2026-12-21. 대상 브랜치 `rust-spike`. 이전 초안(`.audit/rust-port-design.md`, 커밋하지 않은 파일)을 독립 리뷰 지적 23건과 사용자가 새로 정한 다섯 가지에 맞춰 고쳐 쓴 문서다.

이 문서는 `docs/` 밖에 둔다. `scripts/sync_book.py` 는 `docs/` 아래의 모든 문서 파일을 공개 전자책 레포로 내보내고, mkdocs 는 nav 에 없는 파일도 사이트로 만든다. 설계 문서는 전자책의 내용이 아니므로 `design/` 에 둔다.

숫자는 모두 한 장비(Apple M4 10코어, macOS, rustc 1.100.1, CPython 3.15.0, Node 24.6.0, typescript 6.0.3)에서 잰 값이다. 문장 끝에 (실측), (문서 확인), (추정), (미확인)을 붙여 근거의 종류를 가른다. Windows 와 Linux 에서는 아무것도 실행하지 않았다.

## 1. 목표와 범위

bcode 는 팀의 모든 서비스가 같은 클린 아키텍처를 쓰게 강제하는 Claude Code 플러그인이다. 지금은 Python 검사기(`archcheck/archcheck.py`), Python 훅(`hooks/*.py`), 새 서비스 스크립트(`scripts/new_service.py`)로 되어 있다. 이 셋을 Rust 실행 파일 `bcode` 하나로 옮긴다. 이유는 세 가지다.

1. 설치 조건을 줄인다. 지금은 Python 3.11 이상이 필요하고 TypeScript 검사에는 Node.js 와 `typescript` 패키지가 더 필요하다.
2. 파일시스템 오류를 `Result` 로 강제 처리한다. 지난 리뷰에서 `os.walk`, `rglob`, `is_dir` 가 오류를 "없음"으로 바꾼 결함이 반복됐다.
3. 팀 백엔드 언어(Rust)와 맞춘다.

사용자가 정한 것은 다음 다섯 가지이고, 이 문서는 전부 확정으로 다룬다.

| 번호 | 결정 | 이 문서에서 다루는 곳 |
|---|---|---|
| 1 | bcode 레포 자체를 blueprint 구조로 짓는다. bcode 가 bcode 를 검사한다 | 2절, 3절 |
| 2 | Windows 를 포함해 Claude Code 가 도는 모든 곳에서 돈다 | 8절 |
| 3 | JSDoc 타입 문법 오류를 지금처럼 잡는다. `badjsdoc.jsx` 는 계약이다 | 7.4절 |
| 4 | `scripts/new_service.py` 를 `bcode new-service` 로 옮긴다 | 3절(scaffold), 11절 |
| 5 | `python = "3.x"` 는 ruff 의 대상 버전으로 엄격하게 본다 | 7.2절, 9.3절 |

전자책 동기화 `scripts/sync_book.py` 와 `docs_hooks.py` 는 레포 관리 도구이므로 Python 으로 남긴다. 사용자 장비에서 도는 코드가 아니다.

이번 작업(0단계)에서 한 일은 설계, crate 뼈대, 파서 시제품의 결함 수정과 재측정이다. 검사 규칙과 훅은 아직 옮기지 않았다. 검사는 여전히 Python 판이 한다.

## 2. 레포 폴더 배치

```text
blueprint/
├── Cargo.toml                 workspace. 내부 crate 의 path, 공통 lint, release 프로필
├── Cargo.lock
├── rust-toolchain.toml        rustc 버전 고정(빌드 재현용)
├── archcheck.toml             bcode 가 bcode 를 검사하는 설정. 소스 루트는 crates/
├── crates/                    소스 루트(lang = "rust"). 1편 8.1절의 src/ 에 해당한다
│   ├── core/                  crate core-types. 계층에 속하지 않는 기본 타입
│   │   ├── Cargo.toml
│   │   ├── build.rs           rules/rules.toml 에서 규칙 표를 생성(1단계)
│   │   ├── src/
│   │   └── platform/          crate core-platform. I/O 공통 절차. domain 은 쓰지 않는다
│   │       ├── Cargo.toml
│   │       └── src/
│   ├── structure/             컨텍스트. 구조 검사(A01~A08, A11, A12, L01)
│   │   ├── domain/            crate structure-domain
│   │   ├── application/       crate structure-application
│   │   ├── adapter/
│   │   │   ├── inbound/       crate structure-inbound
│   │   │   └── outbound/      crate structure-outbound
│   │   └── infrastructure/    crate structure-infrastructure
│   ├── guard/                 컨텍스트. 도구 호출 전 보호 판정(A09, A10). 같은 다섯 crate
│   ├── scaffold/              컨텍스트. 새 서비스 레포 만들기. 같은 다섯 crate
│   └── app/                   crate bcode. 실행 파일. 여러 컨텍스트를 잇는 조립
│       ├── Cargo.toml
│       ├── src/main.rs
│       └── tests/             fixture 와 훅 시나리오를 실행 파일로 도는 통합 테스트(1단계)
├── rules/rules.toml           규칙 원천. 스킬과 문서가 읽고, core-types 가 빌드 때 포함한다
├── tests/fixtures/            계약. Python 판과 Rust 판이 같은 expect.toml 을 읽는다
├── tests/*.py                 Python 판 테스트(4단계에서 대응하는 Rust 테스트가 생긴 뒤 지운다)
├── archcheck/, hooks/*.py     Python 판(4단계에서 지운다)
├── hooks/hooks.json           훅 등록(3단계에서 실행 파일을 가리키게 바꾼다)
├── parity/                    두 판을 비교하는 도구와 승인된 차이 목록(2단계에 만든다. 4단계에서 지운다)
├── spike/bcode/               파서 후보 비교 시제품(1단계에서 structure/adapter/outbound 로 옮기고 지운다)
├── scripts/sync_book.py       전자책 내보내기. Python 으로 남는다
├── scripts/new_service.py     4단계에서 지운다(bcode new-service 가 대신한다)
├── skills/, agents/, templates/, .claude-plugin/     플러그인 내용
├── docs/, book/, mkdocs.yml, docs_hooks.py           전자책
└── design/bcode-rust.md       이 문서
```

배포되는 플러그인 트리에는 이 밖에 `bin/` 이 더해진다(8.3절). `bin/` 은 CI 가 만들고 소스 브랜치에는 커밋하지 않는다.

소스 루트 이름을 `crates/` 로 정한 이유는 두 가지다. 첫째, 방법론이 정하는 것은 루트 아래의 틀이고 루트 이름은 `archcheck.toml` 의 `path` 로 서비스가 정한다(Kotlin 은 `app/src/main/java/...`, fixture 는 `contexts`). 둘째, Rust crate 는 저마다 `src/` 를 가지므로 루트를 `src/` 로 두면 `src/core/src/lib.rs` 처럼 `src` 가 두 번 나온다. 초판 시제품이 `crates/bcode` 에 있었으므로 그 폴더는 `spike/bcode` 로 옮겼다. `crates/` 아래에 컨텍스트가 아닌 폴더가 있으면 A02 위반이기 때문이다.

## 3. 컨텍스트와 crate

### 3.1 컨텍스트

| 자리 | 하는 일 | 지금의 코드 |
|---|---|---|
| `structure` | 파일 자리와 의존 방향 검사. 명령 `check`, 훅 `post-edit`, `post-bash`, `session-start` | `archcheck.py`, `post_edit.py`, `post_bash.py`, `session_start.py` |
| `guard` | 도구 호출 전에 보호 파일(A10)과 생성 파일(A09)을 판정. 훅 `guard` | `guard.py` |
| `scaffold` | 새 서비스 레포의 설정, 안내 문서, CI 파일을 만든다. 명령 `new-service` | `scripts/new_service.py` |
| `core` | 규칙 번호와 문구, 위반, 언어, 컨텍스트 이름, 경로 조각, 패턴 일치. I/O 없음 | `Violation`, `load_rules`, `glob_match`, `format_violation` |
| `core/platform` | 디스크 표기 경로, 심볼릭 링크 양 끝, `archcheck.toml` 찾기, 글 읽기 | `on_disk`, `on_disk_file`, `file_ends`, `disk_name`, `find_config` |
| `app` | 실행 파일. 명령을 컨텍스트에 잇고, scaffold 의 포트를 structure 의 유스케이스에 잇는다 | `main()` 들 |

초안과 달라진 점과 이유는 이렇다.

- **`session-start` 훅을 structure 에 둔다.** 초안에는 자리가 없었다. 이 훅이 하는 일은 "이 레포는 구조 검사 대상이다"를 알리는 것이고 판단 기준이 `archcheck.toml` 의 존재다. 보호 판정(guard)의 일이 아니다. 훅이라는 전달 방식으로 컨텍스트를 나누지 않는다.
- **`archcheck.toml` 을 읽는 코드가 두 군데다.** structure 는 설정 전체를 검증해 읽는다. guard 는 `generated` 키 하나만, 나머지가 틀려도 읽는다(깨진 설정에서도 생성 파일을 막아야 하고, 깨진 설정 파일 자신은 고칠 수 있어야 한다). 요구가 다르므로 guard 의 outbound 에 `generated` 만 읽는 작은 읽기를 따로 둔다. 지금 `guard.py` 가 `tomllib` 을 직접 부르는 것과 같다. 컨텍스트끼리 import 하지 않는다(A04).
- **scaffold 는 structure 를 포트로만 안다.** `new_service.py` 는 `archcheck` 를 import 해 "만들 설정이 규칙에 맞는가"와 "만든 뒤 검사가 통과하는가"를 확인한다. Rust 판에서는 scaffold 의 application 에 포트 둘을 두고, `app` 이 structure 의 유스케이스로 구현해 꽂는다. A04 의 고치는 법이 정한 방식이다.
- **Kotlin, Swift 읽기도 outbound 에 둔다.** 초안은 outbound 의 예로 파서 crate 를 쓰는 언어만 들었다. 줄 기반 판정은 정규식 crate 가 필요하고 domain 은 외부 crate 를 쓸 수 없다(A08). 다섯 언어의 "글에서 import 를 뽑는 일"을 모두 outbound 에 두고, "그 import 가 어느 자리를 가리키는가"는 domain 에 둔다. 파서가 문법을 알고 domain 이 뜻을 안다.
- **경로 타입을 둘로 가른다.** 디스크를 만져야 만들 수 있는 타입(`DiskDir` 등)은 `core/platform` 에, 글자만으로 되는 타입(`Segments`, `ReportPath`)은 `core` 에 둔다. domain 은 `core/platform` 을 쓸 수 없으므로(A03) domain 에는 디스크 경로가 들어갈 수 없다. 이 제약이 "domain 은 순수 함수"를 컴파일러로 지킨다.
- **규칙 표를 core 에 둔다.** 세 컨텍스트가 모두 위반 문구를 낸다. `rules/rules.toml` 을 `core-types` 의 `build.rs` 가 읽어 `RuleId` 마다 문구를 돌려주는 `match` 를 생성한다. 규칙에 문구가 빠지면 컴파일이 안 된다. `domain_allowed` 와 `protected.paths` 도 같은 파일에 있으므로 같은 생성 결과의 상수로 내놓는다.

### 3.2 crate 목록과 의존

내부 의존은 뼈대에 이미 적었고 Python 검사기가 통과시킨다(3.4절). 외부 의존은 1단계에서 코드와 함께 더할 계획이다.

| crate | 자리 | 내부 의존 | 외부 의존(계획) |
|---|---|---|---|
| `core-types` | `crates/core` | 없음 | 없음. 빌드 의존으로 `toml` |
| `core-platform` | `crates/core/platform` | core-types | `unicode-normalization`, `caseless`, `same-file`, `thiserror` |
| `structure-domain` | `crates/structure/domain` | core-types | 없음 |
| `structure-application` | `crates/structure/application` | core-types, core-platform, structure-domain | `thiserror` |
| `structure-inbound` | `crates/structure/adapter/inbound` | core-types, core-platform, structure-domain, structure-application | `serde`, `serde_json`, `lexopt` |
| `structure-outbound` | `crates/structure/adapter/outbound` | 같음 | `ruff_python_parser`, `ruff_python_ast`, `ruff_text_size`, `oxc_parser`, `oxc_ast`, `oxc_ast_visit`, `oxc_allocator`, `oxc_span`, `oxc_diagnostics`, `toml`, `regex` |
| `structure-infrastructure` | `crates/structure/infrastructure` | 위 넷과 inbound, outbound | 없음 |
| `guard-domain` | `crates/guard/domain` | core-types | 없음 |
| `guard-application` | `crates/guard/application` | core-types, core-platform, guard-domain | `thiserror` |
| `guard-inbound` | `crates/guard/adapter/inbound` | core-types, core-platform, guard-domain, guard-application | `serde`, `serde_json` |
| `guard-outbound` | `crates/guard/adapter/outbound` | 같음 | `toml` |
| `guard-infrastructure` | `crates/guard/infrastructure` | 위 넷과 inbound, outbound | 없음 |
| `scaffold-domain` | `crates/scaffold/domain` | core-types | 없음 |
| `scaffold-application` | `crates/scaffold/application` | core-types, core-platform, scaffold-domain | `thiserror` |
| `scaffold-inbound` | `crates/scaffold/adapter/inbound` | core-types, core-platform, scaffold-domain, scaffold-application | `lexopt` |
| `scaffold-outbound` | `crates/scaffold/adapter/outbound` | 같음 | `serde_json` |
| `scaffold-infrastructure` | `crates/scaffold/infrastructure` | 위 넷과 inbound, outbound | 없음 |
| `bcode` | `crates/app` | core-types, core-platform, structure-application, structure-infrastructure, guard-infrastructure, scaffold-application, scaffold-infrastructure | 없음 |

crate 이름은 방법론 9.1절의 `<컨텍스트>-<계층>` 을 따른다. core 의 crate 이름은 Rust 표준 라이브러리 `core` 와 겹치지 않게 `core-types` 로 했다(Swift 의 `CoreTypes`, `CorePlatform` 과 같은 이름이다).

의존 규칙이 지켜지는 방식은 두 겹이다. `Cargo.toml` 에 적지 않은 crate 는 `use` 할 수 없으므로 컴파일러가 막는다. `Cargo.toml` 에 금지된 crate 를 적으면 검사기가 막는다. outbound 가 application 의 포트만 쓴다는 A06 은 Cargo 수준에서는 판정되지 않는다(crate 의존에는 기호 이름이 없다). 포트를 `structure_application::port` 모듈 하나에 모으고 outbound 는 그 모듈만 `use` 하는 것을 리뷰 규칙으로 둔다.

crate 는 18개다. 866줄짜리 검사기에 비해 많다. 초판은 이 이유로 crate 하나를 권했다. 사용자가 "플러그인도 같은 구조로 맞춘다"로 정했으므로 그 비용을 받아들인다. 얻는 것은 bcode 가 자기 규칙의 첫 사용자가 되어, Rust 서비스가 겪을 불편을 먼저 겪는다는 점이다.

### 3.3 명령

```text
bcode check [--config PATH] [FILE...]         종료 코드 0, 1, 3. 지금의 archcheck.py 와 같다
bcode hook session-start|guard|post-edit|post-bash     stdin 으로 훅 이벤트 JSON. 종료 코드 0, 2
bcode new-service DIR --name ... --lang ...   지금의 new_service.py 와 같은 인자
bcode version [--json]                        버전, 빌드한 커밋, rules.toml 의 sha256, 대상
```

`app` 은 첫 낱말로 컨텍스트를 고르고 stdin 과 나머지 인자를 그 컨텍스트의 inbound 에 넘긴다. inbound 는 글자를 유스케이스 입력으로 옮기고, 결과를 stdout, stderr, 종료 코드로 옮긴다. 환경 변수로 동작을 바꾸는 길은 두지 않는다(8.5절).

### 3.4 bcode 가 bcode 를 검사한다

레포 최상위에 `archcheck.toml` 을 두었다.

```toml
contexts = ["structure", "guard", "scaffold"]

[[root]]
path = "crates"
lang = "rust"
```

지금은 Python 검사기가 이 설정으로 뼈대를 검사한다. 결과는 위반 0건이다(실측, `python3 archcheck/archcheck.py` 종료 코드 0, "archcheck: 위반 없음").

검사가 실제로 무엇을 잡는지도 확인했다. 뼈대를 임시 폴더에 복사해 금지된 의존과 파일 9가지를 넣었더니 9건이 모두 잡혔다(실측).

| 넣은 것 | 잡힌 규칙 |
|---|---|
| structure-domain 이 structure-outbound 에 의존 | A03 |
| structure-domain 이 core-platform 에 의존 | A03 |
| structure-domain 이 외부 crate `toml` 에 의존 | A08 |
| guard-application 이 structure-domain 에 의존 | A04 |
| structure-inbound 가 structure-outbound 에 의존 | A05 |
| core-types 가 guard-domain 에 의존 | A07 |
| scaffold-outbound 가 app(bcode) 에 의존 | A07 |
| `crates/structure/services/x.rs` | A01 |
| `crates/hook/domain/src/lib.rs` (선언하지 않은 컨텍스트) | A02 |

CI(`.github/workflows/test.yml`)에 자기 검사 단계를 더했다. 3단계부터는 같은 커밋에서 빌드한 `bcode check` 가 이 일을 한다. Rust 루트의 검사는 `Cargo.toml` 의 의존과 파일 자리를 본다. `.rs` 파일의 `use` 문은 읽지 않는다. 그 부분은 컴파일러가 맡는다.

## 4. 핵심 타입

### 4.1 core-types (I/O 없음)

```rust
/// build.rs 가 rules/rules.toml 에서 생성한다. 문구가 빠진 규칙은 컴파일되지 않는다.
pub enum RuleId { A01, A02, A03, A04, A05, A06, A07, A08, A09, A10, A11, A12, L01 }
pub struct RuleText { pub title: &'static str, pub rule: &'static str, pub doc: &'static str, pub fix: &'static str }
impl RuleId { pub fn text(self) -> &'static RuleText; }

pub struct Violation {
    pub rule: RuleId,
    pub file: ReportPath,
    pub line: Option<NonZeroU32>,   // 지금의 line == 0 은 None
    pub detail: String,
}

pub enum Lang { Python, TypeScript, Rust, Kotlin, Swift }

/// ^[a-z][a-z0-9]*(_[a-z0-9]+)*$ 이고 app, core, shared 가 아니다. 만드는 함수가 검사한다.
pub struct ContextName(String);

/// 소스 루트 기준 상대 조각. 자리 판정의 입력이다.
pub struct Segments(Vec<String>);

/// 설정 폴더 기준 상대 경로, `/` 구분. 위반 보고와 패턴 일치에만 쓴다.
pub struct ReportPath(String);

/// Python fnmatch 와 같은 패턴. `*` 가 `/` 도 넘는다. `**/` 로 시작하면 앞부분을 떼고 한 번 더 맞춰 본다.
pub struct Pattern(String);
impl Pattern { pub fn matches(&self, path: &str) -> bool; }
```

`Pattern` 은 `globset` 이나 `glob` crate 를 쓰지 않고 직접 옮긴다. 뜻이 다르기 때문이다. A09 와 A10 판정이 이 함수에 걸려 있다.

### 4.2 core-platform (I/O 공통 절차)

지난 리뷰의 결함은 대부분 "밖에서 들어온 그대로의 경로"와 "디스크에 적힌 표기로 바꾼 경로"를 섞어 비교한 데서 나왔다. 둘을 다른 타입으로 만들어 섞으면 컴파일이 안 되게 한다. 필드는 비공개이고 만드는 함수는 이 crate 안에만 있다.

```rust
/// 밖에서 들어온 경로(명령줄 인자, 훅 이벤트, archcheck.toml 의 path, Cargo.toml 의 path).
/// 비교나 접두사 판정 메서드가 없다. 할 수 있는 일은 디스크 표기로 바꾸는 것뿐이다.
pub struct RawPath(PathBuf);

/// 디스크 표기로 바꾼 절대 폴더 경로. 심볼릭 링크를 풀었다.
pub struct DiskDir(PathBuf);

/// 디스크 표기 파일 경로.
pub struct DiskFile(PathBuf);

/// 파일의 양 끝. 보호 판정은 둘 중 하나라도, 구조 검사는 둘 다 본다.
pub struct FileEnds { pub here: DiskFile, pub there: LinkEnd }
pub enum LinkEnd {
    Same,               // 링크가 아니거나 같은 경로로 풀린다
    Other(DiskFile),    // 다른 경로로 풀린다
    Unresolved(Why),    // 순환 링크, 대상 없는 링크. 정상 상태이고 오류가 아니다
}

/// 있는지 물은 결과. "없다"와 "모른다"를 타입으로 가른다.
pub enum Presence { File, Dir, Other, Absent }

pub enum FsError {
    Denied { path: PathBuf },
    Io { path: PathBuf, source: io::Error },
}

impl RawPath {
    pub fn on_disk(&self) -> Result<DiskDir, FsError>;
    pub fn file_ends(&self) -> Result<FileEnds, FsError>;
}
impl DiskDir {
    pub fn contains_dir(&self, other: &DiskDir) -> bool;            // 루트 중첩 거부
    pub fn segments_of(&self, file: &DiskFile) -> Option<Segments>;
    pub fn join_raw(&self, rel: &str) -> RawPath;                   // 합친 결과는 다시 날것이다
    pub fn presence(&self, rel: &str) -> Result<Presence, FsError>;
    pub fn find_config_upward(&self) -> Result<Option<DiskFile>, FsError>;
}
pub fn read_text(file: &DiskFile) -> Result<String, ReadError>;     // UTF-8, BOM 제거
pub enum ReadError { Absent, NotUtf8 { at: usize }, Fs(FsError) }
```

- `starts_with`, `strip_prefix` 같은 비교는 `DiskDir` 과 `DiskFile` 사이에만 있다.
- `DiskDir::join_raw` 의 결과가 `RawPath` 이므로, 디스크 표기 경로에 사용자 글자를 붙이면 표기를 다시 확인해야 한다는 규칙이 타입에 들어간다.
- `NotFound` 와 `NotADirectory` 만 `Presence::Absent` 가 된다. 권한 오류와 그 밖의 I/O 오류는 `Err` 다. 6절에서 자리마다 어떻게 처리하는지 적는다.
- `disk_name` 의 일치 규칙은 그대로 옮긴다. 이름이 그대로 있으면 그 이름을 쓴다. 없으면 NFC 로 정규화하고 대소문자를 접은 키가 같으면서 같은 파일인 항목을 고른다. Python 의 `str.casefold` 와 Rust 의 `to_lowercase` 는 다르므로(`ß`) `caseless` 의 전체 대소문자 접기를 쓴다.
- `Path.resolve()` 는 없는 경로도 풀 수 있는 데까지 푼다. `fs::canonicalize` 는 없는 경로에서 실패하고 Windows 에서는 `\\?\` 접두사를 붙인다. 있는 데까지 풀고 나머지를 붙이는 함수를 직접 쓴다. 이전에서 가장 틀리기 쉬운 곳이다.

### 4.3 structure-domain

```rust
pub enum Layer { Domain, Application, Inbound, Outbound, Infrastructure }

pub enum Place {
    App,
    Core,
    CorePlatform,
    SharedUi,
    Context { name: ContextName, layer: Option<Layer> },  // layer 없음은 import 대상에서만 나온다
}

/// archcheck.toml 이 선언한 것. 디스크 경로는 없다.
pub struct Declared {
    pub contexts: BTreeSet<ContextName>,
    pub generated: Vec<Pattern>,
    pub roots: Vec<RootDecl>,           // 비어 있지 않다(만들 때 보장)
}
pub struct RootDecl { pub path: String, pub lang: RootLang }
pub enum RootLang {
    Python { version: Option<PythonMinor> },     // python 키는 Python 루트에만 있을 수 있다
    TypeScript { alias: Vec<(String, String)> }, // 긴 접두사부터
    Rust,
    Kotlin,
    Swift,
}

/// 루트 폴더에서 미리 읽어 온 사실. domain 은 디스크를 묻지 않고 이 값을 받는다.
pub struct RootShape { pub has_app: bool, pub has_core: bool, pub has_core_platform: bool }

/// 파서가 글에서 읽은 것. 뜻은 아직 붙지 않았다.
pub struct SourceFacts {
    pub imports: Vec<RawImport>,
    pub empty_catches: Vec<NonZeroU32>,          // TypeScript 의 빈 catch(L01). 다른 언어는 비어 있다
}
pub enum RawImport {
    PythonAbsolute { line: u32, dotted: Vec<String> },
    PythonRelative { line: u32, level: u32, dotted: Vec<String> },
    Specifier { line: u32, text: String },                       // TypeScript
    Crate { line: u32, package: String, path: Option<Segments>, dev: bool, remote: bool },
    KotlinName { line: u32, dotted: Vec<String> },
    SwiftModule { line: u32, raw: String },
}

/// 뜻을 붙인 import. 내부이거나 외부이거나 둘 중 하나다.
pub enum Import {
    Internal { line: u32, raw: String, target: Segments, names_symbol: bool },
    External { line: u32, raw: String, package: String },
}

pub struct Unparseable { pub line: Option<NonZeroU32>, pub message: String }

pub fn locate_file(segments: &Segments, declared: &Declared, lang: Lang) -> Result<Place, Violation>;
pub fn resolve(raw: RawImport, from: &Segments, declared: &Declared, root: &RootDecl, shape: &RootShape) -> Option<Import>;
pub fn judge(place: &Place, facts: SourceFacts, ...) -> Vec<Violation>;
```

지금 코드와 달라지는 점이다.

- `Place` 는 `zone`, `context`, `layer` 세 필드의 조합이 아니라 enum 이다. `edge_rule` 이 갈래를 빠뜨리면 컴파일러가 알린다.
- `python`, `alias` 는 언어에 딸린 값이라 `RootLang` 의 갈래 안에 둔다.
- 파서가 돌려주는 것은 `SourceFacts` 다. 초판은 `Result<Vec<RawImport>, Unparseable>` 라고 적어 빈 catch 를 실을 자리가 없었다(지적 15). import 가 없는 파일의 빈 catch(`typescript_edge/.../swallow.ts`)도 이 타입으로 전달된다.
- "core/platform 폴더가 있는가" 같은 디스크 질문은 application 이 먼저 물어 `RootShape` 값으로 넘긴다. 묻다가 실패하면 domain 을 부르기 전에 끝난다(6절).
- `Config` 에 붙어 있던 실행 상태(`tool_error`, `typescript_unavailable`, `ts_imports`, `ts_empty_catches`)는 없어진다. Node 를 한 번에 부르려고 둔 캐시였다.
- Python 표준 라이브러리 이름 표는 domain 의 상수다. 지금은 검사기를 돌리는 Python 의 `sys.stdlib_module_names` 라서 CI(3.12)와 개발 장비(3.15)의 판정이 다를 수 있다. Rust 판은 표를 스크립트로 만들어 커밋하고 `PYTHON_STDLIB_REMOVED` 를 함께 옮긴다.

### 4.4 structure-application

```rust
/// 디스크에 놓인 설정. Declared 에 디스크 표기 경로를 붙였다.
pub struct Workspace {
    pub config_dir: DiskDir,
    pub declared: Declared,
    pub roots: Vec<(DiskDir, RootShape)>,   // declared.roots 와 같은 순서. 서로 겹치지 않는다(만들 때 보장)
}

/// 검사하지 못한 것. 하나라도 있으면 통과가 아니다.
pub enum Gap {
    Unlistable { dir: PathBuf, error: FsError },
    Unknowable { path: PathBuf, error: FsError },
}

pub struct Report { pub violations: Vec<Violation>, pub gaps: Vec<Gap> }

pub enum CheckError {
    NoConfig,                    // 종료 코드 3
    Config(ConfigError),         // A11
}
```

### 4.5 guard-domain, scaffold-domain

```rust
// guard
pub enum ToolCall {
    Shell { command: String },                       // Bash, PowerShell
    File { tool: FileTool, ends: Vec<PathView> },    // Read, Write, Edit, MultiEdit, NotebookEdit, Grep
}
pub struct PathView { pub rel: String, pub full: String }   // 설정 폴더 기준 경로와 전체 경로, `/` 구분
pub enum GeneratedPatterns { Known(Vec<Pattern>), Unreadable }   // 못 읽은 것과 빈 목록을 가른다
pub fn judge(call: &ToolCall, protected: &[Pattern], generated: &GeneratedPatterns, ...) -> Vec<Violation>;

// scaffold
pub struct NewService { name, summary, lang, root, contexts, python, alias, generated, org, harness_ref, with_claude_settings }
pub struct FilePlan(Vec<(RelPath, Vec<u8>)>);
pub enum Existing { Missing, Same, Different }
pub fn plan(request: &NewService, templates: &Templates) -> Result<FilePlan, InputError>;
```

`GeneratedPatterns::Unreadable` 이 "읽지 못한 설정에서는 생성 파일 수정을 막되, 설정 파일 자신은 고칠 수 있게 한다"는 계약을 싣는다.

## 5. 포트 목록

포트는 각 컨텍스트의 application 에 두고 outbound 가 구현한다. 예외는 scaffold 의 두 포트로, `app` 이 structure 의 유스케이스로 구현한다.

| 컨텍스트 | 포트 | 하는 일 | 구현 |
|---|---|---|---|
| structure | `ConfigPort` | `archcheck.toml` 을 찾고 글을 읽어 `RawConfig` 로 | outbound(`toml`, core-platform) |
| structure | `DiskPort` | 날것 경로를 디스크 표기로, 양 끝, `Presence` | outbound(core-platform 에 위임) |
| structure | `SourceTreePort` | 루트 아래 소스 파일 나열. 읽지 못한 폴더는 `Gap` | outbound |
| structure | `SourceTextPort` | 파일 글 읽기. 없음과 실패를 가른다 | outbound(core-platform) |
| structure | `SyntaxPort` | 언어와 글을 받아 `Result<SourceFacts, Unparseable>` | outbound(ruff, oxc, JSDoc 파서, 정규식) |
| structure | `ManifestPort` | `Cargo.toml` 과 workspace 상속을 읽어 `RawImport::Crate` 들로 | outbound(`toml`) |
| structure | `ChangedFilesPort` | git 으로 바뀐 파일 목록. 모르면 `Unknown` | outbound(`git` 실행) |
| guard | `ConfigLocatorPort` | 파일 위로 올라가며 설정 파일을 찾는다 | outbound(core-platform) |
| guard | `GeneratedPatternsPort` | `generated` 만 읽는다. 못 읽으면 `Unreadable` | outbound(`toml`) |
| guard | `DiskPort` | 도구가 가리킨 경로의 양 끝 | outbound(core-platform) |
| scaffold | `TemplatePort` | `templates/arch.yml`, `settings.json` 을 채운 글 | outbound(바이너리에 포함한 템플릿, `serde_json`) |
| scaffold | `ServiceFilesPort` | 이미 있는 파일과 비교, 새 파일만 배타적으로 만들기, 실패하면 이번에 만든 것 지우기 | outbound |
| scaffold | `ConfigRulePort` | 만들 설정 글이 규칙에 맞는가(루트 폴더는 아직 없어도 된다) | app 이 structure 의 `ValidateConfigText` 로 |
| scaffold | `StructureCheckPort` | 만든 레포가 검사를 통과하는가 | app 이 structure 의 `CheckRepo` 로 |

`ChangedFilesPort` 가 `Unknown` 을 돌려주면 레포 전체를 검사한다. 실패를 "바뀐 파일 없음"으로 바꾸지 않고 더 넓게 검사하는 쪽으로 가는 지금 계약을 그대로 둔다.

유스케이스는 이렇다. structure 는 `CheckRepo`, `CheckFiles`, `ValidateConfigText`, `AnnounceRules`. guard 는 `JudgeToolCall`. scaffold 는 `CreateService`.

계층별 테스트는 방법론 9.6절을 따른다. domain 은 값만 넣는 단위 테스트, application 은 가짜 포트, outbound 는 임시 폴더와 fixture, `app` 은 실행 파일을 띄워 `expect.toml` 과 훅 시나리오를 확인한다.

## 6. 오류 처리 방침

결과는 네 가지이고 서로 섞지 않는다.

| 결과 | 뜻 | 밖으로 나가는 모습 |
|---|---|---|
| `ConfigError` | 설정을 믿을 수 없어 아무것도 검사하지 않는다 | A11. CLI 1, 훅 2 |
| `Violation` | 규칙 위반. 해석하지 못한 파일(A12)을 포함한다 | CLI 1, 훅 2 |
| `Gap` | 파일 하나로 돌릴 수 없는 "검사하지 못함"(폴더를 읽지 못함, 있는지 알 수 없음) | "일부 파일을 검사하지 못했다". CLI 1, 훅 2 |
| 보호 판정 불가 | guard 가 경로를 판정하지 못했다 | 도구 호출을 막는다. 훅 2 |

원칙은 이렇다.

- 파일시스템을 만지는 함수는 전부 `Result` 를 돌려준다. `NotFound` 만 "없음"이다. 권한 오류와 그 밖의 I/O 오류를 "없음"으로 바꾸는 코드는 두지 않는다.
- `unwrap`, `expect`, `panic!`, 인덱싱, `let _ =` 로 `Result` 를 버리는 것을 workspace lint 로 막는다(`clippy::unwrap_used`, `expect_used`, `panic`, `indexing_slicing`, `let_underscore_must_use` 를 deny. 뼈대의 `Cargo.toml` 에 이미 적었다). `.ok()` 와 `unwrap_or_default()` 로 `FsError` 를 버리는 코드는 lint 가 없으므로 리뷰에서 거절한다(방법론 9.5절).
- 시제품을 고치다가 이 lint 가 막을 결함을 하나 만들었다. JSDoc 을 바이트 위치로 자르다 한글 글자 중간을 잘라 패닉이 났다(실측. `spike/bcode` 에는 lint 가 없다). 1단계에서 outbound 로 옮길 때 이 lint 아래에서 다시 쓴다.
- 의존은 `thiserror` 까지만 쓴다. 오류 종류로 종료 코드가 갈리므로 타입이 남아 있어야 한다.
- 오류 문구는 지금처럼 한국어 문장으로, 무엇을 못 했고 어떻게 고치는지 적는다.

지금 Python 판이 오류를 "없음"으로 바꾸거나 놓치는 자리와 Rust 판의 처리다. 지적 3이 든 두 자리(`core/platform` 판정, 지워진 파일 판정)를 포함해 전부 찾아 적었다.

| 자리(archcheck.py 줄) | 지금 | Rust 판 | 동작 변화 |
|---|---|---|---|
| `find_config` 의 `is_file` (130) | 오류면 없는 것으로 보고 위로 올라감 | `NotFound` 만 없음. 그 밖은 오류. check 는 1, guard 는 막음 | 있음. 더 실패한다 |
| `disk_name` 의 `except OSError` (171~180) | 입력 이름을 그대로 씀 | `NotFound` 면 입력 이름(아직 없는 파일은 정상). 그 밖은 `FsError` | 있음. 권한 오류에서 실패한다 |
| `file_ends` 의 순환 링크 (164) | 놓인 자리만 돌려줌 | 같음. `LinkEnd::Unresolved` 라는 이름 붙은 정상 상태 | 없음 |
| `load_config_from_text` 의 `root_path.is_dir()` (206) | 오류면 "폴더가 없다" A11 | `Absent` 면 같은 A11. 오류면 "폴더를 확인할 수 없다" A11 | 문구만 |
| `rust_crate_target` 의 `(root/"app").is_dir()` (483) | 오류면 없음 | `RootShape` 를 만들 때 오류면 `Gap` | 있음 |
| `parse_swift` 의 `core`, `core/platform` `is_dir` (652, 654) | 오류면 없음 | 같음. `RootShape` | 있음 |
| `check_imports` 의 `core/platform` `is_dir` (708) | 오류면 없다고 보고 `core` 로 낮춰 domain 의 의존을 통과시킴 | `RootShape`. 오류면 `Gap` 이고 통과시키지 않는다 | 있음. 거짓 통과가 없어진다 |
| `check_file` 의 crate `Cargo.toml` `is_file` (743) | 오류면 없음(A01) | `Absent` 면 A01. 오류면 `Gap` | 있음 |
| `cargo_workspace_deps` 의 상위 `Cargo.toml` `is_file` (495) | 오류면 건너뜀 | 오류면 그 crate 의 `Cargo.toml` 에 A12 | 있음 |
| `cargo_workspace_deps` 의 상위 `Cargo.toml` 읽기 오류 (497) | `check_file` 이 잡아 A12 | 같음. A12 | 없음 |
| `cargo_workspace_deps` 의 `TOMLDecodeError` (498) | 깨진 상위 파일을 건너뛰고 더 위를 찾음 | A12. cargo 도 이 상태에서는 빌드하지 못한다 | 있음. 더 엄격하다 |
| `iter_sources` 의 `rglob`, `is_file` (780) | 읽지 못한 폴더를 조용히 건너뜀 | `Gap` | 있음. 통과하던 실행이 실패한다 |
| `kotlin_prefixes` 의 `continue` (591) | 읽지 못한 파일을 건너뜀 | 그 파일에 A12 | 파일 하나만 검사할 때 있음 |
| `run` 의 `p.is_file()` (814) | 거짓이면 건너뜀 | `Absent` 면 건너뜀(git 변경 목록의 지워진 파일은 정상). 오류면 `Gap` | 있음 |
| `root_of` 의 `is_relative_to` | 디스크를 만지지 않음 | 같음 | 없음 |
| `ast.parse` 의 `ValueError`, `RecursionError`, `MemoryError` | 잡지 않아 추적 출력으로 죽음 | A12 | 있음 |
| guard 의 `generated` 읽기 실패 | A09 로 막음. 설정 파일 자신은 예외 | 같음 | 없음 |
| `post_bash` 의 git 실패 | 레포 전체 검사 | 같음 | 없음 |
| `_load.py` 의 `Path.is_absolute`, `cwd` | 디스크를 만지지 않음 | 같음 | 없음 |

정정 하나. 초판은 상위 `Cargo.toml` 읽기 오류에서 지금 검사기가 "추적 출력으로 죽는다"고 적었다. 틀렸다. `parse_cargo` 를 부른 `check_file` 이 `OSError` 를 잡아 A12 를 낸다(지적 22). Rust 판도 A12 로 둔다.

동작이 바뀌는 줄은 전부 "더 많이 실패한다" 쪽이다. 걱정되는 것은 새 실패가 정상 환경에서 나오는 경우다. 예를 들어 `find_config` 가 위로 올라가다 읽을 수 없는 상위 폴더를 만나는 경우다. 4층 비교(9절)에서 팀 장비와 CI 로 확인한다.

## 7. 파서 선택

### 7.1 비교 방법

`spike/bcode/parity/compare.py` 가 같은 파일을 두 판에 넣고 결과를 파일 단위로 비교한다.

- 기준(Python 판). Python 은 `archcheck.parse_python` 과 같은 `ast.walk` 순회, TypeScript 는 `archcheck.TS_READER` 를 그대로 실행한다.
- Rust 판. `bcode probe-py <파서>` 와 `bcode probe-ts` 가 같은 모양의 JSON 을 낸다.
- 판정. 둘 다 정상이면 import 목록(TypeScript 는 빈 catch 줄 포함)이 완전히 같아야 한다. 둘 다 구문 오류면 줄 번호가 같아야 한다.

비교기의 결함 둘을 고쳤다.

- 말뭉치 폴더가 없거나, 비었거나, 읽지 못한 하위 폴더가 있으면 종료 코드 2 로 끝난다. 전에는 출력 없이 0 이었다(지적 4. 실측. `--py-corpus nonexistent` 가 2 로 끝난다). `--min-files N` 으로 같다고 확인한 파일 수의 하한을 건다.
- 양쪽이 모두 읽지 못한 파일은 "같다"에 넣지 않고 따로 센다(지적 11). 표준 라이브러리에서 UTF-8 이 아닌 파일 3개가 여기에 든다.

### 7.2 Python (실측)

fixture 폴더는 23개다(검사 제외 폴더 계약을 확인하는 `python_skip_dirs` 를 더했다). 그 안의 Python 파일은 39개(기준 import 42개)다. fixture 는 작아서 세 파서를 가르지 못하므로 CPython 3.15 표준 라이브러리 2,054개 파일(기준 import 18,640개)을 두 번째 말뭉치로 썼다. 그중 3개는 양쪽 다 읽지 못해 비교에서 뺐다. 구문을 해석해 비교한 파일은 2,051개다.

| 기준 | ruff_python_parser 0.0.25 | rustpython-parser 0.4.0 | tree-sitter-python 0.25.0 |
|---|---|---|---|
| fixture 39개 파일 일치 | 39 | 38 | 38 |
| `python = "3.10"` 에서 `type` 문을 오류로 잡음(`python_old`) | 예 | 아니오 | 아니오 |
| 표준 라이브러리 2,051개 일치(버전 지정 없음) | 2,050 | 1,981 | 1,992 |
| 정상 파일을 오류로 본 수 | 0 | 70 | 59 |
| import 목록이 다른 파일 | 0 | 0 | 0 |
| 대상 버전 지정 | 있음 | 없음 | 없음 |

정정 둘.

- 초판은 rustpython-parser 가 `import doctest` 를 "조용히 빠뜨렸다"고 적고 탈락 사유로 들었다. 파서의 결함이 아니었다. 시제품의 방문자가 `match` 문의 `case` 본문을 돌지 않았다(rustpython-ast 0.4.0 의 `generic_visit_match_case` 가 빈 함수다). 방문자를 고치니 import 목록 차이가 0이 됐다(지적 10). 남은 탈락 사유는 대상 버전을 지정할 수 없다는 것과 Python 3.15 문법을 읽지 못해 정상 파일 70개를 오류로 본다는 것이다.
- 초판은 `ruff_python_parser` 가 crates.io 에 없어 git 의존으로 받는다고 적었다. 틀렸다(지적 23). crates.io 에 0.0.25 가 있고 설명은 "internal component crate of Ruff" 다(실측, `cargo search`). 시제품을 crates.io 판(`=0.0.25`)으로 바꿔 다시 쟀고 숫자는 같다. 320 MB git 체크아웃은 필요 없다. 내부 crate 라 API 약속이 없다는 점은 그대로다. 버전을 `=` 로 고정하고 올릴 때마다 `compare.py` 를 돌린다.

ruff 가 표준 라이브러리에서 다르게 본 파일 하나는 `test_lazy_import/data/badsyntax/lazy_future_import.py` 다. CPython 은 `lazy from __future__ import` 를 오류로 보고 ruff 는 통과시킨다. 일부러 만든 잘못된 문법 자료다.

대상 버전을 준 결과다. 기준은 CPython 3.15 의 `ast.parse(feature_version=...)` 다.

| `python` | 같다 | Rust 판만 오류 | 둘 다 오류, 줄이 다름 | Python 판만 오류 | import 목록이 다름 |
|---|---|---|---|---|---|
| 3.9 | 1,958 | 54 | 39 | 0 | 0 |
| 3.11 | 1,988 | 58 | 5 | 0 | 0 |
| 3.13 | 1,994 | 54 | 3 | 0 | 0 |

이 말뭉치에서는 차이가 한 방향이다. ruff 가 더 엄격하다. CPython 의 `feature_version` 은 일부 문법만 버전으로 거르고, ruff 는 `lazy import`(3.15), f-string 안의 같은 따옴표(3.12), 첨자 안의 별표 식(3.11), 괄호 없는 여러 예외(3.14)도 거른다. 사용자 결정 5에 따라 이 차이는 의도된 차이로 기록한다(9.3절의 `py-version-strict`). `python = "3.11"` 인 서비스가 3.12 문법을 쓰면 지금은 통과하고 Rust 판에서는 A12 가 난다.

반대 방향의 차이도 있다. 표준 라이브러리가 드러내지 못했을 뿐이다(지적 9). CPython 이 거절하는데 ruff 의 파서가 통과시키는 입력을 리뷰가 둘 찾았다. 없는 future 기능(`from __future__ import annotationss`)과 주석 안의 NUL 문자다. 둘 다 시제품의 읽기에서 직접 거절하게 했고 기준과 같아졌다(실측, 임시 사례 5개 중 5개 일치). 같은 종류가 더 있을 수 있다. CPython 이 구문 트리를 만든 뒤에 거절하는 입력은 ruff 의 파서가 모른다. 그래서 "Rust 판이 항상 더 엄격하다"고 말하지 않는다. 4층 비교에서 "Python 판만 오류"가 나오면 하나씩 읽기에 더한다.

### 7.3 TypeScript: oxc_parser 0.163.0 (실측)

| 말뭉치 | 파일 | 같다 | 다르다 |
|---|---|---|---|
| fixture | 29 | 29 | 0 |
| `node_modules/typescript/lib`(.d.ts, .js) | 119 | 119 | 0 |
| 차이를 찾으려고 만든 임시 사례 | 56 | 40 | 16 |

초판에서는 fixture 가 28개 일치였다. 다르던 한 건이 `badjsdoc.jsx` 다. JSDoc 파서(7.4절)를 넣어 같아졌다.

리뷰가 찾은 결함 넷을 고쳤다.

| 지적 | 결함 | 고친 것 | 확인 |
|---|---|---|---|
| 1 | `@import { X } from "../infrastructure/from.js"` 를 놓침. 여러 줄 `@import` 도 놓침 | 글자 찾기를 버리고 낱말 단위로 읽는다. 문자열 안의 `from` 에 속지 않고 줄을 넘는다 | 임시 사례 01, 02, 15 가 기준과 같다 |
| 12 | `(require)("x")`, `require!("x")`, `(require as L)("x")` 를 의존으로 읽음 | 호출 대상이 바로 식별자 `require` 일 때만 읽는다 | 임시 사례 03 이 기준과 같다 |
| 13 | U+2028, U+2029 를 줄 끝으로 세지 않음 | 줄 표가 ECMAScript 의 줄 끝 다섯 가지를 센다 | 임시 사례 04 가 기준과 같다 |
| 14 | import 마다 파일 처음부터 줄을 다시 셈(제곱 시간) | 파일마다 줄 시작 위치 표를 한 번 만들고 이분 탐색한다 | `import a` 16,000줄이 0.007초, 64,000줄이 0.023초(프로세스 시작 포함). 리뷰가 잰 값은 16,000줄에 0.417초였다 |

임시 사례 56개에서 다른 16건이다. Rust 판이 import 를 놓친 경우는 없다.

| 종류 | 건수 | 내용 | 방향 |
|---|---|---|---|
| Rust 판만 import 를 읽음 | 7 | 백틱 안의 태그, 타입을 받지 않는 태그(`@link`, `@author`, 모르는 태그)의 `{...}`, 중괄호 없는 `@returns` 타입 | Rust 가 더 많이 잡음 |
| Rust 판만 오류 | 3 | `.js` 안의 TypeScript 문법, 최상위 `return`, `namespace` 안의 `import = require` | Rust 가 더 엄격 |
| Python 판만 오류 | 6 | 중복 `@type` 2건, `@extends {import(...)}`, `@see {import(...)}`, `.js` 의 `08`, `import source` | Rust 가 더 느슨 |

"Python 판만 오류" 6건에서 Rust 판은 파일을 읽지 못한 것이 아니다. 구문을 해석했고 import 를 읽었다. A12 대신 그 import 의 규칙으로 판정한다. import 가 숨는 방향의 차이는 찾지 못했다. 임시 사례 56개로 본 것이라 없다고 말할 근거는 아니다.

`typescript/lib` 말뭉치는 전부 정상 파일이고 기준 import 가 36개뿐이다. oxc 와 JSDoc 파서가 정상 파일을 오류로 보지 않는다는 것만 보여 준다.

### 7.4 JSDoc 파서

oxc 는 JSDoc 주석 안의 타입 식을 구문 트리로 만들지 않는다. tsc 는 만든다. 그래서 `/** @type {Array<} */` 의 A12(`badjsdoc.jsx`)와 JSDoc 안의 `import("x")`, `@import` 를 Rust 판이 직접 읽어야 한다. 사용자 결정 3에 따라 작은 파서를 structure 의 outbound 에 둔다. 시제품은 `spike/bcode/src/jsdoc.rs`(307줄)다.

읽는 방식이다.

1. oxc 의 주석 목록에서 `/**` 주석을 고른다. 줄 처음의 공백과 `*` 하나를 같은 길이의 공백으로 바꾼다. 위치가 원본과 그대로 맞는다.
2. 주석 안의 `@이름` 을 태그로 본다. tsc 는 줄 중간의 태그도 인정한다(실측. tsc 에 25가지 모양을 넣어 확인했다). 시제품의 첫 판은 줄 처음만 인정해 `/** 글 뒤의 @type {import("./x").X} */` 를 놓쳤다. 고쳤다.
3. `@import` 는 중괄호 밖의 낱말 `from` 다음에 오는 문자열을 모듈로 읽는다. 문자열이 닫히지 않으면 오류다(`badjsdoc.js`).
4. 그 밖의 태그는 본문의 모든 `{...}` 에서 `import("x")` 를 읽는다. 문자열 안의 중괄호는 세지 않는다. `{` 가 닫히지 않아도 남은 글에서 import 를 읽는다(tsc 도 읽는다).
5. 타입을 받는 태그(`@type`, `@param`, `@returns`, `@typedef`, `@property`, `@this`, `@enum`, `@template`, `@satisfies`, `@throws` 와 별칭)의 첫 `{...}` 는 문법도 본다. 괄호 짝(`<>`, `()`, `[]`, `{}`)은 직접 세고, 나머지 문법은 그 글을 `type T = <글>;` 로 싸서 oxc 의 TypeScript 타입 파서에 넘긴다.
6. JSDoc 진단은 JavaScript 파일(`.js`, `.jsx`, `.mjs`, `.cjs`)에서만 A12 로 올린다. tsc 가 그렇게 한다. import 는 모든 파일에서 읽는다.

타입 문법을 oxc 에 넘기는 이유는 TypeScript 타입 문법 전체(제네릭, 조건부 타입, 매핑 타입, 템플릿 리터럴 타입)를 손으로 다시 쓰지 않기 위해서다. 직접 쓰는 부분은 주석의 구조와 `@import` 다.

판정은 tsc 와 같거나 더 넓게 했다. 놓치는 쪽보다 더 읽는 쪽을 골랐다.

알려진 한계다.

- JSDoc 에만 있는 표기(`?T`, `T=`, `!T`, `*`, `...T`, `function(a)`, `Array.<T>`)는 TypeScript 문법이 아니다. 그런 글자가 보이면 괄호 짝만 본다. 조건부 타입의 `?` 도 여기에 걸리므로 그 타입의 문법 오류는 놓친다. import 는 읽는다.
- tsc 의 의미 진단(같은 태그 중복, `@extends` 와 `@see` 의 이름 참조)은 내지 않는다.
- tsc 는 주석이 선언에 붙었을 때만 읽는다. Rust 판은 모든 `/**` 주석을 읽는다.

1단계에서 JSDoc 전용 표기를 정규화해 oxc 에 넘기는 것까지 할지는 열린 결정이다(12절).

### 7.5 깊게 중첩된 입력 (실측)

Rust 는 스택 넘침을 잡지 못한다. 초판의 대책은 "런처가 비정상 종료 코드를 2 로 바꾼다"였다. 이 대책은 틀렸다(지적 7). PostToolUse 훅이 2 로 끝나도 편집은 이미 됐고, 프로세스가 죽으면 그 실행의 다른 위반도 사라진다. 죽지 않게 하는 쪽으로 바꾼다.

시제품에 두 가지를 넣고 쟀다. 구문 해석을 스택 크기를 정한 스레드에서 돌리는 것과, 괄호 중첩이 한도를 넘는 파일을 파서에 넘기지 않고 구문 오류로 돌려주는 것이다. 표의 "통과"는 프로세스가 정상 종료하고 구문을 해석했다는 뜻이고, "죽음"은 신호(SIGABRT)로 끝났다는 뜻이다. 빈 칸은 재지 않았다.

| 입력 | 겹 | 한도 없음, 스택 8 MiB | 한도 없음, 256 MiB | 한도 없음, 1024 MiB | 한도 1000, 256 MiB | 한도 1000, 1024 MiB |
|---|---|---|---|---|---|---|
| Python `(((…)))` | 1,000 | 통과 | 통과 | 통과 | 통과 | |
| Python `(((…)))` | 20,000 | 죽음 | 통과 | 통과 | 오류(A12) | |
| Python `(((…)))` | 200,000 | 죽음 | 통과 0.03초 | 통과 | 오류(A12) | |
| TypeScript `(((…)))` | 20,000 | 죽음 | 통과 0.26초 | 통과 | 오류(A12) | |
| TypeScript `(((…)))` | 100,000 | 죽음 | 통과 6.09초 | 통과 6.10초 | 오류(A12) | |
| TypeScript `(((…)))` | 200,000 | 죽음 | 20초 넘김 | 20초 넘김 | 오류(A12) | |
| TypeScript `else if` 사슬 | 10,000 | 죽음 | 통과 | 통과 | 통과 | |
| `not`, `-`, `lambda`, `a.b.b`, `1+1`, `!`, `=>` 사슬 | 100,000 | 죽음 | 통과 | 통과 | 통과 | |
| `not`, `-`, `lambda`, `=>`, `else if` 사슬 | 1,000,000 | | | | 죽음 | 통과 0.10~0.18초 |
| `a.b.b`, `1+1`, `!` 사슬, 들여쓰기 | 1,000,000 | | | | 통과 | 통과 |

읽을 것은 넷이다.

- 운영체제 기본 스택(8 MiB)에서는 괄호 20,000겹, `else if` 10,000번에서 죽는다. 스택을 정한 스레드가 필요하다.
- 괄호 한도는 죽음뿐 아니라 시간도 막는다. oxc 는 깊은 괄호에서 시간이 제곱으로 는다(100,000겹에 6초).
- 괄호가 아닌 재귀(`not` 사슬, `else if` 사슬)는 괄호 한도로 잡히지 않는다. 256 MiB 에서 백만 겹이면 죽고 1024 MiB 에서는 통과한다.
- CPython 은 괄호 200겹, 들여쓰기 100단에서 구문 오류를 낸다(실측. `too many nested parentheses`, `too many levels of indentation`). 괄호 한도를 200 으로 두고 표준 라이브러리 2,051개와 `typescript/lib` 119개를 다시 돌려도 결과가 같다(실측). 정상 코드는 200겹에 가지 않는다.

설계다.

1. **괄호 한도.** 파서에 넘기기 전에 괄호 깊이를 센다. 한도를 넘으면 그 줄에 A12 를 낸다("괄호가 N겹 넘게 중첩돼 해석하지 않는다"). 정상적인 거절이고 프로세스는 계속 돈다. 한도는 Python 200(CPython 과 같다), 그 밖은 1,000 으로 한다. 시제품은 문자열과 주석을 가리지 않고 세므로 실제보다 깊게 셀 수 있다. Python 은 1단계에서 파서가 돌려준 토큰으로 세어 CPython 과 맞춘다.
2. **스택 1 GiB 스레드.** 구문 해석은 스택을 1 GiB 로 정한 스레드에서 한다. 예약만 하고 쓴 만큼만 실제 메모리가 든다(추정. Linux 의 엄격한 overcommit 설정에서는 스레드를 만들지 못할 수 있다. 그때는 오류로 끝나고 통과하지 않는다).
3. **패닉은 A12.** release 프로필에서 `panic = "abort"` 를 뺐다. 파서를 부르는 자리를 `catch_unwind` 로 싸서 파서의 패닉을 그 파일의 A12 로 바꾼다. 다른 파일의 결과는 남는다.
4. **그래도 죽는 경우.** 1 GiB 를 넘기는 입력(수 MB 짜리 사슬)이 있으면 프로세스가 죽는다. 훅에서는 막지 못하는 오류가 되어 그 편집에 대한 알림이 가지 않는다. CI 는 0 이 아닌 종료 코드를 실패로 보므로 병합은 막힌다. 이 남은 구멍을 프로세스 분리로 막을지는 열린 결정이다(12절).

guard 훅은 소스를 해석하지 않는다. 경로와 명령 문자열만 본다. 이 절의 위험은 `post-edit`, `post-bash`, `check` 에만 있다.

### 7.6 빌드 크기와 시간 (실측)

`spike/bcode/parity/measure_build.sh` 결과다. 후보마다 빈 target 폴더에서 release 로 빌드했다. 프로필은 `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `strip`, 패닉은 unwind 다. 의존 소스는 미리 받았다.

| 기능 | 빌드(초) | 바이너리(바이트) | 의존 crate 수 |
|---|---|---|---|
| 없음(빈 CLI + serde_json) | 4 | 477,360 | 6 |
| py-ruff | 8 | 1,873,360 | 69 |
| py-rustpython | 16 | 2,864,480 | 84 |
| py-treesitter | 5 | 1,024,592 | 19 |
| ts-oxc(JSDoc 파서 포함) | 25 | 1,493,296 | 111 |
| py-ruff + ts-oxc(권고 조합) | 25 | 2,872,352 | 153 |

시간은 한 번씩 잰 값이고 초 단위 차이는 의미가 없다. macOS arm64 한 대상의 값이다. 검사기 전체를 옮기면 `toml`, `regex`, 유니코드 정규화가 더해진다. 얼마나 커질지는 재지 않았다.

### 7.7 권고

- Python 은 `ruff_python_parser`(crates.io, 버전 고정). 세 후보 중 유일하게 대상 버전을 지정할 수 있고 표준 라이브러리 2,051개 중 2,050개가 기준과 같았다.
- TypeScript 는 `oxc_parser` 와 직접 쓴 JSDoc 파서. fixture 29개가 전부 같다.
- `Cargo.toml` 은 `toml` crate, Swift 와 Kotlin 은 지금의 줄 기반 판정을 `regex` 로 그대로 옮긴다. 시제품에서는 옮기지 않았다.

## 8. 배포

### 8.1 Claude Code 문서에서 확인한 사실

2026-12-21 에 하위 에이전트가 공식 문서를 읽어 원문을 인용해 왔다. 아래는 그 인용이다. 내가 페이지를 직접 열어 대조하지는 않았다.

| 사실 | 원문 | 출처 |
|---|---|---|
| 훅 명령의 셸 | "**Shell form** runs when `args` is absent. The `command` string is passed to a shell: `sh -c` on macOS and Linux, Git Bash on Windows, or PowerShell when Git Bash isn't installed. Set the `shell` field to choose explicitly." | https://code.claude.com/docs/en/hooks#exec-form-and-shell-form |
| `shell` 필드 | "The value `"bash"` runs the command in Git Bash on Windows and in `sh` on macOS and Linux, and `"powershell"` runs it in PowerShell. Defaults to `"bash"`, or to `"powershell"` on Windows when Git Bash isn't installed." | https://code.claude.com/docs/en/hooks#command-hook-fields |
| 셸 없이 실행 | "**Exec form** runs when `args` is present. Claude Code resolves `command` as an executable on `PATH` and spawns it directly with `args` as the argument vector. There is no shell" | https://code.claude.com/docs/en/hooks#exec-form-and-shell-form |
| Windows 의 exec form | "On Windows, exec form requires `command` to resolve to a real executable such as a `.exe`. The `.cmd` and `.bat` shims ... are not executables and can't be spawned without a shell." | 같은 곳 |
| Git Bash 는 선택 | "Installing Git for Windows is optional. ... Without Git for Windows, Claude Code runs shell commands via the PowerShell tool." | https://code.claude.com/docs/en/setup#install-on-native-windows |
| Windows 경로 표기 | "On Windows, most substituted paths use forward slashes ... They keep their native backslashes in an exec-form hook and in a hook that runs through PowerShell" | https://code.claude.com/docs/en/plugins-reference#quoting-and-path-separators |
| 훅에 주는 경로 | "`${CLAUDE_PLUGIN_ROOT}` \| Absolute path of the plugin's installed version". 훅의 `command` 와 `args` 안에서 치환된다 | https://code.claude.com/docs/en/plugins-reference#environment-variables |
| `bin/` | "Files here are on the Bash tool's `PATH` while the plugin is enabled ... claude.ai and Cowork don't install a plugin that has this directory" | https://code.claude.com/docs/en/plugins-reference#standard-layout |
| PostToolUse 의 2 | "`PostToolUse` \| No \| Shows stderr to Claude; the tool already ran" | https://code.claude.com/docs/en/hooks#exit-code-2-behavior-per-event |
| 0, 2 가 아닌 코드 | "**Non-blocking error**: your hook exits with any other code, or fails in some other way, such as failing to start ... The action proceeds unless the hook is one whose failure blocks the action, such as a hook with its `onFailure` field set to `"block"`." | https://code.claude.com/docs/en/hooks#exit-code-output |
| 지원 환경 | "macOS 13.0+, Windows 10 1809+ or Windows Server 2019+, Ubuntu 20.04+, Debian 10+, Alpine Linux 3.19+", "x64 or ARM64 processor" | https://code.claude.com/docs/en/setup#system-requirements |
| 플러그인 소스 | `github`, `url`, `git-subdir` 는 `ref` 와 `sha`. `archive` 는 `url` 과 `sha256`. "When you set it, Claude Code refuses a download that doesn't match." | https://code.claude.com/docs/en/plugins/marketplace-reference#plugin-sources |

Windows 에서 훅 명령을 어떤 셸이 실행하는가에 대한 답은 이렇다. Git for Windows 가 깔려 있으면 Git Bash, 없으면 PowerShell 이다. `args` 를 주면 셸을 거치지 않는다(문서 확인).

문서에 없는 것은 이렇다. exec form 이 Windows 에서 확장자 없는 경로에 `.exe` 를 붙여 찾는지, 플러그인 설치가 실행 권한을 지키는지(macOS 의 git 소스 설치에서는 지켜지는 것을 이 장비에서 봤다), `bin/` 이 Windows 의 PowerShell 도구에서도 PATH 에 드는지, exec form 이 어느 버전부터 되는지.

### 8.2 대상

| 대상 | Rust target | 비고 |
|---|---|---|
| macOS arm64 | `aarch64-apple-darwin` | macOS 러너에서 빌드(링커가 임시 서명을 붙인다) |
| macOS x64 | `x86_64-apple-darwin` | |
| Linux x64 | `x86_64-unknown-linux-musl` | 정적 링크. glibc 와 musl(Alpine) 둘 다에서 돈다(추정. 빌드해 보지 않았다) |
| Linux arm64 | `aarch64-unknown-linux-musl` | 같음 |
| Windows x64 | `x86_64-pc-windows-msvc` | Windows ARM64 에서는 x64 에뮬레이션으로 돈다(추정) |

### 8.3 런처: exec form, 내려받지 않는다

초판의 런처는 `sh` 스크립트가 첫 실행 때 Release 에서 바이너리를 받는 방식이었다. Windows 에서는 쓸 수 없다. Git Bash 가 없으면 `sh` 가 없고, 한 줄 명령을 `sh` 와 PowerShell 양쪽에서 같은 뜻으로 쓸 방법도 마땅치 않다(따옴표로 싼 경로를 실행하려면 PowerShell 은 `&` 가 필요하고 `sh` 에서는 그것이 문법 오류다).

그래서 셸을 거치지 않는 exec form 을 쓴다. 바이너리는 플러그인 트리 안에 들어 있어야 한다. 첫 실행 때 받는 일 자체가 셸을 필요로 하기 때문이다.

```json
{
  "type": "command",
  "command": "${CLAUDE_PLUGIN_ROOT}/bin/bcode",
  "args": ["hook", "guard"],
  "onFailure": "block"
}
```

배포되는 트리의 `bin/` 이다.

```text
bin/
├── bcode                  macOS, Linux 용 선택 스크립트(sh, 5줄)
├── bcode-Darwin-arm64
├── bcode-Darwin-x86_64
├── bcode-Linux-x86_64
├── bcode-Linux-aarch64
└── bcode.exe              Windows x64
```

```sh
#!/bin/sh
bin="$0-$(uname -s)-$(uname -m)"
[ -x "$bin" ] || { echo "bcode: 이 장비($(uname -s) $(uname -m))용 실행 파일이 없다" >&2; exit 2; }
exec "$bin" "$@"
```

- macOS 와 Linux 에서는 `bin/bcode` 가 실행된다. `/bin/sh` 와 `uname` 은 두 운영체제에 늘 있다. 스크립트는 고르기만 하고 `exec` 한다. 종료 코드를 바꾸지 않는다.
- Windows 에서는 같은 경로가 `bin/bcode.exe` 로 풀려야 한다. **이 부분이 미확인이다.** Node 의 프로세스 실행(libuv)은 확장자 없는 이름에 `.com`, `.exe` 를 붙여 찾고 글자 그대로의 이름은 시도하지 않는다고 기억한다(추정. 확인하지 않았다). Claude Code 가 그 방식으로 실행하는지도 모른다.

미확인이므로 두 경우를 다 정해 둔다.

| Windows 실기 시험 결과 | 쓰는 방식 |
|---|---|
| exec form 이 `bin/bcode.exe` 를 실행한다 | 위 설계 그대로 |
| 실행하지 못한다 | shell form 한 줄 `. "${CLAUDE_PLUGIN_ROOT}/hooks/guard.cmd"` 로 바꾼다. `sh` 에서는 `.` 이 파일을 읽어 들이는 명령이고 PowerShell 에서는 `.` 이 실행 연산자다. `guard.cmd` 는 `sh` 와 `cmd.exe` 양쪽에서 읽히는 3줄짜리 파일로, 훅마다 하나 둔다(`sh` 의 `.` 은 인자를 넘기지 못한다) |

둘째 방식도 실행해 보지 않았다(추정). 어느 쪽이든 3단계의 완료 조건에 Windows 실기 시험을 넣는다. Git Bash 가 있는 Windows 와 없는 Windows 둘 다에서 한다. 실패하면 PreToolUse 훅은 `onFailure: "block"` 때문에 모든 도구 호출을 막는다. 조용히 통과하지는 않는다.

Windows 에서 더 할 일이다.

- 훅의 matcher 에 `PowerShell` 을 더한다. Git Bash 가 없으면 셸 명령이 PowerShell 도구로 가므로, 지금의 `Bash` matcher 만으로는 guard 와 post-bash 가 돌지 않는다.
- guard 의 명령 낱말 가르기(`shlex.split`)를 PowerShell 문법에서도 보호 경로가 드러나게 한다. 백슬래시 경로를 `/` 로 바꿔 패턴과 맞춘다.
- 경로. 드라이브 문자, `\\?\` 접두사, 대소문자를 구분하지 않는 볼륨, 심볼릭 링크 대신 쓰이는 정션. `core-platform` 의 테스트를 Windows 러너에서 돌린다.
- post-bash 는 `git` 이 없을 수 있다. 그때는 계약대로 레포 전체를 검사한다.

### 8.4 바이너리와 리뷰한 소스의 대응

초판의 절차는 바이너리 태그에서 빌드하고, 해시를 적은 커밋을 뒤에 따로 만들었다. 그 사이에 규칙이나 소스가 바뀌어도, 잘못된 산출물의 해시가 들어가도 런처의 해시 대조는 통과한다(지적 6). 해시가 같다는 것은 파일이 바뀌지 않았다는 것만 말한다.

바꾼 절차다.

1. 리뷰가 끝난 main 의 커밋에 소스 태그 `src-v0.3.0` 을 붙인다.
2. `release.yml` 이 그 태그의 커밋에서만 돈다. 다섯 대상을 `cargo build --release --locked` 로 빌드한다. 도구 버전은 `rust-toolchain.toml` 로 고정한다.
3. 바이너리는 빌드한 커밋의 해시와 `rules/rules.toml` 의 sha256 을 안에 담는다(`bcode version --json`). 규칙 표는 같은 빌드에서 `build.rs` 가 생성하므로 규칙과 바이너리는 한 커밋에서 나온다.
4. 각 바이너리에 GitHub 의 빌드 출처 증명을 만든다(`actions/attest-build-provenance`). 증명은 산출물의 해시를 저장소, 워크플로, 커밋에 묶는다.
5. CI 가 배포 트리(소스 태그의 플러그인 파일에 `bin/` 을 더한 것)를 부모 없는 커밋으로 만들어 배포 태그 `v0.3.0` 을 붙인다. Release 에도 같은 바이너리와 `SHA256SUMS` 를 올린다.
6. `scripts/verify_release.sh v0.3.0` 이 대응을 확인한다. 배포 태그의 바이너리마다 `gh attestation verify` 로 증명의 커밋이 `src-v0.3.0` 인지 본다. 배포 트리에서 `bin/` 을 뺀 나머지가 소스 태그의 파일과 같은지 본다. 러너에서 돌 수 있는 바이너리의 `version --json` 이 소스 태그의 커밋과 `rules.toml` 해시를 말하는지 본다. `release.yml` 의 마지막 단계가 이 스크립트를 돌리고, 누구든 다시 돌릴 수 있다.

사용자와 서비스 CI 가 쓰는 태그는 지금처럼 `v0.3.0` 이다. main 에 CI 가 커밋을 되돌려 넣는 일이 없다. 소스 브랜치에는 바이너리가 들어가지 않으므로 리뷰는 소스 diff 만 본다.

재현 가능한 빌드는 보조 수단으로 둔다. Linux 두 대상은 `release.yml` 이 별도 작업에서 한 번 더 빌드해 해시가 같은지 본다. macOS 와 Windows 는 서명과 링커 때문에 같은 해시가 나오는지 모른다(미확인). 주된 보증은 4번의 증명이다.

비용도 있다. 배포 태그마다 바이너리 다섯 개가 git 저장소에 쌓인다. 크기는 7.6절의 값에 `toml`, `regex`, 유니코드 표가 더해진 만큼이다(재지 않았다). 부모 없는 커밋이라 서로 기록을 공유하지 않는다. Claude Code 가 플러그인을 받을 때 다른 태그의 객체까지 받는지는 모른다(미확인). 저장소가 무거워지면 마켓플레이스의 `archive` 소스(sha256 을 고정한 zip)로 바꿀 수 있다. 이 선택은 열린 결정이다(12절).

런처는 실행할 때 해시를 대조하지 않는다. 받는 일이 없으므로 대조할 대상이 없다. 설치된 트리를 믿는 근거는 `hooks.json` 을 믿는 근거와 같고, 그것은 사용자가 고정한 태그다. 태그를 옮길 수 없게 저장소 규칙으로 막고, 팀 설정 템플릿(`templates/settings.json`)의 마켓플레이스 항목에 커밋 해시를 함께 적는 것을 3단계에서 시험한다.

### 8.5 우회 경로를 두지 않는다

초판의 `BCODE_BIN`(환경 변수로 다른 실행 파일을 쓰는 길)을 없앤다(지적 2). 프로젝트 설정의 `env` 로 이 변수를 저장소 안의 파일로 돌리면 해시 검증과 guard 가 함께 사라진다.

- 훅 명령의 경로는 `${CLAUDE_PLUGIN_ROOT}` 치환으로만 정해진다. 환경 변수로 실행 파일을 바꾸는 길, PATH 에서 찾는 길을 두지 않는다. 지금의 훅은 PATH 의 `python3` 을 실행하므로 이 점은 지금보다 좁아진다.
- `bcode` 는 동작을 바꾸는 환경 변수를 읽지 않는다. 읽는 것은 인자, stdin, 파일뿐이다.
- 검사기를 개발할 때는 `cargo run -p bcode -- check` 를 쓴다. 훅까지 시험할 때는 `scripts/dev_plugin.sh` 가 로컬에서 빌드한 바이너리로 플러그인 트리를 임시 폴더에 만들고, 그 폴더를 `claude --plugin-dir` 로 연다.
- 대상 목록에 없는 장비에서는 선택 스크립트가 이유를 쓰고 2 로 끝난다. 우회 변수를 알려 주지 않는다. 대상을 더하는 것이 고치는 법이다.

### 8.6 서비스 CI 와 손으로 쓰는 명령

초판은 "CI 도 같은 런처를 쓴다"고만 적었다. Claude Code 밖에는 `CLAUDE_PLUGIN_ROOT` 가 없고, 설치한 사용자가 `bcode check` 를 쳐도 PATH 에 없다(지적 8). 실행 경로를 넷으로 정한다.

| 어디서 | 실행 파일 | 경로 |
|---|---|---|
| Claude Code 훅 | 설치된 플러그인의 바이너리 | `${CLAUDE_PLUGIN_ROOT}/bin/bcode` (exec form) |
| Claude 가 Bash 도구로 | 같은 파일 | `bcode check`, `bcode new-service ...`. 플러그인의 `bin/` 이 Bash 도구의 PATH 에 든다(문서 확인). 스킬은 이 이름으로 부른다 |
| 서비스 레포의 CI | 배포 태그를 checkout 한 트리의 바이너리 | `.blueprint/bin/bcode check`. 지금도 `harness_ref` 태그를 `.blueprint` 에 checkout 한다. 그 트리에 `bin/` 이 있으므로 내려받는 단계가 없다 |
| 사람이 터미널에서 | Release 의 바이너리를 받아 PATH 에 둔 것 | `bcode check`. 설치 문서에 대상별 받는 명령과 `gh attestation verify` 를 적는다 |

`templates/arch.yml` 에서 `setup-python`, `setup-node`, `npm ci` 가 없어진다. CI 는 checkout 한 바이너리에 `gh attestation verify` 를 한 번 돌린 뒤 실행한다.

`bin/` 을 두면 claude.ai 와 Cowork 는 이 플러그인을 설치하지 않는다(문서 확인). 훅과 바이너리로 동작하는 플러그인이라 그 두 곳에서는 어차피 지금 방식으로도 돌지 않을 것으로 본다(추정). 폴더 이름을 `bin/` 이 아닌 것으로 바꾸면 설치는 되지만 Bash 도구의 PATH 에서 빠진다. 열린 결정이다(12절).

## 9. Python 판과의 동등성 검증

### 9.1 네 층

| 층 | 무엇을 비교하나 | 도구 | 상태 |
|---|---|---|---|
| 1. 파서 | 파일별 import 목록, 오류 줄, 빈 catch | `spike/bcode/parity/compare.py` | 있음 |
| 2. fixture 기대값 | `tests/fixtures/*/expect.toml` 의 (규칙, 파일, 줄) 집합과 A11 문구 | `cargo test` 가 같은 `expect.toml` 을 읽음 | 1단계 |
| 3. CLI 와 훅의 출력 | 종료 코드, stdout, stderr | `parity/diff_cli.py` | 2단계 |
| 4. 실제 서비스 레포 | 3층과 같은 비교를 팀 레포에서 | `parity/diff_cli.py <레포>` | 2단계 |

`expect.toml` 은 하나만 둔다. 두 판이 같은 파일을 읽는다. `badjsdoc.jsx` 의 A12 를 지우지 않으므로(사용자 결정 3) 기대값을 고치지 않고 Python 테스트가 그대로 통과한다. 초판은 그 줄을 지우라고 권하면서 Python 테스트의 무변경 통과도 요구해 서로 맞지 않았다(지적 18).

### 9.2 3층 비교기

- 실행 단위를 시나리오라고 부른다. `fixture:<이름>/check-all`, `fixture:<이름>/check-file:<경로>`, `hook:<훅>:<시나리오 이름>` 이다. 훅 시나리오는 `tests/test_hooks.py` 의 것을 옮긴다. 심볼릭 링크와 git 저장소가 필요한 것은 임시 폴더에 만든다.
- 시나리오마다 두 판을 같은 작업 폴더에서 돌려 **종료 코드, stdout, stderr** 를 받는다. stdout 을 뺀 초판은 `session-start` 가 아무것도 출력하지 않아도 통과했다(지적 20). `session-start` 의 안내와 `check` 의 "위반 없음"은 stdout 이다.
- stderr 는 기록으로 쪼갠다. 위반 하나가 기록 하나다(규칙, 파일, 줄, 상세). 맺음 줄("위반 N건", "일부 파일을 검사하지 못했다", 훅의 안내 줄)도 기록이다. 비교는 기록의 집합끼리 한다.
- 비교기에 넣는 정규화는 둘뿐이고 둘 다 규칙으로 고정한다. 파일마다 예외를 두지 않는다.
  - 훅의 위반 순서. Python 판 훅은 찾은 순서로, Rust 판은 정렬해서 낸다. 훅 시나리오는 순서를 보지 않는다. CLI 는 두 판 다 정렬하므로 순서까지 본다.
  - A11 과 A12 상세의 꼬리. `tomllib`, `ast`, tsc 의 오류 문장 대신 `toml`, ruff, oxc 의 문장이 붙는다. 앞부분의 한국어 문구("구문을 해석하지 못했다: " 까지)만 비교한다.
- 비교할 시나리오가 하나도 없거나 폴더를 읽지 못하면 실패다. 시나리오 수의 하한을 CI 에 적는다. 1층 비교기에서 고친 것과 같은 규칙이다.

`tests/test_hooks.py` 와 `CliTest` 를 실행 명령만 바꿔 Rust 판에 돌린다는 초판의 계획은 버린다(지적 19). `CliTest` 에는 Node 가 없을 때 "검사하지 못했다"가 나와야 한다는 단언이 있다. Rust 판은 Node 없이 검사하는 것이 목표다. 그 테스트는 Python 전용으로 두고, Rust 판에는 "Node 가 없는 PATH 에서 TypeScript 의 import 위반을 잡는다"는 테스트를 새로 쓴다.

### 9.3 예외 형식

초판은 의도한 차이를 (파일, 이유)로 적었다. 그러면 한 파일의 A12 차이를 승인한 뒤 같은 파일에서 A03 이 빠져도 통과한다(지적 5). 예외를 기록 하나에 묶는다.

```toml
# parity/expected_diffs.toml
[[diff]]
scenario = "fixture:python_old/check-all"   # 실행 모드까지 포함한다
side = "rust-only"                          # rust-only, python-only, changed 중 하나
rule = "A12"
file = "src/ordering/domain/fstring.py"
line = 3
class = "py-version-strict"                 # 아래 분류 중 하나
approved = "2026-12-28 사용자"

[[exit]]
scenario = "fixture:python_old/check-all"
python = 0
rust = 1
because = ["py-version-strict"]             # 이 시나리오의 [[diff]] 분류로 설명돼야 한다
```

- `[[diff]]` 하나는 기록 하나의 차이와 정확히 맞는다. 맞는 예외가 없는 차이가 하나라도 있으면 실패다.
- 쓰이지 않은 예외도 실패다. 목록이 낡지 않는다.
- 종료 코드와 stdout 의 차이는 `[[exit]]` 로 따로 적고, 그 시나리오의 `[[diff]]` 가 있어야 인정한다. 기록 차이 없이 종료 코드만 다른 것은 예외로 받을 수 없다.
- `changed` 는 같은 (규칙, 파일)에서 줄이 다른 경우다. 양쪽 줄을 `python_line`, `rust_line` 으로 적는다.
- 4층(실제 레포)은 `scenario = "repo:<이름>@<커밋>/check-all"` 로 같은 형식을 쓴다.

의도된 차이의 분류다. 분류에 없는 차이는 결함이다.

| 분류 | 내용 | 방향 | 근거 |
|---|---|---|---|
| `py-version-strict` | `python = "3.x"` 에서 ruff 가 더 많은 문법을 거른다 | Rust 만 A12 | 사용자 결정 5, 7.2절 |
| `fs-error-not-absent` | 파일시스템 오류가 Gap, A12, 차단이 된다 | Rust 가 더 실패 | 6절 표. 오류를 일부러 낸 시나리오에서만 나온다 |
| `cargo-ancestor-broken` | 깨진 상위 `Cargo.toml` 이 A12 | Rust 만 A12 | 6절 |
| `python-crash-to-a12` | Python 판이 예외로 죽던 입력이 A12 | 종료 코드와 기록이 다름 | 6절 |
| `depth-limit` | 괄호 한도를 넘는 파일의 A12. 한도와 줄이 다를 수 있다 | 바뀜 | 7.5절 |
| `jsdoc-wider` | JSDoc 을 더 넓게 읽어 Rust 만 의존을 본다 | Rust 만 위반 | 7.4절 |
| `jsdoc-semantic` | tsc 의 JSDoc 의미 진단을 내지 않는다 | Python 만 A12 | 7.4절 |
| `oxc-stricter` | `.js` 안의 TypeScript 문법, 최상위 `return` 등 | Rust 만 A12 | 7.3절 |
| `oxc-looser` | `.js` 의 `08`, `import source` | Python 만 A12 | 7.3절 |
| `stdlib-table` | 표준 라이브러리 표가 바이너리에 고정된다 | 바뀜 | 4.3절 |
| `no-node-needed` | Node 나 `typescript` 가 없어도 TypeScript 를 검사한다 | Python 만 "검사하지 못했다" | 목표 1 |

"Python 만 A12" 인 세 분류(`jsdoc-semantic`, `oxc-looser`, 그리고 7.2절의 CPython 전용 거절)는 Rust 판이 느슨해지는 쪽이다. 승인할 때 그 파일의 import 를 Rust 판이 읽었는지 기록으로 함께 확인한다.

## 10. 그대로 옮길 계약

지난 리뷰로 굳은 동작이다. 각각 fixture 나 테스트가 있고 Rust 판은 같은 것으로 확인한다.

| 계약 | 지금 위치 | 확인하는 곳 |
|---|---|---|
| 경로를 디스크 표기로 바꾼다 | `on_disk`, `on_disk_file`, `disk_name` | `test_case_insensitive_volume_*` 두 건(macOS 에서만 돈다) |
| 심볼릭 링크는 양 끝을 본다. 보호는 하나라도, 구조 검사는 둘 다 | `file_ends`, `guard.py`, `_load.py` | `test_hooks.py` 의 `SymlinkGuardTest` |
| 같은 파일로 풀린 링크와 원본은 한 번만 검사한다 | `run` 의 `dict.fromkeys` | `test_a_file_and_a_link_to_it_report_each_violation_once` |
| 루트가 서로 겹치면 언어가 달라도 A11 | `load_config_from_text` | `config_nested_root`, `config_nested_root_other_lang` |
| 없는 루트 폴더는 A11(거짓 통과 방지) | 같음 | `config_badroot` |
| 알 수 없는 키, 문자열이 아닌 `generated`, 숫자 `python` 은 A11 | 같음 | `config_exception`, `config_generated_string`, `config_python_number` |
| path 의존은 내부 자리로 풀릴 때만 내부다. 아니면 이름으로 다시 판정 | `parse_cargo` | `rust_path_not_a_layer`, `rust_two_roots` |
| 검사 제외 폴더(`node_modules`, `__pycache__`, `site-packages`, 점으로 시작하는 폴더). 첫 폴더가 컨텍스트 이름이면 그 폴더는 예외 | `skipped` | `python_skip_dirs`(이번에 더했다) |
| 루트 바로 아래에 둘 수 있는 파일(`__init__.py`, `*.d.ts`) | `ROOT_LEVEL_FILES` | `typescript`(`vite-env.d.ts`) |
| Kotlin package 접두사 추정과 폴더 불일치 A01 | `kotlin_prefix*` | `kotlin_prefix`, `kotlin_edge`, `kotlin_platform` |
| Kotlin, Swift 는 줄 처음의 블록 주석만 지운다 | `blank_block_comments` | `kotlin_edge`, `swift_edge` |
| `core/platform` 폴더가 없으면 `core` 로 본다 | `check_imports` | `python_platform_file`, `kotlin_platform` |
| TypeScript alias 는 긴 접두사부터, 루트 밖으로 나가면 검사하지 않는다 | `parse_typescript`, `normalize` | `typescript_edge`(`aliasEscape.ts`) |
| JSDoc 타입 문법 오류와 닫히지 않은 `@import` 는 A12 | `TS_READER` 의 `jsDocDiagnostics` | `typescript_edge`(`badjsdoc.jsx`, `badjsdoc.js`) |
| 읽지 못한 설정에서는 생성 파일 수정을 막는다(A09) | `guard.py` | `test_blocks_generated_edit_when_config_is_malformed` |
| 그때도 설정 파일 자신과 그 링크의 실제 대상은 고칠 수 있다 | `guard.py` 의 `path not in file_ends(cfg_path)` | `test_a_broken_config_can_be_fixed_through_its_real_file` |
| git 정보를 못 얻으면 레포 전체를 검사한다 | `post_bash.py` | `test_hooks.py` |
| 종료 코드. CLI 는 0, 1, 3. 훅은 0, 2 | `main`, 훅 | `CliTest`, `test_hooks.py` |
| `new-service` 는 다시 돌려도 같은 결과이고, 내용이 다른 파일이 있으면 아무것도 만들지 않으며, 실패하면 이번에 만든 파일을 지운다 | `new_service.py` | `tests/test_new_service.py` |

초판의 표에서 고친 것 둘이다.

- 검사 제외 폴더 계약의 확인처로 `python_edge` 를 들었는데, 그 fixture 의 `logging` 과 `build` 는 제외 목록에 없는 이름이라 이 계약을 확인하지 않는다(지적 16). fixture `python_skip_dirs` 를 더했다. 컨텍스트 이름이 `node_modules` 일 때 그 폴더는 검사하고(A08 1건), 그 아래의 `node_modules` 와 점 폴더는 건너뛴다. Python 판이 이 fixture 를 통과한다(실측).
- 깨진 설정 파일을 고칠 수 있게 하는 예외가 빠져 있었다(지적 17). 행을 더했다. `GeneratedPatterns::Unreadable` 이 이 계약을 싣는다(4.5절).

## 11. 단계별 전환 계획

각 단계는 완료 조건을 실행으로 확인한 뒤에 다음으로 간다. 훅은 어느 시점에나 한 판만 쓴다. 3단계 전까지는 Python 판, 3단계부터는 Rust 판이다. `expect.toml` 은 전 단계에서 하나이고 고치지 않는다.

### 0단계. 시제품과 뼈대(이번 작업, 끝남)

- 한 일. 파서 후보 비교와 결함 수정, 재측정. 이 문서. crate 뼈대와 `archcheck.toml`. fixture `python_skip_dirs`.
- 완료 조건(확인함). Python 검사기가 뼈대에서 위반 0건을 낸다. 금지 의존을 넣으면 잡는다. `python3 -m unittest discover -s tests` 62개가 통과한다. `compare.py` 가 fixture 에서 Python 39개, TypeScript 29개 전부 같다고 낸다.

### 1단계. 구현(Python 판과 공존)

- 할 일. 세 컨텍스트를 완성한다. 순서는 `core-types`(규칙 표 생성, `Pattern`) → `core-platform`(테스트 먼저) → structure 의 domain → outbound(시제품을 옮기고 `spike/` 를 지운다) → application, inbound, infrastructure → guard → scaffold → `app` 이다. `new-service` 는 이 단계에 든다(사용자 결정 4). Python 판과 훅, 스킬은 건드리지 않는다. CI 에 `cargo test`, `cargo clippy` 를 macOS, Linux, Windows 러너로 더한다.
- 완료 조건.
  - `cargo test` 가 23개 fixture 의 `expect.toml` 을 읽어 전부 통과한다. 예외 항목이 없다.
  - `tests/test_hooks.py` 와 `tests/test_new_service.py` 의 시나리오마다 대응하는 Rust 테스트가 있고 통과한다. 대응표를 PR 에 싣는다.
  - Node 가 없는 PATH 에서 TypeScript fixture 의 위반을 잡는 테스트가 통과한다.
  - 6절의 lint 가 deny 로 켜진 채 경고가 없다.
  - 레포 최상위에서 `bcode check` 와 `python3 archcheck/archcheck.py` 가 둘 다 위반 0건이다.
  - 7.5절의 두 가지를 따로 확인한다. 괄호 200,000겹 파일에 `bcode check` 가 A12 를 내고 1 로 끝난다(정상 거절). `not` 백만 겹 파일에 죽지 않는다.
  - 기존 `python3 -m unittest discover -s tests` 가 그대로 통과한다.

### 2단계. 동등성

- 할 일. `parity/diff_cli.py` 와 `parity/expected_diffs.toml` 을 9절대로 만든다. CI 에서 macOS 와 Linux 로 돌린다. 팀 서비스 레포에서 4층 비교를 한다.
- 완료 조건.
  - fixture 와 훅 시나리오에서 `expected_diffs.toml` 밖의 차이가 0건이고 쓰이지 않은 예외도 0건이다. macOS 와 Linux 둘 다에서다.
  - 비교한 시나리오 수가 CI 에 적은 하한 이상이다.
  - `expected_diffs.toml` 의 모든 항목이 9.3절의 분류 중 하나이고 사용자가 승인했다.
  - 팀 서비스 레포(백엔드, ML, 웹, iOS, Android 각 하나 이상)에서 두 판의 기록이 같거나, 다른 기록이 전부 승인된 예외다.
  - 표준 라이브러리 말뭉치에서 `compare.py --min-files 1900` 의 결과가 7.2절 표와 같다.

### 3단계. 배포와 훅 교체

- 할 일. `release.yml`, `scripts/verify_release.sh`, `scripts/dev_plugin.sh`, 선택 스크립트를 만든다. `hooks/hooks.json` 의 다섯 명령을 exec form 으로 바꾸고 matcher 에 `PowerShell` 을 더한다. `templates/arch.yml` 과 `.github/workflows/arch.yml` 을 8.6절대로 바꾼다. `skills/new-service/SKILL.md` 가 `bcode new-service` 를 부르게 하고, `skills/arch/SKILL.md`, `templates/CLAUDE.md`, `scripts/new_service.py` 가 만드는 안내의 `python3 .../archcheck.py` 를 `bcode check` 로 바꾼다. `rules.toml` 의 A12 고치는 법("typescript 버전을 올린다")을 "bcode 를 올린다"로 바꾼다. Python 판 소스와 테스트는 남겨 2단계 비교를 CI 에서 계속 돌린다.
- 완료 조건.
  - 시험판 `src-v0.3.0-rc.1` 에서 `release.yml` 이 다섯 대상을 빌드하고 `verify_release.sh` 가 통과한다.
  - Python 과 Node 가 없는 macOS, Linux 장비(또는 컨테이너)에 시험판을 새로 설치하고 세션을 열면 `.env` 읽기가 A10 으로 막히고, 위반을 만드는 편집이 PostToolUse 에서 알려진다. 네트워크를 끊어도 같다.
  - Windows 장비 둘(Git for Windows 있음, 없음)에서 같은 확인을 한다. exec form 이 `bcode.exe` 를 실행하는지 여기서 정해지고, 안 되면 8.3절의 둘째 방식으로 바꿔 다시 확인한다.
  - `bin/` 의 바이너리 하나를 다른 파일로 바꾸면 `verify_release.sh` 가 실패한다.
  - 서비스 레포 하나의 CI 가 새 `arch.yml` 로 통과하고, 위반을 넣은 브랜치에서 실패한다.
  - 새 `new-service` 스킬로 만든 레포가 `bcode check` 를 통과한다.
  - 팀원 한 명 이상이 시험판을 한 주 쓴다.

### 4단계. Python 삭제

- 할 일. `archcheck/archcheck.py`, `hooks/*.py`, `scripts/new_service.py`, `package.json`, `package-lock.json`, `tests/test_archcheck.py`, `tests/test_hooks.py`, `tests/test_new_service.py`, `parity/` 를 지운다. `README.md`, `docs/harness/index.md`, `docs/harness/install.md`, `docs/methodology/05-ai-harness.md` 의 설치 조건과 명령을 고친다. `test.yml` 에서 Node 준비 단계를 뺀다(`sync_book` 테스트 때문에 Python 은 남는다).
- 완료 조건.
  - 2단계의 비교가 삭제 직전 커밋에서 통과했다.
  - `grep -rn "archcheck.py\|new_service.py\|npm ci" .` 가 `book/`, `docs/` 의 과거 서술과 이 문서 밖에서 0건이다.
  - `tests/test_sync_book.py` 가 `archcheck.py` 를 예시 파일로 쓰는 세 곳을 다른 파일로 바꾼 뒤 통과한다.
  - 설치 문서의 준비물에 Python 과 Node 가 없다.

### 5단계. v0.3.0

- 할 일. `plugin.json` 의 버전을 올리고 0.2.x 에서 올라오는 절차를 설치 문서에 적는다. `src-v0.3.0` 을 붙인다.
- 완료 조건.
  - 0.2.x 가 깔린 장비에서 문서의 절차만 따라 0.3.0 으로 올라가고 3단계의 설치 확인이 다시 통과한다.
  - `verify_release.sh v0.3.0` 이 통과한다.
  - 서비스 레포의 CI 가 `v0.3.0` 을 가리킨 채 통과한다.

## 12. 남은 위험과 열린 결정

### 열린 결정

1. **Windows 에서 exec form 이 `bin/bcode.exe` 를 찾는가(8.3절).** 미확인이다. Windows 장비에서 10분이면 정해진다. 안 되면 둘째 방식으로 간다. 3단계 전에 먼저 해 보는 것을 권한다. 설계의 가장 큰 미확인 항목이다.
2. **바이너리를 배포 태그의 git 트리에 넣을 것인가, `archive` 소스로 낼 것인가(8.4절).** 권고는 배포 태그다. 서비스 CI 가 checkout 만으로 바이너리를 얻고, 지금의 설치 명령과 태그 이름이 그대로다. 저장소가 릴리스마다 커지는 것이 비용이다.
3. **`bin/` 이라는 이름(8.6절).** Bash 도구의 PATH 에 드는 대신 claude.ai 와 Cowork 에는 설치되지 않는다. 권고는 `bin/` 이다.
4. **프로세스 분리(7.5절).** 구문 해석을 자식 프로세스에서 돌리면 스택 넘침과 오래 걸리는 입력을 그 파일의 A12 로 바꿀 수 있다. 권고는 하지 않는 것이다. 괄호 한도와 1 GiB 스택으로 재 본 입력은 모두 버티고, 남는 경우는 수 MB 짜리 일부러 만든 파일이며 CI 가 막는다. 1단계에서 실제 코드로 죽는 입력을 찾으면 다시 정한다.
5. **JSDoc 전용 표기(7.4절).** `?T`, `T=` 같은 표기가 든 타입 식은 괄호 짝만 본다. 정규화해서 문법까지 볼지 정한다. 권고는 4층 비교에서 그런 파일이 실제로 나올 때 하는 것이다.
6. **Python 표준 라이브러리 표를 직접 만들 것인가, `ruff_python_stdlib` 를 쓸 것인가.** 권고는 직접 만드는 것이다. 지금 동작과 같은 표를 만들 수 있고 내부 crate 의존이 늘지 않는다.
7. **Windows ARM64 전용 바이너리.** 권고는 x64 하나로 시작하는 것이다.
8. **명령줄 인자 crate.** 권고는 `lexopt`(의존 없음)다. `clap` 은 도움말이 좋지만 바이너리가 커진다.

초판의 열린 결정 가운데 사용자가 정한 것(JSDoc A12, `python` 엄격, `new-service`, Windows)과 이 문서가 정한 것(깨진 상위 `Cargo.toml` 은 A12, 파일시스템 오류 변화는 1단계부터 넣음)은 목록에서 뺐다.

### 위험

- **ruff 는 내부 crate 다.** API 가 예고 없이 바뀐다. 버전을 고정하고, 올리는 주기는 새 Python 문법이 필요할 때로 한정한다.
- **oxc 는 0.x 다.** 파서 타입을 outbound 밖으로 내보내지 않는다.
- **CPython 만 거절하는 입력(7.2절).** 둘을 찾아 맞췄지만 범위를 모른다.
- **TypeScript 차이는 임시 사례 56개로 찾았다.** 실제 코드에서 더 나올 수 있다. 4층 비교가 본다.
- **경로 풀기를 직접 쓴다(4.2절).** 지난 리뷰의 결함이 몰린 곳이고 Windows 가 더해졌다. 테스트를 먼저 옮기고 세 운영체제 러너에서 돌린다.
- **파일시스템 오류가 실패가 된다(6절).** 정상 환경에서 새 실패가 나올 수 있다. 2단계에서 팀 장비로 확인한다.
- **Windows 는 한 번도 실행하지 않았다.** 이 문서의 Windows 내용은 문서 인용과 추정이다. 훅 실행, 경로, PowerShell 명령의 보호 판정이 모두 3단계의 시험에 걸려 있다.
- **musl 정적 빌드와 다섯 대상의 교차 빌드를 해 보지 않았다.**
- **crate 18개의 빌드 시간.** 뼈대의 `cargo check` 는 1.7초다(실측. 코드가 없다). 구현 뒤의 시간은 재지 않았다.
- **뼈대의 빈 crate 는 "쓰지 않는 의존" 경고를 낸다.** 코드가 들어가면 없어진다.
- **CI 의 Rust 단계는 이 장비에서 돌려 보지 못했다.** `test.yml` 에 더한 `cargo check` 가 GitHub 러너에서 도는지는 첫 실행에서 확인한다.

## 부록 A. 독립 리뷰 지적 23건 처리

23건을 모두 받아들였다. 기각은 없다. 11건은 이번에 시제품 코드나 fixture 로 고쳤고(1, 4, 9, 10, 11, 12, 13, 14, 16, 18, 23), 12건은 설계와 문서를 바꿨다(2, 3, 5, 6, 7, 8, 15, 17, 19, 20, 21, 22). 받아들였지만 다 닫지 못한 것은 "남은 것"에 적었다.

| 번호 | 심각도 | 지적 | 처리 | 남은 것 |
|---|---|---|---|---|
| 1 | 높음 | JSDoc `@import` 에서 파일 이름의 `from`, 여러 줄을 놓침 | 코드 수정. 낱말 단위로 읽는 JSDoc 파서로 바꿈(7.4절). 임시 사례 01, 02, 15 일치 | 없음 |
| 2 | 높음 | `BCODE_BIN` 이 해시 검증과 guard 를 우회 | 설계 수정. 변수를 없애고 환경 변수와 PATH 로 실행 파일을 정하는 길을 두지 않음(8.5절) | 없음 |
| 3 | 높음 | 파일시스템 오류를 부재로 다루는 경로 | 설계 수정. `Presence` 와 `FsError` 로 가르고 자리 19곳을 표로 정함(4.2절, 6절). `on_disk`, `file_ends` 가 `Result` 를 돌려줌 | 구현은 1단계 |
| 4 | 높음 | 비교기가 빈 말뭉치를 성공으로 침 | 코드 수정. 없는 폴더, 빈 말뭉치, 읽지 못한 폴더는 종료 코드 2. `--min-files`(7.1절) | 없음 |
| 5 | 높음 | 파일과 이유만으로 허용하는 예외 | 설계 수정. 시나리오, 방향, 규칙, 파일, 줄 단위 예외. 쓰이지 않은 예외도 실패. 종료 코드 차이는 기록 차이로 설명돼야 함(9.3절) | 구현은 2단계 |
| 6 | 높음 | 바이너리 해시와 리뷰한 소스의 대응 | 설계 수정. 소스 태그에서만 빌드, 빌드 출처 증명, 바이너리에 커밋과 규칙 해시를 담음, 대응을 확인하는 스크립트(8.4절) | macOS, Windows 의 재현 빌드는 미확인 |
| 7 | 높음 | 종료 코드를 2 로 바꿔도 편집은 남음. 큰 스택이면 200,000겹이 2 로 끝난다는 조건도 깨짐 | 설계 수정과 실측. 종료 코드 변환을 버림. 괄호 한도로 A12, 1 GiB 스택, 패닉은 A12. 정상 거절과 죽음을 따로 확인(7.5절, 11절 1단계) | 1 GiB 를 넘기는 입력은 죽는다. 프로세스 분리는 열린 결정 4 |
| 8 | 높음 | 서비스 CI 와 손으로 쓰는 CLI 의 실행 경로 | 설계 수정. 네 가지 실행 경로를 정함(8.6절) | Windows PowerShell 도구의 PATH 는 미확인 |
| 9 | 중간 | 대상 버전을 줘도 CPython 이 거절하는 입력을 ruff 가 통과 | 코드 수정(없는 future 기능, NUL 문자)과 서술 수정. "항상 더 엄격하다"는 주장을 뺌(7.2절) | 같은 종류가 더 있을 수 있다 |
| 10 | 중간 | rustpython 의 import 누락은 시제품 방문자의 결함 | 코드 수정. `visit_match_case` 를 직접 돎. 차이 0. 탈락 사유에서 뺌(7.2절) | 없음 |
| 11 | 중간 | 양쪽이 못 읽은 파일을 일치로 셈 | 코드 수정. 따로 세고 "구문을 해석해 비교한 파일" 수를 냄. 2,054 중 3개 | 없음 |
| 12 | 중간 | `require` 판정이 기준보다 넓음 | 코드 수정. 호출 대상이 바로 식별자일 때만(7.3절) | 없음 |
| 13 | 중간 | U+2028, U+2029 를 줄 끝으로 세지 않음 | 코드 수정. 언어별 줄 끝 규칙을 가진 줄 표 | 없음 |
| 14 | 중간 | 줄 번호 계산이 제곱 시간 | 코드 수정. 줄 표와 이분 탐색. 16,000줄 0.007초 | 없음 |
| 15 | 중간 | 파서 반환 타입에 빈 catch 를 실을 자리가 없음 | 설계 수정. `SourceFacts { imports, empty_catches }`(4.3절) | 없음 |
| 16 | 중간 | 검사 제외 폴더 계약을 인용한 fixture 가 확인하지 않음 | fixture `python_skip_dirs` 추가, 표 수정(10절) | `__pycache__`, `site-packages` 는 이 fixture 에 없다. 컨텍스트 이름이 될 수 없는 이름이다 |
| 17 | 중간 | 깨진 설정을 고칠 수 있게 하는 A09 예외가 표에 없음 | 표에 행 추가, `GeneratedPatterns::Unreadable` 로 타입에 실음(4.5절, 10절) | 없음 |
| 18 | 중간 | `badjsdoc.jsx` 삭제 권고와 Python 테스트 무변경이 충돌 | 사용자 결정 3으로 해소. 기대값을 지우지 않고 JSDoc 파서로 맞춤. fixture 29개 일치 | 없음 |
| 19 | 중간 | 기존 CLI 테스트를 명령만 바꿔 Rust 에 쓸 수 없음 | 설계 수정. 그 테스트는 Python 전용, Rust 에는 Node 없이 위반을 잡는 테스트(9.2절, 11절) | 없음 |
| 20 | 중간 | stdout 을 비교하지 않음 | 설계 수정. 종료 코드, stdout, stderr 셋을 비교(9.2절) | 없음 |
| 21 | 중간 | `new_service.py` 이전이 선택인 채 필수 모듈을 삭제 | 사용자 결정 4와 계획 수정. 1단계에 구현, 3단계에 스킬 교체, 4단계에 삭제(11절) | 없음 |
| 22 | 낮음 | 상위 `Cargo.toml` 읽기 오류의 기존 동작 서술이 틀림 | 문서 정정. 지금도 A12 이고 Rust 판도 A12(6절) | 없음 |
| 23 | 낮음 | ruff 파서가 crates.io 에 없다는 근거가 틀림 | 확인하고 시제품을 crates.io 0.0.25 로 바꿔 다시 잼. 숫자 같음(7.2절) | 없음 |

## 부록 B. 다시 재는 법

```sh
# 자기 검사
python3 archcheck/archcheck.py
python3 -m unittest discover -s tests

# 파서 비교
cd spike/bcode
cargo build --release --all-features
python3 parity/compare.py --parsers ruff,rustpython,treesitter
STD=$(python3 -c "import sysconfig;print(sysconfig.get_paths()['stdlib'])")
python3 parity/compare.py --parsers ruff,rustpython,treesitter --py-corpus "$STD" --min-files 1900
python3 parity/compare.py --parsers ruff --py-corpus "$STD" --python 3.9 --python 3.11 --python 3.13
python3 parity/compare.py --ts-corpus ../../node_modules/typescript/lib --min-files 100
python3 parity/compare.py --py-corpus 없는폴더          # 종료 코드 2
./parity/measure_build.sh

# 깊은 입력. 명령 앞에 스택과 한도를 준다
echo '["깊은파일.ts"]' | target/release/bcode --stack-mb 1024 --max-depth 1000 probe-ts
```

임시 사례(TypeScript 56개, Python 5개)와 깊은 입력을 만드는 스크립트는 작업용 임시 폴더에 있었고 커밋하지 않았다. 1단계에서 outbound 의 테스트 자료로 다시 만든다.
