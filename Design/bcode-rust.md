# bcode 를 Rust 실행 파일 하나로 옮기는 설계

작성일 2026-12-21. 대상 브랜치 `rust-spike`. 이전 초안(`.audit/rust-port-design.md`, 커밋하지 않은 파일)을 독립 리뷰 지적 23건과 사용자가 새로 정한 다섯 가지에 맞춰 고쳐 쓴 문서다. 같은 날 2차 독립 리뷰의 지적 18건을 반영해 다시 고쳤고(부록 C), 1단계의 앞부분(core 와 structure, `bcode check`)을 구현하며 실제 코드와 다르던 서술을 코드에 맞췄다. 3차(core 와 structure, 13건)와 4차(guard, scaffold, 훅, 동등성 비교, CI, 19건) 독립 리뷰의 지적을 처리한 내용은 부록 D 와 부록 E 에 있다.

이 문서는 `Docs/` 밖에 둔다. `Book/sync_book.py` 는 `Docs/` 아래의 모든 문서 파일을 공개 전자책 레포로 내보내고, mkdocs 는 nav 에 없는 파일도 사이트로 만든다. 설계 문서는 전자책의 내용이 아니므로 `Design/` 에 둔다.

숫자는 모두 한 장비(Apple M4 10코어, macOS, rustc 1.100.1, CPython 3.15.0, Node 24.6.0, typescript 6.0.3)에서 잰 값이다. 문장 끝에 (실측), (문서 확인), (추정), (미확인)을 붙여 근거의 종류를 가른다. Windows 와 Linux 에서는 아무것도 실행하지 않았다.

## 1. 목표와 범위

bcode 는 팀의 모든 서비스가 같은 클린 아키텍처를 쓰게 강제하는 Claude Code 플러그인이다. 지금은 Python 검사기(`archcheck/archcheck.py`), Python 훅(`hooks/*.py`), 새 서비스 스크립트(`scripts/new_service.py`)로 되어 있다. 이 셋을 Rust 실행 파일 `bcode` 하나로 옮긴다. 이유는 세 가지다.

1. 설치 조건을 줄인다. 지금은 Python 3.11 이상이 필요하고 TypeScript 검사에는 Node.js 와 `typescript` 패키지가 더 필요하다. Rust 판에서는 Python 이 필요 없다. TypeScript, JavaScript 서비스는 Rust 판에서도 Node.js 와 `typescript` 패키지가 필요하다(사용자 결정 6. 그런 서비스에는 둘이 이미 있다).
2. 파일시스템 오류를 `Result` 로 강제 처리한다. 지난 리뷰에서 `os.walk`, `rglob`, `is_dir` 가 오류를 "없음"으로 바꾼 결함이 반복됐다.
3. 팀 백엔드 언어(Rust)와 맞춘다.

사용자가 정한 것은 다음 여섯 가지이고, 이 문서는 전부 확정으로 다룬다.

| 번호 | 결정 | 이 문서에서 다루는 곳 |
|---|---|---|
| 1 | bcode 레포 자체를 blueprint 구조로 짓는다. bcode 가 bcode 를 검사한다 | 2절, 3절 |
| 2 | Windows 를 포함해 Claude Code 가 도는 모든 곳에서 돈다 | 8절 |
| 3 | JSDoc 타입 문법 오류를 지금처럼 잡는다. `badjsdoc.jsx` 는 계약이다. 결정 6 뒤로는 TypeScript 컴파일러가 잡는다 | 7.3절 |
| 4 | `scripts/new_service.py` 를 `bcode new-service` 로 옮긴다 | 3절(scaffold), 11절 |
| 5 | `python = "3.x"` 는 ruff 의 대상 버전으로 엄격하게 본다 | 7.2절, 9.3절 |
| 6 | (2026-12-22) TypeScript, JavaScript 파일은 Rust 판도 Python 판과 똑같이 `node` 와 프로젝트(또는 blueprint)의 `typescript` 패키지로 읽는다. "JSDoc 은 직접 검사기로 유지"를 대체한다 | 7.3절 |

전자책 동기화 `Book/sync_book.py` 와 `docs_hooks.py` 는 레포 관리 도구이므로 Python 으로 남긴다. 사용자 장비에서 도는 코드가 아니다.

0단계에서 한 일은 설계, crate 뼈대, 파서 시제품의 결함 수정과 재측정이다. 1단계의 구현은 끝났다. 세 컨텍스트와 `bcode check`, `bcode hook`, `bcode new-service`, `bcode version` 이 있다(11절). 2단계의 비교기(`Parity/diff_cli.py`)도 있고 fixture 와 훅 시나리오에서 통과한다. 팀 서비스 레포에서 하는 4층 비교와 예외의 사용자 승인이 남았다. 플러그인이 부르는 훅(`hooks/hooks.json`)과 서비스 CI 의 검사는 3단계에서 실행 파일로 바꿨다.

## 2. 레포 폴더 배치

```text
blueprint/
├── Cargo.toml                 workspace. 내부 crate 의 path, 공통 lint, release 프로필
├── Cargo.lock
├── rust-toolchain.toml        rustc 버전 고정(빌드 재현용)
├── clippy.toml                6절의 deny lint 를 테스트 코드에서는 푼다
├── archcheck.toml             bcode 가 bcode 를 검사하는 설정. 소스 루트는 crates/
├── crates/                    소스 루트(lang = "rust"). 1편 8.1절의 src/ 에 해당한다
│   ├── core/                  계층에 속하지 않는 공통 코드. crate 두 개를 나란히 둔다
│   │   ├── types/             crate core-types. I/O 없는 기본 타입. 모든 계층이 쓴다
│   │   │   ├── Cargo.toml
│   │   │   ├── build.rs       rules/rules.toml 에서 규칙 표를 생성
│   │   │   └── src/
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
│   ├── docs/                  컨텍스트. 코드에서 문서를 만들고 커밋된 문서와 견준다. 같은 다섯 crate
│   ├── update/                컨텍스트. 새 버전 알림. 같은 다섯 crate
│   └── app/                   crate bcode. 실행 파일. 여러 컨텍스트를 잇는 조립
│       ├── Cargo.toml
│       ├── src/main.rs
│       └── tests/             실행 파일을 띄워 종료 코드와 출력을 확인하는 통합 테스트
├── libraries/                 서비스의 빌드에서 bin/bcode 를 부르는 Vite 플러그인과 build.rs 용 crate. 규칙이 없어 소스 루트 밖에 둔다
├── rules/rules.toml           규칙 원천. 스킬과 문서가 읽고, core-types 가 빌드 때 포함한다
├── tests/fixtures/            계약. Python 판과 Rust 판이 같은 expect.toml 을 읽는다
├── tests/*.py                 Python 판 테스트(4단계에서 대응하는 Rust 테스트가 생긴 뒤 지운다)
├── archcheck/, hooks/*.py     Python 판(4단계에서 지운다)
├── hooks/hooks.json           훅 등록(3단계에서 실행 파일을 가리키게 바꾼다)
├── scripts/gen_python_stdlib.py   structure-domain 의 Python 표준 라이브러리 이름 표를 만든다
├── scripts/new_service.py     4단계에서 지운다(bcode new-service 가 대신한다)
├── skills/, agents/, templates/, .claude-plugin/     플러그인 내용
├── Parity/                    두 판을 비교하는 도구와 승인된 차이 목록(4단계에서 지운다)
│   ├── compare.py             1층. Python 구문 읽기 비교. outbound 의 예제 실행 파일 probe 를 부른다
│   ├── stdlib_expected.toml   표준 라이브러리 말뭉치의 승인된 판정 표(7.2절)
│   ├── diff_cli.py            3층. CLI 와 훅의 출력 비교(9절)
│   ├── expected_diffs.toml    두 판의 의도된 차이(9.3절)
│   └── fuzz_guard.py          guard 의 무작위 비교
├── Docs/, mkdocs.yml, docs_hooks.py   전자책 원고와 사이트 설정
├── Book/                      전자책 레포(ghingtae/blueprint-book)로 내보내기
│   ├── sync_book.py           내보내기 도구. Python 으로 남는다
│   └── README.md, gitignore, pages.yml   책 레포에 그대로 들어가는 파일
└── Design/                    설계 문서
    ├── bcode-rust.md          이 문서
    └── test-mapping.md        Python 판 테스트와 Rust 테스트의 대응표
```

폴더 이름은 1편 8.5절의 폴더 이름 규칙을 따른다. 빌드와 실행에 들어가는 폴더는 소문자다. `crates/`, `rules/`(빌드 때 실행 파일에 넣는다), `templates/`(실행 파일에 넣는다), `tests/`, `archcheck/`(훅이 실행하는 Python 판), `scripts/`(이름 표 생성기와 Python 판 `new_service.py`)가 그렇다. 지워도 빌드와 실행에 영향이 없는 폴더는 대문자로 시작한다. `Docs/`, `Book/`, `Design/`, `Parity/` 가 그렇다. `Docs/methodology/Figures/` 처럼 원고 안의 폴더도 같다. `Docs/assets/` 는 소문자로 둔다. Material 테마가 사이트의 `assets/` 에 자기 파일(`javascripts/`, `stylesheets/`, `images/`)을 쓰고, 원고의 `assets/logo.png` 도 같은 폴더에 들어간다. 원고 쪽을 `Assets/` 로 바꾸면 사이트에 대소문자만 다른 두 폴더가 생긴다. 도구가 이름을 정한 폴더는 도구를 따른다. Claude Code 플러그인의 `skills/`, `agents/`, `hooks/`, `.claude-plugin/`, GitHub 의 `.github/`, cargo 의 `target/`, npm 의 `node_modules/` 가 그렇다.

배포되는 플러그인 트리에는 이 밖에 `bin/` 이 더해진다(8.3절). `bin/` 은 CI 가 만들고 소스 브랜치에는 커밋하지 않는다.

소스 루트 이름을 `crates/` 로 정한 이유는 두 가지다. 첫째, 방법론이 정하는 것은 루트 아래의 틀이고 루트 이름은 `archcheck.toml` 의 `path` 로 서비스가 정한다(Kotlin 은 `app/src/main/java/...`, fixture 는 `contexts`). 둘째, Rust crate 는 저마다 `src/` 를 가지므로 루트를 `src/` 로 두면 `src/core/src/lib.rs` 처럼 `src` 가 두 번 나온다. 초판 시제품은 `crates/bcode` 에서 `spike/bcode` 로 옮겼다가(`crates/` 아래에 컨텍스트가 아닌 폴더가 있으면 A02 위반이다), 1단계에서 구문 읽기를 `crates/structure/adapter/outbound` 로 옮기고 지웠다. 파서 후보 셋을 견주던 코드(rustpython, tree-sitter)는 옮기지 않았다. 7절의 비교 수치는 그 시제품으로 잰 기록이다. 2단계가 쓰는 비교기는 `Parity/compare.py` 로 옮겨 새 구현을 부르게 했다(7.1절).

## 3. 컨텍스트와 crate

### 3.1 컨텍스트

| 자리 | 하는 일 | 지금의 코드 |
|---|---|---|
| `structure` | 파일 자리와 의존 방향 검사. 명령 `check`, 훅 `post-edit`, `post-bash`, `session-start`, `prompt` | `archcheck.py`, `post_edit.py`, `post_bash.py`, `session_start.py`, `prompt.py` |
| `guard` | 도구 호출 전에 보호 파일(A10)과 생성 파일(A09)을 판정하고 구조 설정(A13)은 사람에게 묻는다. 훅 `guard`, `merge-gate`(PR 병합을 사람에게 묻는다). 명령 `review-verdict`(리뷰 보고서의 판정) | `guard.py`, `merge_gate.py`, `evidence.sh` 의 `passed()` |
| `scaffold` | 새 서비스 레포의 설정, 안내 문서, CI 파일을 만든다. 명령 `new-service` | `scripts/new_service.py` |
| `docs` | 구조 문서와 API 문서를 만들고, 커밋된 문서가 코드와 같은지 본다. 명령 `docs` | `scripts/docs.py` |
| `update` | 새 버전 알림. 훅 `update-notice`(받아 둔 답만 읽는다), `update-refresh`(하루에 한 번 curl 로 묻는다). 플러그인 폴더는 실행 파일이 놓인 `bin/` 의 위다 | `update_notice.py` |
| `core` | 규칙 번호와 문구, 위반, 언어, 컨텍스트 이름, 경로 조각, 패턴 일치. I/O 없음 | `Violation`, `load_rules`, `glob_match`, `format_violation` |
| `core/platform` | 디스크 표기 경로, 심볼릭 링크 양 끝, `archcheck.toml` 찾기, 글 읽기 | `on_disk`, `on_disk_file`, `file_ends`, `disk_name`, `find_config` |
| `app` | 실행 파일. 명령을 컨텍스트에 잇고, scaffold 의 포트를 structure 의 유스케이스에 잇는다 | `main()` 들 |

초안과 달라진 점과 이유는 이렇다.

- **`session-start` 훅을 structure 에 둔다.** 초안에는 자리가 없었다. 이 훅이 하는 일은 "이 레포는 구조 검사 대상이다"를 알리는 것이고 판단 기준이 `archcheck.toml` 의 존재다. 보호 판정(guard)의 일이 아니다. 훅이라는 전달 방식으로 컨텍스트를 나누지 않는다.
- **`archcheck.toml` 을 읽는 코드가 두 군데다.** structure 는 설정 전체를 검증해 읽는다. guard 는 `generated` 키 하나만, 나머지가 틀려도 읽는다(깨진 설정에서도 생성 파일을 막아야 하고, 깨진 설정 파일 자신은 고칠 수 있어야 한다). 요구가 다르므로 guard 의 outbound 에 `generated` 만 읽는 작은 읽기를 따로 둔다. 지금 `guard.py` 가 `tomllib` 을 직접 부르는 것과 같다. 컨텍스트끼리 import 하지 않는다(A04).
- **scaffold 는 structure 를 포트로만 안다.** `new_service.py` 는 `archcheck` 를 import 해 "만들 설정이 규칙에 맞는가"와 "만든 뒤 검사가 통과하는가"를 확인한다. Rust 판에서는 scaffold 의 application 에 포트 둘을 두고, `app` 이 structure 의 유스케이스로 구현해 꽂는다. A04 의 고치는 법이 정한 방식이다.
- **docs 도 structure 를 포트로만 안다(2026-12-24).** 설정 읽기와 "이 파일이 소스인가"의 판정은 structure 에 있다. docs 의 application 에 `LayoutPort` 를 두고 `app` 이 잇는다.
- **Kotlin, Swift 읽기도 outbound 에 둔다.** 초안은 outbound 의 예로 파서 crate 를 쓰는 언어만 들었다. 줄 기반 판정은 정규식 crate 가 필요하고 domain 은 외부 crate 를 쓸 수 없다(A08). 다섯 언어의 "글에서 import 를 뽑는 일"을 모두 outbound 에 두고, "그 import 가 어느 자리를 가리키는가"는 domain 에 둔다. 파서가 문법을 알고 domain 이 뜻을 안다.
- **경로 타입을 둘로 가른다.** 디스크를 만져야 만들 수 있는 타입(`DiskDir` 등)은 `core/platform` 에, 글자만으로 되는 타입(`Segments`, `ReportPath`)은 `core` 에 둔다. domain 은 `core/platform` 을 쓸 수 없으므로(A03) domain 의 함수는 디스크 표기 경로 타입을 받거나 돌려줄 수 없다. 이것이 강제되는 범위는 거기까지다. 3.2절에 강제되는 것과 되지 않는 것을 갈라 적었다.
- **규칙 표를 core 에 둔다.** 세 컨텍스트가 모두 위반 문구를 낸다. `rules/rules.toml` 을 `core-types` 의 `build.rs` 가 읽어 `RuleId` 마다 문구를 돌려주는 `match` 를 생성한다. 규칙에 문구가 빠지면 컴파일이 안 된다. `domain_allowed` 와 `protected.paths` 도 같은 파일에 있으므로 같은 생성 결과의 상수로 내놓는다(`Lang::domain_allowed()`, `PROTECTED_PATHS`). 다섯 언어 가운데 하나라도 허용 목록이 빠지면 빌드가 실패한다.

### 3.2 crate 목록과 의존

내부 의존은 뼈대에 이미 적었고 Python 검사기가 통과시킨다(3.4절). 외부 의존은 구현하며 실제로 쓰는 것만 적었다. 28개 crate 가 전부 구현됐다.

| crate | 자리 | 내부 의존 | 외부 의존 |
|---|---|---|---|
| `core-types` | `crates/core/types` | 없음 | 없음. 빌드 의존으로 `toml`, `sha2`(`rules.toml` 의 해시) |
| `core-platform` | `crates/core/platform` | core-types | `unicode-normalization`, `caseless`, `thiserror`. Windows 에서만 `winapi-util`(파일의 신원. 부록 AB 3번). 테스트에만 `serde`, `serde_json`(`ntpath` 기록을 읽는다) (구현됨) |
| `structure-domain` | `crates/structure/domain` | core-types | 없음 (구현됨) |
| `structure-application` | `crates/structure/application` | core-types, core-platform, structure-domain | `thiserror` (구현됨) |
| `structure-inbound` | `crates/structure/adapter/inbound` | core-types, core-platform, structure-domain, structure-application | `lexopt`, `serde_json`(훅 이벤트) |
| `structure-outbound` | `crates/structure/adapter/outbound` | 같음 | `ruff_python_parser`, `ruff_python_ast`, `ruff_text_size`, `toml`, `regex`, `serde`, `serde_json` (구현됨). 파서 셋은 `=` 로 버전을 고정했다. TypeScript 는 crate 가 아니라 `node` 와 `typescript` 패키지로 읽는다(7.3절). oxc crate 여덟 개는 2026-12-22 에 뺐다 |
| `structure-infrastructure` | `crates/structure/infrastructure` | 위 넷과 inbound, outbound | 없음 (구현됨) |
| `guard-domain` | `crates/guard/domain` | core-types | 없음 |
| `guard-application` | `crates/guard/application` | core-types, core-platform, guard-domain | 없음 |
| `guard-inbound` | `crates/guard/adapter/inbound` | core-types, core-platform, guard-domain, guard-application | `serde_json` |
| `guard-outbound` | `crates/guard/adapter/outbound` | 같음 | `toml`, `regex`(Python 의 `\w` 판정), `serde_json`(리뷰 보고서) |
| `guard-infrastructure` | `crates/guard/infrastructure` | 위 넷과 inbound, outbound | 없음 |
| `scaffold-domain` | `crates/scaffold/domain` | core-types | 없음 |
| `scaffold-application` | `crates/scaffold/application` | core-types, core-platform, scaffold-domain | `thiserror` |
| `scaffold-inbound` | `crates/scaffold/adapter/inbound` | core-types, core-platform, scaffold-domain, scaffold-application | `lexopt` |
| `scaffold-outbound` | `crates/scaffold/adapter/outbound` | 같음 | `serde_json`(`preserve_order`. 템플릿의 키 순서를 지킨다). 25차 리뷰 뒤 `libc`, `same-file`, `winapi-util` 은 쓰지 않는다(부록 Y 1번) |
| `scaffold-infrastructure` | `crates/scaffold/infrastructure` | 위 넷과 inbound, outbound | 없음 |
| `docs-domain` | `crates/docs/domain` | core-types | 없음 |
| `docs-application` | `crates/docs/application` | core-types, core-platform, docs-domain | `thiserror` |
| `docs-inbound` | `crates/docs/adapter/inbound` | core-platform, docs-application | 없음 |
| `docs-outbound` | `crates/docs/adapter/outbound` | core-platform, docs-domain, docs-application | `serde_json`(`preserve_order`, `arbitrary_precision`. 명세의 키 순서와 큰 정수를 지킨다), `regex`(유니코드 분류) |
| `docs-infrastructure` | `crates/docs/infrastructure` | core-platform, docs-application, docs-inbound, docs-outbound | 없음 |
| `update-domain` | `crates/update/domain` | 없음 | 없음 |
| `update-application` | `crates/update/application` | update-domain | 없음 |
| `update-inbound` | `crates/update/adapter/inbound` | update-domain, update-application | 없음 |
| `update-outbound` | `crates/update/adapter/outbound` | 같음 | `serde_json`(플러그인 manifest 와 받은 답) |
| `update-infrastructure` | `crates/update/infrastructure` | update-application, inbound, outbound | 없음 |
| `bcode` | `crates/app` | core-types, core-platform, structure-application, structure-infrastructure, guard-infrastructure, scaffold-application, scaffold-infrastructure, docs-application, docs-infrastructure, update-infrastructure | 없음 |

crate 이름은 방법론 9.1절의 `<컨텍스트>-<계층>` 을 따른다. core 의 crate 이름은 Rust 표준 라이브러리 `core` 와 겹치지 않게 `core-types` 로 했다(Swift 의 `CoreTypes`, `CorePlatform` 과 같은 이름이다).

의존 규칙이 지켜지는 방식은 두 겹이다. `Cargo.toml` 에 적지 않은 crate 는 `use` 할 수 없으므로 컴파일러가 막는다. `Cargo.toml` 에 금지된 crate 를 적으면 검사기가 막는다.

이 두 겹이 강제하는 것과 하지 않는 것을 가른다. 앞 판은 "domain 은 순수 함수"와 "domain 은 외부 crate 를 쓸 수 없다"가 강제된다고 적었는데 둘 다 실제보다 넓은 말이었다(2차 리뷰 17번).

| 규칙 | 강제되는가 | 무엇이 강제하나 |
|---|---|---|
| domain 이 `core-platform`, 다른 계층, 다른 컨텍스트의 crate 를 쓰지 않는다 | 강제된다 | 컴파일러(의존에 없으면 `use` 불가)와 검사기(A03, A04, A07) |
| domain 이 `rules.toml` 의 `domain_allowed.rust` 밖의 외부 crate 를 쓰지 않는다 | 강제된다 | 검사기(A08). 허용 목록은 `std`, `core`, `alloc`, `thiserror`, `rust_decimal`, `uuid`, `chrono` 다. "외부 crate 전면 금지"가 아니다 |
| domain 이 I/O 를 하지 않는다(`std::fs`, `std::net`, `std::process`, `std::env`) | **강제되지 않는다** | 표준 라이브러리는 어느 crate 에서나 쓸 수 있고 검사기는 `.rs` 의 본문을 읽지 않는다. `unsafe_code = "forbid"` 도 이것을 막지 않는다. 리뷰 규칙이다 |
| outbound 가 application 에서 포트만 쓴다(A06) | 강제되지 않는다 | crate 의존에는 기호 이름이 없다. 포트를 `structure_application::port` 모듈 하나에 모으고 outbound 는 그 모듈만 `use` 하는 것을 리뷰 규칙으로 둔다 |

bcode 의 다섯 domain crate 는 지금 `core-types` 말고는 의존이 없고 표준 라이브러리의 I/O 를 부르지 않는다(실측. `grep -rn "std::fs\|std::env\|std::net\|std::process" crates/*/domain/src` 가 0건이다). 이것은 지금의 상태이지 도구가 지키는 불변식이 아니다. 도구로 지키려면 domain crate 폴더에 `clippy.toml` 을 따로 두어 `disallowed-methods`, `disallowed-types` 로 I/O 모듈을 막는 방법이 있다. 열린 결정이다(12절).

crate 는 28개다. 866줄짜리 검사기에 비해 많다. 초판은 이 이유로 crate 하나를 권했다. 사용자가 "플러그인도 같은 구조로 맞춘다"로 정했으므로 그 비용을 받아들인다. 얻는 것은 bcode 가 자기 규칙의 첫 사용자가 되어, Rust 서비스가 겪을 불편을 먼저 겪는다는 점이다.

### 3.3 명령

```text
bcode check [--config PATH] [FILE...]         종료 코드 0, 1, 3. 지금의 archcheck.py 와 같다
bcode hook session-start|prompt|guard|post-edit|post-bash     stdin 으로 훅 이벤트 JSON
bcode hook merge-gate                         stdin 으로 훅 이벤트 JSON. 물을 때만 stdout 에 JSON 을 쓴다
bcode hook update-notice|update-refresh       새 버전 알림. 이벤트를 읽지 않는다
bcode review-verdict FILE                     통과한 리뷰 보고서면 0, 아니면 1, 쓰는 법이 틀리면 2
bcode new-service DIR --name ... --lang ...   지금의 new_service.py 와 같은 인자
bcode docs write|check                        종료 코드 0, 1, 2, 3. 지금의 docs.py 와 같다. 켜지 않은 레포의 check 는 0
bcode version [--json]                        버전, 빌드한 커밋, rules.toml 의 sha256, 대상
```

`app` 은 첫 낱말로 컨텍스트를 고르고 stdin 과 나머지 인자를 그 컨텍스트의 조립(infrastructure)에 넘긴다. 여섯 명령이 다 있다. 모르는 낱말과 모르는 훅 이름에는 쓰는 법을 쓰고 2 로 끝난다.

훅의 종료 코드는 다음과 같다.

| 훅 | 종료 코드 | 돌리지 못했을 때(읽지 못한 이벤트 등) |
|---|---|---|
| `guard` | 0, 2 | 문장을 쓰고 2 로 끝나 도구 호출을 막는다 |
| `session-start`, `post-edit`, `post-bash` | 0, 2 | "검사하지 못했다"를 Claude 에게 보이고 2 로 끝난다(Python 판은 추적 출력과 1 이었다) |
| `prompt` | 0, 1 | 1 로 끝난다. 이 이벤트에서 2 로 끝나면 사용자의 메시지가 지워진다 |
| `merge-gate` | 0 | `gh` 라는 글자가 있는 이벤트를 읽지 못하면 묻는다 |
| `update-notice`, `update-refresh` | 0 | 세션을 막지 않는다 |

`new-service` 는 `--org` 를 주지 않으면 `ghingtae`, `--harness-ref` 를 주지 않으면 `templates/arch.yml` 에 적힌 값을 쓴다(Python 판은 `--org` 가 필수였다). inbound 는 글자를 유스케이스 입력으로 옮기고, 결과를 stdout, stderr, 종료 코드로 옮긴다. 읽는 환경 변수는 8.5절에 있다.

### 3.4 bcode 가 bcode 를 검사한다

레포 최상위에 `archcheck.toml` 을 두었다.

```toml
contexts = ["structure", "guard", "scaffold", "docs", "update"]

[[root]]
path = "crates"
lang = "rust"
```

Python 검사기와 Rust 판이 둘 다 이 설정으로 레포를 검사한다. 결과는 둘 다 위반 0건이다(실측. `python3 archcheck/archcheck.py` 와 `cargo run -p bcode -- check` 가 둘 다 종료 코드 0, "archcheck: 위반 없음"). `crates/app/tests/check.rs` 의 `bcode_passes_its_own_check` 가 이것을 `cargo test` 마다 확인한다.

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

푸시 전 검사(`.githooks/commands.sh`)가 자기 검사를 한다. 3단계부터는 같은 커밋에서 빌드한 `bcode check` 가 이 일을 한다. Rust 루트의 검사는 `Cargo.toml` 의 의존과 파일 자리를 본다. `.rs` 파일의 `use` 문은 읽지 않는다. 그 부분은 컴파일러가 맡는다.

## 4. 핵심 타입

### 4.1 core-types (I/O 없음)

이 절의 타입은 구현된 코드(`crates/core/types/src`)와 같다. 줄임표로 메서드를 줄였다.

```rust
/// build.rs 가 rules/rules.toml 에서 생성한다. 문구가 빠진 규칙은 컴파일되지 않는다.
pub enum RuleId { A01, A02, A03, A04, A05, A06, A07, A08, A09, A10, A11, A12, L01 }
pub struct RuleText { pub title: &'static str, pub rule: &'static str, pub doc: &'static str, pub fix: &'static str, pub enforced_by: &'static str }
impl RuleId { pub const ALL: &'static [RuleId]; pub const fn text(self) -> &'static RuleText; }
pub const PROTECTED_PATHS: &[&str];

pub struct Violation {
    pub rule: RuleId,
    pub file: ReportPath,
    pub line: Option<NonZeroU32>,   // 지금의 line == 0 은 None
    pub detail: String,
}

pub enum Lang { Python, TypeScript, Rust, Kotlin, Swift }
impl Lang { pub const fn domain_allowed(self) -> &'static [&'static str]; }   // rules.toml 의 domain_allowed

/// 위반은 Display 로 세 줄(무엇을 어겼나, 규칙, 고치는 법)이 된다. Python 판의 format_violation 과 글자까지 같다.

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

`Pattern` 은 `globset` 이나 `glob` crate 를 쓰지 않고 직접 옮겼다. 뜻이 다르기 때문이다. A09 와 A10 판정이 이 함수에 걸려 있다. CPython `fnmatch.translate` 의 문자 집합 처리(`[!…]`, 맨 앞의 `]`, 뒤집힌 범위 버리기)까지 옮겼고, 테스트 표 37쌍을 `archcheck.glob_match` 에 넣어 결과가 같은지 대조했다(실측, 불일치 0). 다른 점이 하나 있다. Python 의 `fnmatch.fnmatch` 는 Windows 에서 양쪽을 소문자로 바꾸고 `/` 를 `\` 로 바꾼 뒤 맞춘다. `Pattern` 은 어느 운영체제에서나 대소문자를 구분한다. Windows 의 보호 경로 판정에서 대소문자를 어떻게 할지는 guard 를 옮길 때 정한다(12절).

### 4.2 core-platform (I/O 공통 절차)

지난 리뷰의 결함은 대부분 "밖에서 들어온 그대로의 경로"와 "디스크에 적힌 표기로 바꾼 경로"를 섞어 비교한 데서 나왔다. 둘을 다른 타입으로 만들어 섞으면 컴파일이 안 되게 했다. 필드는 비공개이고 만드는 함수는 이 crate 안에만 있다. 아래는 구현된 코드(`crates/core/platform/src`)다.

```rust
/// 밖에서 들어온 경로(명령줄 인자, 훅 이벤트, archcheck.toml 의 path, Cargo.toml 의 path).
/// 비교나 접두사 판정 메서드가 없다. 할 수 있는 일은 디스크 표기로 바꾸는 것뿐이다.
pub struct RawPath(PathBuf);

/// 디스크 표기로 바꾼 절대 폴더 경로. 심볼릭 링크를 풀었다.
pub struct DiskDir(PathBuf);

/// 디스크 표기 파일 경로. 폴더 부분은 링크를 풀었고 파일 이름은 놓인 자리 그대로다.
pub struct DiskFile(PathBuf);

/// 파일의 양 끝. 보호 판정은 둘 중 하나라도, 구조 검사는 둘 다 본다.
pub struct FileEnds { pub here: DiskFile, pub there: LinkEnd }
pub enum LinkEnd {
    Same,                     // 링크가 아니거나 같은 경로로 풀린다
    Other(DiskFile),          // 다른 경로로 풀린다. 대상이 아직 없어도 경로는 정해진다
    Unresolved(Unresolved),   // 가리키는 경로를 정할 수 없다. 정상 상태이고 오류가 아니다
}
pub enum Unresolved { Loop }  // 링크가 돌고 돌아 자신을 가리킨다

/// 있는지 물은 결과. "없다"와 "모른다"를 타입으로 가른다.
pub enum Presence { File, Dir, Other, Absent }

pub enum FsError {
    Denied { path: PathBuf },
    Loop { path: PathBuf },                 // 폴더 자리의 순환 링크. 풀 수 없다
    Io { path: PathBuf, source: io::Error },
}

impl RawPath {
    pub fn on_disk(&self) -> Result<DiskDir, FsError>;
    pub fn file_ends(&self) -> Result<FileEnds, FsError>;
    pub fn spellings(&self) -> Result<Spellings, FsError>;                // 이 파일을 가리키는 표기 모두. 보호 판정이 쓴다
}
impl FileEnds {
    pub fn each(&self) -> impl Iterator<Item = &DiskFile>;                // 놓인 자리, 그리고 다르면 대상
}
pub struct Spellings { pub here: Vec<Spelling>, pub there: Vec<Spelling> }   // 놓인 자리와 링크가 가리키는 자리. 끝마다 Python 판의 표기가 먼저다
impl Spelling {
    pub fn as_path(&self) -> &Path;                                       // 절대 경로
    pub fn is_pythons(&self) -> bool;                                     // archcheck.py 의 file_ends 가 내던 표기인가
    pub fn config_above(&self) -> Result<Option<Spelling>, FsError>;      // 이 표기의 위에서 가장 가까운 archcheck.toml
    pub fn read_text(&self) -> Result<String, ReadError>;
}
impl DiskDir {
    pub fn contains_dir(&self, other: &DiskDir) -> bool;            // 루트 중첩 거부
    pub fn segments_of(&self, file: &DiskFile) -> Option<Segments>;
    pub fn segments_of_dir(&self, dir: &DiskDir) -> Option<Segments>;
    pub fn report_path(&self, path: &Path) -> ReportPath;           // 이 폴더 기준, `/` 구분
    pub fn join_raw(&self, rel: impl AsRef<Path>) -> RawPath;       // 합친 결과는 다시 날것이다
    pub fn presence(&self, rel: impl AsRef<Path>) -> Result<Presence, FsError>;
    pub fn find_config_upward(&self) -> Result<Option<DiskFile>, FsError>;
    pub fn walk(&self, descend: &mut dyn FnMut(&[String]) -> bool) -> Walk;
}
pub struct Walk { pub files: Vec<DiskFile>, pub failed: Vec<FsError> }  // 읽지 못한 폴더는 failed 에 남는다
impl DiskFile { pub fn parent(&self) -> DiskDir; pub fn presence(&self) -> Result<Presence, FsError>; }
pub fn read_text(file: &DiskFile) -> Result<String, ReadError>;     // UTF-8, BOM 제거
pub enum ReadError { Absent, NotUtf8 { at: usize }, Fs(FsError) }
```

- `starts_with`, `strip_prefix` 같은 비교는 `DiskDir` 과 `DiskFile` 사이에만 있다.
- `DiskDir::join_raw` 의 결과가 `RawPath` 이므로, 디스크 표기 경로에 사용자 글자를 붙이면 표기를 다시 확인해야 한다는 규칙이 타입에 들어간다.
- `NotFound` 와 `NotADirectory` 만 `Presence::Absent` 가 된다. 권한 오류와 그 밖의 I/O 오류는 `Err` 다. 6절에서 자리마다 어떻게 처리하는지 적는다.
- **대상이 아직 없는 링크는 `Other` 다(2차 리뷰 4번).** 앞 판은 대상 없는 링크와 순환 링크를 함께 `Unresolved` 로 두었다. 그러면 `notes.txt` 가 아직 없는 `.env` 를 가리킬 때 `notes.txt` 에 쓰는 것을 보호 판정이 막지 못한다. 쓰면 `.env` 가 생기는데 대조할 대상 경로가 없기 때문이다. Python 판의 `Path.resolve()` 는 없는 경로도 끝까지 풀어 대상 경로를 돌려주고 `guard.py` 는 양쪽을 다 본다. Rust 판도 같게 했다. `Unresolved` 는 순환 링크뿐이다. 순환 링크는 운영체제도 열지 못하므로 그 링크로는 어떤 파일도 만들어지지 않는다. guard 는 `Unresolved` 에서 놓인 자리만 판정했다. 28차 리뷰 뒤에는 그렇지 않다. Python 3.13 부터 `Path.resolve()` 는 순환하는 링크를 만나면 오류 대신 그 링크의 경로를 돌려주고, Python 판은 그 경로로도 판정한다. 보호 판정은 그 표기를 Python 판의 절차로 얻는다(부록 AB 10번). `Unresolved` 는 구조 검사만 쓴다. 테스트 `a_link_to_a_file_that_does_not_exist_yet_still_names_its_target`, `a_link_loop_is_a_named_state_and_not_an_error` 가 두 경우를 확인한다.
- `disk_name` 의 일치 규칙은 그대로 옮겼다. 이름이 그대로 있으면 그 이름을 쓴다. 없으면 NFC 로 정규화하고 대소문자를 접은 키가 같으면서 같은 항목인 이름을 고른다. 같은 항목인지는 항목을 열지 않고 묻는다(24차 리뷰 3, 4번. 부록 X). unix 는 `lstat` 의 장치와 inode 를 견준다. Windows 는 목록에 그대로 없는 이름(대소문자, 8.3 짧은 이름, 끝의 점과 공백)을 `fs::canonicalize` 가 돌려준 경로의 마지막 이름으로 바꾼다. 링크는 `canonicalize` 가 따라가므로 닮은 이름이 하나일 때만 그 이름이고 그 밖에는 오류다. Python 의 `str.casefold` 와 Rust 의 `to_lowercase` 는 다르므로(`ß`) `caseless` 의 전체 대소문자 접기를 쓴다.
- **보호 판정은 경로를 표기 하나로 줄이지 않는다(27차 리뷰 1, 2번. 부록 AA).** 23차부터 26차까지는 경로를 표기 하나(26차에는 둘)로 정규화한 뒤 판정했고, 차례마다 그 표기가 Python 판이 판정하던 표기와 어긋나는 경우가 나왔다. 8.3 짧은 이름(23, 24차), 끝의 점(25차), 닮지 않은 별칭(26차), 폴더만 긴 이름으로 풀린 짧은 이름과 대상 없는 링크의 대소문자 별칭(27차)이다. 표기를 고르는 한 고른 표기와 Python 판의 표기가 다른 입력이 남는다. 그래서 고르지 않는다. `RawPath::spellings` 는 파일의 끝(놓인 자리, 링크가 가리키는 자리)마다 얻을 수 있는 표기를 모두 낸다. (가) Python 판의 표기. `archcheck.py` 의 `file_ends`, `on_disk`, `on_disk_file`, `disk_name` 과 그것이 부르는 CPython 3.15 의 `Path.resolve` 를 절차째 옮겼다(`python.rs`. 28차 리뷰 뒤. 부록 AB). 링크를 풀고, 폴더에 그대로 적히지 않은 이름은 닮은 이름 가운데 같은 파일을 여는 첫 이름으로 바꾸고, 그런 이름이 없거나 견줄 대상을 열지 못하면 요청한 글자를 둔다. `Path.resolve` 는 Unix 에서 `posixpath.realpath`(`python/posix.rs`), Windows 에서 `ntpath.realpath`(`python/nt.rs`)다. 후보 모음 `Ends` 는 이 표기 없이는 만들 수 없고 만든 뒤에는 더할 수만 있다. (나) 요청한 글자 그대로의 표기. 절대 경로로만 만들고 `..` 는 운영체제가 여는 것과 같게 지운다. (다) 디스크 표기. guard 는 표기마다 그 표기의 위에서 `archcheck.toml` 을 찾아 판정하고 하나라도 걸리면 막는다(4.5절). Python 판의 표기가 언제나 후보에 있고 같은 절차로 판정하므로 Python 판이 막던 호출은 막힌다. 표기를 얻다가 난 오류는 그 표기만 빼지 않고 호출을 막는다. Python 판은 `disk_name` 의 오류를 모두 요청한 글자로 바꿨다. Rust 판은 없다는 답(대상 없는 링크, 순환)만 그렇게 한다. 구조 검사는 경로끼리 견줘야 하므로 디스크 표기 하나만 쓴다(`file_ends`). 닮은 이름 여럿이 같은 항목이면(대소문자만 구분하는 볼륨의 하드 링크 `é.rs` 와 `É.rs` 를 분해형 이름으로 가리킨다) 디스크 표기는 폴더 목록의 순서로 고르지 않고 오류다(26차 리뷰 10번).
- `Path.resolve()` 는 없는 경로도 풀 수 있는 데까지 푼다. `fs::canonicalize` 는 없는 경로에서 실패하고 Windows 에서는 `\\?\` 접두사를 붙인다. 그래서 링크를 직접 푼다(`resolve.rs`). 요소마다 `symlink_metadata` 로 묻고, 링크면 `read_link` 의 결과를 남은 요소 앞에 끼워 넣고, 없는 요소는 글자 그대로 붙인다. 링크를 40번 넘게 따라가면 순환이다(Linux 의 한도와 같다). 이전에서 가장 틀리기 쉬운 곳이다.
- `walk` 는 폴더를 직접 훑는다. 하위 폴더는 부르는 쪽이 준 함수가 참일 때만 들어가므로 `node_modules` 같은 제외 폴더를 읽지 않는다(Python 판은 `rglob` 로 전부 읽은 뒤 걸렀다. 결과는 같다). 심볼릭 링크는 파일을 가리킬 때만 파일로 치고, 폴더를 가리키는 링크는 따라 들어가지 않는다. 대상이 없거나 순환하는 링크는 건너뛴다.
- 테스트는 30개다(`crates/core/platform/tests/paths.rs`. 그 가운데 다섯은 `cfg(windows)` 다). `ntpath` 를 옮긴 것은 `python/nt.rs` 의 단위 테스트 둘이 CPython 의 기록과 맞춘다(부록 AB). 임시 폴더에 실제 파일, 링크, 권한 000 폴더를 만든다. 대소문자와 정규화를 구분하지 않는 볼륨의 테스트는 그런 볼륨에서만 단언한다(이 장비의 APFS 에서 돈다). 링크와 권한 테스트는 `cfg(unix)` 다. Windows 에서는 한 번도 돌리지 않았다.

### 4.3 structure-domain

구현된 코드(`crates/structure/domain/src`)다. 외부 의존이 없고 표준 라이브러리의 I/O 를 부르지 않는다.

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
    pub roots: Vec<RootDecl>,
}
pub struct RootDecl { pub path: String, pub lang: RootLang }
pub enum RootLang {
    Python { version: Option<PythonMinor> },     // python 키는 Python 루트에만 있을 수 있다
    TypeScript { alias: Vec<(String, String)> }, // 긴 접두사부터
    Rust,
    Kotlin,
    Swift,
}
/// 3.x 의 x. 구문 해석기가 대상으로 받는 범위(3.7~3.15) 밖의 값은 만들 수 없다.
pub struct PythonMinor(u8);

/// 설정 파일에서 타입만 맞춰 읽은 것. outbound 가 만들고 domain 이 검증한다.
pub struct RawConfig { pub keys: Vec<String>, pub generated: Option<Vec<String>>, pub contexts: Vec<String>, pub roots: Vec<RawRoot> }
pub struct RawRoot { pub keys: Vec<String>, pub path: Option<String>, pub lang: Option<String>, pub alias: Vec<(String, String)>, pub python: RawPython }
pub enum RawPython { Absent, Text(String), NotText }
/// 루트 폴더가 디스크에 있는가. application 이 미리 물어 값으로 넘긴다.
pub enum RootPresence { Dir, Missing, Unknown(String), NotRequired }
pub fn declare_head(raw: &RawConfig, config_name: &str) -> Result<(BTreeSet<ContextName>, Vec<Pattern>), ConfigError>;
pub fn declare_root(raw: &RawRoot, presence: &RootPresence) -> Result<RootDecl, ConfigError>;

/// 같은 언어의 루트들에 공통 폴더가 있는가. domain 은 디스크를 묻지 않고 이 값을 받는다.
pub struct RootShape { pub has_app: bool, pub has_core: bool, pub has_core_platform: bool }

/// 구문 해석기에 넘기는 "이 글을 어떤 문법으로 읽는가".
pub enum SourceKind {
    Python { version: Option<PythonMinor> },
    Script { ext: ScriptExt, declaration: bool },   // ScriptExt 는 ts, tsx, js, jsx, mts, cts, mjs, cjs
    Kotlin,
    Swift,
}
/// 루트 안의 검사 대상 파일. 확장자로 정한다.
pub enum SourceFile { Manifest, RustCode, Text(SourceKind) }
pub fn classify(root: &RootLang, file_name: &str) -> Option<SourceFile>;
pub fn skipped(dirs: &[String], contexts: &BTreeSet<ContextName>) -> bool;

/// 구문 해석기가 글에서 읽은 것. 뜻은 아직 붙지 않았다.
pub struct SourceFacts {
    pub imports: Vec<RawImport>,
    pub empty_catches: Vec<u32>,            // TypeScript 의 빈 catch(L01). 다른 언어는 비어 있다
    pub package: Option<Vec<String>>,       // Kotlin 의 package 선언. 없거나 다른 언어면 None
}
pub enum RawImport {
    PythonAbsolute { line: u32, dotted: Vec<String> },
    PythonRelative { line: u32, level: u32, dotted: Vec<String> },
    Specifier { line: u32, text: String },                       // TypeScript
    Crate { line: u32, package: String, path: Option<Segments>, dev: bool, remote: bool },
    KotlinName { line: u32, dotted: Vec<String> },
    SwiftModule { line: u32, raw: String },
}

/// import 하나를 판정하는 데 필요한 주변 사실.
pub struct Scope<'a> {
    pub declared: &'a Declared,
    pub root: &'a RootLang,
    pub shape: RootShape,
    pub kotlin_prefixes: &'a [Vec<String>],   // 모든 Kotlin 루트에서 모은 package 접두사. 긴 것부터
}

/// 뜻을 붙인 import. 내부이거나 외부이거나 둘 중 하나다.
pub enum Import {
    Internal { line: u32, raw: String, target: Segments, names_symbol: bool },
    External { line: u32, raw: String, package: String },
}

pub struct Unparseable { pub line: u32, pub message: String }
pub struct Misplaced { pub rule: RuleId, pub detail: String }   // A01, A02. 어느 파일인지는 부르는 쪽이 붙인다

pub fn locate_file(segments: &Segments, declared: &Declared, lang: Lang) -> Result<Place, Misplaced>;
pub fn locate_target(segments: &[String], declared: &Declared) -> Option<Place>;
pub fn kotlin_prefix(package: Option<&[String]>, dirs: &[String]) -> Option<Vec<String>>;
pub fn resolve(raw: RawImport, from: &Segments, scope: &Scope<'_>) -> Option<Import>;
pub fn judge(place: &Place, imports: &[Import], file: &ReportPath, scope: &Scope<'_>) -> Vec<Violation>;
```

지금 Python 코드와 달라진 점이다.

- `Place` 는 `zone`, `context`, `layer` 세 필드의 조합이 아니라 enum 이다. `edge_rule` 이 갈래를 빠뜨리면 컴파일러가 알린다.
- `python`, `alias` 는 언어에 딸린 값이라 `RootLang` 의 갈래 안에 둔다.
- 파서가 돌려주는 것은 `SourceFacts` 다. 초판은 `Result<Vec<RawImport>, Unparseable>` 라고 적어 빈 catch 를 실을 자리가 없었다(1차 지적 15). import 가 없는 파일의 빈 catch(`typescript_edge/.../swallow.ts`)도 이 타입으로 전달된다.
- **Kotlin 의 package 선언을 `SourceFacts.package` 로, 접두사 목록을 `Scope.kotlin_prefixes` 로 싣는다(2차 리뷰 9번).** 앞 판의 타입에는 둘 다 없었다. 그러면 import 가 없는 잘못된 package 파일(`kotlin_prefix` 의 `Pay.kt`, 기대값 A01)과 같은 자리의 정상 파일이 같은 값을 돌려주고, 다른 Kotlin 루트의 `core/platform` 에서 얻은 접두사(`kotlin_platform` 의 `Order.kt`, 기대값 A03)를 `resolve` 가 알 수 없다. 접두사는 application 이 모든 Kotlin 루트의 파일에서 한 번 모은다(4.4절). 두 fixture 가 통과한다(실측).
- **`SourceKind` 가 파일 확장자와 대상 Python 버전을 구문 해석기에 전한다(2차 리뷰 10번).** 앞 판의 `SyntaxPort` 는 언어와 글만 받아, 같은 글을 `.js` 와 `.ts` 에서 다르게 읽거나 `python = "3.10"` 과 `"3.12"` 에서 다르게 읽을 수 없었다. `Lang` 은 다섯 갈래 그대로 두고(자리 판정은 언어만 본다) 문법을 정하는 값은 `SourceKind` 에 둔다. 2026-12-22 뒤로 TypeScript 루트의 파일은 `SourceFile::Script` 이고 `SourceKind` 에 들지 않는다. 어떤 문법으로 읽을지는 TypeScript 컴파일러가 파일 이름으로 정한다(7.3절).
- **지원하지 않는 Python 버전은 설정 오류다(2차 리뷰 11번).** `PythonMinor::new` 는 3.7~3.15 만 받는다. `python = "3.5"` 나 `"3.99"` 는 A11 이고 문구에 지원 범위를 적는다. 범위는 `ruff_python_parser` 0.0.25 가 대상으로 받는 범위이고, outbound 의 테스트 `the_supported_version_range_is_the_parser_s` 가 domain 의 상수와 파서의 값이 같은지 확인한다. 파서를 올려 범위가 바뀌면 이 테스트가 실패한다. 숫자로 적은 `python = 3.10` 은 지금처럼 A11 이다(`config_python_number`).
- 설정 검증은 Python 판의 순서를 지킨다(generated 의 타입, 알 수 없는 키, 컨텍스트 이름, 루트마다 키·lang·폴더·python, 루트 없음, 루트 중첩). 폴더가 있는지는 application 이 먼저 물어 `RootPresence` 값으로 넘긴다. 한 설정에 오류가 여럿일 때 처음 것 하나를 보고하므로 순서가 같아야 두 판의 A11 문구가 같다. Python 판이 예외로 죽던 입력(`path` 가 없는 루트, 문자열이 아닌 `contexts`)은 A11 이다.
- "core/platform 폴더가 있는가" 같은 디스크 질문은 application 이 먼저 물어 `RootShape` 값으로 넘긴다. 묻다가 실패하면 검사하지 못한 것(Gap)으로 남는다(6절).
- `Config` 에 붙어 있던 실행 상태(`tool_error`, `typescript_unavailable`, `ts_imports`, `ts_empty_catches`)는 설정이 아니라 검사 한 번(`Run`)의 상태로 옮겼다. Node 를 루트마다 한 번만 부르려고 둔 캐시다. Rust 판도 Node 를 부르므로(7.3절) 같은 것을 `Run` 의 `scripts`, `without_compiler`, `compiler_failure` 가 맡는다.
- Python 표준 라이브러리 이름 표는 domain 의 상수다. 지금은 검사기를 돌리는 Python 의 `sys.stdlib_module_names` 라서 CI(3.12)와 개발 장비(3.15)의 판정이 다를 수 있다. Rust 판은 `scripts/gen_python_stdlib.py` 가 만든 표(CPython 3.15 의 296개)를 커밋했고 `PYTHON_STDLIB_REMOVED` 를 함께 옮겼다. 대상 버전을 적지 않은 루트는 Python 판을 돌릴 수 있던 3.11 부터 3.15 까지 모두에 있는 이름만 표준으로 본다(24차 리뷰 6번. 부록 X). `--check` 로 커밋된 표가 그 Python 의 표와 같은지 본다.

### 4.4 structure-application

구현된 코드(`crates/structure/application/src`)다.

```rust
/// 디스크에 놓인 설정. Declared 에 디스크 표기 경로를 붙였다.
pub struct Workspace {
    pub config_dir: DiskDir,
    pub declared: Declared,
    pub roots: Vec<DiskDir>,        // declared.roots 와 같은 순서. 서로 겹치지 않는다(만들 때 보장)
    pub shapes: Vec<RootShape>,     // 같은 순서. 같은 언어의 루트끼리 합친 값
    pub gaps: Vec<Gap>,             // 루트의 모양을 묻다가 답을 얻지 못한 것
}

/// 검사하지 못한 것. 하나라도 있으면 통과가 아니다.
pub struct Gap { pub kind: GapKind, pub path: PathBuf, pub reason: String }
pub enum GapKind { Unlistable, Unknowable }

pub struct Report { pub violations: Vec<Violation>, pub gaps: Vec<Gap> }

pub enum CheckError {
    NoConfig,                    // 종료 코드 3
    Config(ConfigError),         // A11
    Path(FsError),               // 검사할 경로나 설정 파일의 자리를 정하지 못했다. 종료 코드 1
}

pub struct CheckRequest { pub cwd: RawPath, pub config: Option<RawPath>, pub files: Vec<RawPath> }
pub struct Checker<'p> { pub config: &'p dyn ConfigPort, pub syntax: &'p dyn SyntaxPort, pub manifest: &'p dyn ManifestPort }
impl Checker<'_> {
    pub fn check(&self, request: &CheckRequest) -> Result<Report, CheckError>;   // 설정을 찾아 아래 둘 중 하나를 부른다
    pub fn check_repo(&self, workspace: &Workspace) -> Report;
    pub fn check_files(&self, workspace: &Workspace, files: &[DiskFile]) -> Report;
}
pub fn load(config: &dyn ConfigPort, config_file: &DiskFile) -> Result<Workspace, ConfigError>;
pub fn validate_config_text(config: &dyn ConfigPort, text: &str, config_dir: &DiskDir, name: &str) -> Result<(), ConfigError>;
```

`Gap` 은 앞 판에서 `FsError` 를 품은 enum 이었다. 같은 Gap 을 여러 보고에 실어야 하는데(`Workspace.gaps`) `io::Error` 는 복제할 수 없다. 종류, 경로, 이유 문장을 가진 값으로 바꿨다. Gap 은 어느 종류든 종료 코드가 같으므로 오류 타입을 남길 이유가 없다.

Kotlin 의 package 접두사는 검사 한 번에 한 번만 모은다. 모든 Kotlin 루트의 파일을 읽어 `SyntaxPort` 로 package 를 얻고 `kotlin_prefix` 로 접두사를 만든다. 그 과정에서 읽지 못한 파일은, 그 파일을 따로 검사하지 않는 실행(파일 하나만 검사할 때)이면 A12 로 보고한다(6절).

### 4.5 guard-domain, scaffold-domain

구현된 코드(`crates/guard/domain/src`, `crates/scaffold/domain/src`)다.

```rust
// guard
pub enum ToolCall {
    Shell { dialect: Dialect, command: String },      // Bash 는 Posix, PowerShell 은 PowerShell
    File { access: Access, targets: Vec<Target> },    // 링크면 놓인 자리와 대상이 따로 든다
}
pub enum Dialect { Posix, PowerShell }
pub enum Access { Read, Edit }                         // Write, Edit, MultiEdit, NotebookEdit 만 Edit
pub struct Target { pub spellings: Vec<Spelling> }   // 파일의 한 끝을 가리키는 표기 모두. 하나라도 걸리면 막고 처음 걸린 표기로 한 번 보고한다
pub struct Spelling { pub rel: String, pub full: String, pub generated: Generated }   // 설정 폴더 기준 경로와 전체 경로(`/` 구분), 그 표기의 위에서 찾은 설정의 것
pub enum Generated { NoConfig, Known(Vec<String>), Unreadable { target_is_the_config: bool } }
pub fn judge(call: &ToolCall, protected: &[&str]) -> Vec<Violation>;

// scaffold
pub struct Inputs { name, summary, lang, root, contexts, python, alias, generated, org, harness_ref: Option<String>, with_claude_settings }
pub struct NewService { /* 검증한 입력. 필드는 비공개다 */ }
impl NewService { pub fn new(inputs: Inputs, default_harness_ref: &str) -> Result<Self, InputError>; pub fn config_text(&self) -> String; }
pub struct Templates { pub workflow: String, pub settings: String }
pub struct FilePlan(Vec<PlannedFile>);                 // PlannedFile { path: RelPath, content: Vec<u8> }
pub enum Existing { Missing, Same, Different }
pub fn plan(service: &NewService, templates: &Templates) -> FilePlan;
pub fn to_create<'p>(plan: &'p FilePlan, existing: &[Existing]) -> Result<Vec<&'p PlannedFile>, Vec<&'p RelPath>>;
pub fn template_harness_ref(workflow_template: &str) -> Option<&str>;
```

`Generated::Unreadable { target_is_the_config }` 가 "읽지 못한 설정에서는 생성 파일 수정을 막되, 설정 파일 자신은 고칠 수 있게 한다"는 계약을 싣는다. 설정 파일 자신인지는 application 이 설정 파일의 양 끝과 견줘 정한다.

guard 가 Python 판과 일부러 다른 점은 넷이다. 넷 다 더 많이 막는 쪽이고 9.3절의 분류로 적었다. Python 판이 막던 것을 Rust 판이 놓치는 방향은 없게 했다(무작위 Bash 명령 6000개에서 놓침 0건. 실측, `Parity/fuzz_guard.py`).

- **패턴 일치는 어느 운영체제에서나 대소문자를 접은 것도 본다(열린 결정 11 의 기본값).** macOS 의 기본 볼륨과 Windows 는 대소문자를 구분하지 않는다. `cat .ENV` 는 `.env` 를 읽는다. Python 판은 Windows 에서만 접었다(`fnmatch.fnmatch`). 일치는 넷 중 하나라도 맞으면 맞다. 적힌 그대로, 양쪽을 소문자로 바꿔서, `\` 를 `/` 로 바꿔서, 그것을 소문자로 바꿔서다. 접은 것만 보면 안 된다(4차 리뷰 2번). 패턴 `src/[!A].ts` 를 소문자로 바꾸면 `[!a]` 가 되어, 적힌 그대로는 맞던 `src/a.ts` 가 빠진다. `\` 를 `/` 로 바꾼 일치는 Windows 의 `fnmatch` 가 두 구분자를 같게 보던 것을 옮긴 것이다(4차 리뷰 3번). `generated = ['src\generated\*.ts']` 가 `src/generated/a.ts` 를 막는다. `Pattern` 은 그대로 대소문자를 구분하고 guard 의 domain 이 네 가지를 차례로 넘긴다.
- **셸 명령의 낱말은 셸처럼 가른다. 따옴표 밖의 연산자(`; | & ( ) < >`)에서 낱말이 끝나고, `#` 는 낱말 처음에서만 주석이다.** Python 의 `shlex.split(comments=True)` 는 공백에서만 가르고 낱말 중간의 `#` 뒤도 버린다. `echo a#b; cat .env` 가 `echo`, `a` 로 읽혀 `.env` 가 사라졌다(실측). 앞 판은 `#` 규칙만 셸에 맞추고 연산자에서는 가르지 않았다. 그래서 `cat .env;#note` 의 낱말이 `.env;#note` 가 되어 Python 판이 막던 명령을 놓쳤다(4차 리뷰 1번). 연산자 바로 뒤의 `#` 는 낱말 처음이라 주석이다. **25차 리뷰 뒤에는 따옴표와 주석의 자리를 읽지 않고 가른 낱말로도 판정한다(부록 Y 4번).** 명령 전체를 공백, 연산자, 백틱, `{ } , = # :` 에서 가르고 따옴표 글자를 지운다. 따옴표나 주석이 어디서 열리는지를 셸과 다르게 읽어도 이 낱말은 달라지지 않는다. 따옴표 안의 글에 낱말로 적힌 보호 경로도 막는다. **Python 판이 보던 낱말로도 한 번 더 판정한다.** `cat .env#x` 처럼 shlex 가 `#` 에서 끊어 `.env` 로 막던 명령은 셸의 낱말(`.env#x`)로는 걸리지 않는다. shlex 와 같은 가르기를 따로 돌려, 셸의 낱말로 걸린 것을 품고 있지 않은 낱말만 더한다. 표 19쌍을 Python 판의 `command_tokens` 에 넣어 대조했다(실측).
- **PowerShell 도구의 명령도 판정한다.** 작은따옴표(`''`), 큰따옴표, 백틱 이스케이프, 연산자 글자(`;|&(){},=<>`)로 낱말을 가르고 `-Path:값` 꼴의 값도 낱말로 낸다. 두 셸 모두 낱말의 백슬래시를 `/` 로 바꾼 것도 패턴과 맞춘다. PowerShell 쪽은 Windows 에서 돌려 보지 않았다. 변수 전개(`$env:X`)나 별칭으로 이름을 감춘 명령은 Bash 쪽과 마찬가지로 잡지 못한다.
- **셸 낱말은 경로 표기를 정리한 꼴로도 본다(4차 리뷰 5번).** `.claude/./settings.json`, `.claude//settings.json`, `.claude/hooks/../settings.json` 은 같은 파일이다. 빈 조각과 `.` 을 버리고 `x/..` 를 지운 꼴을 원래 낱말 옆에서 한 번 더 판정한다. 링크를 풀지 않는 글자 위의 정리라 원래 낱말을 대신하지 않는다. 보고에는 명령에 적힌 낱말을 쓴다.

훅 이벤트는 JSON 객체여야 한다(4차 리뷰 6번). 최상위가 `null` 이나 배열이거나 `tool_input` 이 객체가 아니면 판정하지 못한 것이고, guard 는 막는다. 구조 검사 훅도 같은 입력을 "검사하지 못했다"로 알린다(2).

**`merge-gate` 의 알려진 한계.** 이 훅은 무심코 한 병합을 잡는 것이고 작정하고 피하는 것을 막는 장치가 아니다. 다음 명령은 두 판 모두 묻지 않는다(실측. 2026-12-24).

- 빈 따옴표로 끊은 낱말(`g""h pr merge 1`, `gh p""r merge 1`)
- 변수로 만든 명령(`G=gh; $G pr merge 1`)
- 대문자 `GH`
- `fish -c` 와 `pwsh -c` 에 넘긴 글
- `curl` 로 부른 GitHub API

최종 관문은 GitHub 의 브랜치 보호다.

scaffold 가 만드는 글(설정, `CLAUDE.md`, 워크플로, 권한 파일)은 Python 판이 만들던 것과 바이트까지 같다(실측. `diff_cli.py` 의 `new-service` 시나리오 14개가 만든 파일의 sha256 을 견준다). 문구도 같게 두었다(`new_service:` 접두사, "이 스크립트를", `CLAUDE.md` 의 `python3 <blueprint>/archcheck/archcheck.py`). 3단계에서 스킬과 함께 바꾼다.

scaffold 가 파일을 다루는 방식은 Python 판과 세 곳에서 다르다(4차 리뷰 9~12번). 만들 자리에 이미 있는 것은 일반 파일일 때만 읽는다. FIFO 나 장치를 읽으면 끝나지 않을 수 있다(Python 판도 일반 파일만 읽었고, 앞 판의 Rust 가 이것을 놓쳤다). 링크가 가리키는 파일을 읽지 못하면 "내용이 다르다"가 아니라 읽기 실패로 알린다. **만들 폴더 아래의 중간 폴더가 심볼릭 링크면 만들지 않는다.** `.github` 나 소스 루트가 레포 밖을 가리키는 링크면 Python 판은 그 밖에 파일을 만들었다. 만들 폴더 자체는 사용자가 준 경로라 링크여도 따라간다. 25차 리뷰 뒤에는 되돌리지 않는다. 만든 것은 다시 지우지 않는다(부록 Y 1번, 12절). 27차 리뷰 뒤에는 임시 폴더를 거치지 않고 만들 자리에 바로 만든다(부록 AA 3, 4, 7번). 없는 폴더는 위에서부터 `create_dir` 로, 파일은 `create_new` 로 만든다. 만들기 전에 알 수 있는 실패(거칠 자리에 파일이나 링크가 있다, 만들 자리에 무엇이 있다)는 먼저 모두 살펴 아무것도 만들지 않고 알린다. 링크를 따라가지 않는 것은 Python 판과 다른 동작이고 사용자가 승인하지 않았다(열린 결정 16).

## 5. 포트 목록

포트는 각 컨텍스트의 application 에 두고 outbound 가 구현한다. 예외는 scaffold 의 두 포트로, `app` 이 structure 의 유스케이스로 구현한다.

| 컨텍스트 | 포트 | 하는 일 | 구현 | 상태 |
|---|---|---|---|---|
| structure | `ConfigPort` | `archcheck.toml` 의 글을 타입만 맞춘 `RawConfig` 로 | outbound(`toml`) | 구현됨 |
| structure | `SyntaxPort` | `SourceKind` 와 글을 받아 `Result<SourceFacts, Unparseable>`. Python, Kotlin, Swift | outbound(ruff, 정규식) | 구현됨 |
| structure | `ScriptPort` | 설정 폴더, 소스 루트, 파일 목록을 받아 파일마다 `Result<SourceFacts, Unparseable>`. 컴파일러를 돌리지 못하면 `ScriptToolError`(`Unavailable` 은 그 루트에서 다시 묻지 않는다, `Failed` 는 파일마다 다시 묻는다) | outbound(`node` 와 `typescript` 패키지, `tsc.rs`) | 구현됨 |
| structure | `ManifestPort` | `Cargo.toml` 과 workspace 상속을 읽어 `RawImport::Crate` 들로 | outbound(`toml`, core-platform) | 구현됨 |
| structure | `ChangedFilesPort` | git 으로 바뀐 파일 목록. 모르면 `Unknown` | outbound(`git` 실행) | 구현됨 |
| guard | `GeneratedPatternsPort` | `generated` 만 읽는다. 못 읽으면 `Unreadable` | outbound(`toml`) | 구현됨 |
| scaffold | `TemplatePort` | `templates/arch.yml`, `settings.json` 을 채운 글과 템플릿에 적힌 기본 버전 | outbound(`include_str!` 로 넣은 템플릿, `serde_json`) | 구현됨 |
| scaffold | `ServiceFilesPort` | 이미 있는 파일과 비교, 덮어쓰지 않고 만들 자리에 바로 만들기, 만드는 도중 실패하면 만든 것과 덜 찬 파일을 알리기 | outbound | 구현됨 |
| scaffold | `ConfigRulePort` | 만들 설정 글이 규칙에 맞는가(루트 폴더는 아직 없어도 된다) | app 이 structure 의 `validate_config_text` 로 | 구현됨 |
| scaffold | `StructureCheckPort` | 만든 레포가 검사를 통과하는가. `bcode check --config` 한 번의 기록(종료 코드, stdout, stderr)을 돌려준다 | app 이 `Structure::check` 로 | 구현됨 |

**경로를 다루는 일은 포트로 감싸지 않는다.** 앞 판에는 `DiskPort`(디스크 표기, 양 끝, `Presence`), `SourceTreePort`(파일 나열), `SourceTextPort`(글 읽기), guard 의 `ConfigLocatorPort` 와 `DiskPort` 가 있었다. 구현하며 뺐다. 이유는 둘이다. 첫째, `DiskDir` 과 `DiskFile` 은 디스크를 만져야만 만들어지므로(4.2절) 가짜 포트가 그 값을 지어낼 수 없다. 포트로 감싸도 application 의 테스트는 실제 임시 폴더가 필요하다. 둘째, 그 포트의 구현은 `core-platform` 의 함수를 그대로 부르는 한 줄이 된다. `core-platform` 이 이미 "여러 컨텍스트가 함께 쓰는 I/O 공통 절차"이고 application 은 그것을 쓸 수 있다(A03 이 막는 것은 domain 뿐이다). 포트로 남긴 것은 외부 crate 가 필요하거나 가짜로 바꿔 흐름을 볼 가치가 있는 셋(설정 읽기, 구문 읽기, Cargo.toml 읽기)이다. guard 를 옮길 때도 같은 기준을 쓴다.

**`SyntaxPort` 의 입력은 `SourceKind` 다(2차 리뷰 10번).** 4.3절에 적었다.

`ChangedFilesPort` 가 `Unknown` 을 돌려주면 레포 전체를 검사한다. 실패를 "바뀐 파일 없음"으로 바꾸지 않고 더 넓게 검사하는 쪽으로 가는 지금 계약을 그대로 둔다. git 이 없을 때, 레포가 아닐 때, 커밋이 하나도 없을 때, 출력이 UTF-8 이 아닐 때가 `Unknown` 이다. 구현은 Python 판과 두 가지가 다르다. 이름을 `-z` 로 받아 git 이 따옴표로 감싸는 이름(한글 등)을 그대로 읽고, git 이 말하는 최상위의 절대 경로를 쓰지 않고 이름을 설정 폴더 기준으로 바꿔 붙인다(`rev-parse --show-prefix`). 같은 폴더를 git 과 bcode 가 다른 표기로 적어도(Windows 의 짧은 이름, 링크를 거친 경로) 어긋나지 않는다. Python 판은 따옴표로 감싼 이름을 파일로 찾지 못해 건너뛰었고, 서비스가 git 레포의 하위 폴더에 있으면 untracked 파일의 경로를 잘못 붙였다(9.3절의 `git-names-exact`).

유스케이스는 이렇다. structure 는 `Checker::check`(레포 전체와 파일 목록), `Checker::check_edited`(post-edit), `Checker::check_after_shell`(post-bash), `in_service`(session-start), `validate_config_text`. guard 는 `Guard::judge`. scaffold 는 `CreateService::create`.

계층별 테스트는 방법론 9.6절을 따른다. 지금 있는 것은 이렇다(실측. `cargo test --workspace` 가 217개를 돌려 전부 통과한다. macOS 한 장비의 수다).

| crate | 테스트 | 수 |
|---|---|---|
| core-types | 규칙 표, 컨텍스트 이름, 위반 문구, `Pattern`(CPython 과 대조한 표) | 5 |
| core-platform | 임시 폴더의 경로, 링크, 권한, 볼륨 | 15 |
| structure-domain | 값만 넣는 단위 테스트(자리, 해석, 판정, 설정 검증) | 13 |
| structure-outbound | Python 구문 읽기, 괄호 한도, 줄 기반 판정, Cargo.toml, 설정 읽기, TypeScript 컴파일러의 결과 옮기기 | 25 |
| structure-application | 가짜 포트로 본 유스케이스의 흐름(경로는 실제 임시 폴더). 훅 유스케이스 5개 포함 | 10 |
| structure-infrastructure | 23개 fixture 의 `expect.toml` 계약, 규칙마다 fixture 가 있는지, 대소문자 볼륨 두 건 | 4 |
| guard-domain | 셸 낱말 가르기(`shlex` 와 대조한 표), A09·A10 판정 | 11 |
| guard-outbound | `generated` 만 읽기 | 2 |
| scaffold-domain | 만들 글, 입력 검증, 무엇을 만들지 | 7 |
| scaffold-application | 가짜 포트로 본 유스케이스의 흐름 | 5 |
| scaffold-outbound | 템플릿 채우기, 실제 폴더에 만들어 놓기 | 6 |
| bcode | 실행 파일을 띄워 본 종료 코드와 출력(`check` 13, 훅 39, `new-service` 15, `version` 2) | 69 |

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
- `unwrap`, `expect`, `panic!`, 인덱싱, `let _ =` 로 `Result` 를 버리는 것을 workspace lint 로 막는다(`clippy::unwrap_used`, `expect_used`, `panic`, `indexing_slicing`, `let_underscore_must_use` 를 deny. 최상위 `Cargo.toml` 에 있다). 테스트 코드에서는 `clippy.toml` 로 앞의 넷을 푼다. 테스트는 실패를 패닉으로 알리는 것이 정상이다. 푸는 범위는 `#[test]` 함수와 `#[cfg(test)]` 모듈이고, `build.rs` 와 `examples/` 는 제품 코드와 같은 lint 를 받는다. `cargo clippy --workspace --all-targets -- -D warnings` 가 clippy 경고 없이 끝난다(실측). `.ok()` 와 `unwrap_or_default()` 로 `FsError` 를 버리는 코드는 lint 가 없으므로 리뷰에서 거절한다(방법론 9.5절).
- 시제품을 고치다가 이 lint 가 막을 결함을 하나 만들었다. JSDoc 을 바이트 위치로 자르다 한글 글자 중간을 잘라 패닉이 났다(실측. 시제품에는 lint 가 없었다). outbound 로 옮기며 이 lint 아래에서 다시 썼다. 자르는 자리는 전부 `get(a..b)` 이고 글자 경계가 어긋나면 빈 글이 된다.
- 의존은 `thiserror` 까지만 쓴다. 오류 종류로 종료 코드가 갈리므로 타입이 남아 있어야 한다.
- 오류 문구는 지금처럼 한국어 문장으로, 무엇을 못 했고 어떻게 고치는지 적는다.

지금 Python 판이 오류를 "없음"으로 바꾸거나 놓치는 자리와 Rust 판의 처리다. 지적 3이 든 두 자리(`core/platform` 판정, 지워진 파일 판정)를 포함해 전부 찾아 적었다.

| 자리(archcheck.py 줄) | 지금 | Rust 판 | 동작 변화 |
|---|---|---|---|
| `find_config` 의 `is_file` (130) | 오류면 없는 것으로 보고 위로 올라감 | `NotFound` 만 없음. 그 밖은 오류. check 는 1, guard 는 막음. prompt 는 안내 없이 0(Python 판은 버전에 따라 안내가 나오기도 한다) | 있음. 더 실패한다 |
| `disk_name` 의 `except OSError` (171~180) | 입력 이름을 그대로 씀 | `NotFound` 면 입력 이름(아직 없는 파일은 정상). 그 밖은 `FsError` | 있음. 권한 오류에서 실패한다 |
| `file_ends` 의 순환 링크 (164) | 놓인 자리만 돌려줌 | 같음. `LinkEnd::Unresolved(Loop)` 라는 이름 붙은 정상 상태 | 없음 |
| `file_ends` 의 대상 없는 링크 (163) | `resolve()` 가 없는 대상 경로까지 풀어 양 끝을 돌려줌 | 같음. `LinkEnd::Other(대상 경로)`. 순환 링크와 함께 묶지 않는다(4.2절) | 없음 |
| `file_ends` 에서 폴더 자리의 순환 링크 | `on_disk_file` 이 `try` 밖이라 추적 출력으로 죽음 | `FsError::Loop`. check 는 1 | 있음 |
| `load_config_from_text` 의 `root_path.is_dir()` (206) | 오류면 "폴더가 없다" A11 | `Absent` 면 같은 A11. 오류면 "폴더를 확인할 수 없다" A11 | 문구만 |
| `load_config_from_text` 의 `on_disk` (205) | `disk_name` 이 오류를 삼켜 입력 그대로 씀 | 오류면 "폴더를 확인할 수 없다" A11 | 있음 |
| `rust_crate_target` 의 `(root/"app").is_dir()` (483) | 오류면 없음 | `RootShape` 를 만들 때 오류면 `Gap`. 값은 있다고 본다(더 엄격한 쪽) | 있음 |
| `parse_swift` 의 `core`, `core/platform` `is_dir` (652, 654) | 오류면 없음 | 같음. `RootShape` | 있음 |
| `check_imports` 의 `core/platform` `is_dir` (708) | 오류면 없다고 보고 `core` 로 낮춰 domain 의 의존을 통과시킴 | `RootShape`. 오류면 `Gap` 이고 통과시키지 않는다 | 있음. 거짓 통과가 없어진다 |
| `check_file` 의 crate `Cargo.toml` `is_file` (743) | 오류면 없음(A01) | `Absent` 면 A01. 오류면 `Gap` | 있음 |
| `cargo_workspace_deps` 의 상위 `Cargo.toml` `is_file` (495) | 오류면 건너뜀 | 오류면 그 crate 의 `Cargo.toml` 에 A12 | 있음 |
| `cargo_workspace_deps` 의 상위 `Cargo.toml` 읽기 오류 (497) | `check_file` 이 잡아 A12 | 같음. A12 | 없음 |
| `cargo_workspace_deps` 의 `TOMLDecodeError` (498) | 깨진 상위 파일을 건너뛰고 더 위를 찾음 | A12. cargo 도 이 상태에서는 빌드하지 못한다 | 있음. 더 엄격하다 |
| `iter_sources` 의 `rglob`, `is_file` (780) | 읽지 못한 폴더를 조용히 건너뜀 | `Gap` | 있음. 통과하던 실행이 실패한다 |
| `kotlin_prefixes` 의 `continue` (591) | 읽지 못한 파일을 건너뜀 | 그 파일에 A12 | 파일 하나만 검사할 때 있음 |
| `run` 의 `p.is_file()` (814) | 거짓이면 건너뜀 | `Absent` 면 건너뜀(git 변경 목록의 지워진 파일은 정상). 순환 링크도 `Absent` 다(`DiskFile::presence`. 폴더를 훑을 때와 같은 판단). 그 밖의 오류면 `Gap` | 있음 |
| `main` 의 `file_ends`, `find_config` | 오류를 삼키거나 추적 출력으로 죽음 | `CheckError::Path`. "검사할 경로를 확인하지 못했다"를 쓰고 1 | 있음 |
| `iter_sources` 가 만난 링크의 대상 확인 | `is_file()` 이 오류를 거짓으로 바꿈 | 대상이 없거나 순환하면 건너뜀. 그 밖의 오류는 `Gap` | 있음 |
| `root_of` 의 `is_relative_to` | 디스크를 만지지 않음 | 같음 | 없음 |
| `ast.parse` 의 `ValueError`, `RecursionError`, `MemoryError` | 잡지 않아 추적 출력으로 죽음 | A12 | 있음 |
| guard 의 `generated` 읽기 실패 | A09 로 막음. 설정 파일 자신은 예외 | 같음 | 없음 |
| `post_bash` 의 git 실패 | 레포 전체 검사 | 같음 | 없음 |
| `_load.py` 의 `Path.is_absolute`, `cwd` | 디스크를 만지지 않음 | 같음 | 없음 |

정정 하나. 초판은 상위 `Cargo.toml` 읽기 오류에서 지금 검사기가 "추적 출력으로 죽는다"고 적었다. 틀렸다. `parse_cargo` 를 부른 `check_file` 이 `OSError` 를 잡아 A12 를 낸다(지적 22). Rust 판도 A12 로 둔다.

동작이 바뀌는 줄은 전부 "더 많이 실패한다" 쪽이다. 걱정되는 것은 새 실패가 정상 환경에서 나오는 경우다. 예를 들어 `find_config` 가 위로 올라가다 읽을 수 없는 상위 폴더를 만나는 경우다. 4층 비교(9절)에서 팀 장비와 CI 로 확인한다.

## 7. 파서 선택

### 7.1 비교 방법

`Parity/compare.py` 가 같은 파일을 두 판에 넣고 결과를 파일 단위로 비교한다.

- 기준(Python 판). `archcheck.parse_python` 과 같은 `ast.walk` 순회다. TypeScript 는 2026-12-22 뒤로 여기서 비교하지 않는다. 두 판이 같은 스크립트로 같은 컴파일러를 돌린다(7.3절). 아래의 TypeScript 수치(fixture 29개, `typescript/lib` 119개)는 그 전의 기록이다.
- Rust 판. `crates/structure/adapter/outbound/examples/probe.rs` 가 구조 검사가 쓰는 구문 읽기(`Parsers`)를 그대로 불러 같은 모양의 JSON 을 낸다. `cargo build --release -p structure-outbound --example probe` 로 만든다. 예제 실행 파일이라 배포하는 `bcode` 에는 들어가지 않는다.
- 판정. 둘 다 정상이면 import 목록이 완전히 같아야 한다. 둘 다 구문 오류면 줄 번호가 같아야 한다. Python 의 import 한 줄은 구조 검사가 쓰는 값인 (줄, 상대 단계, 점으로 이은 이름)이다.

**비교기는 시제품과 함께 지우지 않는다(2차 리뷰 13번).** 앞 판의 계획은 1단계에서 `spike/` 를 통째로 지우고 2단계에서 그 아래의 `compare.py` 를 다시 요구했다. 지운 뒤에는 돌릴 수 없고, 이전 커밋의 시제품으로 돌려도 새 구현을 검증하지 못한다. 비교기를 `Parity/` 로 옮기고 새 구현을 부르게 했다. 옮긴 뒤 아래 수치(fixture 68개, 표준 라이브러리 2,054개 네 묶음, `typescript/lib` 119개)가 시제품 때와 같다(실측).

시제품의 비교기는 파서 후보 셋(`--parsers ruff,rustpython,treesitter`)을 견줬다. 후보를 고른 뒤이므로 그 선택지와 탈락한 두 후보의 코드는 옮기지 않았다. 7.2절과 7.6절의 rustpython, tree-sitter 수치는 시제품으로 잰 기록이고 지금 레포에서 다시 잴 수 없다(커밋 `1b5b4b3` 의 `spike/bcode` 에서 잴 수 있다).

비교기의 결함 셋을 고쳤다.

- 말뭉치 폴더가 없거나, 비었거나, 읽지 못한 하위 폴더가 있으면 종료 코드 2 로 끝난다. 전에는 출력 없이 0 이었다(1차 지적 4. 실측. `--py-corpus nonexistent` 가 2 로 끝난다). `--min-files N` 으로 같다고 확인한 파일 수의 하한을 건다.
- 양쪽이 모두 읽지 못한 파일은 "같다"에 넣지 않고 따로 센다(1차 지적 11). 표준 라이브러리에서 UTF-8 이 아닌 파일 3개가 여기에 든다.
- **기본 실행(fixture)도 같은 규칙을 받는다(2차 리뷰 15번).** 전에는 fixture 의 루트 폴더가 없거나 `is_file` 이 거짓이면 조용히 건너뛰어, TypeScript 자료가 통째로 사라져도 Python 39개만 비교하고 0 으로 끝났다. 이제 선언한 루트 폴더가 없으면(설정 오류를 기대하는 fixture 는 예외) 2 로 끝나고, 언어별 파일 수가 하한(Python 39, TypeScript 29)보다 적어도 2 로 끝난다. 파일 나열은 말뭉치와 같은 함수를 쓴다. `typescript_edge/src` 를 다른 이름으로 바꾸고 돌리면 "fixture 의 루트 폴더가 없다"로 끝난다(실측).

승인된 차이를 판정하는 조건도 더했다. 표준 라이브러리 말뭉치는 다른 파일이 하나 있어 종료 코드가 늘 1 이었고, 2단계의 완료 조건("결과가 7.2절 표와 같다")을 사람이 눈으로 대조해야 했다. `--expect Parity/stdlib_expected.toml` 을 주면 묶음마다 다르게 판정된 파일과 그 판정이 표와 같을 때만 0 으로 끝난다. 표는 CPython 버전에 딸려 있으므로(말뭉치가 그 버전의 표준 라이브러리다) 표에 적힌 버전(3.15.0)과 다른 Python 으로 돌리면 2 로 끝난다. 네 묶음 모두 0 으로 끝난다(실측).

표는 처음에 판정별 파일 수였다(`"같다" = 2050`). CI 에서 실패했다. 같은 3.15.0 인데 CI 의 표준 라이브러리 폴더에는 `.py` 가 2,494개, 이 장비에는 2,054개였다. `actions/setup-python` 은 `site-packages`(pip)를 그 폴더 안에 둔다. python.org 의 3.15.0 소스의 `Lib/` 는 2,052개다(실측). 파일 수는 설치마다 다르다. 그래서 표를 "같다가 아닌 파일의 상대 경로와 판정"으로 바꿨다. 표에 없는 파일이 다르게 판정되면 실패, 표에 있는 파일이 다른 판정을 받아도 실패다. 표에 있는데 말뭉치에 없는 파일은 실패가 아니다. 같다고 읽힌 파일 수에는 하한(`min_same = 1900`)만 둔다. `--skip-dir site-packages` 로 표준 라이브러리가 아닌 폴더를 말뭉치에서 뺀다. 이 장비의 설치와 python.org 의 소스에서 다른 파일의 목록이 같았다(실측. 버전 지정 없음 1개, 3.9 는 93개, 3.11 은 63개, 3.13 은 57개). CI 의 설치에서 같은지는 CI 가 본다(미확인).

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
- 초판은 `ruff_python_parser` 가 crates.io 에 없어 git 의존으로 받는다고 적었다. 틀렸다(지적 23). crates.io 에 0.0.25 가 있고 설명은 "internal component crate of Ruff" 다(실측, `cargo search`). 시제품을 crates.io 판(`=0.0.25`)으로 바꿔 다시 쟀고 숫자는 같다. 320 MB git 체크아웃은 필요 없다. 내부 crate 라 API 약속이 없다는 점은 그대로다. 버전을 `=` 로 고정하고 올릴 때마다 `compare.py --expect` 를 돌린다.

ruff 가 표준 라이브러리에서 다르게 본 파일 하나는 `test_lazy_import/data/badsyntax/lazy_future_import.py` 다. CPython 은 `lazy from __future__ import` 를 오류로 보고 ruff 는 통과시킨다. 일부러 만든 잘못된 문법 자료다. 23차 리뷰 뒤 Rust 판이 이 문법을 스스로 거절해 이 차이는 없어졌다(부록 W).

대상 버전을 준 결과다. 기준은 CPython 3.15 의 `ast.parse(feature_version=...)` 다.

| `python` | 같다 | Rust 판만 오류 | 둘 다 오류, 줄이 다름 | Python 판만 오류 | import 목록이 다름 |
|---|---|---|---|---|---|
| 3.9 | 1,958 | 54 | 39 | 0 | 0 |
| 3.11 | 1,988 | 58 | 5 | 0 | 0 |
| 3.13 | 1,994 | 54 | 3 | 0 | 0 |

이 말뭉치에서는 차이가 한 방향이다. ruff 가 더 엄격하다. CPython 의 `feature_version` 은 일부 문법만 버전으로 거르고, ruff 는 `lazy import`(3.15), f-string 안의 같은 따옴표(3.12), 첨자 안의 별표 식(3.11), 괄호 없는 여러 예외(3.14)도 거른다. 사용자 결정 5에 따라 이 차이는 의도된 차이로 기록한다(9.3절의 `py-version-strict`). `python = "3.11"` 인 서비스가 3.12 문법을 쓰면 지금은 통과하고 Rust 판에서는 A12 가 난다.

반대 방향의 차이도 있다. 표준 라이브러리가 드러내지 못했을 뿐이다(지적 9). CPython 이 거절하는데 ruff 의 파서가 통과시키는 입력을 리뷰가 둘 찾았다. 없는 future 기능(`from __future__ import annotationss`)과 주석 안의 NUL 문자다. 둘 다 시제품의 읽기에서 직접 거절하게 했고 기준과 같아졌다(실측, 임시 사례 5개 중 5개 일치). 같은 종류가 더 있을 수 있다. CPython 이 구문 트리를 만든 뒤에 거절하는 입력은 ruff 의 파서가 모른다. 그래서 "Rust 판이 항상 더 엄격하다"고 말하지 않는다. 4층 비교에서 "Python 판만 오류"가 나오면 하나씩 읽기에 더한다.

**지원 범위 밖의 버전은 받지 않는다(2차 리뷰 11번).** 시제품은 `python` 의 부 버전을 숫자로만 바꿔 파서에 넘겼다. `ruff_python_parser` 0.0.25 가 아는 대상은 3.7 부터 3.15 까지이고 그 밖의 값에는 버전별 문법 검사가 없다. 그래서 `python = "3.5"` 에서 3.6 부터 되는 변수 주석(`ncalls: str`)이 통과했다(리뷰가 `pstats.py` 로 확인). CPython 의 `feature_version=(3, 5)` 는 거절한다. "엄격하게 본다"(사용자 결정 5)면서 범위 밖에서는 조용히 느슨해지는 것은 맞지 않으므로 설정 오류(A11)로 했다. 문구는 지원 범위를 적고, 더 새 버전이면 bcode 를 올리라고 알린다. Python 판은 `"3.5"` 와 `"3.99"` 를 받으므로 이 설정에서는 두 판의 결과가 다르다(9.3절의 `py-version-range`). 숫자로 적은 `python = 3.10` 은 두 판 모두 A11 이다.

### 7.3 TypeScript, JavaScript: node 와 typescript 패키지 (실측)

**사용자 결정(2026-12-22).** Rust 판도 TypeScript, JavaScript 파일을 Python 판과 똑같이 `node` 와 프로젝트(또는 blueprint)의 `typescript` 패키지로 읽는다. 사용자의 말은 이렇다. "TS/JS 에서는 node 와 typescript 가 설치가 되어 있어야 하니깐 문제될 것이 없다. 그렇게 하자." 앞의 "JSDoc 은 직접 검사기로 유지" 결정을 대체한다.

**왜 바꿨나.** 앞 판은 `oxc_parser` 0.163.0 으로 코드를 읽고, JSDoc 을 손으로 쓴 코드로 읽고, 두 파서가 다르게 읽는 자리를 메우려고 파일 원문에서 의존을 다시 찾았다. tsc 가 읽는 것을 다른 도구로 다시 짓는 일이었다. 5차부터 13차까지 독립 리뷰가 돌 때마다 tsc 와 다르게 읽는 새 반례가 나왔고 지적의 대부분이 이 읽기였다(부록 F~M). 전제를 네 번 바꿨고 그때마다 미승인 예외 분류가 늘었다(`jsdoc-superset`, `jsdoc-catch`, `jsdoc-once`, `escaped-name-refused`, `jsdoc-too-long`, `text-superset`, `oxc-looser`). tsc 의 결과를 그대로 쓰면 같은 읽기가 구조에서 나온다. 증명할 것이 없다.

**구조.**

- **스크립트는 파일 하나다.** `crates/structure/adapter/outbound/src/ts_reader.js`(3,863바이트). Python 판은 TypeScript 를 처음 읽을 때 이 파일을 읽고(`ts_reader()`), Rust 판은 `include_str!` 로 실행 파일에 넣는다(`tsc.rs`). 두 판의 스크립트가 어긋날 수 없다.
- **호출은 Python 판과 같다.** `node -e <스크립트> <base...>` 를 돌리고 stdin 으로 파일 경로 목록을 JSON 으로 넘긴다. base 는 `typescript` 패키지를 찾을 폴더 셋이다. 설정 파일의 폴더와 소스 루트는 두 판이 같다. 첫째 base 는 Python 판에서는 blueprint 폴더(`archcheck.py` 의 두 단 위)이고, Rust 판에서는 `bcode` 실행 파일이 놓인 폴더다(링크로 불렸으면 링크가 가리키는 파일의 폴더). node 는 base 에서 위로 올라가며 `node_modules/typescript` 를 찾으므로 플러그인의 `bin/bcode` 도, 개발 빌드의 `target/<프로필>/bcode` 도 blueprint 폴더에서 `npm ci` 로 깐 패키지를 찾는다. 실행 파일의 자리를 알 수 없으면 node 를 부르지 않고 그 루트를 검사하지 못했다고 남긴다(부록 N 3번).
- **패키지 찾기는 node 에 맡긴다.** base 마다 `require.resolve('typescript', {paths: [base]})` 하고, 오류가 `MODULE_NOT_FOUND` 이면서 첫 줄이 `Cannot find module 'typescript'` 일 때만 다음 base 로 간다. 찾은 뒤의 오류(초기화 throw, 권한, 깨진 `main`, 객체가 아닌 내보낸 값)는 다음 base 로 넘어가지 않고 load 오류다. NODE_PATH 는 `require.resolve` 가 본다. 한 base 안에서 node 가 읽지 못한 폴더나 `package.json` 을 "없음"으로 보고 위 폴더로 올라가는 것도 node 의 규칙 그대로 따른다(부록 O 의 남은 위험).
- **출력 꼴은 하나다.** `ts_reader.js` 머리 주석에 적었다. Rust 판은 serde 타입(`deny_unknown_fields`)으로, Python 판은 `fits()` 로 응답 전체를 검사한다. 키가 더 있거나 모자라거나, 배열 자리에 다른 값이, 줄 자리에 0~2^32 밖의 수나 bool 이, 글 자리에 null 이 오거나, 결과의 파일이 넘긴 파일과 다른 집합이면 도구 오류이고 결과를 하나도 반영하지 않는다. stdout 이 UTF-8 이 아니어도 같다.
- **포트는 `ScriptPort` 하나다(5절).** `structure-application` 의 `Run` 이 Python 판의 `run` 과 같은 순서로 부른다. 전체 검사는 루트의 파일을 나열한 뒤, 파일 지정 검사는 대상 파일을 루트별로 모은 뒤 한 번에 넘긴다. 루트마다 node 는 한 번 돈다. 자리가 틀린 파일(A01, A02)도 목록에 든다. Python 판이 그렇게 한다.
- **결과는 옮기기만 한다.** `imports` 는 `RawImport::Specifier`, `emptyCatches` 는 L01 의 줄, `diagnostics` 의 첫 항목은 A12 다. A12 의 문장은 `<tsc 의 문장> (TypeScript <버전>)` 이고 Python 판과 글자까지 같다. 파일을 node 가 읽지 못하면 A12 "파일을 읽을 수 없다: <node 의 문장>" 이다. 줄 번호는 tsc 가 센 값이다. Rust 판에는 ECMAScript 의 줄 세기, 괄호 세기, 이름 글자 표가 남아 있지 않다.

**검사하지 못한 경우(실측. 문구는 Python 판과 같다).** 전부 `Gap`(6절)이 되어 `check` 는 1, 훅은 2 로 끝난다. 줄 머리는 `check` 에서 `archcheck: 일부 파일을 검사하지 못했다. `, 훅에서 `bcode: 일부 파일을 검사하지 못했다. ` 이고 훅은 끝에 "이 사실을 사용자에게 알린다"를 붙인다. 자리 판정(A01, A02)은 컴파일러 없이도 한다.

| 경우 | 문구 | 그 루트를 다시 묻는가 |
|---|---|---|
| `node` 가 PATH 에 없다 | node 를 찾지 못해 TypeScript 파일을 검사할 수 없다. Node.js 를 설치한다 | 묻지 않는다 |
| `node` 를 띄우지 못했다(권한 등) | node 를 실행하지 못해 TypeScript 파일을 검사할 수 없다: <운영체제의 문장> | 묻지 않는다. Python 판은 이 경우도 위의 "찾지 못해" 문구를 쓴다 |
| `typescript` 패키지가 세 base 어디에도 없다 | typescript 패키지를 찾지 못해 TypeScript 파일을 검사할 수 없다. 서비스에서 npm install 을 하거나 blueprint 에서 npm ci 를 한다 | 묻지 않는다 |
| 찾은 `typescript` 를 불러오지 못했다 | typescript 패키지를 불러오지 못해 TypeScript 파일을 검사할 수 없다: <자리>: <오류 첫 줄>. 진입점을 정하지 못했으면 <자리> 는 고정 표기 `require.resolve('typescript')` 이고 패키지의 자리는 node 의 말에 있다(부록 Q 5번). 불러오다 던졌으면 찾은 파일이다 | 묻지 않는다 |
| 찾은 `typescript` 에 파서(`createSourceFile`)가 없다(TypeScript 7). 같은 폴더의 `typescript6`, `@typescript/typescript6`, 다음 base 의 것을 차례로 찾고, 어디에도 없을 때다 | typescript 패키지를 불러오지 못해 TypeScript 파일을 검사할 수 없다: <찾은 파일>: 이 버전에는 검사기가 쓰는 파서가 없다. 서비스에서 npm install -D typescript6@npm:typescript@6 을 하고 이어서 npm rebuild typescript 를 한다 | 묻지 않는다 |
| node 가 0 이 아닌 코드로 끝났다 | TypeScript import 를 읽지 못했다: <stderr 의 앞 300자. 줄바꿈은 " \| " 로 접어 한 줄이다> | 파일마다 다시 묻는다 |
| node 의 출력이 약속한 꼴이 아니다 | TypeScript 컴파일러의 출력이 약속한 꼴이 아니다. 꼴은 `ts_reader.js` 머리 주석이고 두 판의 수용 규칙은 하나다(부록 Q) | 파일마다 다시 묻는다 |

넷째 줄은 Python 판의 동작을 그대로 옮긴 것이다. 컴파일러가 스택을 다 써서 죽는 파일(괄호 200,000겹)이 루트에 하나 있으면 첫 실행이 통째로 실패하고, 두 판 모두 파일마다 node 를 다시 돌려 그 파일만 검사하지 못한 것으로 남긴다. 다른 파일의 위반은 보고된다. 그런 루트에서는 node 가 파일 수만큼 돈다. 여러 번 실패하면 마지막 이유 하나만 알린다. 이것도 Python 판과 같다.

**짝 없는 서로게이트.** tsc 는 `'pg/\uD800/x'` 같은 모듈 이름을 그 값 그대로 내놓는다. Rust 의 문자열은 그 값을 담지 못하고, 다른 글자로 바꾸면 다른 모듈 이름과 같아진다(8차 리뷰 11번). 두 판은 node 의 응답을 같은 규칙으로 받는다(부록 Q). 응답 전체가 꼴에 맞을 때에만 서로게이트가 든 파일 결과를 그 파일의 A12 로 두고, 다른 파일의 결과는 남긴다. 꼴 오류가 하나라도 있으면 응답 전체가 도구 오류다. 17차 리뷰 전에는 Python 판이 그 값으로 규칙을 판정해 미승인 예외(`surrogate-refused`)였다.

**Rust 판만 다른 자리는 하나다.**

- **UTF-8 로 적을 수 없는 경로.** 파일 목록은 JSON 이라 그런 경로를 넘기지 못한다. node 에 넘기지 않고 그 파일을 A12 로 알린다. Python 판은 깨진 이름을 넘기고 node 가 그 파일을 열지 못해 A12 가 된다(추정. 돌려 보지 않았다. macOS 의 APFS 는 그런 이름을 만들지 못한다).

**Windows(미확인. 실행하지 않았다).**

- 명령줄 길이. `-e` 로 넘기는 스크립트는 3,863바이트이고 base 경로 셋이 붙는다. Windows 의 `CreateProcess` 한도는 32,767자다(문서 지식). 파일 목록은 명령줄이 아니라 stdin 으로 간다.
- 인자의 따옴표. 스크립트에는 큰따옴표와 줄바꿈이 있다. Rust 표준 라이브러리의 `Command` 는 인자를 MSVC 런타임의 규칙으로 감싼다. Python 의 `subprocess` 도 같은 규칙이다(문서 지식).
- `node` 찾기. `Command::new("node")` 는 Windows 에서 `.exe` 를 붙여 실행 파일의 폴더, 시스템 폴더, PATH 순으로 찾는다. `node.cmd` 같은 셸 래퍼만 있는 설치는 찾지 못한다. Python 판의 `subprocess.run(["node", ...])` 도 같다.
- 출력의 인코딩. 두 판 모두 node 의 stdout 을 UTF-8 로 읽고, 읽지 못하면 꼴 오류다. stderr 는 두 판 모두 읽지 못한 바이트를 U+FFFD 로 바꿔 읽는다.
- Windows 에서는 확인하지 않는다. 2026-12-24 에 사용자가 GitHub 의 테스트를 모두 없애고 로컬(macOS)에서만 하기로 정했다. 그 전까지는 windows-latest 에서 node 를 부르는 테스트(`crates/app/tests/check.rs`, `hooks.rs`, `structure-infrastructure` 의 fixture 계약)를 포함한 `cargo test` 가 통과했다.

**실측(macOS, Node 24.6.0, typescript 6.0.3, 릴리스 빌드).** 세 말뭉치를 TypeScript 루트의 `ordering/domain` 아래에 두고 두 판의 `check` 를 돌렸다. 외부 의존이 전부 A08 이 되므로 읽은 의존이 출력에 드러난다.

| 말뭉치 | 파일 | 위반 | 두 판의 stderr | Rust 판(초) | Python 판(초) | oxc 판(초) |
|---|---|---|---|---|---|---|
| `node_modules/typescript/lib` | 119 | 42 | 20,777바이트가 같다 | 1.1 | 1.1 | 0.45 |
| TSX 말뭉치(excalidraw, query, shadcn) | 7,763 | 29,841 | 17,284,181바이트가 같다 | 3.0 | 3.0 | 1.8 |
| JS 라이브러리 말뭉치 | 12,113 | 2,888 | 1,582,470바이트가 같다 | 3.5 | 4.1 | 1.9 |

- 종료 코드와 stdout 도 같다. 시간은 두 번 잰 것 가운데 둘째 값이다. Rust 판의 시간은 node 가 tsc 로 파일을 읽는 시간이다. Python 판과 같은 일을 하므로 같은 수가 나온다.
- oxc 판(커밋 `217105e`)은 더 빨랐지만 다른 것을 읽었다. 같은 말뭉치에서 위반이 227건, 36,176건, 21,336건이었다. tsc 보다 넓게 읽은 결과다.
- 파일 하나를 검사하는 시간(편집 뒤 훅의 경우)은 Rust 판 108 ms, Python 판 143 ms, oxc 판 4 ms 다(열 번의 중앙값). node 를 띄우고 `typescript` 를 읽어 들이는 데만 102 ms 가 든다.
- 바이너리는 4,781,776바이트에서 3,833,024바이트가 됐다. `Cargo.lock` 의 패키지는 163개에서 108개가 됐다.
- 3층 비교(`diff_cli.py`)는 280개 시나리오를 바이트로 비교해 예외 밖의 차이가 0건이다. TypeScript 의 차이는 없다(17차 리뷰 뒤. 그 전에는 `surrogate-refused` 하나였다).

**지운 것.** `script.rs`(oxc 로 읽기), `jsdoc.rs`(JSDoc 문법), `raw_scan.rs`(원문에서 의존 찾기), `identifier_gap.rs`(이름 글자 표), `js_depth.rs`(괄호 세기), `scripts/gen_identifier_gap.py`, `Parity/fuzz_jsdoc.py`, `compare.py` 와 `probe` 의 TypeScript 비교, CI 의 그 단계들, oxc crate 여덟 개(`oxc_allocator`, `oxc_ast`, `oxc_ast_visit`, `oxc_parser`, `oxc_span`, `oxc_str`, `oxc_syntax`, `oxc_diagnostics`). 앞 판의 설명은 이 문서의 커밋 `217105e` 에 있다.

### 7.4 JSDoc 읽기 (대체됨)

2026-12-22 의 결정(7.3절)으로 대체됐다. JSDoc 의 의존, JSDoc 안의 빈 catch, JSDoc 타입의 문법 오류는 TypeScript 컴파일러가 읽은 그대로다. `badjsdoc.jsx` 의 A12(사용자 결정 3)도 tsc 의 진단이다. 손으로 쓴 JSDoc 읽기(`jsdoc.rs`, `raw_scan.rs`)와 그 규칙, 한도(주석 32 KiB), 말뭉치 수치는 지웠다. 그 기록은 커밋 `217105e` 의 이 절과 부록 F~M 에 있다.

### 7.5 깊게 중첩된 입력 (실측)

Rust 는 스택 넘침을 잡지 못한다. 초판의 대책은 "런처가 비정상 종료 코드를 2 로 바꾼다"였다. 이 대책은 틀렸다(지적 7). PostToolUse 훅이 2 로 끝나도 편집은 이미 됐고, 프로세스가 죽으면 그 실행의 다른 위반도 사라진다. 죽지 않게 하는 쪽으로 바꾼다.

아래 표는 시제품에 두 가지를 넣고 잰 기록이다. 시제품의 한도는 문자열과 주석을 가리지 않고 괄호를 셌다(이 결함은 표 아래의 설계에서 고쳤다). 구문 해석을 스택 크기를 정한 스레드에서 돌리는 것과, 괄호 중첩이 한도를 넘는 파일을 파서에 넘기지 않고 구문 오류로 돌려주는 것이다. 표의 "통과"는 프로세스가 정상 종료하고 구문을 해석했다는 뜻이고, "죽음"은 신호(SIGABRT)로 끝났다는 뜻이다. 빈 칸은 재지 않았다.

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

설계이고, 전부 구현했다.

1. **괄호 한도(Python).** 파서에 넘기기 전에 괄호 깊이를 센다. 한도를 넘으면 그 줄에 A12 를 낸다("괄호가 N겹 넘게 중첩돼 해석하지 않는다"). 정상적인 거절이고 프로세스는 계속 돈다. 한도는 200 이다(CPython 과 같다). TypeScript 와 JavaScript 에는 한도가 없다. node 가 읽고(7.3절), 깊은 입력에서는 node 가 `RangeError: Maximum call stack size exceeded` 로 끝난다. bcode 는 죽지 않고 그 파일을 검사하지 못했다고 알린다.
2. **스택 1 GiB 스레드.** `bcode check` 는 검사 전체를 스택을 1 GiB 로 정한 스레드에서 돌린다(`structure-infrastructure` 의 `on_parser_stack`). 예약만 하고 쓴 만큼만 실제 메모리가 든다(추정. Linux 의 엄격한 overcommit 설정에서는 스레드를 만들지 못할 수 있다. 그때는 오류를 쓰고 1 로 끝난다. 통과하지 않는다).
3. **패닉은 A12.** release 프로필에서 `panic = "abort"` 를 뺐다. `SyntaxPort` 의 구현이 파서를 부르는 자리를 `catch_unwind` 로 싸서 파서의 패닉을 그 파일의 A12 로 바꾼다. 다른 파일의 결과는 남는다.
4. **그래도 죽는 경우.** 1 GiB 를 넘기는 입력(수 MB 짜리 사슬)이 있으면 프로세스가 죽는다. 훅에서는 막지 못하는 오류가 되어 그 편집에 대한 알림이 가지 않는다. CI 는 0 이 아닌 종료 코드를 실패로 보므로 병합은 막힌다. 이 남은 구멍을 프로세스 분리로 막을지는 열린 결정이다(12절).

**문자열과 주석 속의 괄호는 세지 않는다(2차 리뷰 12번).** 시제품은 글자만 보고 세어서, 문자열 속의 닫는 괄호가 실제 중첩을 상쇄했다. TypeScript 에서 `(")" + ` 를 되풀이하면 구문 트리는 깊어지는데 센 깊이는 1을 넘지 않았다. 언어마다 다르게 고쳤다.

- **Python 은 파서와 같은 렉서로 센다.** `ruff_python_parser::lexer::lex` 가 공개돼 있다. 파서를 부르기 전에 토큰만 뽑아 여는 괄호와 닫는 괄호 토큰으로 깊이를 센다. 문자열, 주석, f-string 의 글자는 괄호 토큰이 아니고, f-string 의 식 안에 있는 괄호는 토큰이므로 센다. 파서가 보는 것과 같은 토큰이므로 어긋날 수 없다. 같은 자리에서 들여쓰기도 100단을 한도로 센다. 두 한도 모두 CPython 토크나이저의 값이다(`too many nested parentheses`, `too many levels of indentation`). 렉서는 재귀하지 않는다. 테스트 `brackets_inside_strings_and_comments_do_not_cancel_real_nesting` 이 `(')' + ` 400번, 줄마다 `( # )` 400번, f-string 의 식 안 300겹이 거절되고 문자열 속 여는 괄호 5,000개는 통과하는 것을 확인한다.
- **TypeScript 와 JavaScript 는 세지 않는다.** 앞 판은 `js_depth.rs` 로 직접 훑어 1,000겹에서 거절했다. 2026-12-22 에 지웠다. 위 표의 TypeScript 줄은 oxc 로 읽던 때의 기록이다.

**개발 빌드에서도 의존 crate 는 최적화한다.** `[profile.dev.package."*"] opt-level = 3`. 최적화하지 않은 파서는 스택을 훨씬 많이 써서 1 GiB 에서도 `not` 백만 겹에 죽는다(실측. 이 설정 전에 테스트가 SIGABRT 로 끝났다). 테스트가 배포판의 동작을 말하게 하려는 설정이다.

확인한 것이다(실측. `crates/app/tests/check.rs` 가 실행 파일로 돌린다).

| 입력 | 결과 |
|---|---|
| Python `(((…)))` 200,000겹과 위반이 있는 다른 파일 | 종료 코드 1. `deep.py:1` 에 A12 "괄호가 200겹 넘게". 다른 파일의 A08 도 보고되고 "위반 2건" |
| TypeScript `(((…)))` 200,000겹과 위반이 있는 다른 파일들 | 종료 코드 1. "일부 파일을 검사하지 못했다. TypeScript import 를 읽지 못했다: …RangeError…". 다른 파일의 위반 다섯 건도 보고된다. Python 판의 출력과 같다. 문구 뒤에 붙는 node 의 덤프는 넘친 자리가 실행마다 달라 `diff_cli.py` 가 바이트로 비교하지 못한다. 20차 리뷰 뒤 그 시나리오를 빼고 같은 계약을 두 판의 테스트 `a_file_that_crashes_the_compiler_fails_the_run_and_the_rest_is_still_judged`(`crates/app/tests/check.rs`, `tests/test_archcheck.py`)가 본다. 파일을 넣기 전의 stderr 뒤에 "검사하지 못했다" 한 줄만 더해지고 종료 코드는 1 이다 |
| Python `not` 백만 겹 | 종료 코드 0. 죽지 않는다 |

guard 훅은 소스를 해석하지 않는다. 경로와 명령 문자열만 본다. 이 절의 위험은 `post-edit`, `post-bash`, `check` 에만 있다.

### 7.6 빌드 크기와 시간 (실측)

시제품의 `parity/measure_build.sh` 결과다(시제품과 함께 지웠다. 커밋 `1b5b4b3` 에 있다). 후보마다 빈 target 폴더에서 release 로 빌드했다. 프로필은 `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `strip`, 패닉은 unwind 다. 의존 소스는 미리 받았다.

| 기능 | 빌드(초) | 바이너리(바이트) | 의존 crate 수 |
|---|---|---|---|
| 없음(빈 CLI + serde_json) | 4 | 477,360 | 6 |
| py-ruff | 8 | 1,873,360 | 69 |
| py-rustpython | 16 | 2,864,480 | 84 |
| py-treesitter | 5 | 1,024,592 | 19 |
| ts-oxc(JSDoc 파서 포함) | 25 | 1,493,296 | 111 |
| py-ruff + ts-oxc(권고 조합) | 25 | 2,872,352 | 153 |

시간은 한 번씩 잰 값이고 초 단위 차이는 의미가 없다. macOS arm64 한 대상의 값이다.

구조 검사를 옮긴 뒤의 `bcode`(`check` 만 있다. `toml`, `regex`, 유니코드 정규화, `lexopt` 가 더해졌다)는 같은 프로필, 같은 장비에서 4,392,560 바이트다(실측. `cargo build --release -p bcode`, 의존을 미리 빌드한 상태에서 17초). 시제품의 권고 조합보다 1.5 MB 크다. guard, scaffold, 훅을 더하면 `serde_json` 만큼 더 커진다(재지 않았다).

세 컨텍스트를 모두 넣고 oxc 를 뺀 지금의 `bcode` 는 3,833,024바이트다(실측. 2026-12-22. oxc 가 있던 커밋 `217105e` 는 4,781,776바이트). 위 표의 ts-oxc 줄은 지금 쓰지 않는 조합의 기록이다.

### 7.7 권고

- Python 은 `ruff_python_parser`(crates.io, 버전 고정). 세 후보 중 유일하게 대상 버전을 지정할 수 있고 표준 라이브러리 2,051개 중 2,050개가 기준과 같았다.
- TypeScript 와 JavaScript 는 파서 crate 를 쓰지 않는다. `node` 와 `typescript` 패키지로 읽는다(7.3절. 2026-12-22 의 사용자 결정). 앞의 권고는 `oxc_parser` 와 직접 쓴 JSDoc 파서였다.
- `Cargo.toml` 은 `toml` crate, Swift 와 Kotlin 은 지금의 줄 기반 판정을 `regex` 로 그대로 옮겼다. 23개 fixture 에서 두 판의 `check` 출력을 통째로 비교하면 20개가 글자까지 같고, 나머지 3개(`python_edge`, `python_old`, `typescript_edge`)는 A12 상세의 꼬리(파서가 붙인 영어 문장)만 다르다(실측). 9.2절이 정한 정규화 대상이다.
- `toml` crate 1.2 는 TOML 1.1 을 읽는다. Python 의 `tomllib` 은 1.0 이다. 1.1 에서만 되는 문법(줄을 넘는 인라인 표, 인라인 표의 끝 쉼표, `\e`, `\xHH`)을 쓴 `archcheck.toml` 이나 `Cargo.toml` 은 Python 판에서 오류이고 Rust 판에서 읽힌다(문서 확인. 실행해 보지 않았다). 9.3절의 `toml-newer` 다.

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
| Windows x64 | `x86_64-pc-windows-msvc` | |
| Windows ARM64 | `aarch64-pc-windows-msvc` | Windows 10 on ARM 은 x64 를 에뮬레이션하지 않는다(x86 만 한다. x64 는 Windows 11 부터다). x64 하나로는 Claude Code 가 지원한다고 적은 Windows 10 ARM64 를 덮지 못한다(2차 리뷰 8번) |
| Windows 선택기 | `i686-pc-windows-msvc` | `bcode.exe`. 장비를 보고 위 둘 중 하나를 실행한다(8.3절). 32비트 x86 은 x64 와 ARM64 의 Windows 10, 11 모두에서 돈다(문서 확인. 빌드와 실행은 해 보지 않았다) |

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
├── bcode                  macOS, Linux 용 선택 스크립트(sh)
├── bcode-Darwin-arm64
├── bcode-Darwin-x86_64
├── bcode-Linux-x86_64
├── bcode-Linux-aarch64
├── bcode.exe              Windows 용 선택기(32비트 x86)
├── bcode-Windows-x64.exe
└── bcode-Windows-arm64.exe
```

```sh
#!/bin/sh
# 이 장비에 맞는 bcode 실행 파일을 골라 그대로 넘긴다. PATH 에서 아무것도 찾지 않는다.
for uname in /usr/bin/uname /bin/uname; do
  [ -x "$uname" ] && break
done
case "$0" in
  */*) here="$0" ;;
  *) here="./$0" ;;
esac
system="$("$uname" -s)"
case "$system" in
  # Git Bash. 장비는 옆의 선택기가 고른다.
  MINGW* | MSYS* | CYGWIN*) bin="$here.exe" ;;
  *) bin="$here-$system-$("$uname" -m)" ;;
esac
if [ ! -x "$bin" ]; then
  echo "bcode: 이 장비용 실행 파일이 없다: ${bin##*/}" >&2
  [ "${1:-} ${2:-}" = "hook guard" ] && exit 2
  exit 1
fi
exec "$bin" "$@"
```

- macOS 와 Linux 에서는 `bin/bcode` 가 실행된다. 스크립트는 고르기만 하고 `exec` 한다. 종료 코드를 바꾸지 않는다.
- **스크립트는 PATH 에서 아무것도 찾지 않는다(2차 리뷰 5번).** 앞 판은 `uname` 을 이름만으로 네 번 불렀다. 훅이 물려받은 PATH 의 앞쪽에 다른 `uname` 이 있으면 guard 가 시작되기도 전에 그것이 실행되고, PATH 가 비어 있으면 지원 장비에서도 실행 파일을 고르지 못한다. 8.5절의 "PATH 에서 찾는 길을 두지 않는다"와 맞지 않았다. `uname` 을 절대 경로 둘 가운데 있는 것으로 부르고, 나머지는 셸의 내장 명령(`[`, `echo`, `exec`)만 쓴다. 이 스크립트를 macOS 에서 돌려 보았다(실측). `env -i PATH=/nonexistent` 에서 `check` 가 0 으로 끝나고, 가짜 `uname` 만 든 폴더를 PATH 로 줘도 가짜가 실행되지 않으며, 맞는 실행 파일이 없으면 2 로 끝난다. Linux 에서 `uname` 이 두 경로 가운데 하나에 있는지는 확인하지 않았다(추정. Debian, Ubuntu 는 `/usr/bin/uname`, Alpine 은 `/bin/uname` 이다). 둘 다 없으면 실행 파일을 찾지 못해 2 로 끝난다.
- 스크립트의 원본은 소스에 `launcher/bcode.sh` 로 커밋한다(3단계). CI 가 만들어 내는 파일이 아니라 리뷰한 파일을 그대로 복사한다. 배포 검증이 이 파일을 대조한다(8.4절).
- Windows 에서는 같은 경로가 `bin/bcode.exe` 로 풀려야 한다. **이 부분이 미확인이다.** Node 의 프로세스 실행(libuv)은 확장자 없는 이름에 `.com`, `.exe` 를 붙여 찾고 글자 그대로의 이름은 시도하지 않는다고 기억한다(추정. 확인하지 않았다). Claude Code 가 그 방식으로 실행하는지도 모른다.
- **`bcode.exe` 는 선택기다(2차 리뷰 8번).** exec form 은 파일 하나를 가리키므로 Windows 에서도 "장비를 보고 고르는 일"을 누군가 해야 하는데 셸이 없다. 32비트 x86 으로 빌드한 작은 실행 파일이 그 일을 한다. Windows 가 32비트 프로세스에 주는 환경 변수 `PROCESSOR_ARCHITEW6432` 로 장비의 실제 아키텍처를 알아내 옆의 `bcode-Windows-x64.exe` 나 `bcode-Windows-arm64.exe` 를 같은 인자와 표준 입출력으로 실행하고 그 종료 코드로 끝난다. 실행하지 못하면 이유를 쓰고 2 로 끝난다. 이 선택기는 `crates/` 밖의 별도 crate 로 둔다(구조 검사 대상이 아니다. 업무 판단이 없는 배포 도구다). 대안은 `bcode.exe` 자체를 32비트 x86 으로 빌드하는 것이다. 파일이 하나로 줄지만 32비트 주소 공간에서는 1 GiB 스택(7.5절)을 예약하지 못할 수 있다. 어느 쪽으로 할지는 사람이 정할 일이라 열린 결정으로 올렸다(12절). 이 문서는 선택기를 기본값으로 적는다. 선택기도 대안도 빌드해 보지 않았다.

미확인이므로 두 경우를 다 정해 둔다.

| Windows 실기 시험 결과 | 쓰는 방식 |
|---|---|
| exec form 이 `bin/bcode.exe` 를 실행한다 | 위 설계 그대로 |
| 실행하지 못한다 | shell form 한 줄 `. "${CLAUDE_PLUGIN_ROOT}/hooks/guard.cmd"` 로 바꾼다. `sh` 에서는 `.` 이 파일을 읽어 들이는 명령이고 PowerShell 에서는 `.` 이 실행 연산자다. `guard.cmd` 는 `sh` 와 `cmd.exe` 양쪽에서 읽히는 3줄짜리 파일로, 훅마다 하나 둔다(`sh` 의 `.` 은 인자를 넘기지 못한다) |

둘째 방식도 실행해 보지 않았다(추정). 어느 쪽이든 3단계의 완료 조건에 Windows 실기 시험을 넣는다. Git Bash 가 있는 Windows 와 없는 Windows 둘 다에서 한다. 실패하면 PreToolUse 훅은 `onFailure: "block"` 때문에 모든 도구 호출을 막는다. 조용히 통과하지는 않는다.

Windows 에서 더 할 일이다.

- 훅의 matcher 에 `PowerShell` 을 더한다. Git Bash 가 없으면 셸 명령이 PowerShell 도구로 가므로, 지금의 `Bash` matcher 만으로는 guard 와 post-bash 가 돌지 않는다.
- guard 의 명령 낱말 가르기(`shlex.split`)를 PowerShell 문법에서도 보호 경로가 드러나게 한다. 백슬래시 경로를 `/` 로 바꿔 패턴과 맞춘다.
- 경로. 드라이브 문자, `\\?\` 접두사, 대소문자를 구분하지 않는 볼륨, 심볼릭 링크 대신 쓰이는 정션. Windows 에서는 테스트하지 않는다(2026-12-24 부터).
- post-bash 는 `git` 이 없을 수 있다. 그때는 계약대로 레포 전체를 검사한다.

### 8.4 바이너리와 리뷰한 소스의 대응

초판의 절차는 바이너리 태그에서 빌드하고, 해시를 적은 커밋을 뒤에 따로 만들었다. 그 사이에 규칙이나 소스가 바뀌어도, 잘못된 산출물의 해시가 들어가도 런처의 해시 대조는 통과한다(지적 6). 해시가 같다는 것은 파일이 바뀌지 않았다는 것만 말한다.

바꾼 절차다.

1. 리뷰가 끝난 main 의 커밋에 소스 태그 `src-v0.3.0` 을 붙인다.
2. `release.yml` 이 그 태그의 커밋에서만 돈다. 일곱 대상(8.2절)을 `cargo build --release --locked` 로 빌드한다. 도구 버전은 `rust-toolchain.toml` 로 고정한다.
3. 바이너리는 빌드한 커밋의 해시와 `rules/rules.toml` 의 sha256 을 안에 담는다(`bcode version --json`). 규칙 표는 같은 빌드에서 `build.rs` 가 생성하므로 규칙과 바이너리는 한 커밋에서 나온다.
4. `bin/` 에 들어가는 **모든 파일**에 GitHub 의 빌드 출처 증명을 만든다(`actions/attest-build-provenance`). 바이너리 일곱과 선택 스크립트 `bin/bcode` 다. 증명은 산출물의 해시를 저장소, 워크플로, 커밋에 묶는다.
5. CI 가 배포 트리를 러너 안에서 지금의 `stable` 을 잇는 커밋으로 만들고 배포 태그 `v0.3.0` 을 붙인다. 이때는 아직 올리지 않는다. 배포 트리는 소스 태그의 플러그인 파일에 `bin/` 을 더하고, `.claude-plugin/marketplace.json` 의 플러그인 `source` 를 `"./"` 로 적은 것이다(아래 "기본 설치 명령"). `SHA256SUMS` 는 배포 트리에 넣지 않는다. 러너의 임시 폴더에 만들어 Release 에만 올린다. 트리에 넣으면 `bin/` 밖에 소스 태그에 없는 파일이 생겨 6번의 넷째 확인과 맞지 않는다(4차 리뷰 17번).
6. `scripts/verify_release.sh` 가 대응을 확인한다. **공개하기 전에 돌린다(4차 리뷰 18번).** `release.yml` 은 `verify_release.sh --local v0.3.0` 으로 러너 안의 커밋과 `bin/` 을 먼저 대조하고, 통과한 뒤에만 배포 태그를 밀고 Release 를 만든다. 그다음 `verify_release.sh v0.3.0` 으로 공개된 것을 한 번 더 본다. 뒤의 명령은 누구든 다시 돌릴 수 있다. 앞 판은 태그와 Release 를 올린 뒤에 검증했다. 검증이 실패해도 사용자는 이미 받을 수 있었고, 같은 버전의 재시도는 이미 있는 태그와 부딪혔다. 이미 낸 버전의 소스 태그를 다시 밀면 `preflight` 가 빌드 전에 멈춘다. 확인하는 것은 아래 다섯이고, 공개된 것을 볼 때는 Release 의 파일이 태그의 `bin/` 과 같은지도 본다. 받은 실행 파일은 출처 증명을 확인한 뒤에만 실행한다.
   - `bin/` 의 파일 목록이 정확히 여덟 개(위 그림)다. 더 있거나 덜 있으면 실패다.
   - `bin/` 의 파일마다 `gh attestation verify` 로 증명의 커밋이 `src-v0.3.0` 인지 본다. 선택 스크립트도 포함한다.
   - **`bin/bcode` 가 소스 태그의 `launcher/bcode.sh` 와 바이트까지 같다(2차 리뷰 6번).** 앞 판은 바이너리의 증명만 보고 소스 대조에서 `bin/` 을 통째로 뺐다. 그러면 바이너리 다섯을 그대로 두고 선택 스크립트만 바꿔도 검증이 통과한다. 훅과 서비스 CI 가 맨 먼저 실행하는 것이 이 스크립트다. 리뷰한 원본과 직접 대조한다.
   - 배포 트리에서 `bin/` 을 뺀 나머지가 소스 태그의 파일과 같다. 다른 것이 허용되는 파일은 `.claude-plugin/marketplace.json` 하나이고, 그 차이는 플러그인 `source` 값 하나여야 한다(소스 태그의 값을 `"./"` 로 바꾼 결과와 바이트까지 같은지 본다).
   - 러너에서 돌 수 있는 바이너리의 `version --json` 이 소스 태그의 커밋과 `rules.toml` 해시를 말한다.

**기본 설치 명령이 바이너리 있는 트리를 가리키게 한다(2차 리뷰 7번).** 지금 설치 문서의 기본 명령 `/plugin install bcode --marketplace ghingtae/tool-rust-blueprint-bcode` 에는 ref 가 없다. ref 가 없으면 기본 브랜치의 `marketplace.json` 을 읽고, 거기 적힌 `source: "./"` 는 그 브랜치의 트리다(문서 확인). 소스 브랜치에는 `bin/` 이 없으므로, 3단계에서 훅을 실행 파일로 바꾼 뒤에는 이 명령으로 설치한 플러그인의 guard 가 실행 파일을 찾지 못하고 모든 도구 호출을 막는다. 고치는 방법은 기본 브랜치의 마켓플레이스가 배포 태그를 가리키게 하는 것이다.

- main 의 `.claude-plugin/marketplace.json` 은 플러그인 `source` 를 `{"source": "github", "repo": "ghingtae/tool-rust-blueprint-bcode", "ref": "v0.3.0", "sha": "<배포 커밋>"}` 로 적는다. ref 없이 마켓플레이스를 더한 사용자도 배포 트리를 받는다. `sha` 를 함께 적으면 Claude Code 가 맞지 않는 내려받기를 거절한다(문서 확인).
- 이 두 값(ref, sha)은 배포가 끝나야 정해진다. 검증을 통과한 뒤 두 줄을 바꾸는 PR 을 사람이 연다. 그때 `verify_release.sh` 를 다시 돌려 sha 를 대조하고 병합한다. 그 PR 이 병합되기 전까지 기본 설치는 직전 배포판을 준다. 깨진 상태를 주지 않는다.
- 배포 트리 안의 `marketplace.json` 은 `source: "./"` 다. `ghingtae/tool-rust-blueprint-bcode@v0.3.0` 처럼 태그로 마켓플레이스를 더한 사용자와 서비스 CI 는 그 트리 자신을 받는다. 소스 태그의 파일과 이 한 값이 다르고, 검증이 그 차이를 확인한다.
- 첫 전환(0.2.x 에서 0.3.0)에서는 main 의 `source` 가 `"./"` 인 채로 훅을 실행 파일로 바꾸는 커밋이 들어가면 안 된다. 3단계의 순서를 "마켓플레이스가 `v0.2.x` 태그를 가리키게 먼저 바꾼다 → 훅을 바꾼다 → 배포한다 → 마켓플레이스를 `v0.3.0` 으로 올린다"로 정한다(11절).

이 방식은 Claude Code 로 실제 설치해 확인하지 않았다(미확인. `github` 소스의 `ref` 와 `sha` 가 같은 저장소의 다른 태그를 가리켜도 되는지를 포함한다). 대안은 설치 문서의 모든 명령에 태그를 적고 ref 없는 설치는 지원하지 않는다고 밝히는 것, 그리고 저장소의 기본 브랜치를 배포 브랜치로 바꾸는 것이다. 사람이 정할 일이라 열린 결정으로 올렸다(12절).

사용자와 서비스 CI 가 쓰는 태그는 지금처럼 `v0.3.0` 이다. main 에 CI 가 커밋을 직접 넣는 일은 없다(PR 을 연다). 소스 브랜치에는 바이너리가 들어가지 않으므로 리뷰는 소스 diff 만 본다.

재현 가능한 빌드는 확인하지 않는다. 보증은 4번의 증명이다.

비용도 있다. 배포 태그마다 바이너리 일곱 개가 git 저장소에 쌓인다. 크기는 7.6절의 값에 `toml`, `regex`, 유니코드 표가 더해진 만큼이다(재지 않았다). 배포 커밋은 `stable` 을 이으므로 `stable` 을 통째로 받으면 앞 배포의 실행 파일도 함께 받는다. Claude Code 가 플러그인을 받을 때 다른 태그의 객체까지 받는지는 모른다(미확인). 저장소가 무거워지면 마켓플레이스의 `archive` 소스(sha256 을 고정한 zip)로 바꿀 수 있다. 이 선택은 열린 결정이다(12절).

런처는 실행할 때 해시를 대조하지 않는다. 받는 일이 없으므로 대조할 대상이 없다. 설치된 트리를 믿는 근거는 `hooks.json` 을 믿는 근거와 같고, 그것은 사용자가 고정한 태그다. 태그를 옮길 수 없게 저장소 규칙으로 막고, 팀 설정 템플릿(`templates/settings.json`)의 마켓플레이스 항목에 커밋 해시를 함께 적는 것을 3단계에서 시험한다.

### 8.5 우회 경로를 두지 않는다

초판의 `BCODE_BIN`(환경 변수로 다른 실행 파일을 쓰는 길)을 없앤다(지적 2). 프로젝트 설정의 `env` 로 이 변수를 저장소 안의 파일로 돌리면 해시 검증과 guard 가 함께 사라진다.

- 훅 명령의 경로는 `${CLAUDE_PLUGIN_ROOT}` 치환으로만 정해진다. 환경 변수로 실행 파일을 바꾸는 길, PATH 에서 찾는 길을 두지 않는다. 지금의 훅은 PATH 의 `python3` 을 실행하므로 이 점은 지금보다 좁아진다.
- 실행할 `bcode` 를 바꾸는 환경 변수는 없다. 코드가 직접 읽는 환경 변수는 다음이 전부다. 구조 검사와 `guard` 의 판정은 아무것도 읽지 않는다.

  | 환경 변수 | 읽는 곳 | 쓰임 |
  |---|---|---|
  | `CLAUDE_PLUGIN_DATA` | `update-notice`, `update-refresh` | 받은 답을 두는 곳. 없으면 아무것도 하지 않는다 |
  | `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC` | 같음 | 알림 끄기 |
  | `SystemRoot` | 같음 | Windows 의 curl 자리 |
  | `BCODE_INDEX` | `bcode docs` | 커밋 전 훅이 만들고 있는 커밋의 인덱스를 준다. 조립(`docs-infrastructure`)이 읽어 값으로 넘긴다 |
  | `HOME`(Windows 는 `USERPROFILE`) | `merge-gate` | `cd ~` 를 풀 때의 집 폴더(`std::env::home_dir`) |

  `bcode` 가 띄우는 `git`, `node`, `curl` 은 환경 변수를 그대로 물려받는다.
- 검사기를 개발할 때는 `cargo run -p bcode -- check` 를 쓴다. 훅까지 시험할 때는 `scripts/dev_plugin.sh` 가 로컬에서 빌드한 바이너리로 플러그인 트리를 임시 폴더에 만들고, 그 폴더를 `claude --plugin-dir` 로 연다.
- 대상 목록에 없는 장비에서는 선택 스크립트와 Windows 선택기가 이유를 쓰고 2 로 끝난다. 우회 변수를 알려 주지 않는다. 대상을 더하는 것이 고치는 법이다.
- 선택 스크립트는 `uname` 을 절대 경로로 부른다(8.3절). `bcode` 가 PATH 에서 찾아 실행하는 것은 셋이다. `git`(`post-bash` 훅과 `bcode docs`), `node`(TypeScript, JavaScript 파일을 읽을 때), `curl`(`update-refresh`. Windows 는 `SystemRoot` 아래의 것)이다. `post-bash` 는 `git` 이 없거나 실패하면 레포 전체를 검사한다. PATH 의 `git` 이 다른 프로그램이어서 "바뀐 파일 없음"을 거짓으로 답하면 그 훅은 아무것도 검사하지 않는다. post-bash 는 이미 실행된 명령 뒤의 알림이고 막는 것은 guard 와 CI 다. `guard` 와 `merge-gate` 는 다른 프로그램을 실행하지 않는다.

### 8.6 서비스 CI 와 손으로 쓰는 명령

초판은 "CI 도 같은 런처를 쓴다"고만 적었다. Claude Code 밖에는 `CLAUDE_PLUGIN_ROOT` 가 없고, 설치한 사용자가 `bcode check` 를 쳐도 PATH 에 없다(지적 8). 실행 경로를 다섯으로 정한다.

| 어디서 | 실행 파일 | 경로 |
|---|---|---|
| Claude Code 훅 | 설치된 플러그인의 바이너리 | `${CLAUDE_PLUGIN_ROOT}/bin/bcode` (exec form) |
| Claude 가 Bash 도구로 | 같은 파일 | `bcode check`, `bcode new-service ...`. 플러그인의 `bin/` 이 Bash 도구의 PATH 에 든다(문서 확인). 스킬은 이 이름으로 부른다 |
| 서비스 레포의 CI | 배포 태그를 checkout 한 트리의 바이너리 | `.blueprint/bin/bcode check`. 지금도 `harness_ref` 태그를 `.blueprint` 에 checkout 한다. 그 트리에 `bin/` 이 있으므로 내려받는 단계가 없다 |
| 서비스 레포의 빌드 | 의존성으로 받은 배포 태그의 바이너리 | `package.json` 의 `bcode/vite`, `Cargo.toml` 의 `bcode-build`. 둘 다 같은 태그의 `bin/bcode` 를 부른다. npm 패키지의 진입점이라 이 레포의 `package.json` 은 4단계에도 남는다 |
| 사람이 터미널에서 | Release 의 바이너리를 받아 PATH 에 둔 것 | `bcode check`. 설치 문서에 대상별 받는 명령과 `gh attestation verify` 를 적는다 |

`templates/arch.yml` 에서 `setup-python` 이 없어진다. `setup-node` 와 `npm ci`(TypeScript, JavaScript 파일이 있는 서비스에서만 돈다)는 남는다. Rust 판도 그 서비스에서는 node 와 `typescript` 패키지를 쓴다(7.3절). CI 는 checkout 한 바이너리에 `gh attestation verify` 를 한 번 돌린 뒤 실행한다.

`bin/` 을 두면 claude.ai 와 Cowork 는 이 플러그인을 설치하지 않는다(문서 확인). 훅과 바이너리로 동작하는 플러그인이라 그 두 곳에서는 어차피 지금 방식으로도 돌지 않을 것으로 본다(추정). 폴더 이름을 `bin/` 이 아닌 것으로 바꾸면 설치는 되지만 Bash 도구의 PATH 에서 빠진다. 열린 결정이다(12절).

## 9. Python 판과의 동등성 검증

### 9.1 네 층

| 층 | 무엇을 비교하나 | 도구 | 상태 |
|---|---|---|---|
| 1. 파서 | Python 파일별 import 목록, 오류 줄. TypeScript 는 두 판이 같은 컴파일러를 돌리므로 여기서 보지 않는다(7.3절) | `Parity/compare.py` 와 `Parity/stdlib_expected.toml` | 있음. 새 구현을 부른다 |
| 2. fixture 기대값 | `tests/fixtures/*/expect.toml` 의 (규칙, 파일, 줄) 집합과 A11 문구 | `cargo test` 가 같은 `expect.toml` 을 읽음(`structure-infrastructure` 의 `tests/fixtures.rs`) | 있음. 23개 통과 |
| 3. CLI 와 훅의 출력 | 종료 코드, stdout, stderr | `Parity/diff_cli.py` 와 `Parity/expected_diffs.toml` | 있음. macOS 에서 280개 시나리오를 바이트로 비교해 예외 밖의 차이 0건(미승인 예외로 설명되는 것 11개) |
| 4. 실제 서비스 레포 | 3층과 같은 비교를 팀 레포에서 | `Parity/diff_cli.py <레포>` | 도구는 있다. 팀 레포에서는 돌리지 않았다 |

`expect.toml` 은 하나만 둔다. 두 판이 같은 파일을 읽는다. `badjsdoc.jsx` 의 A12 를 지우지 않으므로(사용자 결정 3) 기대값을 고치지 않고 Python 테스트가 그대로 통과한다. 초판은 그 줄을 지우라고 권하면서 Python 테스트의 무변경 통과도 요구해 서로 맞지 않았다(지적 18).

### 9.2 3층 비교기

- 실행 단위를 시나리오라고 부른다. `fixture:<이름>/check-all`, `fixture:<이름>/check-file:<경로>`, `hook:<훅>:<시나리오 이름>`, `cli:<이름>`, `new-service:<이름>` 이다. fixture 의 파일별 실행은 `expect.toml` 을 뺀 모든 파일에 한다. 훅 시나리오는 `tests/test_hooks.py` 의 것을 옮긴다. 심볼릭 링크와 git 저장소가 필요한 것은 임시 폴더에 만든다.
- 시나리오마다 두 판을 같은 작업 폴더에서 돌려 **종료 코드, stdout, stderr** 를 받는다. stdout 을 뺀 초판은 `session-start` 가 아무것도 출력하지 않아도 통과했다(지적 20). `session-start` 의 안내와 `check` 의 "위반 없음"은 stdout 이다.
- **비교는 바이트 그대로다(20차 리뷰 뒤).** 판마다 실행(단계)마다 (종료 코드, stdout 바이트, stderr 바이트)를 받아 그대로 견준다. 출력을 글로 풀지 않고, 줄로 쪼개지 않고, 위반 기록으로 해석하지 않고, 머리 뒤를 자르지 않고, 순서를 무시하지 않고, 줄바꿈을 바꾸지 않는다. 17~20차 리뷰가 매번 출력 글을 해석하는 정규화에서 실제 차이를 숨기는 입력을 찾았다(5~7건씩). 출력이 모듈 이름 같은 입력을 그대로 찍는 한 해석하는 정규화는 그 입력에 끌린다. 그래서 해석하는 자리를 없앴다(부록 T).
- 여러 번 돌리는 `new-service` 시나리오는 단계마다 따로 견준다. 출력을 이어 붙이면 첫 실행의 안내가 둘째 실행으로 옮겨 가도 같아 보였다(20차 리뷰 3번). `new-service` 는 단계마다, 그 단계 뒤에 남은 파일의 내용, 폴더, 링크가 가리키는 곳까지 바이트로 견준다(폴더를 빼면 되돌리기가 남긴 빈 폴더의 차이가 가려진다). 마지막 단계 뒤에만 보면 첫 단계에서만 남긴 것을 둘째 단계가 지울 때 가려진다(21차 리뷰 2번). **견주는 범위는 repo 가 아니라 그 시나리오의 실행 폴더 전체다(22차 리뷰 뒤).** 판마다 `sandbox/new-service/<이름>` 을 통째로 지우고 같은 경로에 다시 만들며, 명령은 그 안의 `work` 에서 돌고 repo 는 `work/repo` 다. repo 밖(`../shared`)에 만든 것, repo 가 링크로 바뀐 것, 실행 폴더의 상위(`../cache`)에 남긴 것이 모두 그 안이라 차이로 나오고, 다음 판 전에 지워진다. 링크는 따라가지 않고 링크로 적는다. 일반 파일만 열어 읽고(막히지 않게 열어 연 것이 일반 파일인지 다시 본다), FIFO 같은 특수 파일은 종류만 적는다. 열면 멈출 수 있어서다(22차 리뷰 1, 2, 6번). 이것은 예외로 설명할 수 없고 다르면 늘 실패다. 결과를 훑다 읽지 못한 폴더나 파일이 있거나 판 사이에 실행 폴더를 지우거나 만들지 못하면 비교하지 않고 2 로 끝난다(4차 리뷰 16번, 22차 리뷰 7번).
- **바꾸는 것은 하나다.** 그 시나리오가 실행 때 만든 임시 폴더의 정확한 경로(바이트)를 `<TMP>` 로 바꾼다. 바꾸기 전 출력에 `<TMP>` 가 이미 있으면 그 시나리오는 실패다. 바꾼 것과 원래 있던 것을 가리지 못한다(20차 리뷰 6번). `<TMP>` 가 없는 출력에서 이 치환은 되돌릴 수 있다. `<TMP>` 는 앞부분과 뒷부분이 겹치지 않아, 바꾼 뒤의 `<TMP>` 는 모두 바꾼 자리다. **두 판은 같은 임시 폴더에서 돈다.** `new-service` 도 같은 경로의 실행 폴더에서 차례로 돌고 판마다 그 폴더를 새로 만든다. 그래서 두 판에 같은 되돌릴 수 있는 치환이 걸리고, 판끼리의 비교는 바꾸기 전 바이트의 비교와 같다. 판마다 다른 폴더를 쓰던 때는 `repo` 와 `repo-old` 처럼 앞부분만 같은 경로가 두 판에서 같은 글로 바뀌었다(21차 리뷰 1번). 경로 경계에서만 바꾸는 길은 쓰지 않았다. 파일 이름에는 `/` 와 NUL 말고 어떤 바이트도 올 수 있어 경계를 정할 수 없다. 치환이 남아 있는 까닭은 예외 파일이다. 실행마다 임시 폴더가 달라도 적힌 출력이 맞아야 한다.
- 시나리오 이름에는 파일과 레포 이름이 들어간다. UTF-8 로 쓸 수 없는 이름은 원래 바이트로 다룬다. 비교기는 stdout 과 stderr 의 인코딩을 UTF-8 과 `surrogateescape` 로 고정해 그 바이트를 그대로 쓴다. 로케일이나 `PYTHONIOENCODING`(cp949, ASCII)에 따라 바뀌지 않는다(22차 리뷰 3번). `--suggest` 는 `scenario = { base64 = "..." }` 로 낸다. 차이를 알리다 예외로 죽지 않는다(21차 리뷰 3번).
- 훅 이벤트는 바이트로 보낸다. UTF-8 로 쓸 수 없는 경로(Linux 의 아무 바이트 경로)는 `surrogateescape` 로 원래 바이트가 되어 두 판에 같은 바이트로 간다. 비교기가 예외로 죽지 않는다(20차 리뷰 5번).
- **출력이 실행마다 달라지는 시나리오는 두지 않는다.** 바이트 비교가 되지 않기 때문이다. 컴파일러가 스택을 다 써서 죽는 파일(옛 `cli:file-that-crashes-the-compiler`)은 node 의 덤프가 넘친 자리에 따라 달라(같은 판을 두 번 돌려도 다르다. 실측) 빼고, 같은 계약을 두 판의 테스트로 옮겼다(7.5절 표). 그 밖의 시나리오는 같은 명령을 세 번 돌려 결과가 같았다(실측).
- 비교할 시나리오가 하나도 없거나 폴더를 읽지 못하면 실패다(종료 코드 2). 시나리오 수의 하한을 CI 에 적는다(`--min-scenarios 240`. macOS 에서 295개(25차 리뷰 뒤 실측), Linux 에서는 대소문자와 정규화를 구분하지 않는 볼륨의 두 시나리오가 빠져 293개로 본다. Linux 의 수는 추정이고 CI 가 확인한다). 1층 비교기에서 고친 것과 같은 규칙이다.
- 비교기가 실제로 실패하는지 확인했다(실측, 20차 리뷰 뒤). 예외의 시나리오 이름을 없는 것으로 바꾸면 그 시나리오는 예외 밖의 차이, 그 예외는 쓰이지 않은 예외로 나와 1 로 끝난다. Rust 판의 stdout 을 버리는 가짜 실행 파일을 주면 11개 시나리오가 다르다고 나온다. 종료 코드를 늘 0 으로 바꾸는 가짜를 주면 172개가 다르고 예외 11개가 쓰이지 않는다. 하한을 999 로 주면 2 로 끝난다.
- 비교기의 판정은 `tests/test_diff_cli.py` 가 두 판 대신 정한 바이트를 쓰는 작은 프로세스를 돌려 확인한다(승인 형식, 예외 파일의 꼴과 읽을 수 없는 예외 파일, 미승인 집계, 예외 없는 바이트 차이, 적힌 바이트와 한 바이트 다른 출력, `--suggest` 의 왕복, 임시 폴더 경로와 `<TMP>`, UTF-8 이 아닌 경로의 훅 이벤트, UTF-8 이 아닌 시나리오 이름과 출력 인코딩, 단계별 출력, 단계마다 만든 결과, repo 밖의 결과와 링크로 바뀐 repo, 상위에 남긴 것, FIFO, 두 판의 같은 폴더, 읽지 못한 폴더, 지우지 못한 실행 폴더). 20차 리뷰 일곱 건, 21차 리뷰의 비교기 네 건, 22차 리뷰의 비교기 여섯 건을 하나씩 되살리면 테스트가 실패한다(실측. 부록 T, U, V).
- 손으로 고른 시나리오 밖은 `Parity/fuzz_guard.py` 가 본다. 보호 경로, 연산자, 따옴표, `#`, 경로 조각을 무작위로 이어 붙인 Bash 명령을 두 판의 guard 에 넣고, Python 판이 막는데 Rust 판이 놓친 명령이 하나라도 있으면 실패한다. 씨앗 셋에 2000개씩 6000개에서 놓침 0건이다(실측). Rust 만 막는 명령(582개)은 실패가 아니다. 5차 리뷰 뒤에 낱말 목록에 빈 따옴표, U+001C, U+001F, U+00A0, heredoc 을 더했다. 리뷰가 찾은 두 명령은 그 글자들이 목록에 없어 이 스크립트가 보지 못한 것이었다. 25차 리뷰 뒤에는 Bash 를 기준으로도 본다. 보호 경로를 따옴표, `$'..'`, 줄 이어쓰기, 명령 치환, 중괄호로 적은 명령을 진짜 Bash 로 돌려, `cat`, `ls`, `echo` 가 받은 인자에 보호 경로가 있는데 Rust 판이 놓치면 실패한다. 씨앗 셋 6000개 가운데 Bash 가 보호 경로를 넘긴 4698개에서 놓침 0건이다(실측. 고치기 전 실행 파일은 씨앗 1 의 1565개 가운데 446개를 놓쳤다).

`tests/test_hooks.py` 와 `CliTest` 를 실행 명령만 바꿔 Rust 판에 돌린다는 초판의 계획은 버린다(지적 19). 대응하는 Rust 테스트를 따로 둔다(`Design/test-mapping.md`). `CliTest` 의 "Node 가 없으면 검사하지 못했다가 나온다"는 단언은 2026-12-22 뒤로 Rust 판에도 그대로 맞는다(`without_node_placement_is_still_checked_and_the_gap_is_reported`).

### 9.3 예외 형식

초판은 의도한 차이를 (파일, 이유)로 적었다. 그러면 한 파일의 A12 차이를 승인한 뒤 같은 파일에서 A03 이 빠져도 통과한다(지적 5). 그 뒤의 판은 예외를 stderr 를 해석한 기록 하나(규칙, 파일, 줄, 상세)에 묶었고, 해석이 17~20차 리뷰가 찾은 숨김을 낳았다. 20차 리뷰 뒤로 예외는 시나리오 하나에 두 판의 정확한 출력을 적는다.

```toml
# Parity/expected_diffs.toml
[[diff]]
scenario = "hook:guard:bash-hash-inside-word"     # 시나리오 하나에 [[diff]] 하나
class = "shell-comment"                           # 아래 분류 중 하나
approved = { on = 2026-12-28, by = "계정" }        # 승인 기록. 미승인은 approved = false. by 는 GitHub 계정 이름
note = "회의에서 정했다"                            # 사정을 적는 글. 승인 여부는 여기서 읽지 않는다
python = [
  { code = 0, stdout = "", stderr = "" },
]
rust = [
  { code = 2, stdout = "", stderr = "위반 [A10] …\n  규칙: …\n  고치는 법: …\n" },
]
```

- `python`, `rust` 는 그 판의 단계별 `{ code, stdout, stderr }` 목록이다. 실제 출력이 적힌 것과 단계 수, 종료 코드, 바이트까지 같을 때만 설명된 차이다. 한 바이트라도 다르면(마지막 줄바꿈이 맨 앞으로 옮겨 가도, 한 줄만 CRLF 가 되어도, 줄 번호의 한 자리가 전각 숫자여도) 예외 밖의 차이다(20차 리뷰 1, 2, 4번).
- 바이트는 UTF-8 글이면 한 줄 TOML 문자열로 적는다. 제어 문자는 이스케이프한다(여러 줄 문자열은 TOML 이 줄바꿈을 바꿀 수 있어 쓰지 않는다). UTF-8 이 아니면 `{ base64 = "..." }` 로 적는다. `diff_cli.py --suggest` 가 이 꼴을 그대로 내고, 붙이면 그 출력이 그대로 설명된다(20차 리뷰 7번). 손으로 적지 않는다. 사람은 `class`, `note`, `approved` 만 채운다.
- 출력 속의 임시 폴더 경로는 `<TMP>` 로 적힌다(9.2절).
- 두 판의 출력이 같은 예외, 같은 시나리오의 예외 둘, 정한 키(`scenario`, `class`, `approved`, `note`, `python`, `rust`) 밖의 키는 형식 오류로 2 다. `diff` 가 표의 배열이 아니거나(`diff = [42]`, 빈 `[diff]` 표), `scenario` 가 글이나 `{ base64 = "..." }` 가 아니거나, `class` 가 글이 아니어도 한 문장과 2 다. traceback 으로 죽거나 `--unapproved` 에서 통과하지 않는다(21차 리뷰 6번).
- `scenario` 는 글이다. UTF-8 로 쓸 수 없는 이름만 `{ base64 = "..." }` 로 적는다(9.2절).
- 쓰이지 않은 예외도 실패다. 목록이 낡지 않는다.
- 4층(실제 레포)은 `scenario = "repo:<이름>@<커밋>/check-all"` 로 같은 형식을 쓴다.
- 그 판의 출력 전체를 적으므로 바꿔야 할 일이 생기면(문구를 고치는 등) 그 시나리오의 예외를 `--suggest` 로 다시 만들어 붙이고, 승인을 다시 받는다.
- **`approved` 는 글이 아니다(4차 리뷰 13번, 7차 리뷰 17번).** `false` 면 승인을 기다리는 예외이고, `{ on = 2026-12-28, by = "계정" }` 이면 승인 기록이다. `on` 은 TOML 의 날짜 값이고 `by` 는 GitHub 계정 이름의 꼴(영문자와 숫자, 사이의 하이픈, 39자까지)이어야 한다. 그 밖의 값(글, `true`, 키가 더 있거나 모자란 표)은 형식 오류로 2 다. 사정을 적는 글은 `note` 에 둔다. 첫 판은 키가 있기만 하면 승인된 차이로 쳤고, 그 뒤의 판은 `"YYYY-MM-DD 승인한 사람"` 꼴의 글에서 승인을 읽었다. 글에서 읽는 동안 리뷰가 네 번(4, 5, 6, 7차) 미룬 기록이 승인으로 읽히는 글을 찾았다(`"2026-12-21 미승인"`, `"2026-12-21 (미승인)"`, `"2026-12-21 pending!"`, `"2026-12-21 김경태 (미승인)"`). 금지어를 더하는 길을 버리고 글을 읽는 자리를 없앴다. **승인할 수 있는 사람도 예외 파일에 적지 않는다(8차 리뷰 9번).** 7차 뒤의 판은 예외 파일 맨 위에 `approvers` 목록을 두고 거기 적힌 말이 사람 이름인지를 금지어와 정규식으로 가렸다. `approved` 의 글에서 하던 일을 자리만 옮긴 것이었고, 8차 리뷰가 `approvers = ["미승인."]`, `pending.`, `²` 를 통과시켰다. 말이 이름인지를 글의 뜻으로 가리는 코드는 끝이 없다. 그 코드와 `approvers` 목록을 지웠다. 미승인 예외로 설명되는 시나리오를 따로 세어 알리고, `diff_cli.py --unapproved` 가 미승인 예외의 수로 실패한다. CI 는 이 명령을 따로 단계로 두며 단계 이름에 "사용자가 승인하기 전까지 실패가 정상이다"라고 적는다. 미승인을 통과로 바꾸는 옵션은 두지 않는다.
- **`diff_cli.py` 는 승인 기록의 형식만 본다. 누가 승인할 수 있는지는 보지 않는다(10차 리뷰 5, 6, 7, 12, 13, 14번).** 8차 뒤의 판은 작업 폴더의 `.github/CODEOWNERS` 에서, 9차 뒤의 판은 기준 브랜치의 커밋에서 그 파일을 읽어 `by` 가 예외 파일의 주인인지 가렸다. 그러려면 GitHub 의 CODEOWNERS 규칙(패턴, 잘못된 줄을 건너뛰는 법, 크기 제한, 파일을 찾는 자리)을 흉내 내야 했고, 10차 리뷰가 그 흉내에서 여섯 군데의 어긋남을 찾았다. 어긋남을 하나씩 메우는 길은 끝이 없고, 다 메워도 통제가 되지 않는다. PR 은 `Parity/diff_cli.py` 와 `.github/workflows/test.yml` 도 고칠 수 있고 `pull_request` 워크플로는 PR 의 것으로 돈다. 레포 안의 스크립트로는 `approved` 를 고쳐 적은 사람이 누구인지도, 검사 자체가 바뀌지 않았는지도 확인하지 못한다. 그래서 흉내(`--approvers-from-ref`, `codeowners_at`, `owns`, `approvers`)와 CI 의 기준 커밋 fetch 단계를 지웠다. `by` 에 아무 계정 이름이나 적어도 형식 검사는 통과한다.
- **승인의 통제는 GitHub 의 브랜치 보호와 CODEOWNERS 다.** CODEOWNERS 의 해석은 GitHub 이 한다. 사용자가 할 일은 둘이다. `.github/CODEOWNERS` 에 `/Parity/ @계정` 과 `/.github/ @계정` 을 둔다(예외 파일, 비교 스크립트, 워크플로가 같은 주인에게 간다). main 의 브랜치 보호 규칙에서 "Require a pull request before merging" 과 "Require review from Code Owners" 를 켠다. 그러면 `approved` 를 고치는 변경도, 검사를 고치는 변경도 주인의 리뷰 없이는 병합되지 않는다. 지금 이 레포에는 CODEOWNERS 도 그 설정도 없다. 누가 주인인지는 레포가 정하는 일이라 이 작업에서 만들지 않았다(열린 결정 14). `diff_cli.py --unapproved` 가 막는 것은 승인하지 않은 예외가 실수로 남은 채 지나가는 일이다.

의도된 차이의 분류다. 분류에 없는 차이는 결함이다.

| 분류 | 내용 | 방향 | 근거 |
|---|---|---|---|
| `py-version-strict` | `python = "3.x"` 에서 ruff 가 더 많은 문법을 거른다 | Rust 만 A12 | 사용자 결정 5, 7.2절 |
| `fs-error-not-absent` | 파일시스템 오류가 Gap, A12, 차단이 된다 | Rust 가 더 실패 | 6절 표. 오류를 일부러 낸 시나리오에서만 나온다 |
| `cargo-ancestor-broken` | 깨진 상위 `Cargo.toml` 이 A12 | Rust 만 A12 | 6절 |
| `python-crash-to-a12` | Python 판이 예외로 죽던 입력이 A12 나 A11 이 된다(해석 중의 `ValueError`, `path` 없는 루트, 문자열이 아닌 `contexts`) | 종료 코드와 기록이 다름 | 6절, 4.3절 |
| `py-version-range` | `python` 이 3.7~3.15 밖이면 A11. Python 판은 받는다 | Rust 만 A11 | 7.2절 |
| `toml-newer` | TOML 1.1 문법을 쓴 설정이나 `Cargo.toml` 을 Rust 판만 읽는다. Python 3.11~3.14 의 `tomllib` 은 TOML 1.0 이고 3.15 는 1.1 을 읽는다(실측. 3.15.0 이 인라인 표의 끝 쉼표를 받는다). 동등성 비교는 3.15.0 을 고정하므로 이 분류는 비교에 나오지 않는다. 3.14 이하에서는 Python 판이 그런 설정을 깨진 것으로 보고 guard 가 모든 편집을 A09 로 막았다. Rust 판은 설정을 읽으므로 `generated` 에 걸리는 파일만 막는다(4차 리뷰 4번, 기각. 부록 E) | Python 만 A11, A12, A09 | 7.7절 |
| `a12-wording` | Python 파일의 A12 "구문을 해석하지 못했다: " 뒤 문장을 Python 판은 `ast` 가, Rust 판은 ruff 나 bcode 가 짓는다. 파일과 줄은 같다. 괄호 한도를 넘는 파일(옛 `depth-limit`. CPython 과 같은 한도 200겹, 들여쓰기 100단)도 이것이다. TypeScript 에는 이 차이가 없다 | 문구만 바뀜 | 7.2절, 7.5절 |
| `os-error-wording` | `new-service` 가 되돌린 뒤 붙이는 원인을 Python 판은 운영체제의 오류 문장(`[Errno 20] Not a directory: …`)으로, Rust 판은 자기 문장으로 적는다 | 문구만 바뀜 | 8절 |
| `stdlib-table` | 표준 라이브러리 표가 바이너리에 고정된다. 대상 버전(`python = "3.x"`)보다 뒤에 들어온 모듈은 표준이 아니다(23차 리뷰 뒤) | 바뀜. 뒤의 것은 Rust 만 A08 | 4.3절, 부록 W |
| `shell-comment` | guard 가 셸 명령의 `#` 를 낱말 처음에서만 주석으로 본다. shlex 가 `#` 뒤를 버려 놓치던 낱말을 본다. 주석 안의 글도 낱말로 판정한다(23차 리뷰 뒤) | Rust 만 A10 | 4.5절, 부록 W |
| `shell-flat` | guard 가 명령을 따옴표와 주석의 자리를 읽지 않고 가른 낱말로도 판정한다(25차 리뷰 뒤). 공백, 연산자, 백틱, `{ } , = # :` 에서 가르고 따옴표 글자를 지운다. 따옴표 안의 글에 낱말로 적힌 보호 경로도 막는다 | Rust 만 A10 | 4.5절, 부록 Y |
| `shell-operator` | guard 가 셸 낱말을 따옴표 밖의 연산자에서 끝낸다. `true;cat<.claude/settings.json` 의 경로가 낱말로 드러난다 | Rust 만 A10 | 4.5절 |
| `guard-path-spelling` | guard 가 셸 낱말의 경로 표기를 정리한 꼴로도 판정한다(`.claude/./settings.json`) | Rust 만 A10 | 4.5절 |
| `guard-case-fold` | guard 의 패턴 일치가 어느 운영체제에서나 대소문자를 접은 것과 구분자를 한쪽으로 모은 것(`\` 를 `/` 로, `/` 를 `\` 로)도 본다 | Rust 만 A10, A09 | 4.5절, 열린 결정 11 |
| `git-names-exact` | post-bash 가 git 의 변경 목록을 `-z` 로 읽고 설정 폴더 기준으로 붙인다 | Rust 만 위반 | 5절 |
| `json-wording` | `docs` 가 읽는 `openapi.json` 이 JSON 이 아닐 때 "JSONDecodeError: " 뒤 문장을 라이브러리가 짓는다 | 문구만 바뀜 | 아래 |

`docs` 에서 두 판이 다른 자리는 이 밖에 넷이고, 시나리오를 두지 않았다. (1) serde_json 은 `NaN`, `Infinity`, 128겹이 넘는 중첩을 거절한다. (2) 권한 때문에 읽지 못한 폴더를 Python 판은 빈 폴더로 보고 Rust 판은 실패로 끝낸다. (3) 타입이 틀린 명세의 이유(`TypeError` 의 글)가 다를 수 있다. 그 글은 Python 버전마다 다르다. 실패한다는 사실은 같다(`Parity/fuzz_docs.py` 가 본다). (4) 스키마 이름에 유니코드 17 에서 새로 생긴 글자가 있으면 링크의 이름이 다르다. 표가 라이브러리의 버전을 따른다.

다음 차이도 두 판을 돌려 확인했다(실측. 2026-12-24, macOS). 시나리오는 두지 않았다.

- `docs`. 글 자리에 목록이 온 명세(`description`, `format`)는 목록을 글로 적는다. 그 안의 인쇄할 수 없는 글자(U+200B, U+00A0, U+2028)를 Python 판은 `\xa0` 처럼 이스케이프로 적고 Rust 판은 글자 그대로 둔다(공백인 글자는 빈칸이 된다).
- `docs`. 4300자리를 넘는 정수가 있으면 Python 판은 `ValueError` 로 실패하고 Rust 판은 적힌 대로 옮긴다.
- `docs`. 짝 없는 서로게이트(`\ud800`)가 있는 명세를 Rust 판은 읽지 못한다. Python 판은 그 글이 문서에 들어가지 않으면 성공하고, 들어가면 문서를 쓰다가 추적 출력과 함께 죽는다.
- 훅 이벤트에 짝 없는 서로게이트가 있으면 Rust 판은 이벤트를 읽지 못한다(종료 코드는 3.3절). `prompt` 는 Python 판이 0 과 함께 안내를 내는 입력에서 1 로 끝나고, `guard` 는 Python 판이 통과시키는 호출을 막는다.
- `merge-gate`. `cd ~다른사용자` 를 Python 판은 그 사용자의 집 폴더로 풀어 보고, Rust 판은 풀지 않고 묻는다.
- `review-verdict`. UTF-8 로케일(`en_US.UTF-8`, `ko_KR.UTF-8`)에서 `evidence.sh` 의 `tr` 은 NBSP(U+00A0), U+2003, U+3000 도 공백으로 지워 `머지해도 된다` 의 빈칸 자리에 이런 글자가 온 보고서도 통과시킨다. Rust 판은 로케일과 상관없이 ASCII 공백만 본다.
- `review-verdict`. JSON 보고서에 `NaN` 이나 `Infinity` 가 있으면 `merge_ready` 가 `true` 일 때 Python 판은 통과, Rust 판은 불통이다.

"Python 만 A12" 인 분류(`toml-newer`, 그리고 7.2절의 CPython 전용 거절)는 Rust 판이 느슨해지는 쪽이다. 승인할 때 그 파일의 import 를 Rust 판이 읽었는지 기록으로 함께 확인한다.

**지금의 `expected_diffs.toml`(실측, macOS. 20차 리뷰 뒤).** 280개 시나리오 가운데 269개는 두 판이 바이트까지 같다. 다른 열하나는 전부 예외로 설명되고 `approved` 가 전부 `false` 다. `diff_cli.py --unapproved` 는 11건을 세고 1 로 끝난다. 일부러 다르게 한 다섯은 `hook:guard:bash-hash-inside-word`(`shell-comment`), `hook:guard:bash-upper-case-name`(`guard-case-fold`), `hook:guard:bash-operator-glued-to-path`(`shell-operator`), `hook:guard:bash-dot-segment-in-path`(`guard-path-spelling`), `hook:post-bash:untracked-name-git-would-quote`(`git-names-exact`)다. 문구만 다른 여섯은 19차까지 시나리오가 선언한 머리 뒤를 잘라 비교하던 것이다. `fixture:python_edge/check-all`, 그 fixture 의 `broken.py`, `indent100.py` 파일별 실행, `fixture:python_old/check-all`, 그 fixture 의 `match.py` 파일별 실행(`a12-wording`), `new-service:folder-cannot-be-made`(`os-error-wording`)다. 바이트 비교로 바꾸며 숨김 없이 드러내 예외로 옮겼고, 승인은 사용자가 한다(열린 결정 14). Python 의 `ast` 문장은 Python 버전마다 다를 수 있다. 비교는 Python 3.15.0 을 고정한다(CI 의 `parity` 작업). `cli:unpaired-surrogate-in-a-module-name`(`surrogate-refused`)은 17차 리뷰 뒤 두 판이 같아져 예외를 지웠다. TypeScript 를 컴파일러로 읽기 전(12차 리뷰 뒤)에는 열세 분류였다. 그때 TypeScript 읽기를 보려고 넣은 시나리오 열여덟은 지우지 않았다. 두 판이 같아야 하는 시나리오로 남아 회귀를 막는다. node 가 없는 장비의 셋(`cli:typescript-without-node`, `cli:typescript-file-without-node`, `hook:post-edit:typescript-without-node`)을 더했다. 이 절 처음 목록의 나머지 분류는 fixture 와 훅 시나리오에서 하나도 나오지 않았다. 그 분류들이 실제로 나오는지는 4층 비교가 본다.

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
| `new-service` 는 다시 돌려도 같은 결과이고, 내용이 다른 파일이 있으면 아무것도 만들지 않는다 | `new_service.py` | `tests/test_new_service.py` |
| `new-service` 가 파일을 만들다 실패하면(쓰기 오류) 이번에 만든 파일을 지운다. Rust 판은 지우지 않는다. 만든 것을 남기고 알리며, 쓰다가 실패한 파일은 덜 찬 채 남았다고 따로 알린다(Python 판과 다르다. 부록 Y 1번, 부록 AA 7번). 만들기 전에 알 수 있는 실패에서는 두 판 모두 아무것도 남기지 않는다 | `new_service.py` 155~173줄의 `except OSError` | `tests/test_new_service.py` 의 쓰기 실패 주입 |
| `new-service` 가 파일을 다 만든 뒤의 구조 검사에서 위반이 나오면 만든 파일을 남기고 위반을 보고하며 0 이 아닌 코드로 끝난다 | `new_service.py` 178줄(`ac.main` 호출은 되돌리기 범위 밖이다) | 두 판에 함께 더했다. `test_a_failing_structure_check_after_creation_keeps_the_files`, `a_failing_structure_check_after_creation_keeps_the_files` |

**`new-service` 의 되돌리기는 실패 종류마다 다르다(2차 리뷰 16번).** 앞 판은 "실패하면 이번에 만든 파일을 지운다"고 한 줄로 적었다. Python 판은 그렇게 하지 않는다. 파일을 쓰다 난 `OSError` 에서만 지우고, 마지막 구조 검사가 실패하면 파일을 남긴다. 기존 소스에 위반이 있는 레포에 설정과 워크플로를 만들면 그 경우가 된다. 남기는 쪽이 맞다고 본다. 그때 고칠 것은 기존 소스의 위반이고, 그 위반을 보여 주는 것이 방금 만든 설정이다. 지우면 사용자는 같은 명령을 다시 돌려 같은 실패를 본다. 그래서 Python 판의 동작을 계약으로 적고 두 경로를 갈랐다. `ServiceFilesPort` 의 되돌리기는 파일을 만드는 동안의 실패에만 쓴다.

초판의 표에서 고친 것 둘이다.

- 검사 제외 폴더 계약의 확인처로 `python_edge` 를 들었는데, 그 fixture 의 `logging` 과 `build` 는 제외 목록에 없는 이름이라 이 계약을 확인하지 않는다(지적 16). fixture `python_skip_dirs` 를 더했다. 컨텍스트 이름이 `node_modules` 일 때 그 폴더는 검사하고(A08 1건), 그 아래의 `node_modules` 와 점 폴더는 건너뛴다. Python 판이 이 fixture 를 통과한다(실측).
- 깨진 설정 파일을 고칠 수 있게 하는 예외가 빠져 있었다(지적 17). 행을 더했다. `GeneratedPatterns::Unreadable` 이 이 계약을 싣는다(4.5절).

## 11. 단계별 전환 계획

각 단계는 완료 조건을 실행으로 확인한 뒤에 다음으로 간다. 훅은 어느 시점에나 한 판만 쓴다. 3단계 전까지는 Python 판, 3단계부터는 Rust 판이다. `expect.toml` 은 전 단계에서 하나이고 고치지 않는다.

### 0단계. 시제품과 뼈대(이번 작업, 끝남)

- 한 일. 파서 후보 비교와 결함 수정, 재측정. 이 문서. crate 뼈대와 `archcheck.toml`. fixture `python_skip_dirs`.
- 완료 조건(확인함). Python 검사기가 뼈대에서 위반 0건을 낸다. 금지 의존을 넣으면 잡는다. `python3 -m unittest discover -s tests` 62개가 통과한다. `compare.py` 가 fixture 에서 Python 39개, TypeScript 29개 전부 같다고 낸다.
- 0단계가 최상위에 `archcheck.toml` 을 두면서 훅 테스트 하나가 다른 분기를 타게 됐다(2차 리뷰 18번). `test_file_outside_any_service_is_ignored` 는 `tests/test_hooks.py` 자신을 가리켰는데, 그 파일 위에 이제 설정 파일이 있어 "설정 없음" 분기가 아니라 "루트 밖의 파일" 분기로 통과했다. 임시 폴더의 파일로 설정 없음 분기를 보는 테스트를 두고, 기존 테스트는 이름을 실제 분기에 맞췄다(`test_file_outside_every_root_of_a_service_is_ignored`). `post_edit.py` 의 그 분기를 2 로 바꾸면 새 테스트가 실패하고 옛 테스트는 통과한다(실측).

### 1단계. 구현(Python 판과 공존)

- 할 일. 세 컨텍스트를 완성한다. 순서는 `core-types`(규칙 표 생성, `Pattern`) → `core-platform`(테스트 먼저) → structure 의 domain → outbound(시제품의 구문 읽기를 옮기고 `spike/` 를 지운다. 비교기는 `Parity/` 로 옮겨 새 구현을 부르게 한다) → application, inbound, infrastructure → guard → scaffold → `app` 이다. `new-service` 는 이 단계에 든다(사용자 결정 4). Python 판과 훅, 스킬은 건드리지 않는다. CI 에 `cargo test`, `cargo clippy` 를 macOS, Linux, Windows 러너로 더한다.
- 완료 조건.
  - `cargo test` 가 23개 fixture 의 `expect.toml` 을 읽어 전부 통과한다. 예외 항목이 없다.
  - `tests/test_hooks.py` 와 `tests/test_new_service.py` 의 시나리오마다 대응하는 Rust 테스트가 있고 통과한다. 대응표를 PR 에 싣는다.
  - Node 가 없는 PATH 에서 TypeScript fixture 의 자리 위반을 잡고 의존을 검사하지 못했다고 알리는 테스트가 통과한다(2026-12-22 에 바꿨다. 그 전의 조건은 Node 없이 다섯 위반을 전부 잡는 것이었다).
  - 6절의 lint 가 deny 로 켜진 채 경고가 없다.
  - 레포 최상위에서 `bcode check` 와 `python3 archcheck/archcheck.py` 가 둘 다 위반 0건이다.
  - 7.5절의 두 가지를 따로 확인한다. 괄호 200,000겹 파일에 `bcode check` 가 A12 를 내고 1 로 끝난다(정상 거절). `not` 백만 겹 파일에 죽지 않는다.
  - 기존 `python3 -m unittest discover -s tests` 가 통과한다.

**1단계의 진행 상황(2026-12-21).** 앞부분을 끝냈다. `core-types`, `core-platform`, structure 의 다섯 crate, 그리고 `check` 만 아는 `app` 이다. 아래는 그 범위에서 확인한 것이다(전부 실측).

| 완료 조건 | 결과 |
|---|---|
| 23개 fixture 의 `expect.toml` | `structure-infrastructure` 의 `each_fixture_reports_exactly_the_expected_violations` 가 23개를 전부 맞춘다. `expect.toml` 은 고치지 않았다. 기대값은 전부 구조 검사의 것이다(guard 의 A09, A10 은 `expect.toml` 에 없다) |
| Node 없는 PATH | `without_node_placement_is_still_checked_and_the_gap_is_reported` 가 환경 변수를 비우고 PATH 를 빈 폴더로 두어 `typescript` fixture 에서 A02 한 건과 "node 를 찾지 못해" 한 줄, 종료 코드 1 을 확인한다 |
| lint | `cargo clippy --workspace --all-targets -- -D warnings` 가 clippy 경고 0건으로 끝난다. `cargo fmt --check` 통과. cargo 가 내는 "쓰지 않는 의존" 경고가 guard, scaffold 의 빈 crate 와 `app` 에서 16건 남는다. 그 crate 에 코드가 들어가면 없어진다 |
| 자기 검사 | `bcode check` 와 `python3 archcheck/archcheck.py` 둘 다 "위반 없음", 종료 코드 0 |
| 깊은 입력 | 7.5절 끝의 표 |
| Python 테스트 | 63개 통과. 0단계의 62개에서 하나 늘었다. 2차 리뷰 18번을 고치며 훅 테스트 하나를 둘로 갈랐다 |
| `cargo test --workspace` | 88개 통과(5절의 표) |

**1단계의 나머지(2026-12-21).** guard, scaffold, structure 의 훅 셋과 `ChangedFilesPort`, `version`, 네 명령을 아는 `app` 을 더했다. 아래는 확인한 것이다(전부 실측, macOS).

| 완료 조건 | 결과 |
|---|---|
| 훅과 `new-service` 시나리오의 Rust 테스트 | `tests/test_hooks.py` 의 테스트 함수 25개 전부, `tests/test_new_service.py` 의 12개 가운데 11개에 대응하는 Rust 테스트가 있다. 남은 하나(`--org` 필수)는 동작을 일부러 바꿔 반대 방향의 테스트가 대신한다. 대응표는 `Design/test-mapping.md` |
| lint | `cargo clippy --workspace --all-targets -- -D warnings` 가 경고 0건. "쓰지 않는 의존" 경고도 없어졌다. `cargo fmt --check` 통과 |
| 자기 검사 | `bcode check` 와 `python3 archcheck/archcheck.py` 둘 다 "위반 없음" |
| Python 테스트 | 84개 통과. 3·4·5차 리뷰 뒤에 열아홉 늘었다(`tests/test_diff_cli.py` 열, `tests/test_release_workflow.py` 넷, `tests/test_compare.py` 다섯) |
| `cargo test --workspace` | 233개 통과 |
| 테스트 | `.githooks/pre-push` 가 개발하는 컴퓨터(macOS)에서 fmt, clippy, test, 자기 검사, Python 테스트(3.11 과 지금 버전), 동등성 비교, 실행 시험을 돌린다. GitHub 는 테스트하지 않는다(2026-12-24 사용자 결정) |

Windows 와 Linux 에서는 여전히 이 장비로 아무것도 돌리지 않았다.

### 2단계. 동등성

- 할 일. `Parity/diff_cli.py` 와 `Parity/expected_diffs.toml` 을 9절대로 만든다(만들었다). 1층 비교기(`Parity/compare.py`)는 이미 `Parity/` 에 있고 새 구현을 부른다. `.githooks/pre-push` 가 macOS 에서 돌린다. 팀 서비스 레포에서 4층 비교를 한다(하지 않았다).
- 완료 조건.
  - fixture 와 훅 시나리오에서 `expected_diffs.toml` 밖의 차이가 0건이고 쓰이지 않은 예외도 0건이다. macOS 에서는 통과한다(실측. 280개 시나리오를 바이트로 비교, 쓰인 예외 11). Linux 는 2026-12-24 까지 GitHub 에서 통과했고 그 뒤로는 보지 않는다.
  - 비교한 시나리오 수가 CI 에 적은 하한 이상이다.
  - `expected_diffs.toml` 의 모든 항목이 9.3절의 분류 중 하나이고 사용자가 승인했다. **채워졌다.** 2026-12-23 에 사용자가 스물네 항목을 모두 승인했다. 승인하지 않은 항목이 새로 생기면 푸시 전 검사가 실패한다(9.3절).
  - 팀 서비스 레포(백엔드, ML, 웹, iOS, Android 각 하나 이상)에서 두 판의 기록이 같거나, 다른 기록이 전부 승인된 예외다.
  - 표준 라이브러리 말뭉치에서 `compare.py --skip-dir site-packages --min-files 1900 --expect Parity/stdlib_expected.toml` 이 네 묶음(버전 지정 없음, 3.9, 3.11, 3.13) 모두 0 으로 끝난다. 표가 7.2절의 수치다. 지금 통과한다(실측).

### 3단계. 배포와 훅 교체

- 2026-12-24 에 한 것. 훅, 스킬, `scripts/evidence.sh`, `scripts/git_hooks.sh`, `arch.yml` 이 모두 `bin/bcode` 를 부른다. main 의 `marketplace.json` 은 `stable` 을 가리킨다. 같은 커밋에 담아 순서가 어긋날 수 없다. `scripts/dev_bin.sh` 가 개발용 `bin/` 을 만든다. 실행 파일이 없는 장비에서 선택 스크립트와 Windows 선택기는 guard 만 2 로 끝나고 나머지는 1 로 끝난다. 시험판(`-rc.1`)은 두지 않는다. 배포 태그를 내도 `stable` 을 옮기기 전에는 아무에게도 가지 않으므로 그 태그로 설치해 확인한다. Python 판은 두 판을 견주는 데만 남았고 0.3.0 을 낸 뒤 지운다.
- 2026-12-24 에 바꾼 것. 배포 커밋은 부모 없는 커밋이 아니라 지금의 `stable` 을 부모로 잇는다. 사용자가 `stable` 을 따라가므로 그 브랜치를 앞으로만 옮길 수 있어야 한다. `release.yml` 은 배포 태그와 Release 까지 만들고, `stable` 은 시험판을 확인한 사람이 옮긴다. Windows 선택기는 `IsWow64Process2` 대신 Windows 가 32비트 프로세스에 주는 환경 변수 `PROCESSOR_ARCHITEW6432` 로 고른다. 그 값을 바꿔도 함께 배포한 두 실행 파일 밖의 것은 실행하지 못한다. `launcher/smoke.mjs` 는 푸시 전 검사가 개발하는 컴퓨터에서 돌린다. 장비별 실행 시험과 Linux 재빌드 대조는 2026-12-24 에 사용자 결정으로 없앴다. Windows 와 Linux 용 실행 파일은 만들기만 하고 돌려 보지 않는다.
- 2026-12-23 에 더한 것. 새 버전 알림(`hooks/update_notice.py`)은 Python 판에만 있고 비교 대상이 아니다. 구조를 판정하지 않고 네트워크(`curl`)를 쓰기 때문이다. 이 단계에서 `bcode hook update-notice` 로 옮긴다. 플러그인 배포는 `stable` 브랜치로 하고(`Docs/contributing.md`), 아래의 배포 태그와 마켓플레이스 계획은 그 브랜치가 배포 트리를 가리키게 고쳐 다시 정한다.
- 할 일. main 의 `marketplace.json` 이 지금의 배포 태그(`v0.2.x`)를 가리키게 먼저 바꾼다(8.4절. 그래야 훅을 바꾼 main 이 기본 설치로 나가지 않는다). `release.yml`, `scripts/verify_release.sh`, `scripts/dev_plugin.sh`, 선택 스크립트 `launcher/bcode.sh`, Windows 선택기를 만든다. `hooks/hooks.json` 의 다섯 명령을 exec form 으로 바꾸고 matcher 에 `PowerShell` 을 더한다. `templates/arch.yml` 과 `.github/workflows/arch.yml` 을 8.6절대로 바꾼다. `skills/new-service/SKILL.md` 가 `bcode new-service` 를 부르게 하고, `skills/arch/SKILL.md`, `templates/CLAUDE.md`, `scripts/new_service.py` 가 만드는 안내의 `python3 .../archcheck.py` 를 `bcode check` 로 바꾼다. `rules.toml` 의 A12 고치는 법("typescript 버전을 올린다")을 "bcode 를 올린다"로 바꾼다. Python 판 소스와 테스트는 남겨 2단계 비교를 푸시 전 검사에서 계속 돌린다.
- 완료 조건.
  - 시험판 `src-v0.3.0-rc.1` 에서 `release.yml` 이 일곱 대상을 빌드하고 `verify_release.sh` 가 통과한다.
  - Python 이 없는 macOS, Linux 장비(또는 컨테이너)에 시험판을 새로 설치하고 세션을 열면 `.env` 읽기가 A10 으로 막히고, 위반을 만드는 편집이 PostToolUse 에서 알려진다. 네트워크를 끊어도 같다. Node 도 없는 장비에서는 Python, Rust, Kotlin, Swift 서비스가 그대로 돌고, TypeScript 서비스의 편집은 "node 를 찾지 못해" 로 알려진다.
  - Windows 장비 둘(Git for Windows 있음, 없음)에서 같은 확인을 한다. ARM64 장비(Windows 10 과 11)에서도 한다. 장비가 없으면 그 대상은 "빌드만 했고 실행은 확인하지 못했다"고 릴리스 노트에 적는다. exec form 이 `bcode.exe` 를 실행하는지 여기서 정해지고, 안 되면 8.3절의 둘째 방식으로 바꿔 다시 확인한다.
  - `bin/` 의 바이너리 하나를 다른 파일로 바꾸면 `verify_release.sh` 가 실패한다. 선택 스크립트 `bin/bcode` 를 한 글자 바꿔도 실패하고, `bin/` 에 파일을 하나 더해도 실패한다.
  - ref 없이 `/plugin install bcode --marketplace ghingtae/tool-rust-blueprint-bcode` 로 새로 설치한 장비에서 guard 가 실행 파일을 찾는다.
  - `env -i PATH=/nonexistent` 로 선택 스크립트를 실행해도 맞는 실행 파일이 돈다. macOS 에서만 확인한다.
  - 서비스 레포 하나의 CI 가 새 `arch.yml` 로 통과하고, 위반을 넣은 브랜치에서 실패한다.
  - 새 `new-service` 스킬로 만든 레포가 `bcode check` 를 통과한다.
  - 팀원 한 명 이상이 시험판을 한 주 쓴다.

### 4단계. Python 삭제

- 할 일. `archcheck/archcheck.py`, `hooks/*.py`, `scripts/new_service.py`, `tests/test_archcheck.py`, `tests/test_hooks.py`, `tests/test_new_service.py`, `Parity/` 를 지운다. `README.md`, `Docs/harness/index.md`, `Docs/harness/install.md`, `Docs/methodology/05-ai-harness.md` 의 설치 조건과 명령을 고친다. `test.yml` 에서 Node 준비 단계를 뺀다(`sync_book` 테스트 때문에 Python 은 남는다).
- 완료 조건.
  - 2단계의 비교가 삭제 직전 커밋에서 통과했다.
  - `grep -rn "archcheck.py\|new_service.py" .` 가 `Book/`, `Docs/` 의 과거 서술과 이 문서 밖에서 0건이다.
  - `tests/test_sync_book.py` 가 `archcheck.py` 를 예시 파일로 쓰는 세 곳을 다른 파일로 바꾼 뒤 통과한다.
  - 설치 문서의 준비물에 Python 이 없다. Node 와 `typescript` 패키지는 TypeScript, JavaScript 서비스의 준비물로 남는다.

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
4. **프로세스 분리(7.5절).** 구문 해석을 자식 프로세스에서 돌리면 스택 넘침과 오래 걸리는 입력을 그 파일의 A12 로 바꿀 수 있다. 권고는 하지 않는 것이다. 괄호 한도와 1 GiB 스택으로 재 본 입력은 모두 버티고, 남는 경우는 수 MB 짜리 일부러 만든 파일이며 CI 가 막는다. 2차 리뷰 뒤에 이 결정의 무게가 조금 달라졌다. TypeScript 의 괄호 한도는 JSX 의 글과 일부 정규식 자리에서 피할 수 있고(7.5절), 그 구멍을 끝까지 막는 방법은 이것뿐이다. 그래도 권고는 그대로다. 피해서 얻는 것이 "자기 레포의 검사가 느려진다"이기 때문이다.
5. **JSDoc 전용 표기.** 대체됐다(2026-12-22). JSDoc 은 TypeScript 컴파일러가 읽는다(7.3절).
6. **Python 표준 라이브러리 표를 직접 만들 것인가, `ruff_python_stdlib` 를 쓸 것인가.** 권고는 직접 만드는 것이다. 지금 동작과 같은 표를 만들 수 있고 내부 crate 의존이 늘지 않는다.
7. **Windows 에서 장비에 맞는 실행 파일을 고르는 방법(8.2절, 8.3절).** x64 하나로는 Windows 10 ARM64 를 덮지 못하므로 ARM64 바이너리는 더한다(2차 리뷰 8번. 앞 판의 "x64 하나로 시작한다"는 권고를 거둔다). 정할 것은 고르는 방법이다. 기본값은 32비트 x86 선택기 `bcode.exe` 가 x64 나 ARM64 실행 파일을 실행하는 것이다. 대안은 `bcode.exe` 하나를 32비트 x86 으로 빌드하는 것(파일 하나, 1 GiB 스택을 예약하지 못할 수 있다), 그리고 Windows 10 ARM64 를 지원 범위에서 빼고 문서에 밝히는 것이다. 어느 것도 빌드해 보지 않았다.
8. **명령줄 인자 crate.** 권고는 `lexopt`(의존 없음)다. `clap` 은 도움말이 좋지만 바이너리가 커진다.

9. **ref 없는 기본 설치 명령(8.4절).** 기본값은 main 의 `marketplace.json` 이 배포 태그와 커밋을 가리키고, 배포 뒤에 그 두 값을 올리는 PR 을 여는 것이다. 대안은 설치 문서의 모든 명령에 태그를 적고 ref 없는 설치를 지원하지 않는 것, 저장소의 기본 브랜치를 배포 브랜치로 바꾸는 것이다. 기본값은 실제 설치로 확인하지 않았다.
10. **domain 의 I/O 를 도구로 막을 것인가(3.2절).** 지금은 리뷰 규칙이다. domain crate 폴더마다 `clippy.toml` 을 두어 `std::fs`, `std::net`, `std::process`, `std::env` 를 `disallowed-methods`, `disallowed-types` 로 막을 수 있다. 가장 가까운 `clippy.toml` 하나만 읽히므로 최상위의 설정을 그 파일에도 되풀이해야 한다. bcode 만의 장치가 되고 서비스의 Rust domain 에는 같은 것을 방법론이 따로 정해야 한다. 권고는 guard, scaffold 의 domain 이 생긴 뒤에 한 번에 정하는 것이다.
11. **guard 의 패턴 일치에서 대소문자(4.1절, 4.5절).** guard 를 옮기며 기본값을 정했다. 어느 운영체제에서나 접는다. Python 판은 Windows 에서만 접었으므로 macOS 와 Linux 에서는 Rust 판이 더 막는다(`.ENV`, `KEY.PEM`). 대안은 Python 판처럼 Windows 에서만 접는 것이다. 그러면 macOS 의 기본 볼륨에서 `cat .ENV` 가 `.env` 를 읽는 구멍이 남는다. 대소문자를 구분하는 Linux 볼륨에서 이름이 `.ENV` 인 다른 파일을 막는 것이 비용이다. 사용자가 다르게 정하면 `guard-domain` 의 `matches` 한 함수를 바꾸면 된다.
12. **`new-service` 의 `--org` 기본값.** `ghingtae` 로 했다(blueprint 가 공개된 조직). 다른 조직이 자기 포크를 쓰면 `--org` 를 준다. Python 판은 필수였다.
13. **`bcode version` 은 작업 폴더가 깨끗했는지 말하지 않는다.** 빌드한 커밋만 담는다. 커밋하지 않은 변경이 있는 채로 빌드한 실행 파일도 그 커밋을 말한다. 배포는 CI 가 태그를 checkout 해 빌드하므로 문제가 없고, 개발 빌드에서만 어긋날 수 있다. `-dirty` 표시를 붙일지는 정하지 않았다.
14. **미승인 예외 스물네 항목의 승인(9.3절).** **결정됨: 2026-12-23 에 사용자가 모두 승인했다.** 아래는 승인 전까지의 기록이다. 25차 리뷰 뒤 여덟이 늘었다(부록 Y. 분류 `shell-flat` 의 `hook:guard:bash-` 시나리오 여덟). 그 전은 열여섯이다. 23차 리뷰 뒤 셋이 늘었다(부록 W. `hook:guard:bash-comment`, `hook:guard:bash-hash-inside-parameter-default`, `cli:python-module-newer-than-the-target`). 24차 리뷰 뒤 둘이 더 늘었다(부록 X. `hook:guard:bash-quoted-path-after-parameter-default`, `cli:python-module-newer-than-the-oldest-runtime`). 아래의 열한 항목 설명은 그 전의 것이다. 20차 리뷰 뒤 예외는 시나리오 하나에 `[[diff]]` 하나다. 열한 시나리오, 일곱 분류다. 일부러 다르게 한 다섯 시나리오의 다섯 분류(`shell-comment`, `shell-operator`, `guard-path-spelling`, `guard-case-fold`, `git-names-exact`)와, 바이트 비교로 바꾸며 잘라 비교하던 자리에서 옮겨 온 여섯 시나리오의 두 분류(`a12-wording`, `os-error-wording`. 문구만 다르고 종료 코드와 위반 자리는 같다)다. `surrogate-refused` 는 17차 리뷰 뒤 Python 판도 그 파일을 A12 로 두어 없어졌다. 2026-12-22 에 TypeScript 를 컴파일러로 읽으면서 일곱 분류(`jsdoc-superset`, `jsdoc-catch`, `jsdoc-once`, `escaped-name-refused`, `jsdoc-too-long`, `text-superset`, `oxc-looser`)가 없어졌다. Rust 판이 덜 막는 분류는 이제 없다. 다섯 모두 Rust 판이 더 막거나 더 검사하는 쪽이다. 승인은 `approved` 를 `{ on = 날짜, by = "GitHub 계정" }` 으로 고쳐 적는 것이다. `diff_cli.py` 는 그 형식만 보고, 적힌 계정이 승인할 자격이 있는지는 보지 않는다(10차 리뷰 뒤. 9.3절). **승인의 통제는 사용자가 GitHub 에 두어야 한다.** `.github/CODEOWNERS` 에 `/Parity/ @계정` 과 `/.github/ @계정` 을 두고, main 의 브랜치 보호 규칙에서 "Require a pull request before merging" 과 "Require review from Code Owners" 를 켠다. CODEOWNERS 의 해석은 GitHub 이 한다. 지금 이 레포에는 둘 다 없고, 누가 주인인지는 사용자가 정할 일이라 이 작업에서 파일을 만들지 않았다. 둘이 없는 동안에는 main 에 쓸 수 있는 사람이면 누구나 `approved` 를 고쳐 적을 수 있다. 승인 전까지 CI 의 "미승인 예외 수" 단계가 실패하고, 그것이 정상이다. 받아들이지 않을 분류가 있으면 그 동작을 Python 판과 같게 되돌리고 시나리오의 예외를 지운다.
15. **TOML 1.1 로 적은 설정에서의 guard(9.3절 `toml-newer`, 부록 E 4번).** Python 3.11~3.14 의 Python 판은 그런 `archcheck.toml` 을 깨진 것으로 보고 설정 파일을 뺀 모든 편집을 막았다. Rust 판은 설정을 읽고 `generated` 에 걸리는 파일만 막는다. 기본값은 지금대로 두는 것이다. 막던 이유가 "설정을 읽지 못해 생성 파일인지 알 수 없다"였고 Rust 판은 알 수 있기 때문이다. 대안은 TOML 1.0 에 없는 문법을 따로 찾아 설정을 깨진 것으로 보는 것이다. `toml` crate 에는 1.0 만 받는 방식이 없어 직접 써야 한다.
16. **`new-service` 는 링크인 중간 폴더를 거쳐 만들지 않는다(4.5절).** Python 판은 따라갔다. 기본값은 따라가지 않는 것이다. `.github` 나 소스 루트를 레포 안의 다른 폴더로 링크해 둔 레포에서는 `new-service` 가 실패하고 이유를 말한다. 그런 레포를 받아야 하면 "링크의 대상이 만들 폴더 안에 있을 때만 따라간다"로 바꿀 수 있다.
17. **JSDoc 의 문법 오류를 모든 `/**` 주석에서 본다.** 대체됐다(2026-12-22). tsc 가 읽는 주석만 읽는다(7.3절).

18. **의존은 tsc 가 읽는 것보다 넓게 읽는다.** 사용자가 정했다(2026-12-22). 넓게 읽지 않는다. TypeScript, JavaScript 는 Rust 판도 `node` 와 `typescript` 패키지로 읽고 tsc 가 읽은 것만 의존이다(7.3절). 넓게 읽던 판의 실측과 대안은 커밋 `217105e` 의 이 항목에 있다.

초판의 열린 결정 가운데 사용자가 정한 것(JSDoc A12, `python` 엄격, `new-service`, Windows)과 이 문서가 정한 것(깨진 상위 `Cargo.toml` 은 A12, 파일시스템 오류 변화는 1단계부터 넣음)은 목록에서 뺐다.

### 위험

- **ruff 는 내부 crate 다.** API 가 예고 없이 바뀐다. 버전을 고정하고, 올리는 주기는 새 Python 문법이 필요할 때로 한정한다.
- **TypeScript 서비스의 검사는 node 와 `typescript` 패키지에 달려 있다(7.3절).** 없으면 의존을 검사하지 못하고 실패로 끝난다. 통과가 되지는 않는다. 서비스에 깔린 `typescript` 의 판이 다르면 같은 파일의 판정이 달라질 수 있다. Python 판도 같았다. 편집 뒤 훅은 파일 하나에 100 ms 쯤 든다(node 를 띄우고 패키지를 읽는 시간. 실측).
- **Windows 에서 node 를 부르는 길은 더 확인하지 않는다(7.3절).** 명령줄 길이, 인자의 따옴표, `node.exe` 찾기는 문서 지식으로 적었다. 2026-12-24 까지는 GitHub 의 windows-latest 에서 통과했다. `node.cmd` 같은 셸 래퍼만 있는 설치에서는 node 를 찾지 못한다(Python 판도 같다).
- **CPython 만 거절하는 입력(7.2절).** 둘을 찾아 맞췄지만 범위를 모른다.
- **경로 풀기를 직접 쓴다(4.2절).** 지난 리뷰의 결함이 몰린 곳이고 Windows 가 더해졌다. 테스트를 먼저 옮겼다. 지금은 macOS 에서만 돌린다.
- **파일시스템 오류가 실패가 된다(6절).** 정상 환경에서 새 실패가 나올 수 있다. 2단계에서 팀 장비로 확인한다.
- **Windows 는 한 번도 실행하지 않았다.** 이 문서의 Windows 내용은 문서 인용과 추정이다. 훅 실행, 경로, PowerShell 명령의 보호 판정이 모두 3단계의 시험에 걸려 있다.
- **musl 정적 빌드와 일곱 대상의 교차 빌드를 해 보지 않았다.**
- **crate 18개의 빌드 시간.** 뼈대의 `cargo check` 는 1.7초였다(코드가 없을 때). 의존 crate 를 개발 빌드에서도 최적화하게 한 뒤(7.5절) 파서 crate 들을 다시 빌드하는 데 47초가 걸렸다(실측. `cargo test -p structure-outbound` 한 번). 그 뒤의 증분 빌드는 1초 안팎이다. 빈 target 에서 workspace 전체를 빌드하는 시간은 재지 않았다.
- **PowerShell 명령의 낱말 가르기는 근사다(4.5절).** 따옴표와 백틱, 연산자 글자만 안다. Windows 에서 돌려 보지 않았다.
- **`new-service` 가 쓰는 도중에 실패하는 경우는 실행 파일 수준에서 확인하지 못했다.** 파일을 연 뒤 `write` 가 실패하는 경우다. 그때 덜 찬 파일이 남고 그 자리를 알린다. 쓰기 실패를 넣어 보는 단위 테스트(`a_file_that_could_not_be_filled_is_reported_as_left_partial`)와 잠긴 폴더로 만드는 실제 실패(`a_folder_that_cannot_be_written_keeps_what_was_made_before_it`)로 나눠 확인했다(`Design/test-mapping.md`).
- **`release.yml` 의 공개 단계는 한 번도 돌리지 않았다.** 빌드, 출처 증명, Release 가 모두 소스 태그를 밀어야 돈다. Linux 와 Windows 빌드는 2026-12-24 에 GitHub 에서 통과했고, macOS 빌드는 장비를 배정받지 못해 GitHub 에서 확인하지 못했다.
- **`toml` crate 는 TOML 1.1 을 읽는다.** Python 3.14 이하의 Python 판보다 느슨하다(7.7절, 열린 결정 15). Python 3.15.0 의 `tomllib` 도 1.1 을 읽는다(실측).
- **guard 가 Python 판을 품는다는 것은 무작위 명령 6000개, 문자 범위가 든 무작위 패턴 6000개와 손으로 고른 시나리오로 본 것이다.** 증명이 아니다. 패턴 일치는 CPython 의 `fnmatch.translate` 를 따라 적은 것이라 CPython 이 그 변환을 바꾸면 어긋난다(잰 버전은 3.15.0. 부록 I 10번). 명령을 만드는 낱말 목록(`Parity/fuzz_guard.py` 의 `ATOMS`)에 없는 글자 조합은 보지 못했다. Bash 가 기준인 검사(부록 Y 4번)도 그 재료(`BASH_PATHS`, `BASH_DECOYS`, `BASH_JOINTS`)로 지은 명령만 본다. 값을 계산해야 아는 인자(변수와 명령 치환의 값, 와일드카드, `$'\x2e'` 같은 이스케이프 표기)는 guard 가 보지 않는다.
- **`new-service` 는 같은 대상 경로를 다른 프로세스가 동시에 바꾸는 상황을 지원하지 않는다. 그런 경우의 결과는 정의하지 않는다(부록 Z).** 이 명령은 한 사용자가 한 번 실행하는 생성 명령이고 막는 검사가 아니다. Python 판에는 동시 작업자에 대한 보호가 없다. 22차부터 26차까지 "실행 중에 다른 프로세스가 임시 폴더나 중간 폴더를 바꿔치기한다"는 지적은 고칠 때마다 다음 지적을 낳았다. 26차의 셋도 이 부류였다. 27차 리뷰 뒤 임시 폴더가 없어져 남은 것은 하나다. 중간 폴더가 링크인지 본 뒤에 링크로 바뀌면 따라간다(26차 2번). 틈을 없애려면 폴더 핸들을 기준으로 여는 방식(`openat`)이 필요하고 표준 라이브러리에 없다. 이미 있는 단순한 보호는 그대로 둔다. 있던 파일은 덮어쓰지 않고, 링크인 중간 폴더는 거치지 않고, 제자리에 놓은 것은 다시 지우지 않는다.
- **`build.rs` 는 git 의 reftable 저장 방식을 모른다.** 브랜치 파일도 그 위 폴더도 없으면 git 폴더 전체를 지켜본다. 다시 도는 횟수가 늘 뿐 낡은 커밋을 말하지는 않는다(추정. reftable 저장소에서 돌려 보지 않았다).
- **짝 없는 서로게이트가 든 모듈 이름은 파일을 막는다(7.3절).** tsc 가 읽은 모듈 이름에 `\uD800` 같은 값이 짝 없이 있으면 두 판 모두 그 파일을 A12 로 알린다(17차 리뷰 전에는 Rust 판만). tsc 가 의존으로 읽는 자리의 문자열만 해당한다. 설명 글이나 예제의 문자열은 걸리지 않는다. JS 라이브러리 말뭉치 12,113개 파일에서 두 판의 출력이 같았으므로 0건이다(실측).
- **승인 기록은 형식만 검사한다(9.3절, 열린 결정 14).** 브랜치 보호와 CODEOWNERS 가 없는 동안에는 `approved` 를 누가 고쳐 적었는지 아무것도 확인하지 않는다.
- **`new-service` 는 만든 것을 되돌리지 않는다(부록 Y 1번, 부록 AA 3, 4, 7번).** 22차부터 25차까지 차례마다 되돌리기가 다른 작업자의 파일을 지우는 경우가 나왔다. 여럿이 쓰는 폴더에서 이번 실행이 만든 것만 골라 지울 수 있다는 전제를 버렸다. 25, 26차에는 이번 실행만 쓰는 임시 폴더에 만들어 이름 바꾸기와 하드 링크로 놓았다. 27차에 그 구조에서 셋이 더 나왔다. 하드 링크의 실패를 까닭을 가리지 않고 복사로 넘겼고, 복사하다 실패하면 덜 찬 파일을 남긴 채 지웠다고 알렸고, 하위 폴더에서 만들어 옮긴 파일에는 폴더가 한 세대만 물려주는 ACL 이 붙지 않았다. 마지막 것은 옮겨 놓는 구조로는 고칠 수 없다. 파일이 물려받는 것은 만든 자리에서 정해진다(macOS 에서 `chmod +a "everyone deny chown,file_inherit"` 로 재현했다. 그 폴더에 바로 만든 파일에는 붙고 하위 폴더에서 만들어 하드 링크로 놓은 파일에는 붙지 않는다). 그래서 Python 판처럼 만들 자리에 바로 만든다. 없는 폴더는 위에서부터 `create_dir` 로, 파일은 `create_new` 로 만들어 있던 것을 덮어쓰지 않는다. 남는 것은 셋이다. 첫째, 만드는 도중에 실패하면(한 폴더만 쓸 수 없다, 공간이 없다, 그 사이에 누가 같은 이름을 만들었다) 앞서 만든 것이 남는다. 그 자리를 알리고 1 로 끝난다. 같은 입력으로 다시 돌리면 남은 것만 만든다. Python 판은 이 경우 만든 것을 경로로 지운다. 둘째, 파일을 새로 연 뒤 쓰다가 실패하면 덜 찬 파일이 남는다. 그 자리를 따로 알린다. 지워야 다시 돌릴 수 있다(내용이 다른 파일로 보인다). 셋째, 새 레포의 폴더가 한 번에 나타나지 않는다. 만드는 동안 다른 프로세스가 덜 만들어진 폴더를 볼 수 있다. Windows 에서는 돌려 보지 않았다(`x86_64-pc-windows-msvc` 대상 clippy 까지).
- **Windows 와 Linux 에서 테스트하지 않는다.** 2026-12-24 에 GitHub 의 테스트를 없앴다. 그 두 곳에서만 나는 결함은 쓰는 사람이 먼저 만난다.

## 부록 A. 1차 독립 리뷰 지적 23건 처리

이 표는 0단계에 쓴 그대로다. 2차 리뷰는 이 가운데 일곱 건(1, 2, 4, 5, 7, 15, 20)이 닫히지 않았다고 봤고, 그 처리는 부록 C 에 있다. 표의 `spike/` 경로는 그때의 위치다.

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
# 자기 검사와 테스트
python3 archcheck/archcheck.py
cargo run -q -p bcode -- check
python3 -m unittest discover -s tests
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check

# 파서 비교(1층)
cargo build --release -p structure-outbound --example probe
python3 Parity/compare.py
STD=$(python3 -c "import sysconfig;print(sysconfig.get_paths()['stdlib'])")
python3 Parity/compare.py --py-corpus "$STD" --skip-dir site-packages --min-files 1900 --expect Parity/stdlib_expected.toml
python3 Parity/compare.py --py-corpus "$STD" --skip-dir site-packages --min-files 1900 --python 3.9 --python 3.11 --python 3.13 --expect Parity/stdlib_expected.toml
python3 Parity/compare.py --py-corpus 없는폴더          # 종료 코드 2

# 두 판의 check 출력을 fixture 마다 통째로 비교(3층의 맛보기. 2단계의 diff_cli.py 가 대신한다)
for fx in tests/fixtures/*/; do (cd "$fx" && python3 ../../../archcheck/archcheck.py 2>&1 | cmp -s - <(../../../target/debug/bcode check 2>&1) && echo "같다 $fx" || echo "다르다 $fx"); done

# Python 표준 라이브러리 표가 이 Python 의 것과 같은가
python3 scripts/gen_python_stdlib.py --check

# 3층. 종료 코드 0 은 예외 밖의 차이와 쓰이지 않은 예외가 없다는 뜻이다. 미승인 예외는 --unapproved 가 따로 센다(있으면 1)
cargo build -p bcode
python3 Parity/diff_cli.py --min-scenarios 240
python3 Parity/diff_cli.py --unapproved
python3 Parity/fuzz_guard.py                         # Python guard 가 막는 Bash 명령을 Rust guard 도 막는가
```

깊은 입력(괄호 200,000겹, 사슬 백만 겹)은 `crates/app/tests/check.rs` 와 outbound 의 단위 테스트가 만들어 돌린다. 스택과 한도를 바꿔 가며 재던 시제품의 `--stack-mb`, `--max-depth` 는 없어졌다. 값이 코드에 고정됐다(스택 1 GiB, 한도 200 과 1,000).

시제품 때의 임시 사례(TypeScript 56개, Python 5개)는 작업용 임시 폴더에 있었고 커밋하지 않았다. 그 가운데 리뷰가 문제 삼은 모양은 outbound 의 단위 테스트로 다시 적었다(`python.rs`. TypeScript 의 것은 2026-12-22 에 `jsdoc.rs`, `script.rs` 와 함께 지웠다. 그 모양들은 `Parity/diff_cli.py` 의 시나리오와 fixture `typescript_edge` 에 남아 두 판이 같은지 본다). 56개 전부를 다시 만들지는 않았다.

## 부록 C. 2차 독립 리뷰 지적 18건 처리

2차 리뷰(Codex, 2026-12-21)는 0단계의 결과를 보고 18건을 냈다. 18건을 모두 받아들였다. 기각은 없다. 9건은 코드로 고쳤고(1, 2, 3, 4, 11, 12, 15, 18 과 9·10 의 타입), 9건은 설계를 바꿨다. 번호는 리뷰가 낸 순서다. "확인"은 이번에 실행해 본 것이고, 실행하지 못한 것은 "남은 것"에 적었다.

| 번호 | 심각도 | 지적 | 처리 | 확인 | 남은 것 |
|---|---|---|---|---|---|
| 1 | 높음 | JSDoc 모듈 이름 안의 `@` 를 태그로 읽어 scoped package 의존을 놓침 | 코드 수정. 먼저 자르지 않고 훑으며, 중괄호와 `@import` 절과 중괄호 없는 타입 안의 문자열을 통째로 건너뛴다(7.4절) | 테스트 `an_at_sign_inside_a_module_name_is_not_a_tag`. 리뷰의 두 입력이 `@team/pkg` 를 읽고 오류를 내지 않는다 | 없음 |
| 2 | 높음 | JSDoc 모듈 문자열의 이스케이프를 풀지 않아 계층 위반이 통과 | 코드 수정. `\uXXXX`, `\u{…}`, `\xHH`, 한 글자 이스케이프, 줄 잇기를 푼다 | 테스트 `escapes_in_a_module_name_are_resolved`. 리뷰의 입력이 `../infrastructure/db` 로 읽힌다 | 없음 |
| 3 | 높음 | 중괄호 없는 타입과 매개변수 이름 뒤의 타입은 문법 검사를 건너뜀 | 코드 수정. `@type` 의 중괄호 없는 타입, 이름 뒤의 `{...}` 를 본다. 산문 속 `{` 는 오류로 보지 않게 좁혔다(7.4절) | 테스트 `a_bare_type_and_a_type_after_the_parameter_name_are_checked_too`. 리뷰의 두 입력이 오류다 | 중괄호 없는 타입의 끝은 근사다. tsc 와 임시 사례로 다시 대조하지 않았다 |
| 4 | 높음 | 대상 없는 링크를 순환 링크와 함께 `Unresolved` 로 두면 보호 대상 쓰기를 놓침 | 타입과 코드 수정. 대상 없는 링크는 `LinkEnd::Other(대상 경로)`, 순환만 `Unresolved(Loop)`(4.2절, 6절 표) | 테스트 `a_link_to_a_file_that_does_not_exist_yet_still_names_its_target`, `a_link_loop_is_a_named_state_and_not_an_error` | guard 가 이 값을 쓰는 것은 guard 를 옮길 때 |
| 5 | 높음 | Unix 선택 스크립트가 PATH 의 `uname` 을 실행 | 설계 수정. `uname` 을 절대 경로 둘 가운데 있는 것으로 부르고 나머지는 셸 내장 명령만 쓴다(8.3절, 8.5절) | macOS 에서 스크립트를 돌렸다. 빈 PATH 에서 0, 가짜 `uname` 이 앞선 PATH 에서도 가짜가 실행되지 않음, 대상이 없으면 2 | Linux(glibc, Alpine)에서 돌리지 않았다. 3단계 완료 조건에 넣었다 |
| 6 | 높음 | 배포 검증에서 실제 진입점인 선택 스크립트가 빠짐 | 설계 수정. 스크립트 원본을 소스에 커밋하고, 검증이 `bin/` 의 파일 목록, 스크립트와 원본의 바이트 일치, 스크립트의 출처 증명을 본다(8.4절) | 없음(3단계에 만든다) | 구현은 3단계. 완료 조건에 "스크립트를 한 글자 바꾸면 실패"를 넣었다 |
| 7 | 높음 | ref 없는 기본 설치 명령이 바이너리 없는 소스 브랜치를 설치 | 설계 수정. main 의 `marketplace.json` 이 배포 태그와 커밋을 가리키고, 배포 트리의 것은 `"./"`. 검증이 그 한 값의 차이를 확인한다. 3단계의 순서도 정했다(8.4절, 11절) | 없음 | 실제 설치로 확인하지 않았다. 사람이 정할 일이라 열린 결정 9로 올렸다 |
| 8 | 높음 | Windows x64 하나로는 Windows 10 ARM64 를 덮지 못함 | 설계 수정. ARM64 바이너리를 더하고 32비트 x86 선택기 `bcode.exe` 가 고른다. "x64 하나로 시작" 권고를 거뒀다(8.2절, 8.3절) | 없음 | 빌드도 실행도 하지 않았다. 고르는 방법은 열린 결정 7 |
| 9 | 높음 | 파서 반환 타입에 Kotlin package 선언과 여러 루트의 접두사가 없음 | 타입과 코드 수정. `SourceFacts.package`, `Scope.kotlin_prefixes`. application 이 모든 Kotlin 루트에서 접두사를 한 번 모은다(4.3절, 4.4절) | fixture `kotlin_prefix`(import 없는 `Pay.kt` 의 A01), `kotlin_platform`(다른 루트의 접두사로 A03), `kotlin_edge` 가 통과 | 없음 |
| 10 | 중간 | `SyntaxPort` 의 입력만으로는 JSX 구분과 Python 대상 버전 판정을 할 수 없음 | 타입과 코드 수정. 입력을 `SourceKind`(확장자, 선언 파일 여부, 대상 버전)로 바꿨다(4.3절, 5절) | 테스트 `the_extension_decides_the_grammar`, `syntax_newer_than_the_target_version_is_an_error` | 없음 |
| 11 | 높음 | 지원하지 않는 Python 버전을 조용히 받아들임 | 코드 수정. 3.7~3.15 밖의 `python` 은 A11. 범위가 파서의 것과 같은지 테스트가 본다(4.3절, 7.2절, 9.3절의 `py-version-range`) | domain 테스트(`"3.5"`, `"3.99"` 가 설정 오류), outbound 테스트 `the_supported_version_range_is_the_parser_s`, fixture `config_python_number` | Python 판과 결과가 달라지는 설정이 생긴다. 분류를 더했고 사용자 승인이 필요하다 |
| 12 | 높음 | 문자열과 주석 속 닫는 괄호가 깊이 제한을 상쇄 | 코드 수정. Python 은 ruff 의 렉서 토큰으로 센다. TypeScript 는 문자열, 템플릿, 주석, 정규식을 건너뛰는 훑기로 센다(7.5절) | 테스트 `brackets_inside_strings_and_comments_do_not_cancel_real_nesting`, `closers_inside_strings_comments_templates_and_regexes_do_not_cancel_nesting`. 리뷰의 입력이 거절된다 | **TypeScript 는 다 닫지 못했다.** JSX 의 글과 `)`, `}` 뒤의 정규식에서 훑기가 어긋날 수 있다. 피한 파일은 느려지거나 제한 시간에 걸리고 통과하지는 않는다. Python 은 닫았다 |
| 13 | 높음 | 1단계에서 지우는 비교기를 2단계가 다시 요구 | 설계와 코드 수정. 비교기를 `Parity/compare.py` 로 옮기고 outbound 의 예제 실행 파일을 부르게 했다. 승인된 판정 표와 `--expect` 를 더해 "표와 같다"를 종료 코드로 판정한다(7.1절, 11절) | 옮긴 뒤 fixture 68개와 표준 라이브러리 네 묶음, `typescript/lib` 119개의 수치가 시제품 때와 같다. `--expect` 가 네 묶음에서 0 | 탈락한 두 파서 후보의 수치는 지금 레포에서 다시 잴 수 없다(커밋 `1b5b4b3`) |
| 14 | 높음 | 동등성 예외가 같은 줄의 서로 다른 위반을 구분하지 못함 | 설계 수정. 예외의 열쇠에 상세를 넣고, 같은 열쇠가 여럿이면 개수까지 맞춘다. stdout 이 다르면 양쪽 값을 적는다(9.3절) | 없음(2단계에 만든다) | 구현은 2단계 |
| 15 | 중간 | `compare.py` 의 기본 fixture 비교가 한 언어의 자료가 사라져도 성공 | 코드 수정. 선언한 루트 폴더가 없으면 2, 언어별 파일 수가 하한보다 적으면 2, 파일 나열은 말뭉치와 같은 함수(7.1절) | `typescript_edge/src` 의 이름을 바꾸고 돌리면 "fixture 의 루트 폴더가 없다"로 끝난다 | 없음 |
| 16 | 중간 | `new-service` 의 마지막 구조 검사 실패 때 되돌리기 계약이 실제 Python 동작과 다름 | 설계 수정. 계약을 Python 판의 동작에 맞춰 둘로 갈랐다. 파일을 만들다 실패하면 지우고, 만든 뒤의 구조 검사가 실패하면 남긴다(10절) | `new_service.py` 를 읽어 확인(되돌리기는 `except OSError` 안에만 있다) | 뒤쪽 경로의 테스트가 두 판 모두에 없다. scaffold 를 옮길 때 더한다 |
| 17 | 중간 | 의존 검사와 컴파일러가 domain 의 순수성과 외부 crate 전면 금지를 강제한다는 설명이 틀림 | 문서 정정. 강제되는 것과 되지 않는 것을 표로 갈랐다. domain 의 I/O 는 강제되지 않는다고 적었다(3.1절, 3.2절) | `grep` 으로 지금의 domain 에 I/O 호출이 0건임을 확인. 이것은 상태이지 불변식이 아니라고 적었다 | 도구로 막을지는 열린 결정 10 |
| 18 | 낮음 | 최상위 `archcheck.toml` 때문에 훅 테스트가 "설정 없음" 분기를 타지 않음 | 코드 수정. 임시 폴더의 파일로 그 분기를 보는 테스트를 두고 기존 테스트는 이름을 실제 분기에 맞췄다(11절 0단계) | `post_edit.py` 의 분기를 2 로 바꾸면 새 테스트가 실패한다. Python 테스트 63개 통과 | 없음 |

2차 리뷰는 1차의 일곱 건이 닫히지 않았다고 봤다. 대응은 이렇다. 1차 1번(JSDoc 의존 누락)은 2차 1, 2번으로, 1차 2번(PATH 로 실행 경로가 바뀜)은 2차 5번으로, 1차 4번(비교기가 빈 자료를 성공으로 침)은 2차 15번으로, 1차 5번과 20번(예외 형식, stdout)은 2차 14번으로, 1차 7번(깊은 입력)은 2차 12번으로, 1차 15번(파서 반환 타입)은 2차 9, 10번으로 이어진다.

## 부록 D. 3차 독립 리뷰 지적 13건 처리

대상은 core 와 structure 다. 리뷰는 Codex(GPT)가 했고 판정은 병합 보류였다. 열둘을 고치고 하나를 기각했다. 고친 것마다 리뷰가 든 입력을 테스트로 먼저 만들어 실패를 확인한 뒤 고쳤다. 테스트 이름은 `crates/` 아래 해당 파일에 있다.

| # | 지적 | 처리 | 재현 테스트 |
|---|---|---|---|
| 1 | oxc 가 뒤쪽 주석으로 분류한 JSDoc 의 의존을 놓친다 | 고침. `/**` 블록 주석을 모두 읽는다(7.4절 1번) | `script.rs` `a_jsdoc_on_the_same_line_as_the_previous_token_is_read`, fixture `jsdocEdge.js` |
| 2 | 템플릿 리터럴 타입의 `${...}` 안의 import 를 건너뛴다 | 고침. `${...}` 안을 타입 식으로 읽는다. 5차 리뷰 뒤에는 템플릿의 짝을 읽지 않는다(7.4절) | `jsdoc_deps.rs` `an_import_inside_any_template_nesting_is_found` |
| 3 | 중괄호 없는 조건부 타입의 뒤쪽 의존과 다음 줄의 구문 오류를 놓친다 | 고침. 조건부 타입을 잇고, 다음 줄의 타입을 읽고, 의존은 다음 태그 앞까지 읽는다 | `jsdoc.rs` `a_bare_conditional_type_and_a_bare_type_on_the_next_line_are_read`, fixture `badjsdocNextLine.js` |
| 4 | `\u{...}` 를 여섯 자리에서 자른다 | 고침. 자릿수 한도를 없앴다 | `jsdoc_deps.rs` `escapes_are_resolved_the_way_tsc_resolves_them` |
| 5 | ASCII 가 아닌 공백 뒤의 모듈 이름을 놓친다 | 고침. ECMAScript 의 공백을 건너뛴다 | `jsdoc_deps.rs` `the_keyword_may_be_written_with_escapes_and_spaced_out` |
| 6 | 기본값 있는 선택 매개변수 뒤의 타입을 검사하지 않는다 | 고침. `[이름 = 기본값]` 을 이름 하나로 읽는다. 기본값의 괄호 짝도 본다 | `jsdoc.rs` `a_type_after_an_optional_parameter_with_a_default_is_checked`, fixture `badjsdocDefault.js` |
| 7 | UTF-8 이 아닌 파일명을 전체 검사에서 오류 없이 뺀다 | 고침. 손실 변환한 이름으로 확장자를 본다. 파일 지정 검사와 같아진다 | `structure-application` `a_file_name_that_is_not_utf8_is_still_a_source_file`, `crates/app/tests/check.rs` `a_file_whose_name_is_not_utf8_is_checked`(APFS 는 그런 이름을 만들지 못해 macOS 에서는 건너뛴다. Linux 의 CI 가 돌린다) |
| 8 | CR 만 쓰는 Kotlin, Swift 에서 둘째 줄부터의 import 가 사라진다 | 고침. 줄 기반 판정 전에 `\r\n` 과 `\r` 을 `\n` 으로 바꾼다(Python 의 글 읽기와 같다) | `line_based.rs` `a_lone_carriage_return_ends_a_line`, fixture `CrOnly.swift`, `CrOnly.kt` |
| 9 | U+2028, U+2029 뒤의 코드를 주석으로 보고 괄호 한도를 비껴간다 | 고침. 한 줄 주석과 정규식이 네 줄 끝 글자에서 끝난다 | `js_depth.rs` `a_unicode_line_separator_ends_a_line_comment` |
| 10 | JSDoc 타입을 읽는 두 번째 oxc 호출에 괄호 한도가 없다 | 고침. 넘기기 전에 1000겹 한도를 건다(`<` 와 `${` 포함) | `jsdoc.rs` `nesting_past_the_limit_inside_a_type_is_refused_before_parsing` |
| 11 | Python 들여쓰기 한도가 CPython 보다 한 단 느슨하다 | 고침. 100단째에서 거절한다. CPython 3.15.0 은 99단을 받고 100단을 거절한다(실측) | `python.rs` `indentation_past_cpython_s_limit_is_refused`, fixture `indent100.py` |
| 12 | 확인한 상위 `Cargo.toml` 이 읽기 직전에 사라지면 workspace 의존을 버린다 | 고침. 확인 뒤의 "없음"은 실패(A12)다. 경합은 만들 수 없어 읽은 결과를 판정하는 함수를 따로 두고 시험한다 | `cargo.rs` `a_manifest_above_that_vanishes_between_the_check_and_the_read_is_a_failure` |
| 13 | 순환 링크를 파일로 지정하면 Gap 이 되어 1 로 끝난다 | **기각.** 재현되지 않는다(실측). `bcode check src/ordering/domain/loop.py` 는 자기 자신을 가리키는 링크와 두 링크가 서로를 가리키는 경우 모두 0 으로 끝나고 아무것도 쓰지 않는다. `DiskFile::presence` 가 `fs::metadata` 의 오류를 받으면 `link_target_presence` 로 다시 묻고, 그 함수가 순환을 `Absent` 로 돌려준다. 리뷰는 빌드 없이 코드를 따라가며 이 되묻기를 놓쳤다 | `crates/app/tests/check.rs` `a_link_loop_named_as_a_file_is_skipped_like_in_a_whole_check`(지금 동작을 붙든다) |

3차 리뷰를 고치며 tsc 와 견줘 더 찾은 것도 고쳤다. `@this`, `@enum`, `@implements`, `@augments`, `@extends` 의 중괄호 없는 타입, 타입 없는 `@type`, 중괄호 없는 `@satisfies`, 중괄호 없는 타입의 백틱이다(7.4절). 견주는 데는 JavaScript 조각을 tsc(Python 판의 `TS_READER`)와 Rust 의 구문 읽기에 함께 넣는 스크립트를 썼다. 스크립트는 레포에 두지 않았다. 같은 비교를 1층 비교기(`Parity/compare.py`)가 fixture 로 계속 한다.

## 부록 E. 4차 독립 리뷰 지적 19건 처리

대상은 guard, scaffold, 훅, 동등성 비교, CI 다. 리뷰는 Codex(GPT)가 했고 판정은 병합 보류였다. 열여덟을 고치고 하나를 기각했다.

| # | 지적 | 처리 | 재현 테스트 |
|---|---|---|---|
| 1 | Bash 연산자 직후의 주석이 보호 파일 낱말에 붙어 A10 이 사라진다 | 고침. 따옴표 밖의 연산자에서 낱말을 끝내고, Python 판이 보던 낱말로도 판정한다(4.5절) | `crates/guard/domain/tests/judge.rs` `a_comment_right_after_an_operator_does_not_hide_the_protected_word`, `what_the_python_guard_blocked_through_a_hash_inside_a_word_is_still_blocked`, `Parity/fuzz_guard.py` |
| 2 | 패턴을 통째로 소문자로 바꿔 `[!A]` 같은 패턴의 일치를 잃는다 | 고침. 적힌 그대로의 일치를 버리지 않는다 | `judge.rs` `folding_case_never_drops_a_match_the_pattern_had_as_written` |
| 3 | Windows 에서 `\` 로 적은 `generated` 패턴의 보호가 사라진다 | 고침. `\` 를 `/` 로 바꾼 일치도 본다. 어느 운영체제에서나 본다. Windows 에서 돌려 보지는 못했다 | `judge.rs` `a_generated_pattern_written_with_backslashes_still_protects` |
| 4 | TOML 1.1 문법의 설정을 Python 3.11~3.14 는 깨진 것으로 보고 모든 편집을 막는데 Rust 는 읽는다 | **기각.** 사실은 맞다. 고치지 않는 이유는 둘이다. 첫째, Python 판이 막던 이유가 "설정을 읽지 못해 생성 파일인지 알 수 없다"였고 Rust 판은 그 설정을 읽어 `generated` 를 안다. 보호 대상인 생성 파일은 그대로 막힌다. 둘째, 기준으로 고정한 Python 3.15.0 의 `tomllib` 은 같은 설정을 읽는다(실측. 인라인 표의 끝 쉼표와 줄바꿈, `\e`, `\xHH` 를 받는다). 두 판의 차이가 아니라 Python 버전 사이의 차이다. 9.3절의 `toml-newer` 에 A09 를 더해 적었고 사용자가 달리 정할 수 있게 열린 결정 15 로 올렸다 | 없음 |
| 5 | 셸 경로의 중복 구분자와 `.` 표기를 정리하지 않아 Claude 설정 파일을 놓친다 | 고침. 정리한 꼴로도 판정한다. Python 판에도 있던 구멍이라 Rust 만 막는다(`guard-path-spelling`, 미승인) | `judge.rs` `a_path_spelled_with_extra_separators_or_dots_is_the_same_file` |
| 6 | JSON 이지만 이벤트의 꼴이 아닌 입력을 조용히 허용한다 | 고침. 객체가 아닌 이벤트, 객체가 아닌 `tool_input`, 글이 아닌 `tool_name` 은 오류다 | `crates/app/tests/hooks.rs` `hooks_refuse_json_that_is_not_shaped_like_an_event` |
| 7 | stdin 읽기 오류를 알리다 stderr 쓰기도 실패하면 101 로 끝난다 | 고침. `main` 의 출력이 쓰기 실패에 패닉하지 않는다 | `hooks.rs` `links::a_hook_still_exits_two_when_stdin_cannot_be_read_and_stderr_is_closed` |
| 8 | git 의 `diff.relative` 설정 때문에 하위 서비스의 추적 파일 변경을 놓친다 | 고침. `git diff --no-relative` | `hooks.rs` `post_bash_finds_tracked_changes_when_git_is_set_to_print_relative_names` |
| 9 | 만들 자리의 특수 파일을 읽어 멈추거나 메모리를 다 쓴다 | 고침. 일반 파일만 읽는다 | `crates/scaffold/adapter/outbound/tests/files.rs` `on_unix::a_special_file_in_the_way_is_different_and_is_never_read` |
| 10 | 링크의 읽기 오류를 내용 충돌로 바꿔 원인을 숨긴다 | 고침. 읽기 실패로 알린다. 대상 없는 링크는 "다른 것"이다 | `files.rs` `on_unix::a_link_whose_target_cannot_be_read_is_an_error_not_a_difference` |
| 11 | 중간 폴더의 심볼릭 링크를 따라가 레포 밖에 파일을 만든다 | 고침. 링크인 중간 폴더를 거쳐 만들지 않는다. Python 판과 다른 동작이다(열린 결정 16) | `files.rs` `on_unix::nothing_is_created_through_a_linked_folder`, `the_target_folder_itself_may_be_a_link` |
| 12 | 되돌리기가 파일의 동일성을 확인하지 않아 남의 파일을 지울 수 있다 | 고침. 만들 때 연 파일과 같은 파일일 때만 지운다. 확인과 지우기 사이의 틈은 남는다(12절) | `crates/scaffold/adapter/outbound/src/files.rs` `undo_leaves_a_file_that_someone_else_put_in_the_same_place` |
| 13 | 미승인 예외를 승인된 차이로 처리해 CI 가 성공한다 | 고침. `approved` 의 꼴을 둘로 정하고 미승인을 따로 센다. CI 에 실패하는 단계를 따로 둔다(9.3절). 그때 미승인 6건이었고 지금은 9건이라 그 단계는 실패한다 | `tests/test_diff_cli.py` `Approval` |
| 14 | 오류 메시지 정규화가 검사하지 못한 파일과 사용자 안내의 차이까지 숨긴다 | 고침. "일부 파일을 검사하지 못했다" 줄을 자르지 않는다 | `test_diff_cli.py` `Records` |
| 15 | `new-service` 재실행 시나리오에서 마지막 실행 전의 종료 코드를 잃는다 | 고침. 실행마다의 종료 코드를 기록으로 남긴다 | `test_diff_cli.py` `NewService.test_an_exit_code_before_the_last_step_is_compared` |
| 16 | 생성 결과를 훑을 때 폴더 읽기 오류를 무시한다 | 고침. 읽지 못하면 2 로 끝난다. 폴더와 링크도 기록한다 | `test_diff_cli.py` `NewService.test_a_folder_that_cannot_be_listed_stops_the_comparison`, `test_folders_and_links_are_part_of_the_result` |
| 17 | 배포 커밋에 `SHA256SUMS` 가 들어가 소스 대응 검증을 만족할 수 없다 | 고침. 러너의 임시 폴더에 만들어 Release 에만 올린다(8.4절) | `tests/test_release_workflow.py` `test_the_checksum_file_is_not_written_into_the_tree_that_gets_committed` |
| 18 | 소스와 산출물의 대응 검증 전에 배포 태그와 Release 를 공개한다 | 고침. `verify_release.sh --local` 이 통과한 뒤에만 공개한다. 이미 낸 버전은 빌드 전에 멈춘다. 워크플로는 여전히 초안이고 돌려 보지 않았다 | `test_release_workflow.py` `test_nothing_is_published_before_the_local_tree_is_verified`, `test_a_version_that_was_already_released_stops_before_anything_is_built` |
| 19 | packed-refs 에만 있는 브랜치에서 새 커밋 뒤에 `version` 의 커밋이 낡는다 | 고침. 브랜치 파일이 없으면 그 파일이 생길 폴더를 지켜본다 | `crates/app/tests/build_watch.rs` |

테스트를 먼저 만들 수 없던 것이 둘 있다. 부록 D 의 12번과 이 표의 12번, 19번은 고칠 함수의 모양이 먼저 있어야 테스트가 컴파일된다. 12번(되돌리기)은 고친 뒤에 확인 조건을 늘 참으로 바꿔 테스트가 실패하는 것을 봤고, 19번은 옛 동작을 그대로 옮긴 함수로 테스트가 실패하는 것을 본 뒤 고쳤다. 부록 D 의 12번은 옛 코드에 판정 함수가 없어 실패를 실행으로 보지 못했다.

부록 D 의 JSDoc 테스트 가운데 의존을 보던 것은 5차 리뷰 뒤에 `jsdoc_deps.rs` 로 옮겼다. 리뷰가 낸 의존 반례 전부는 `script.rs` 의 `every_jsdoc_dependency_the_reviews_found_missing_is_read` 가 한 번에 본다.

## 부록 F. 5차 독립 리뷰 지적 13건 처리

> **대체됨(2026-12-22).** 이 부록의 TypeScript, JavaScript 읽기 항목(oxc, JSDoc, 원문 읽기, 이름 글자 표, 괄호 세기)은 그때의 구현에 대한 기록이다. 그 구현은 지웠고 지금은 `node` 와 `typescript` 패키지로 읽는다(7.3절). 가리키는 파일(`script.rs`, `jsdoc.rs`, `raw_scan.rs`, `js_depth.rs`, `identifier_gap.rs`, `fuzz_jsdoc.py`)과 분류(`jsdoc-*`, `text-superset`, `oxc-looser`, `escaped-name-refused`)는 더 없다. guard, 파일시스템, new-service, 비교기에 대한 항목은 그대로 유효하다.

대상은 4차까지 고친 것 전체다. 리뷰는 Codex(GPT)가 했고 판정은 병합 보류였다. 열셋을 모두 고쳤다. 기각한 것은 없다. JSDoc 의 의존을 놓친 둘(4, 5번)은 하나씩 고치지 않고 전제를 바꿔 없앴다(7.4절). 고친 것마다 리뷰가 든 입력을 테스트로 먼저 만들어 실패를 확인했다. 10번은 고칠 타입의 모양이 먼저 있어야 테스트가 컴파일돼 실패를 실행으로 보지 못했다.

| # | 지적 | 처리 | 재현 테스트 |
|---|---|---|---|
| 1 | 빈 따옴표 다음의 `#` 를 주석으로 읽어 뒤의 보호 파일 명령을 놓친다(`echo ""#x; cat .env`) | 고침. 빈 따옴표도 낱말을 시작한다. 낱말이 시작됐으면 `#` 는 글자다 | `crates/guard/domain/tests/judge.rs` `a_hash_right_after_empty_quotes_is_part_of_the_word_not_a_comment`, `Parity/fuzz_guard.py`(낱말 목록에 빈 따옴표를 더했다) |
| 2 | shlex 가 실패했을 때의 공백 분리가 Python 의 `str.split` 과 다르다(U+001C~U+001F) | 고침. `str.isspace` 의 글자에서 가른다 | `judge.rs` `the_whitespace_fallback_splits_where_python_str_split_does` |
| 3 | Windows `fnmatch` 의 구분자 변환을 반대 방향으로 구현했다(`src[0-_]generated/*.ts`) | 고침. `/` 를 `\` 로 모은 일치도 본다. 앞의 방향(`\` 를 `/` 로)도 남긴다. Windows 에서 돌려 보지 못했다 | `judge.rs` `a_generated_pattern_that_matches_only_with_backslash_separators_still_protects` |
| 4 | CR 이나 U+2028 뒤의 줄 머리 별표가 남아 JSDoc 의 의존을 놓친다 | 전제를 바꿔 없앴다. 의존은 주석 원문에서 찾고 별표를 건너뛸 수 있는 글자로 본다. 문법 검사 쪽의 별표도 네 줄 끝 글자 뒤에서 지운다 | `script.rs` `every_jsdoc_dependency_the_reviews_found_missing_is_read`, `jsdoc_deps.rs` `a_line_prefix_after_any_line_terminator_does_not_hide_the_module`, `jsdoc.rs` `a_line_prefix_after_any_line_terminator_is_blanked`, fixture `jsdocNested.ts` |
| 5 | 중첩 템플릿의 백틱과 중괄호를 잘못 짝지어 import 를 놓친다 | 전제를 바꿔 없앴다. 템플릿의 짝을 읽지 않는다 | `jsdoc_deps.rs` `an_import_inside_any_template_nesting_is_found`, fixture `jsdocNested.ts` |
| 6 | 중괄호 없는 타입의 마지막 점을 잘라내 A12 를 놓친다(`@type Foo.`) | 고침. 점 뒤에 이름이 오지 않으면 점까지 타입에 넣는다 | `jsdoc.rs` `a_bare_type_ending_in_a_dot_is_an_error_unless_a_name_follows`, fixture `badjsdocDot.js` |
| 7 | 기본값 있는 매개변수의 타입이 다음 줄에 오면 문법 검사가 빠진다 | 고침. 이름 다음 줄의 `{...}` 도 타입이다. 기본값이 없는 이름에서도 그렇다(tsc 에 넣어 확인했다). `{@link}` 는 뺀다 | `jsdoc.rs` `a_type_on_the_line_after_the_parameter_name_is_checked`, fixture `badjsdocParamNextLine.js` |
| 8 | 기본값의 비교 연산자를 타입 괄호로 읽어 맞는 주석을 거절한다(`[a = 1 < 2]`) | 고침. 기본값에서는 `<`, `>` 를 세지 않는다 | `jsdoc.rs` `a_comparison_in_a_default_value_is_not_a_type_bracket` |
| 9 | 템플릿 보간식 안의 제네릭 중첩에 1000겹 한도가 걸리지 않는다 | 고침. `${...}` 안에서도 `<` 를 센다. 닫는 괄호는 짝이 맞을 때만 한 겹을 내린다 | `jsdoc.rs` `generic_nesting_inside_a_template_interpolation_counts_toward_the_limit` |
| 10 | 파일을 만든 직후 핸들 복제나 신원 조회가 실패하면 빈 파일이 되돌리기 목록에서 빠진다 | 고침. 만들자마자 목록에 적는다. 신원을 모르는 파일은 지우지 않고 남았다고 알린다 | `crates/scaffold/adapter/outbound/src/files.rs` `undo_reports_a_file_whose_identity_was_never_learned` |
| 11 | 되돌리기가 교체된 경로를 따라 열어 남의 링크를 지우거나 FIFO 에서 멈춘다 | 고침. 열지 않고 묻는다(unix 는 `lstat`). 만들 때 연 파일을 되돌릴 때까지 열어 두어 inode 번호가 다시 쓰이지 않게 한다 | `files.rs` `undo_does_not_follow_a_link_someone_put_where_the_file_was`, `undo_does_not_open_a_fifo_someone_put_where_the_file_was` |
| 12 | 승인자 없이 날짜와 미승인 문구만 적어도 승인으로 인정한다 | 고침. 달력에 있는 날짜와 글자가 든 이름이 있어야 한다. 아니면 형식 오류다 | `tests/test_diff_cli.py` `Approval.test_a_date_without_a_person_is_not_an_approval` |
| 13 | 원격 배포 태그 조회에 실패해도 태그가 없는 것으로 보고 빌드를 시작한다 | 고침. `git ls-remote --exit-code` 가 2 일 때만 지나간다. 워크플로는 여전히 초안이다 | `tests/test_release_workflow.py` `test_a_failed_lookup_of_the_remote_tag_is_not_read_as_no_tag`(그 단계의 스크립트를 가짜 git 으로 돌린다) |

5차 리뷰와 함께 CI 의 실패 둘도 고쳤다. Windows 의 clippy 는 `#[cfg(unix)]` 테스트만 쓰는 import 가 파일 머리에 있어 실패했다(`GapKind`, `LinkEnd`, `Unresolved`). macOS 에서 `cfg(unix)` 를 거짓으로 바꿔 clippy 를 돌려 찾았고 그 상태에서 경고 0건이다. Windows 에서 테스트가 통과하는지는 여전히 미확인이다. 1층의 표준 라이브러리 비교는 표의 형식을 바꿨다(7.1절).

## 부록 G. 6차 독립 리뷰 지적 17건 처리

> **대체됨(2026-12-22).** 이 부록의 TypeScript, JavaScript 읽기 항목(oxc, JSDoc, 원문 읽기, 이름 글자 표, 괄호 세기)은 그때의 구현에 대한 기록이다. 그 구현은 지웠고 지금은 `node` 와 `typescript` 패키지로 읽는다(7.3절). 가리키는 파일(`script.rs`, `jsdoc.rs`, `raw_scan.rs`, `js_depth.rs`, `identifier_gap.rs`, `fuzz_jsdoc.py`)과 분류(`jsdoc-*`, `text-superset`, `oxc-looser`, `escaped-name-refused`)는 더 없다. guard, 파일시스템, new-service, 비교기에 대한 항목은 그대로 유효하다.

대상은 5차까지 고친 것 전체다. 리뷰는 Codex(GPT)가 했고 판정은 병합 보류였다. 열일곱을 모두 재현했고 모두 고쳤다. 기각한 것은 없다. JSDoc 의 의존을 놓친 일곱(1, 2, 3, 5, 10, 11, 12번)과 13, 17번은 하나씩 고치지 않았다. 세 번의 리뷰가 같은 전제 위의 수정을 무너뜨렸으므로 전제를 글로 적고 시험한 뒤 읽기를 바꿨다(7.4절). 나머지는 리뷰가 든 입력을 테스트로 먼저 만들어 실패를 확인하고 고쳤다. JSDoc 쪽은 넓힌 `fuzz_jsdoc.py` 를 앞 판의 실행 파일에 돌려 실패(18,000개 가운데 601개)를 먼저 봤다.

| # | 지적 | 처리 | 재현 테스트 |
|---|---|---|---|
| 1 | `@import` 가 없는 JSDoc 타입 식의 `require` 의존을 놓친다 | 고침. `require` 를 닻으로 읽는다. 식이 올 수 있는 자리(괄호 안, `@import` 뒤)에서 읽는다 | `jsdoc_deps.rs` `statements_and_calls_inside_a_type_expression_are_found`, `script.rs` `dependencies_and_empty_catches_in_code_inside_a_jsdoc_are_read`, fixture `jsdocCode.ts` |
| 2 | 호출 괄호 앞의 `?.` 와 타입 인자를 처리하지 않는다 | 고침. `?.` 를 건너뛰고, `<` 뒤로는 주석 끝까지 `(` 다음의 문자열을 든다 | `optional_chaining_and_type_arguments_before_the_call_do_not_hide_the_module` |
| 3 | tsc 가 공백으로 보는 U+0085, U+200B 가 빠져 있다 | 고침. 공백 목록을 없앴다. 낱말 사이의 ASCII 가 아닌 글자는 모두 건너뛴다 | `any_whitespace_tsc_knows_may_sit_between_the_words` |
| 4 | Windows 구분자 변환과 `**/` 접두사 생략을 함께 적용하지 못한다 | 고침. 접두사를 구분자를 바꾸기 전에 뗀다 | `crates/guard/domain/tests/judge.rs` `the_prefix_is_dropped_before_the_separators_are_unified` |
| 5 | 닫히지 않은 `@import` 절을 되풀이하면 시간과 메모리가 길이의 제곱으로 는다 | 고침. 절 읽기가 지나간 (위치, 상태)를 기억한다. 1,600,000회에 0.35초(7.4절) | `reading_time_is_linear_in_the_comment_length` |
| 6 | 되돌리는 폴더의 신원을 확인하지 않아 다른 작업자의 폴더를 지울 수 있다 | 고침. 만든 폴더의 신원을 적어 두고 같을 때만 지운다. 확인과 삭제 사이의 경합은 남는다(12절) | `files.rs` `undo_does_not_remove_a_folder_reached_through_a_link_someone_put_in_the_path`, `undo_does_not_remove_a_folder_someone_else_made_in_the_same_place` |
| 7 | 만든 파일이 옮겨지고 그 자리가 다른 것으로 바뀌면 남은 파일을 알리지 않는다 | 고침. 그 자리의 것이 만든 것이 아니면 그 자리를 알린다. 자리가 비었으면 열어 둔 파일의 링크 수로 지워진 것과 옮겨진 것을 가린다(Windows 는 가리지 못해 알린다) | `undo_does_not_follow_a_link_someone_put_where_the_file_was`(돌려준 값을 본다), `undo_reports_a_file_that_was_moved_away_but_not_one_that_was_deleted` |
| 8 | `compare.py` 가 stat 실패를 없는 파일로 본다 | 고침. 대상 없는 링크만 파일이 아니라고 보고, 그 밖의 실패는 실행을 2 로 끝낸다 | `tests/test_compare.py` `Corpus` |
| 9 | 괄호로 감싼 미승인 문구를 승인자 이름으로 받는다 | 고침. 이름은 글자나 숫자로 시작하고 `미승인` 을 품지 못한다 | `tests/test_diff_cli.py` `Approval.test_a_date_without_a_person_is_not_an_approval` |
| 10 | 중괄호형 유니코드 이스케이프가 든 서로게이트 쌍을 복원하지 못한다 | 고침. 값을 UTF-16 단위로 모은다 | `a_surrogate_pair_written_with_any_mix_of_escapes_is_one_character` |
| 11 | 마지막 이스케이프나 다중 바이트 글자가 한도를 넘으면 4096바이트 제한을 피한다 | 고침. 한도를 닫는 따옴표를 보기 전에, 본문 전체에 건다 | `a_literal_past_the_limit_is_refused_and_reported_not_skipped` |
| 12 | 정상적인 `@import` 의 문자열 export 이름까지 외부 라이브러리로 판정한다 | 고침. 중괄호 안에서 `{` 나 `,` 다음에 오는 문자열은 들지 않는다. tsc 가 그 자리에서 모듈을 읽지 않는다는 것은 파서를 읽고 무작위 주석으로 봤다(조각 `{'a-b' as A}`, `{x, 's2' as B}`) | `a_string_export_name_is_not_a_module`, fixture `jsdocCode.ts` 11행 |
| 13 | JSDoc 안에서 tsc 가 찾는 빈 catch 가 L01 에서 빠진다 | 고침. Python 판은 L01 을 낸다(실측). `catch` 를 닻으로 읽는다 | `an_empty_catch_inside_a_type_expression_is_found`, fixture `jsdocCode.ts` 9행 |
| 14 | 매개변수 뒤의 `{@...}` 를 모두 링크로 처리한다 | 고침. `link`, `linkcode`, `linkplain` 만 링크다 | `jsdoc.rs` `only_the_three_link_tags_are_not_a_type_after_the_name`, fixture `badjsdocLink.js` |
| 15 | 중괄호 없는 타입의 점 뒤를 한 글자만 확인한다 | 고침. 이은 이름 뒤에서 타입이 계속되면 끝까지 읽는다 | `a_name_continued_after_a_dot_and_a_space_is_checked_to_its_end`, fixture `badjsdocDotName.js` |
| 16 | 줄 머리 별표 앞에 유니코드 공백이 있으면 타입 문법 검사를 건너뛴다 | 고침. tsc 가 공백으로 보는 글자를 모두 지운다 | `a_line_prefix_indented_with_any_whitespace_is_still_a_prefix`, fixture `badjsdocIndent.js` |
| 17 | `fuzz_jsdoc.py` 가 같은 줄의 같은 의존이 여러 번 나올 때 일부 누락을 찾지 못한다 | 고침. 개수로 견준다. 빈 catch 도 견준다. 조각을 종류별 표로 넓혔다 | 넓힌 스크립트를 앞 판의 실행 파일에 돌리면 601개에서 실패한다 |

전제 시험에서 리뷰에 없던 놓침을 찾았다. 주석 안의 `export … from`, import 선언, `import = require`, 중괄호 없는 화살표 함수 본문의 문장이다(7.4절). 미승인 예외의 수는 그대로다(`[[diff]]` 아홉, `[[exit]]` 여섯). `jsdoc-superset` 의 범위가 넓어졌으므로 열린 결정 18의 글을 고쳤다.

## 부록 H. 7차 독립 리뷰 지적 19건 처리

> **대체됨(2026-12-22).** 이 부록의 TypeScript, JavaScript 읽기 항목(oxc, JSDoc, 원문 읽기, 이름 글자 표, 괄호 세기)은 그때의 구현에 대한 기록이다. 그 구현은 지웠고 지금은 `node` 와 `typescript` 패키지로 읽는다(7.3절). 가리키는 파일(`script.rs`, `jsdoc.rs`, `raw_scan.rs`, `js_depth.rs`, `identifier_gap.rs`, `fuzz_jsdoc.py`)과 분류(`jsdoc-*`, `text-superset`, `oxc-looser`, `escaped-name-refused`)는 더 없다. guard, 파일시스템, new-service, 비교기에 대한 항목은 그대로 유효하다.

대상은 6차까지 고친 것 전체다. 리뷰는 Codex(GPT)가 했고 판정은 병합 보류였다. 열아홉을 모두 재현했다. 기각한 것은 없다. 열여섯을 고쳤고, 하나(7번)는 틈을 좁히고 남은 구간을 적었고, 둘(11, 13번)은 고치지 않기로 정하고 차이를 예외와 알려진 놓침으로 올렸다.

JSDoc 의 의존을 놓친 넷(1, 2, 3, 4번)과 12, 13, 14번은 하나씩 고치지 않았다. 3, 5, 6, 7차 리뷰가 "의존이 될 수 있는 문자열의 자리를 따라 적을 수 있다"는 같은 전제 위의 수정을 네 번 무너뜨렸다. 전제를 버리고 읽기를 다시 썼다(7.4절). 자리를 가리던 코드(괄호 깊이, 첫 `@`, 내보내는 이름, 호출과 절의 꼴, 화살표 본문)를 지워 `jsdoc_deps.rs` 의 구현이 826줄에서 388줄로 줄었다. 재현은 리뷰의 입력을 tsc 와 앞 판의 실행 파일에 나란히 넣어 확인했고(1, 2, 3, 4, 11, 12, 13, 14, 18, 19번), 나머지는 테스트를 먼저 만들어 실패를 본 뒤 고쳤다.

| # | 지적 | 처리 | 재현 테스트 |
|---|---|---|---|
| 1 | 괄호 없는 제네릭 제약식의 `require` 와 타입 인자 붙은 `import` 를 놓친다 | 고침. 자리를 따지지 않는다. 낱말 뒤의 문자열은 모두 후보다 | `jsdoc_deps.rs` `a_string_after_the_word_is_a_candidate_wherever_it_sits`, `script.rs` `a_dependency_in_a_jsdoc_is_read_wherever_the_string_sits`, fixture `jsdocPlace.ts` |
| 2 | U+2028, U+2029 뒤에서 줄 주석의 괄호 상태를 복구하지 않아 의존과 빈 catch 를 놓친다 | 고침. 괄호를 세지 않는다. `/` 를 만나면 그 뒤로는 모든 따옴표가 문자열을 연다 | 위와 같다 |
| 3 | 조건문 뒤의 JSX 를 식으로 인식하지 못해 의존과 빈 catch 를 놓친다 | 고침. JSX 를 읽는 파일에서 `<` 를 만나면 그 뒤로는 모든 따옴표가 문자열을 연다. `.js` 계열도 JSX 를 읽는 파일이다 | 위와 같다(`.tsx`). `fuzz_jsdoc.py` 가 `.tsx` 를 만든다 |
| 4 | 화살표 함수의 첫 `import *` 를 호출로 오인해 뒤의 문장을 놓친다 | 고침. 본문이 어디서 열리는지 가리지 않는다 | 위와 같다, fixture `jsdocPlace.ts` |
| 5 | 같은 줄의 여러 닻이 다음 줄의 공백을 되풀이해 읽어 시간이 제곱으로 는다 | 고침. 의존 읽기와 빈 catch 읽기 모두 주석을 한 번 지나간다. 리뷰의 입력 1.1 MB 를 0.01초에 읽는다(앞 판은 400 KB 에 0.62초. 실측) | `jsdoc_deps.rs` `reading_time_is_linear_in_the_comment_length` |
| 6 | 새 폴더의 신원 조회 실패를 삼키고 파일 생성을 계속한다 | 고침. 만든 직후에 폴더를 열어 쥐고, 쥐지 못하면 만들기를 그만둔다. 그 폴더는 남았다고 알린다 | `files.rs` `a_new_folder_that_cannot_be_held_stops_the_creation_and_is_reported` |
| 7 | 폴더를 만든 뒤 신원을 처음 적기 전에 교체되면 남의 폴더를 자신의 것으로 적는다 | 좁혔고 남는다. 만든 직후에 `O_NOFOLLOW`, `O_DIRECTORY` 로 열어 핸들의 신원을 적는다. 링크나 FIFO 로 바뀐 것은 오류가 된다. 만들기와 열기 사이에 같은 자리에 다른 **폴더**가 놓이는 것은 가리지 못한다. 만들면서 여는 호출이 없다(12절) | 6번의 테스트. 남은 구간은 테스트로 재현하지 못한다 |
| 8 | Unix 폴더의 신원을 적으면서 inode 재사용을 막지 않는다 | 고침. 폴더를 되돌릴 때까지 열어 쥔다 | `files.rs` `undo_does_not_remove_a_folder_made_after_ours_was_deleted`. macOS(APFS)는 번호를 곧바로 다시 쓰지 않아 이 테스트는 고치기 전에도 통과한다. 실패를 먼저 보지 못했다 |
| 9 | 신원을 확인한 파일이 삭제 직전에 옮겨지면 남은 파일 보고가 빠진다 | 고침. 지우려는 순간에 그 자리가 비어 있으면 열어 둔 파일의 링크 수로 지워진 것과 옮겨진 것을 가린다 | `files.rs` `a_file_that_vanished_just_before_its_removal_is_gone_only_if_it_was_deleted` |
| 10 | 옮겨진 폴더는 원래 자리가 비어 있으면 남은 자리로 알리지 않는다 | 고침. 쥔 폴더가 지워졌다고 확인될 때만 알리지 않는다. macOS 는 지워진 폴더도 가리지 못해 남았을 수 있다고 알린다(12절) | `files.rs` `undo_reports_a_folder_that_was_moved_away_but_not_one_that_was_deleted` |
| 11 | tsc 가 빈 것으로 읽는 catch(`catch (1) { f() }`, `catch (e) { private foo }`)를 놓친다 | 고치지 않는다. 빈 catch 는 `catch [(...)] {}` 꼴만 읽기로 정했다. 이 꼴들은 알려진 놓침이고 `jsdoc-catch`(미승인)다. 자리를 가리는 코드를 다시 넣지 않으면 설명 글의 "catch" 와 가릴 수 없다(7.4절, 열린 결정 18) | `jsdoc_deps.rs` `the_other_shapes_tsc_reads_as_an_empty_catch_are_not_read` 가 놓침을 적어 둔다. 시나리오 `cli:jsdoc-empty-catch` |
| 12 | 템플릿의 8진 이스케이프와 정상 이스케이프가 섞이면 tsc 의 모듈 이름을 복원하지 못한다 | 고침. `scanEscapeSequence` 를 그대로 따르고, 자리에 따라 달라지는 두 값을 다 낸다 | `jsdoc_deps.rs` `an_octal_escape_in_a_template_gives_both_values_tsc_can_read`, fixture `jsdocPlace.ts` |
| 13 | `type` 한정자가 붙은 문자열 export 이름을 외부 라이브러리로 판정한다 | 고치지 않는다. 내보내는 이름을 가리는 것이 자리 판단이다. 이제 `type` 이 없어도 내보내는 이름은 후보이고 Rust 만 A08 이다(`jsdoc-superset`, 미승인) | `jsdoc_deps.rs` `a_string_export_name_is_a_candidate_too`. 시나리오 `cli:jsdoc-string-that-is-not-a-module` |
| 14 | 타입의 `catch` 속성과 문자열 `'catch'` 를 빈 catch 로 막는다 | 고침. `catch` 뒤가 [`(...)`] `{` `}` 일 때만 빈 catch 다 | `jsdoc_deps.rs` `an_empty_catch_is_the_plain_shape_only`, fixture `jsdocPlace.ts` |
| 15 | guard 가 `**/` 접두사를 두 번 떼어 `**/**/*.ts` 가 최상위 `root.ts` 까지 막는다 | 고침. 적힌 그대로만 견주는 `Pattern::as_written` 을 두고 guard 가 한 번만 뗀다 | `crates/guard/domain/tests/judge.rs` `the_prefix_is_dropped_only_once` |
| 16 | `compare.py` 가 훑은 뒤 사라진 일반 파일과 상위 경로가 바뀐 파일을 대상 없는 링크로 보아 견주지 않는다 | 고침. 링크인지를 `lstat` 으로 확인하고 링크가 아니면 2 로 끝난다 | `tests/test_compare.py` `test_a_listed_file_that_vanished_or_whose_folder_changed_stops_the_run` |
| 17 | `diff_cli.py` 가 미승인을 뜻하는 글(`pending!`, `김경태 (미승인)`)을 승인으로 받는다 | 고침. 같은 지적이 네 번째라 글에서 승인을 읽는 자리를 없앴다. `approved` 는 `false` 이거나 `{ on = 날짜, by = approvers 의 이름 }` 이다(9.3절) | `tests/test_diff_cli.py` `Approval` |
| 18 | 링크 태그 이름의 경계를 ASCII 로만 보아 `{@link-foo Bar}`, `{@link한 Bar}` 의 A12 를 놓친다 | 고침 | `jsdoc.rs` `a_link_tag_name_ends_where_tsc_ends_it`, fixture `badjsdocLinkName.js` |
| 19 | 점 뒤로 이은 이름 다음에 공백이 있으면 계속되는 타입을 검사하지 않는다(`@type Foo. Bar \|`) | 고침. 고치며 찾은 `@type Foo <` 는 남겼다(7.4절의 알려진 한계) | `jsdoc.rs` `a_type_that_goes_on_after_the_continued_name_and_a_space_is_checked`, fixture `badjsdocDotNameSpace.js` |

미승인 예외는 `[[diff]]` 아홉에서 열여섯으로 늘었다(`[[exit]]` 는 여섯 그대로). 늘어난 일곱은 `cli:jsdoc-string-that-is-not-a-module` 의 다섯(내보내는 이름과 템플릿 타입을 닫는 백틱 뒤의 글이 Rust 만 A08)과 `cli:jsdoc-empty-catch` 의 둘(깨진 catch 는 Python 만 L01, `@example` 의 빈 catch 는 Rust 만 L01)이다. 앞의 다섯은 두 판이 같아야 하는 fixture 에 있던 세 줄을 시나리오로 옮긴 것이다. JSDoc 을 넓게 읽는 값은 열린 결정 18에 실측과 함께 적었다.

## 부록 I. 8차 독립 리뷰 지적 11건 처리

> **대체됨(2026-12-22).** 이 부록의 TypeScript, JavaScript 읽기 항목(oxc, JSDoc, 원문 읽기, 이름 글자 표, 괄호 세기)은 그때의 구현에 대한 기록이다. 그 구현은 지웠고 지금은 `node` 와 `typescript` 패키지로 읽는다(7.3절). 가리키는 파일(`script.rs`, `jsdoc.rs`, `raw_scan.rs`, `js_depth.rs`, `identifier_gap.rs`, `fuzz_jsdoc.py`)과 분류(`jsdoc-*`, `text-superset`, `oxc-looser`, `escaped-name-refused`)는 더 없다. guard, 파일시스템, new-service, 비교기에 대한 항목은 그대로 유효하다.

대상은 7차까지 고친 것 전체다. 리뷰는 Codex(GPT)가 했고 판정은 병합 보류였다. 열하나를 모두 재현했다. 기각한 것은 없다. 열하나를 모두 고쳤다. 재현은 리뷰의 입력을 tsc 6.0.3 과 앞 판의 실행 파일에 나란히 넣어 확인했고(1, 2, 3, 5, 6, 11번), 나머지는 테스트를 먼저 만들어 실패를 본 뒤 고쳤다.

1번은 7차 뒤에 남긴 가정("따옴표를 삼키는 토큰이 시작할 수 있는 글자를 안다")의 반례였다. 삼키는 토큰이 아니라 스캐너가 읽는 방식이 바뀌는 길이었고, 목록에 낱말 하나를 더하는 것으로도 닫힌다. 그렇게 하지 않고 기본값을 뒤집었다. 따옴표가 짝을 이룬다는 것을 예외로 두고, 예외가 서는 글자를 tsc 의 `scan` 을 읽어 정해 두었다(7.4절의 3, 4). 9번도 같은 꼴이었다. 글의 뜻을 따지는 코드를 `approved` 에서 `approvers` 로 옮겨 두었던 것을 지웠다.

| # | 지적 | 처리 | 재현 테스트 |
|---|---|---|---|
| 1 | JSDoc 의 `module` 이름 경로가 삼키는 따옴표 때문에 의존을 놓친다 | 고침. 낱말 뒤의 모든 따옴표가 문자열을 여는 것이 기본값이고, 짝을 이룬다고 보는 것은 정해 둔 글자뿐인 동안만이다. 낱말 `module`, `\`, 제어 문자, 모든 파일의 `<` 에서 기본값으로 돌아간다. JS 라이브러리 말뭉치에서 더 읽는 파일이 417개에서 421개, 후보가 16,401건에서 16,617건이 된다(실측) | `jsdoc_deps.rs` `a_quote_inside_a_module_name_path_does_not_pair_with_the_next_one`, `a_backslash_outside_a_string_makes_every_quote_open_a_string`. `fuzz_jsdoc.py` 의 "module 이름 경로" |
| 2 | 이름에 `\uXXXX` 와 `\u{X}` 가 섞이면 tsc 가 읽는 import 와 require 를 놓친다 | 고침. `\u` 가 있으면 낱말이 있는 것으로 본다. tsc 가 `\u{...}` 앞의 글자를 이름에서 빠뜨리는 것을 따라 풀지 않는다 | `jsdoc_deps.rs` `a_name_with_an_escape_counts_as_the_word`. `fuzz_jsdoc.py` 의 "이름의 이스케이프" |
| 3 | 문자열 안의 가짜 `catch` 가 뒤의 진짜 빈 catch 를 건너뛰게 한다 | 고침. `catch` 마다 그 뒤를 따로 읽는다. 시간이 길이에 비례하도록 건너뛴 곳을 한 번에 구해 둔다. `jsdoc-catch` 의 범위는 그대로다(깨진 꼴의 catch 만 놓친다) | `jsdoc_deps.rs` `a_catch_that_is_not_empty_does_not_hide_the_one_after_it`, 시간 테스트의 입력 하나. `fuzz_jsdoc.py` 의 "문자열 안의 catch" |
| 4 | 점과 공백으로 이어지는 긴 타입을 읽는 시간이 제곱으로 는다 | 고침. 낱말 `extends` 를 앞에서 읽은 곳 다음에서만 찾는다. 앞 판은 1 MB 에 82.70초, 지금은 0.02초다(릴리스 빌드 실측) | `jsdoc.rs` `reading_a_bare_type_is_linear_in_its_length` |
| 5 | 링크 태그 이름의 유니코드 경계가 tsc 와 다르다(`{@link·Bar}`) | 고침. 이름의 글자를 oxc 의 `is_identifier_part` 로 가린다 | `jsdoc.rs` `a_link_tag_name_ends_where_tsc_ends_it`, fixture `badjsdocLinkMark.js` |
| 6 | 이은 이름 다음 줄의 점에서 타입이 계속되는 것을 놓친다 | 고침. `.` 은 줄을 넘어서도 이름을 잇는다. 고치며 찾은 `Foo .`, `Foo .Bar \|` 도 고쳤다. `Foo\n .Bar <` 와 `Foo .. x` 는 남겼다(7.4절의 알려진 한계) | `jsdoc.rs` `a_dot_after_a_name_and_a_gap_continues_the_type`, fixture `badjsdocDotNextLine.js`, `badjsdocGapDot.js` |
| 7 | 끝에 구분자가 있는 새 폴더 경로에서는 `O_NOFOLLOW` 가 교체된 링크를 거부하지 못한다 | 고침. 만든 폴더를 끝의 구분자를 뗀 표기로 적고 쥔다. 되돌릴 때의 신원 조회와 지우기도 그 표기를 쓴다 | `files.rs` `a_trailing_separator_does_not_make_a_swapped_link_pass_as_the_new_folder` |
| 8 | 파일 삭제가 성공하면 다른 이름으로 남은 하드 링크를 알리지 않는다 | 고침. 이름을 지운 뒤에도 링크 수가 남아 있으면 그 자리를 남았다고 알린다. Windows 에서는 가리지 못한다(12절) | `files.rs` `undo_reports_a_file_that_lives_on_under_a_hard_link` |
| 9 | 승인자 이름 검사가 `미승인.`, `pending.`, `²` 를 받는다 | 고침. 말이 이름인지 가리는 코드와 예외 파일의 `approvers` 를 지웠다. 승인할 수 있는 사람은 CODEOWNERS 가 예외 파일의 주인으로 적은 GitHub 계정이다(9.3절). 지금은 그 파일이 없어 아무도 승인할 수 없다 | `tests/test_diff_cli.py` `test_who_may_approve_is_not_written_in_the_file_of_exceptions`, `test_an_owner_is_a_github_account_on_the_line_of_this_file` |
| 10 | 문자 범위 변환이 Python guard 의 A09 일치를 놓친다(`**/[z-a!].ts`) | 고침. CPython 처럼 뒤집힌 범위를 뺀 다음에 맨 앞의 `!` 를 본다. `Pattern::new` 도 같은 변환을 쓴다 | `pattern.rs` `matches_like_python_fnmatch` 의 사례 서른넷. `fuzz_guard.py` 의 패턴 검사(앞 판은 씨앗 1의 2000개에서 넷을 놓친다) |
| 11 | 짝 없는 서로게이트를 U+FFFD 로 바꿔 서로 다른 모듈 이름이 같은 별칭에 걸린다 | 고침. 바꿔 읽지 않고 그 파일을 A12 로 알린다. 코드의 모듈 이름도 같게 했다. Python 만 A08, Rust 만 A12 인 차이가 생긴다(`surrogate-refused`, 미승인) | `jsdoc_deps.rs` `a_literal_with_an_unpaired_surrogate_is_refused_and_reported`, `script.rs` `a_module_name_with_an_unpaired_surrogate_is_not_read_as_another_name`. 시나리오 `cli:unpaired-surrogate-in-a-module-name` |

미승인 예외는 `[[diff]]` 열여섯에서 스물로 늘었다(`[[exit]]` 는 여섯 그대로). 늘어난 넷은 `cli:jsdoc-string-that-is-not-a-module` 의 둘(모듈 이름에 `\u` 를 적은 두 줄. 닫는 따옴표 뒤의 글이 Rust 만 A08 이다. 두 판이 같아야 하는 fixture 에 있던 줄을 시나리오로 옮겼다)과 `cli:unpaired-surrogate-in-a-module-name` 의 둘이다. 넷 모두 Rust 판이 더 막는 쪽이다.

## 부록 J. 9차 독립 리뷰 지적 10건 처리

> **대체됨(2026-12-22).** 이 부록의 TypeScript, JavaScript 읽기 항목(oxc, JSDoc, 원문 읽기, 이름 글자 표, 괄호 세기)은 그때의 구현에 대한 기록이다. 그 구현은 지웠고 지금은 `node` 와 `typescript` 패키지로 읽는다(7.3절). 가리키는 파일(`script.rs`, `jsdoc.rs`, `raw_scan.rs`, `js_depth.rs`, `identifier_gap.rs`, `fuzz_jsdoc.py`)과 분류(`jsdoc-*`, `text-superset`, `oxc-looser`, `escaped-name-refused`)는 더 없다. guard, 파일시스템, new-service, 비교기에 대한 항목은 그대로 유효하다.

대상은 8차까지 고친 것 전체다. 리뷰는 Codex(GPT)가 했고 판정은 병합 보류였다. 열을 모두 재현했다. 아홉을 고쳤고 하나(9번)는 고치지 않고 미승인 예외로 두었다. 재현은 리뷰의 입력을 tsc 6.0.3, CPython 3.15.0, 앞 판의 실행 파일에 넣어 확인했고, 고칠 때는 테스트를 먼저 만들어 실패를 본 뒤 고쳤다.

2번과 3번은 8차 9번의 수정이 남긴 전제의 반례였다. 승인자 목록을 예외 파일에서 CODEOWNERS 로 옮겼지만 둘 다 검사받는 변경 안의 파일이었다. 목록을 기준 브랜치에서 읽게 했다. 그래도 PR 은 검사 스크립트와 워크플로를 고칠 수 있으므로 이 검사는 통제가 아니고, 그 점을 9.3절에 적었다.

5, 6, 7번은 중괄호 없는 타입의 점 처리 세 군데였다. 하나씩 고친 뒤 점으로 이은 이름을 무작위로 만들어 tsc 와 견줬고, 거기서 같은 종류 둘을 더 찾아 고쳤다(리터럴로 시작하는 타입, 클래스 이름을 받는 세 태그).

| # | 지적 | 처리 | 재현 테스트 |
|---|---|---|---|
| 1 | 코드 본문에서 혼합 유니코드 이스케이프로 적은 `require` 의존을 놓친다 | 고침. 이름의 원문을 tsc 의 규칙으로 다시 풀어 호출 자리의 `require` 를 견준다. 두 파서의 이름이 다르고 tsc 의 것이 키워드면 그 파일을 A12 로 알린다(`i\u006dXX\u{70}ort('pg')`. 넓혀 보다 찾았다). 인자의 짝 없는 서로게이트 검사에도 닿는다(7.3절) | `script.rs` `an_escaped_name_in_code_is_the_name_tsc_reads`, `tests/test_compare.py` `TscKeywords`, 시나리오 `cli:require-written-with-escapes`, `fuzz_jsdoc.py` 의 코드 파일(앞 판은 씨앗 1의 2000개에서 24건을 놓친다) |
| 2 | 한 PR 이 CODEOWNERS 에 자기를 올리고 예외를 스스로 승인한다 | 고침. 승인자를 기준 브랜치의 커밋에서 읽는다(`--approvers-from-ref`, 기본 `origin/main`). 읽지 못하면 2 로 끝난다. CI 는 PR 의 base 커밋을 가져와 넘긴다. 브랜치 보호가 실제 통제라는 것을 적었다(9.3절) | `tests/test_diff_cli.py` `test_the_owners_are_read_from_the_base_branch_not_from_the_change` |
| 3 | 뒤의 CODEOWNERS 줄이 소유권을 풀거나 바꿔도 앞 줄의 계정을 인정한다 | 고침. GitHub 의 규칙으로 견준다. 마지막으로 일치한 줄이 이기고 계정이 없는 줄은 소유권을 푼다. 뜻을 정하지 못하는 줄(`!`, `[ ]`, `\`, `***`)은 소유권을 푼 줄로 본다 | `tests/test_diff_cli.py` `test_an_owner_is_a_github_account_on_the_last_line_that_matches_this_file`(거절 28가지, 인정 14가지) |
| 4 | 되돌린 뒤 파일의 링크 수를 확인하지 못해도 지워졌다고 친다 | 고침. 링크 수가 0 이라고 확인된 파일만 지워진 것이다. Windows 는 닫기 전에 링크 수를 묻고 이름이 하나뿐이라고 확인된 파일만 지워졌다고 본다(`winapi-util`). Windows 쪽은 `x86_64-pc-windows-msvc` 대상 clippy 까지만 확인했다(12절) | `files.rs` `a_file_whose_link_count_cannot_be_read_is_not_counted_as_removed` |
| 5 | 타입 낱말 뒤의 점을 모두 잇지 않아 tsc 가 거절하는 타입을 받는다(`@type string . x \|`) | 고침. `void`, `null`, `true`, `false`, `this` 뒤의 점만 잇지 않는다. 점 뒤에 적은 낱말은 이름이다(7.4절) | `jsdoc.rs` `a_dot_after_a_type_word_reads_the_word_as_a_name` |
| 6 | 점 뒤 이름의 첫 글자에 이름을 시작하지 못하는 글자를 받는다(`@type Foo. ·Bar`) | 고침. 첫 글자를 oxc 의 `is_identifier_start` 로 가린다 | `jsdoc.rs` `the_name_after_a_dot_starts_with_a_letter_that_can_start_a_name` |
| 7 | 점 다음 줄에 이름 둘이 이어지는 오류를 놓친다 | 고침. 점 뒤에 줄 끝이 있고 이름 뒤의 같은 줄에 이름이 또 오면 점까지 넣어 거절한다 | `jsdoc.rs` `two_names_on_the_line_after_a_dot_mean_the_name_is_missing` |
| 8 | 태그가 되풀이되는 주석의 문법 검사가 제곱 시간이다 | 고침. 실패한 찾기(줄 끝, 닫히지 않은 문자열, 닫히지 않은 중괄호)를 적어 두고 되풀이하지 않는다. `@type { ` 를 되풀이한 400 KB 가 5.17초에서 0.01초가 된다(릴리스 빌드 실측) | `jsdoc.rs` `reading_repeated_tags_is_linear_in_the_length_of_the_comment`(1 MB 열세 가지) |
| 9 | JSDoc 하나가 여러 노드에 붙을 때 Python 판은 같은 위반을 붙은 수만큼 낸다 | 고치지 않는다. 미승인 예외로 둔다(`jsdoc-once`). 실제 출력이 다르다. `/** @type {import('pg')} */` 다음 줄에 `x => 0;` 을 둔 domain 파일에서 Python 판은 같은 A08 을 세 번 내고 "위반 3건", Rust 판은 한 번 내고 "위반 1건" 이다(실측). 막는 파일과 줄, 종료 코드는 같다. 맞추려면 tsc 가 JSDoc 을 붙이는 노드 종류와 자리(`withJSDoc` 을 부르는 노드 가운데 시작 자리가 같은 것 전부)를 oxc 의 트리 위에 다시 적어야 하고, 어긋난 자리마다 건수가 새로 달라진다. 얻는 것은 같은 줄의 되풀이다. JS 라이브러리 말뭉치 12,039개 파일에서 Python 판의 기록이 Rust 판보다 많은 파일은 없다(실측) | 시나리오 `cli:jsdoc-on-several-nodes` |
| 10 | 뒤집힌 범위를 뺀 뒤 남은 하이픈의 뜻이 CPython 과 다르다(`**/[z-a!-z].ts`) | 고침. `!` 만 남은 첫 조각 뒤의 `-` 는 글자다. Rust 판만 더 막던 쪽이다 | `pattern.rs` `matches_like_python_fnmatch` 의 사례 열셋. `fuzz_guard.py` 가 대문자 없는 패턴에서 Rust 판만 막는 것도 실패로 센다(앞 판은 씨앗 1, 2 에서 3건) |

미승인 예외는 `[[diff]]` 스물에서 스물넷으로 늘었다(`[[exit]]` 는 여섯 그대로). 늘어난 넷은 전부 9번의 `cli:jsdoc-on-several-nodes` 다. Python 만 내는 A08 둘과 "위반 3건", "위반 1건" 줄이다. 사용자가 맞추기로 정하면 이 넷과 시나리오를 지우고 붙는 노드 수를 세는 코드를 넣는다.

## 부록 K. 10차 독립 리뷰 지적 15건 처리

> **대체됨(2026-12-22).** 이 부록의 TypeScript, JavaScript 읽기 항목(oxc, JSDoc, 원문 읽기, 이름 글자 표, 괄호 세기)은 그때의 구현에 대한 기록이다. 그 구현은 지웠고 지금은 `node` 와 `typescript` 패키지로 읽는다(7.3절). 가리키는 파일(`script.rs`, `jsdoc.rs`, `raw_scan.rs`, `js_depth.rs`, `identifier_gap.rs`, `fuzz_jsdoc.py`)과 분류(`jsdoc-*`, `text-superset`, `oxc-looser`, `escaped-name-refused`)는 더 없다. guard, 파일시스템, new-service, 비교기에 대한 항목은 그대로 유효하다.

대상은 9차까지 고친 것 전체다. 리뷰는 Codex(GPT)가 했고 판정은 병합 보류였다. 열다섯 가운데 열둘이 9차에서 넣은 두 가지 흉내에서 나왔다. 이스케이프로 적은 이름을 tsc 처럼 다시 읽는 코드(1, 2, 3, 4, 11번)와 GitHub 의 CODEOWNERS 규칙을 따라 적은 코드(5, 6, 7, 12, 13, 14번)다. 둘 다 앞 차례의 지적을 고치며 넣었고, 넣은 자리에서 새 지적이 나왔다. 같은 전제("남의 규칙을 충분히 따라 적을 수 있다")의 수정이 두 차례 같은 문을 통과하지 못했으므로 전제를 버렸다. 흉내를 지우고, 가릴 수 없는 입력은 막거나(이름) 검사하지 않는다고 적었다(승인자). 8번도 같은 꼴이다. 느린 입력을 꼴마다 고치지 않고 길이를 막았다. 이 세 결정은 사용자를 대신해 일을 맡긴 쪽이 정했고, 새 분류 둘은 미승인 예외로 올렸다.

| # | 지적 | 처리 | 확인 |
|---|---|---|---|
| 1 | import 대입문의 `reqbad\u{75}ire` 를 놓친다 | 흉내를 지움. 이름을 이스케이프로 적은 파일은 A12 다(7.3절) | `script.rs` `code_that_spells_a_name_with_an_escape_is_not_read` |
| 2 | import 한 이름(`x as imXX\u{70}ort`)에는 검사가 닿지 않는다 | 같다. 구문 트리의 자리가 아니라 토큰으로 가리므로 자리마다 닿는지 따질 것이 없다 | 같은 테스트 |
| 3 | 클래스 멤버 이름(`coXX\u{6e}structor`)과 타입 멤버 이름(`neXX\u{77}`)을 놓친다 | 같다 | 같은 테스트 |
| 4 | tsc 가 이름 글자로 보지 않는 코드 포인트(`Ᲊ`)를 받는다 | 같다 | 같은 테스트 |
| 5 | 문법이 잘못된 CODEOWNERS 줄에서 유효한 계정만 골라 승인자로 인정한다 | 해석을 지움. `approved` 는 형식만 본다. 통제는 브랜치 보호와 CODEOWNERS 이고 해석은 GitHub 이 한다(9.3절, 열린 결정 14) | `tests/test_diff_cli.py` `test_only_the_form_is_checked` |
| 6 | 연속된 `**` 조각을 잘못 변환한다 | 같다. `owns` 가 없다 | |
| 7 | 수동 실행에서 기본 브랜치와 이름이 같은 태그의 승인자를 읽는다 | 같다. CI 의 기준 커밋 fetch 단계가 없다 | |
| 8 | 끝에서 닫히는 문자열을 공유하는 반복 태그가 제곱 시간이다 | 주석 하나를 32 KiB 로 막는다. 넘고 태그가 있으면 A12 다. 실패한 찾기 기록 셋은 지웠다. 한도 길이에서 리뷰의 꼴은 0.03초, 가장 느린 꼴은 0.1초 안팎이다(릴리스 빌드 실측. 7.4절) | `jsdoc.rs` `a_comment_past_the_limit_is_refused_and_reported_not_skipped`, `the_slowest_comments_at_the_limit_are_read_in_under_a_second` |
| 9 | `typeof` 뒤의 `this` 에서 타입을 끊어 `@type typeof this.` 를 받는다 | 고침. `typeof` 뒤의 낱말은 이름이다 | `jsdoc.rs` `a_dot_after_a_type_word_reads_the_word_as_a_name` |
| 10 | 클래스 태그의 첫 이름에 하이픈이나 이스케이프가 있으면 뒤의 깨진 문법을 건너뛴다 | 고치지 않음. 알려진 한계에 적었다(7.4절). Rust 판이 A12 를 덜 내는 쪽이고 의존은 읽는다 | |
| 11 | 잘못된 이스케이프 뒤에 다중 바이트 글자가 있으면 패닉한다(`const x\u한글`) | 패닉하던 `tsc_name` 이 없다. oxc 의 진단과 이스케이프 이름 거절로 1행의 A12 다 | `script.rs` 같은 테스트 |
| 12 | CODEOWNERS 경로가 폴더여도 파일 목록을 규칙으로 읽는다 | 5번과 같다. `codeowners_at` 이 없다 | |
| 13 | GitHub 이 크기 제한으로 무시하는 CODEOWNERS 도 승인 근거로 쓴다 | 5번과 같다 | |
| 14 | main 을 처음 만드는 push 에서 없는 기준 커밋을 가져오려 한다 | 5번과 같다. fetch 단계가 없다 | |
| 15 | `fuzz_guard.py` 의 역방향 비교가 구분자를 모은 표기의 일치를 결함으로 센다 | 고침. Rust 판이 견주는 표기 가운데 어느 것도 CPython 의 `fnmatch` 로 맞지 않을 때만 실패다. 리뷰의 입력(`--seed 235 --count 97`)이 통과한다 | `python3 Parity/fuzz_guard.py --seed 235 --count 97` |

**새로 막히는 파일(실측).** 이스케이프로 적은 이름 때문에 막힌 파일은 JS 라이브러리 말뭉치 12,113개와 `typescript/lib` 119개에서 0개다. 주석 길이 한도에 걸린 파일도 0개다. 말뭉치에서 Rust 판이 오류로 막는 파일 수는 앞 판과 같은 53개다.

**미승인 예외.** `[[diff]]` 가 스물넷에서 서른으로, `[[exit]]` 가 여섯에서 여덟으로 늘었다. `escaped-name-refused` 의 `[[diff]]` 넷과 `[[exit]]` 하나(`cli:require-written-with-escapes` 는 Python 만 A08, Rust 만 A12. `cli:name-written-with-escapes` 는 Python 판이 위반 없이 읽는 `export const a = 1;` 을 Rust 판이 A12 로 막는다), `jsdoc-too-long` 의 `[[diff]]` 둘과 `[[exit]]` 하나다.

**줄 수.** 9차 뒤의 커밋에서 이 부록까지 설계 문서를 뺀 파일에서 지운 줄이 더한 줄보다 많다(수는 커밋 기록에 있다). 지운 것은 `tsc_name` 과 키워드 표 84개, 그 표를 지키던 테스트, CODEOWNERS 를 읽고 견주던 함수 셋과 그 테스트, CI 의 fetch 단계, 실패한 찾기 기록 셋이다.

## 부록 L. 11차 독립 리뷰 지적 6건 처리

> **대체됨(2026-12-22).** 이 부록의 TypeScript, JavaScript 읽기 항목(oxc, JSDoc, 원문 읽기, 이름 글자 표, 괄호 세기)은 그때의 구현에 대한 기록이다. 그 구현은 지웠고 지금은 `node` 와 `typescript` 패키지로 읽는다(7.3절). 가리키는 파일(`script.rs`, `jsdoc.rs`, `raw_scan.rs`, `js_depth.rs`, `identifier_gap.rs`, `fuzz_jsdoc.py`)과 분류(`jsdoc-*`, `text-superset`, `oxc-looser`, `escaped-name-refused`)는 더 없다. guard, 파일시스템, new-service, 비교기에 대한 항목은 그대로 유효하다.

대상은 10차까지 고친 것 전체다. 리뷰는 Codex(GPT)가 했고 판정은 병합 보류였다. 여섯을 모두 재현했고 모두 고쳤다. 기각한 것은 없다. 1, 2, 4번은 같은 꼴이다. oxc 와 tsc 가 같은 글을 다르게 읽는 자리에서 Python 판이 막던 것을 Rust 판이 통과시켰다. 10차의 원칙을 그대로 따랐다. tsc 의 읽기를 따라 적지 않고, 두 파서가 다르게 읽을 수 있는 꼴을 만나면 그 파일을 A12 로 막는다. 이 원칙은 사용자를 대신해 일을 맡긴 쪽이 정했고, 새 분류 둘은 미승인 예외로 올렸다.

| # | 지적 | 처리 | 확인 |
|---|---|---|---|
| 1 | `await /\u0072equire("pg")/g` 를 oxc 는 정규식으로, tsc 는 나눗셈 사이의 `require` 호출로 읽어 A08 을 놓친다 | 고침. 정규식 토큰의 원문을 다시 읽지 않고, `/` 의 읽기가 앞 문맥에 달린 자리가 있는 파일을 A12 로 막는다(7.3절). 리뷰의 입력 말고 `a<b>/…/g`(JavaScript 파일), `await !/…/g`, 의존의 문자열이 정규식 토큰 밖에 놓이는 꼴 둘도 같은 규칙으로 막힌다(넷 다 이 작업에서 tsc 로 재현했다). 이 가운데 `a<b>/…/g` 의 설명은 틀렸다. tsc 가 그렇게 읽는 것은 `.ts` 파일이고 JavaScript 파일에서는 의존을 내지 않는다(12차 리뷰 7번, 부록 M). 이 판정은 12차 뒤에 지웠다 | `script.rs` `a_slash_whose_reading_depends_on_the_context_is_not_read`, `fuzz_jsdoc.py` 의 `/` 코드, 시나리오 `cli:slash-read-by-context` |
| 2 | oxc 가 HTML 주석으로 버리는 `<!--` 뒤의 코드에서 의존과 JSDoc 이 모두 빠진다 | 고침. oxc 가 HTML 주석(`<!--`, 줄 머리의 `-->`)을 하나라도 읽은 파일을 A12 로 막는다 | `script.rs` `a_file_with_an_html_comment_is_not_read`, 시나리오 `cli:html-comment` |
| 3 | 닫히지 않은 문자열 탐색 기록을 지워 한도 32 KiB 안에서 세제곱 시간이 든다 | 고침. 리뷰의 꼴을 한도 길이로 만들면 14.8초였다(릴리스 빌드 실측). 문자열의 기록 하나를 되살려 0.05초 안팎이 됐다. 느린 꼴 탐색을 테스트로 두고 19,072가지를 다시 쟀다. 가장 느린 것은 0.087초다(7.4절) | `jsdoc.rs` `the_slowest_comments_at_the_limit_are_read_in_under_a_second`(리뷰의 꼴을 더했다), `slow_shapes_at_the_limit` |
| 4 | U+1C89 를 이스케이프 없이 이름에 적으면 Python 판만 A12 다 | 고침. Python 판이 막는 것을 Rust 판이 통과시킨 놓침이 맞다(실측). oxc 만 이름의 글자로 받는 코드 포인트를 두 파서에 물어 표로 두고, 그 글자가 이름에 있으면 A12 로 막는다(7.3절). 두 판이 같아졌으므로 예외는 없다 | `script.rs` `a_name_with_a_letter_tsc_does_not_know_is_not_read`, `scripts/gen_identifier_gap.py --check`, 시나리오 `cli:name-letter-tsc-does-not-know` |
| 5 | 승인 계정 형식 검사가 하이픈을 39자에 넣어 세지 않는다 | 고침. 전체 길이를 먼저 본다. 영숫자와 하이픈, 39자 이하, 하이픈으로 시작하거나 끝나지 않고 하이픈이 이어지지 않는다 | `tests/test_diff_cli.py` `test_only_the_form_is_checked` |
| 6 | `fuzz_jsdoc.py` 가 이스케이프로 적은 이름이 든 코드를 Rust 판이 막지 않아도 통과한다 | 고침. 코드에 `\` 가 있는데 Rust 판이 막지 않았으면 tsc 가 그 파일을 어떻게 읽든 실패다 | 이스케이프 이름 거절을 끈 실행 파일에 `--seed 1 --count 300` 을 돌리면 1 로 끝나고, tsc 가 진단 없이 읽는 `(\u{78})('m1');` 을 놓침으로 센다(실측). 지금의 실행 파일에서 씨앗 1, 2, 3 의 놓침은 0건이다 |

**새로 막히는 파일(실측).** JS 라이브러리 말뭉치 12,113개, `typescript/lib` 119개, TSX 가 많은 공개 저장소 셋의 7,806개에서 새 세 까닭으로 막힌 파일은 0개다. JS 말뭉치에서 Rust 판이 오류로 막는 파일 수는 앞 판과 같은 53개다. 한도 1% 에 한참 못 미쳐 판정을 더 좁히지 않았다. 처음 판에서 걸린 맞는 코드 세 꼴(`x! / y`, `n++ / 2`, `<p a={1} />`)은 좁혀서 받는다.

**상한 안의 가장 느린 시간(실측).** 릴리스 빌드 0.087초(`@a{` 의 되풀이), 최적화하지 않은 빌드는 열 배쯤이다. 열한 꼴을 재는 테스트는 릴리스 빌드에서 통틀어 0.23초에 끝난다.

**미승인 예외.** `[[diff]]` 가 서른에서 서른넷으로 늘었고 `[[exit]]` 는 여덟 그대로다. `slash-context-refused` 의 둘(`cli:slash-read-by-context` 는 Python 만 A08, Rust 만 A12)과 `html-comment-refused` 의 둘(`cli:html-comment` 도 같다)이다. 두 시나리오 모두 두 판의 종료 코드는 1 로 같다. 이 두 분류에는 Python 판이 위반 없이 읽는 파일을 Rust 판이 막는 경우도 든다(`yield /re/` 같은 꼴). 시나리오로는 두지 않았다.

**리뷰가 낸 여섯 밖에서 본 것.** `.js`, `.mjs`, `.cjs` 파일을 tsc 는 JSX 를 읽는 문법으로, oxc 는 JSX 없이 읽는다. JSX 의 글 안에 따옴표를 넣어 뒤의 `require` 를 숨기는 꼴 둘을 만들어 보았고 oxc 가 둘 다 문법 오류로 막았다(실측). 통과로 끝나는 꼴은 찾지 못했다. 찾지 못한 것이지 없다는 근거는 아니다(12절).

## 부록 M. 12차 독립 리뷰 지적 7건 처리

> **대체됨(2026-12-22).** 이 부록의 TypeScript, JavaScript 읽기 항목(oxc, JSDoc, 원문 읽기, 이름 글자 표, 괄호 세기)은 그때의 구현에 대한 기록이다. 그 구현은 지웠고 지금은 `node` 와 `typescript` 패키지로 읽는다(7.3절). 가리키는 파일(`script.rs`, `jsdoc.rs`, `raw_scan.rs`, `js_depth.rs`, `identifier_gap.rs`, `fuzz_jsdoc.py`)과 분류(`jsdoc-*`, `text-superset`, `oxc-looser`, `escaped-name-refused`)는 더 없다. guard, 파일시스템, new-service, 비교기에 대한 항목은 그대로 유효하다.

대상은 11차까지 고친 것 전체다. 리뷰는 Codex(GPT)가 했고 판정은 병합 보류였다. 일곱을 모두 재현했다. 1, 2, 3번은 11차에 넣은 `/` 문맥 판정이 놓친 자리이고 하나씩 막지 않았다. 일을 맡긴 쪽이 전제를 바꾸기로 정했다. "두 파서가 같은 토큰 열을 만든다고 확인할 수 있다"를 버리고, 코드의 의존을 구문 트리와 파일 원문의 합집합으로 읽는다(7.3절). 파일 전체를 JSDoc 처럼 넓게 읽으면 domain 계층에서 쓸 수 없어(JS 라이브러리 말뭉치의 54% 파일에서 55만 건을 더 읽는 판이) 이 작업에서 JSDoc 밖의 읽기를 문자열 앞의 글로 좁혔다. 그 좁히기는 사용자의 승인이 필요하다(열린 결정 18).

| # | 지적 | 처리 | 확인 |
|---|---|---|---|
| 1 | 문장 하나가 올 자리의 `let` 뒤에서 줄이 바뀌면 자동 세미콜론 삽입이 갈려 이름 뒤의 `/` 가 의존을 숨긴다 | 전제를 바꿔 없앴다. `/` 의 읽기를 판정하지 않고 원문에서 `require(` 뒤의 문자열을 읽는다. 리뷰의 세 입력과 첫 시도 기록의 `while(a) let⏎x⏎/ ' / + require("pg") + / '/g` 가 Python 판과 같은 A08 을 낸다 | `script.rs` `a_dependency_the_two_parsers_read_differently_is_read_from_the_text`, 시나리오 `cli:let-before-a-line-end`, `fuzz_jsdoc.py` 의 `SLASH_BEFORE` |
| 2 | oxc 가 JSX 의 글로 묶은 영역의 `/` 와 `require` 가 판정에서 빠진다 | 위와 같다. 원문 읽기는 토큰을 쓰지 않는다. 리뷰의 세 입력 모두 같은 A08 이다 | 같은 테스트, 시나리오 `cli:jsx-text` |
| 3 | 타입 인자 안의 `await` 를 oxc 는 비교식으로 읽어 `require` 호출이 사라진다. 퍼즈에 `.mts` 가 없다 | 위와 같다. `(` 앞의 `>` 를 타입 인자를 닫는 것일 수 있다고 본다(파일의 앞에 `<` 가 따르는 `require` 나 `import` 가 있을 때). `/ 2` 가 없는 `require<await[T]>("pg")` 도 읽는다. 퍼즈의 확장자에 `.mts` 를 더했다 | 같은 테스트, 시나리오 `cli:await-in-type-arguments` |
| 4 | 식별자 글자 표가 JavaScript 의 JSDoc 타입 이름에는 쓰이지 않는다 | 고침. 새 구조에서도 뜻이 있다. 글자 표는 의존이 아니라 A12 를 맞추려고 남긴 것이고(7.3절) 이 입력도 Python 판만 A12 였다. 타입 식을 oxc 에 넘길 때 토큰을 받아 이름에 그 글자가 있으면 A12 다. JSDoc 전용 표기가 든 타입 식은 토큰으로 가르지 않으므로 식 어디에 있든 막는다 | `script.rs` `a_name_with_a_letter_tsc_does_not_know_is_not_read`, 시나리오 `cli:name-letter-tsc-does-not-know-in-jsdoc` |
| 5 | 퍼즈가 Python 판만 A12 를 내는 새 회귀를 성공으로 처리한다 | 고쳤고, 남는 것을 드러냈다. 리뷰의 입력(`if (x) let⏎y⏎/ 2`)은 지금도 Python 판만 A12 다. tsc 의 문법을 따라 적지 않으면 막지 못한다. Rust 판이 덜 막는 분류 `oxc-looser` 의 미승인 예외로 올렸다. 퍼즈는 그런 파일을 진단 문장별로 세어 찍는다. 실패로 치지는 않는다 | 시나리오 `cli:syntax-error-only-tsc-reports`, 퍼즈 출력의 "tsc 만 진단" 줄(씨앗 셋에서 7,997개) |
| 6 | JSX 태그 다음 줄의 `/` 를 보는 틀이 줄바꿈 대신 역슬래시와 n 을 만든다 | 고침. 실제 줄바꿈을 만든다 | `fuzz_jsdoc.py` `SLASH_BEFORE` |
| 7 | JavaScript 에서 `a<b>/…/g` 를 tsc 가 타입 인자와 나눗셈으로 읽는다는 설명이 재현되지 않는다 | 고침. 리뷰가 맞다. tsc 는 JavaScript 파일에서 식의 타입 인자를 읽지 않아 의존을 내지 않는다(`.js`, `.mjs`, `.cjs`, `.jsx` 실측). `.ts` 에서만 `pg` 를 읽는다. 7.3절을 실측대로 고쳤고 부록 L 의 1번에 바로잡는 말을 달았다. Rust 판은 `.js` 에서도 `pg` 를 읽는다(더 읽는 쪽) | 7.3절, `script.rs` 의 같은 테스트는 `.ts` 의 입력만 둔다 |

**구조.** `jsdoc_deps.rs` 를 `raw_scan.rs` 로 옮기고 파일 전체를 읽게 했다(앞 부록들의 `jsdoc_deps.rs` 는 이 파일이다). JSDoc 일 수 있는 글은 oxc 의 주석 목록이 아니라 원문의 `/**` 에서 찾는다. `script.rs` 에서 `slash_read_by_context`, `operand_must_follow`, HTML 주석 막기와 그 테스트 둘을 지웠다. 시나리오 둘(`cli:slash-read-by-context`, `cli:html-comment`)은 이름을 그대로 두고 예외를 지웠다. 이제 두 판이 같아야 한다.

**이스케이프 이름 막기와 글자 표는 남겼다.** 의존을 지키는 데는 필요 없다. 원문 읽기가 이스케이프가 든 낱말을 낱말로 본다. 남긴 까닭은 A12 다. 둘 다 tsc 만 문법 오류로 막는 파일을 Rust 판도 막게 하고, 말뭉치에서 걸리는 파일이 없다(실측. 세 말뭉치 0개). `/` 문맥 판정은 같은 일을 하지 못했다(5번의 입력을 통과시켰다).

**놓침과 더 읽음(실측. 7.3절의 표).** 세 말뭉치와 fixture 에서 놓친 의존은 0건이다. JS 라이브러리 말뭉치에서 tsc 보다 더 읽는 파일은 421개(3.50%)에서 554개(4.60%)가 됐다. JSDoc 밖에서 더 읽는 파일은 132개(1.10%)다. fixture 의 `check` 출력은 두 판이 같다.

**미승인 예외.** `[[diff]]` 가 서른넷에서 서른다섯, `[[exit]]` 가 여덟에서 열이 됐다. `slash-context-refused` 의 둘과 `html-comment-refused` 의 둘이 없어졌다. `oxc-looser` 의 둘과 종료 코드 하나(`cli:syntax-error-only-tsc-reports`. Python 만 A12), `text-superset` 의 셋과 종료 코드 하나(`cli:dependency-written-in-a-comment-or-string`. 문장 뒤 주석의 `require('pg')` 와 문자열 값의 빈 catch 를 Rust 만 A08, L01 로 낸다)가 들어왔다.

**리뷰가 낸 일곱 밖에서 본 것.** 주석으로 막아 둔 import 는 위반이 아니라는 fixture `typescript_edge` 의 약속이 원문 읽기로 깨질 뻔했다(`// import axios from 'axios'`, `/* import { y } from 'zod' */`). `//` 나 `/*` 로 시작하는 줄을 tsc 가 어떻게 읽어도 코드가 아닐 때만 건너뛰게 해 지켰다(7.3절의 3). 템플릿 안의 `// ${require("pg")}` 와 JSX 의 글 안의 `// {require("pg")}` 는 tsc 가 읽고 Rust 판도 읽는다(실측).

## 부록 N. 14차 독립 리뷰 지적 5건 처리

대상은 5290ec1(TypeScript 를 `node` 와 `typescript` 패키지로 읽는 구조)이다. 리뷰는 Codex(GPT)가 했고 판정은 병합 보류였다. 다섯을 모두 재현했고 모두 고쳤다. 기각한 것은 없다.

| # | 지적 | 처리 | 확인 |
|---|---|---|---|
| 1 | `ts_reader.js` 가 typescript 패키지를 찾고 불러오다 난 오류를 모두 "없음"으로 삼키고 다음 자리로 넘어간다 | 고침. 다음 자리로 넘어가는 것은 `require.resolve` 가 `Cannot find module 'typescript'` 로 실패하고, node 가 보는 자리 어디에도 `node_modules/typescript` 가 없을 때뿐이다. node 는 읽지 못한 `package.json` 도 없는 것으로 보므로 폴더를 직접 본다. 그 밖의 오류(권한, 모듈 초기화, 깨진 `main`)는 `{"error":"load","message":...}` 로 알린다. 두 판 모두 "typescript 패키지를 불러오지 못해 TypeScript 파일을 검사할 수 없다: <자리>: <오류 첫 줄>" 로 그 루트를 검사하지 못했다고 남긴다 | `tsc.rs` `a_typescript_package_that_fails_to_load_is_reported_not_skipped`, `a_place_without_the_package_is_skipped`, `test_archcheck.py` `test_a_package_that_fails_to_load_is_reported_not_skipped`. 권한 없는 `typescript.js`, 권한 없는 `package.json`, 권한 없는 `node_modules`, 없는 `main` 을 손으로 확인했다 |
| 2 | `archcheck.py` 가 모듈을 불러올 때 공유 스크립트를 읽어, 읽지 못하면 guard 와 Python 파일 검사까지 traceback 으로 끝난다 | 고침. `ts_reader()` 가 TypeScript 를 처음 읽을 때 한 번 읽는다. 읽지 못하면 그 TypeScript 루트만 검사하지 못했다고 남긴다. Rust 판은 스크립트를 실행 파일에 넣으므로 해당 없다 | `test_hooks.py` `UnreadableTsReaderTest` 셋(.env 막기 A10 종료 2, Python 파일 A04 종료 2, TypeScript 파일은 "검사하지 못했다") |
| 3 | `exe_dir` 가 실행 파일 자리를 알지 못한 오류를 버려 첫 탐색 자리가 사라진다 | 고침. `exe_dir` 가 이유를 돌려준다. `TypeScriptCompiler` 는 그 자리를 모르면 다른 자리에서 찾지 않고, 그 루트를 "bcode 실행 파일의 자리를 알지 못해 TypeScript 파일을 검사할 수 없다: <이유>" 로 검사하지 못했다고 남긴다. 종료 코드는 node 가 없을 때와 같다(검사하지 못한 자리가 있으면 통과가 아니다). 세션 시작의 규칙 원천 안내는 규칙 표가 실행 파일 안에 있으므로 자리를 몰라도 그 사실을 알린다 | `outbound/src/lib.rs` `without_the_bcode_place_typescript_is_not_read_elsewhere`. 목록 권한이 없는 폴더(`chmod 311`)에 둔 bcode 로 fixture `typescript` 를 검사하면 고치기 전에는 다른 자리의 컴파일러로 위반 5건만 냈고, 고친 뒤에는 TypeScript 루트를 검사하지 못했다고 알리고 종료 1 이다 |
| 4 | 한 파일 결과의 꼴이 틀리면 A12 로 남아 파일마다 다시 묻지 않는다 | 고침. 꼴이 틀린 결과와 넘긴 파일의 결과가 없는 것은 컴파일러 출력의 오류(`ScriptToolError::Failed`)다. 부르는 쪽이 파일마다 다시 묻는다. 짝 없는 서로게이트로 옮기지 못한 파일만 그 파일의 A12 로 둔다. Python 판도 같은 꼴 검사를 하고 어긋나면 도구 오류다(전에는 `KeyError` traceback) | `tsc.rs` `a_result_of_another_shape_is_a_tool_failure_not_a_syntax_error`, `every_kind_of_unpaired_surrogate_fails_only_that_file`, `test_archcheck.py` `test_a_file_result_of_another_shape_is_a_tool_error` |
| 5 | 비정상 종료한 node 의 stderr 에서 CR 까지 300자에 세어 Python 판과 문구가 달라진다 | 고침. Python 의 `text=True` 처럼 CRLF 와 CR 을 LF 로 바꾼 뒤 자른다 | `tsc.rs` `stderr_is_cut_after_line_endings_become_lf`(리뷰의 `1234\r\n` 55줄과 `END`) |

## 부록 O. 15차 독립 리뷰 지적 10건 처리

대상은 6eafc7f 다. 리뷰는 Codex(GPT)가 했고 판정은 병합 보류였다. 패키지 찾기의 넷(1, 5, 6, 10번)은 14차에 넣은 `present()` 가 node 의 탐색 규칙을 따라 적은 탓이었다. 흉내를 늘리지 않고 지웠다. 찾기는 `require.resolve` 하나에 맡긴다(TypeScript 절의 "패키지 찾기는 node 에 맡긴다"). 출력 꼴의 여섯(2, 3, 4, 7, 8, 9번)은 꼴을 `ts_reader.js` 머리 주석 하나로 정하고 두 판이 그 꼴로 응답 전체를 검사하게 해서 고쳤다. 기각한 것은 없다.

| # | 지적 | 처리 | 확인 |
|---|---|---|---|
| 1 | 가까운 자리의 탐색이 실패해도 위 폴더의 다른 컴파일러로 통과한다 | 일부. 찾은 패키지를 불러오지 못하면 다음 base 로 넘어가지 않는다(14차와 같다). 한 base 안에서 node 가 읽지 못한 `node_modules`, 읽지 못한 `package.json`, 진입점 없는 `typescript` 폴더를 "없음"으로 보고 위 폴더나 다음 base 로 가는 것은 node 의 규칙이라 그대로 둔다. 남은 위험이다 | 새 스크립트로 실측. 권한 없는 `package.json`, 권한 없는 `node_modules`, 빈 `typescript` 폴더, 가까운 `node_modules` 가 막히고 부모 폴더에 6.0.3 이 있는 경우 모두 6.0.3 으로 검사했다. 없는 `main` 은 load 오류다 |
| 2 | Python 판이 배열 자리의 빈 객체나 빈 글을 받아 위반을 놓친다 | 고침. `fits()` 가 배열은 list, 줄은 bool 이 아닌 0~2^32 정수, 글은 str 인지 본다 | `test_archcheck.py` `test_any_reply_of_another_shape_is_one_tool_error` |
| 3 | Rust 판이 첫 진단만 읽고 나머지 응답을 보지 않아 A12 로 끝난다 | 고침. serde 타입으로 응답 전체를 읽은 뒤에 결과를 돌려준다 | `tsc.rs` `any_reply_of_another_shape_is_one_tool_failure`. 고치기 전에는 `[[2,"x"],false]` 에 A12 를 냈다 |
| 4 | Python 판이 요청하지 않은 파일의 결과를 캐시해 다음 루트의 검사를 건너뛴다 | 고침. 두 판 모두 결과의 파일이 넘긴 파일과 같은 집합이 아니면 도구 오류이고, 결과를 하나도 반영하지 않는다 | 위 두 테스트. Python 은 실패 뒤 `ts_imports` 가 비어 있는지도 본다 |
| 5 | `present()` 가 node 가 보지 않는 `node_modules/node_modules` 를 막는다 | 고침. `present()` 를 지웠다 | `tsc.rs` `a_folder_node_does_not_search_does_not_block_the_next_place`. 고치기 전에는 EACCES load 오류였다 |
| 6 | NODE_PATH 를 `present()` 가 보지 않는다 | 고침. `present()` 를 지웠고 NODE_PATH 는 `require.resolve` 가 base 마다 본다. NODE_PATH 의 진입점 없는 `typescript` 폴더는 node 가 없는 것으로 보므로 다음 base 로 간다. 1번과 같은 남은 위험이다 | 실측. `NODE_PATH=<blueprint>/node_modules` 에서 base `/tmp` 가 6.0.3 을 찾는다 |
| 7 | Python 판의 node 출력 디코딩 실패가 traceback 이 된다 | 고침. 바이트로 받는다. stdout 은 UTF-8 로 읽고 못 읽으면 꼴 오류, stderr 는 U+FFFD 로 바꿔 읽고 CRLF 와 CR 을 LF 로 바꾼 뒤 자른다 | `test_archcheck.py` `test_node_stderr_that_is_not_utf8_is_still_a_tool_error`, 위 꼴 테스트의 `\xff` 두 경우. PATH 의 가짜 node 로 돌린다 |
| 8 | `{"error":"missing","message":null}` 을 두 판이 다르게 본다 | 고침. 두 판 모두 꼴 오류다 | 위 두 꼴 테스트 |
| 9 | 같은 꼴 오류에 두 판의 문구가 다르다 | 고침. 꼴이 어떻게 다르든 두 판 모두 "TypeScript 컴파일러의 출력이 약속한 꼴이 아니다" 한 문장이다 | 위 두 꼴 테스트가 문장 전체를 비교한다 |
| 10 | 찾은 패키지가 null 을 내보내면 "없음"으로 안내한다 | 고침. 객체가 아닌 값을 내보내면 "<자리>: 내보낸 값이 객체가 아니다" 로 load 오류다 | `tsc.rs` `a_package_that_exports_no_object_is_reported_as_a_load_failure`. 고치기 전에는 "찾지 못해" 였다 |

**남은 위험.**

- node 가 "없음"으로 보는 깨진 설치(1, 6번). 가까운 자리의 설치가 깨져 있으면 위 폴더나 다음 base 의 컴파일러로 검사한다. 판정은 그 컴파일러로 한 것이라 통과가 될 수 있다. node 가 `require('typescript')` 를 할 때와 같은 결과다.
- 짝 없는 서로게이트가 든 파일의 결과는 Rust 판이 그 파일만 A12 로 둔다(`surrogate-refused`). 그 파일의 결과가 다른 자리에서도 꼴이 틀리면 Rust 판은 A12, Python 판은 꼴 오류다. `ts_reader.js` 는 그런 출력을 내지 않는다.
- `cli:file-that-crashes-the-compiler`. 스크립트가 커지자 두 판의 node 가 다른 자리에서 스택이 넘쳐 덤프가 달라졌다. 같은 판도 실행 조건마다 넘치는 자리가 다르다(실측 12196, 14570, 36076, 36159 줄). `diff_cli.py` 는 "TypeScript import 를 읽지 못했다: " 뒤를 비교하지 않는다. 그 뒤의 글이 어긋나도 diff_cli 는 잡지 못한다. stderr 를 자르는 규칙은 `tsc.rs` `stderr_is_cut_after_line_endings_become_lf` 가 본다.
- 같은 키가 두 번 나오는 객체. Rust 판의 구조체는 오류로 보고, `files` 맵과 Python 판은 뒤의 값을 쓴다. `JSON.stringify` 는 그런 출력을 내지 않는다.

## 부록 P. 16차 독립 리뷰 지적 8건 처리

대상은 68236eb 다. 리뷰는 Codex(GPT)가 했고 판정은 병합 보류였다. 여덟 건 모두 재현했고 전부 고쳤다. 기각한 것은 없다. 각 건은 재현 테스트를 먼저 넣어 실패를 본 뒤 고쳤다(8번은 고치기 전 테스트가 통과하던 변이를 새 테스트가 잡는 것으로 확인했다). 커밋은 2be7cc6(1, 3~8번)과 aabbdbb(2번)다.

| # | 지적 | 처리 | 확인 |
|---|---|---|---|
| 1 | Rust 판이 최상위 JSON 배열을 정상 응답이나 패키지 오류로 받는다 | 고침. serde 는 struct 를 배열로도 받는다. 응답과 파일 결과의 첫 글자가 `{` 일 때만 읽는다. Python 판은 원래 객체만 받았다 | `tsc.rs` `any_reply_of_another_shape_is_one_tool_failure`, `test_archcheck.py` `test_any_reply_of_another_shape_is_one_tool_error` 에 `["6.0.3",{...}]`, `["missing"]`, `["load","boom"]`, 배열인 파일 결과 둘을 더했다. 고치기 전 Rust 는 첫 것을 정상으로 읽었다 |
| 2 | diff_cli 의 덤프 제외가 일반 위반과 훅의 후속 안내까지 지운다 | 고침. "일부 파일을 검사하지 못했다. TypeScript import 를 읽지 못했다: " 로 시작하는 줄의 그 말 바로 뒤, 300자 안이고 ". 이 사실을 사용자에게 알린다." 앞까지만 뺀다 | `test_diff_cli.py` `NodeDump`. 리뷰의 재현(import 이름에 그 말, 위반 1건과 2건)과 후속 안내가 빠진 훅 출력이 이제 다르다. 덤프만 다른 출력은 여전히 같다 |
| 3 | Python 판이 깊이 중첩된 JSON 에서 RecursionError traceback 으로 끝난다 | 고침. 꼴 오류로 알린다. 약속한 꼴의 깊이는 다섯 겹이라 두 판의 한도(serde_json 128, Python 재귀 한도) 밖은 어느 쪽이든 꼴 오류다 | 위 두 꼴 테스트의 20만 겹 배열. Python 3.15 는 1만 6천 겹을 읽으므로 20만 겹으로 재현했다 |
| 4 | 같은 resolve 실패를 두 판이 다른 경로로 보고한다 | 고침. node 의 오류에 `e.path`(찾은 패키지의 package.json)가 있으면 첫 base 대신 그 폴더를 적는다 | `tsc.rs` `a_package_that_fails_to_resolve_is_reported_at_the_package`, `test_archcheck.py` 의 같은 이름. 찾기를 하위 폴더에서 시작한다. 고치기 전에는 그 하위 폴더를 적었다 |
| 5 | 패키지 오류 메시지의 짝 없는 서로게이트로 Rust 판이 원인을 잃고 재시도한다 | 고침. `ts_reader.js` 가 던진 값의 짝 없는 서로게이트를 U+FFFD 로 바꾼다. 스크립트가 아닌 출력에 대비해 Python 판도 `version` 과 `message` 의 짝 없는 서로게이트를 꼴 오류로 본다(Rust 판과 같은 집합) | `a_load_error_with_an_unpaired_surrogate_keeps_its_cause` 두 판. 위 꼴 테스트의 `oops\ud800` 과 `6.0.3\udc00` |
| 6 | 패키지가 문자열로 못 바꾸는 값을 던지면 보고 코드가 다시 실패한다 | 고침. 바꾸지 못하면 "문자열로 바꿀 수 없는 값을 던졌다" 로 load 오류다 | `a_thrown_value_that_cannot_become_text_is_still_a_load_failure` 두 판. 고치기 전에는 `TypeError` 로 node 가 죽었다 |
| 7 | 줄 번호 `-0` 을 Python 판만 받는다 | 고침. Python 판도 `-0` 을 정수로 읽지 않아 꼴 오류다 | 위 두 꼴 테스트의 `[[-0,"pg"]]` |
| 8 | 잘못된 UTF-8 테스트가 문자열 안의 실제 바이트를 보지 않는다 | 고침. 0xFF 를 `version` 과 모듈 이름의 JSON 문자열 안에 둔다 | 응답을 손실 디코딩하는 변이를 넣으면 새 테스트가 실패했다. 고치기 전 입력으로는 통과했다 |

**남은 위험.**

- 4번은 node 의 오류에 `e.path` 가 있을 때만 고쳐진다. `e.path` 없이 첫 base 에서 찾기가 실패하면(예: `exports` 가 막은 경우, 실측하지 않았다) 두 판은 여전히 각자의 첫 base 를 적는다. 판정은 같고 문구만 다르다.
- 2번의 끝 찾기는 node 의 stderr 안에 ". 이 사실을 사용자에게 알린다." 가 들어 있으면 그 자리에서 끝난다. check 출력은 끝 표시가 없어 300자 안의 뒤 글(두 판 모두 없음)을 함께 뺀다.

## 부록 Q. 17차 독립 리뷰 지적 6건 처리

대상은 2453727 이다. 리뷰는 Codex(GPT)가 했고 판정은 병합 보류였다. 여섯 건 모두 재현했고 전부 고쳤다. 기각한 것은 없다. 각 건은 재현 테스트를 먼저 넣어 실패를 본 뒤 고쳤다. 커밋은 0503854(1, 2, 4번), cbbcbf9(5번), e06079f(3, 6번)다.

"깨진 응답" 부류는 경우마다 덧대지 않고 두 판이 받아들이는 응답 집합을 한 규칙으로 정했다. 규칙은 `ts_reader.js` 머리 주석에 있다. 출력은 UTF-8 이고, 적힌 꼴과 정확히 같아야 한다(객체 자리는 객체, 적힌 키만, 한 객체에 같은 키는 한 번, null 없음, 줄은 0 이상 2^32 미만의 정수, 넘긴 파일과 같은 경로 집합). 이 꼴이 아니면 어느 경우든 응답 전체가 같은 말의 도구 오류이고 부르는 쪽이 파일마다 다시 묻는다. 짝 없는 서로게이트는 `version`, `message` 에 있으면 꼴 오류다. 파일 결과의 글에 있으면 응답 전체가 꼴에 맞을 때에 한해 그 파일만 A12 다. Rust 판은 글을 바이트로 읽어(serde_json 이 서로게이트를 WTF-8 로 넘긴다) 표시만 해 두고 꼴 검사를 마친 뒤 판정한다. Python 판은 `object_pairs_hook` 으로 중복 키를 거절하고, 꼴 검사를 마친 뒤 같은 자리에서 같은 말의 A12 를 낸다.

| # | 지적 | 처리 | 확인 |
|---|---|---|---|
| 1 | 같은 경로가 두 번 나오면 Rust 판이 앞의 값을 검사하지 않고 버린다 | 고침. `files` 를 직접 읽는 방문자가 같은 경로를 거절한다. 파일 결과와 응답은 derive 한 struct 가 거절한다 | `tsc.rs` `any_reply_of_another_shape_is_one_tool_failure` 에 중복 키 일곱 경우. 고치기 전에는 중복 경로 둘을 정상으로 읽었다 |
| 2 | 서로게이트가 있으면 다른 꼴 오류까지 A12 로 처리해 재시도를 건너뛴다 | 고침. 오류 문장에서 surrogate 를 찾던 분기를 지웠다. 서로게이트는 꼴 검사를 다 마친 뒤에만 판정한다. Python 판도 그 파일을 A12 로 두어 두 판이 같아졌고, 미승인 예외 `surrogate-refused` 두 건을 지웠다 | `tsc.rs` `a_surrogate_does_not_excuse_another_shape_error_in_a_batch`(리뷰의 재현)와 위 테스트의 네 경우. 고치기 전에는 모두 A12 였다. `test_archcheck.py` `test_an_unpaired_surrogate_in_a_well_formed_reply_fails_only_that_file`. 시나리오 `cli:unpaired-surrogate-in-a-module-name` 이 이제 같다 |
| 3 | 줄바꿈이 든 모듈 이름이 node 오류 줄을 흉내 내 실제 위반과 훅 안내 차이를 숨긴다 | 고침. diff_cli 가 위반 기록(상세의 줄바꿈 포함)을 먼저 가르고, 그 밖의 줄에만 덤프 제외를 적용한다. 덤프 제외는 그 한 줄 안이다. 줄 단위가 되려면 덤프가 한 줄이어야 해서 두 판 모두 node 의 stderr 앞 300자의 줄바꿈을 " \| " 로 접는다. 300자 한도의 검사는 줄 한도로 바뀌어 지웠다 | `test_diff_cli.py` `test_a_module_name_that_forges_the_node_line_is_still_compared`(check 와 훅, pg 와 mysql, 규칙 줄 제거, 건수 줄 제거). 리뷰의 입력을 실제 컴파일러와 두 CLI 로 돌려 두 판의 기록이 같고, 한쪽 출력의 pg 를 mysql 로 바꾸면 비교가 차이를 잡는 것을 확인했다(실측). 접기는 `tsc.rs` `stderr_is_cut_after_line_endings_become_lf_and_folded_into_one_line`, `test_archcheck.py` `test_node_stderr_is_folded_into_one_line` |
| 4 | Python 판이 중복 필드를 뒤의 값으로 덮어써 Rust 판이 거절하는 응답을 받는다 | 고침. 1번과 같은 규칙이다 | `test_archcheck.py` `test_any_reply_of_another_shape_is_one_tool_error` 에 같은 일곱 경우. 고치기 전에는 일곱 모두 통과하거나 패키지 오류였다 |
| 5 | exports 해석 실패에서 패키지 자리를 잘못 적거나 두 판이 다른 자리를 적는다 | 고침. `e.path` 로 자리를 짐작하던 분기를 지웠다. 진입점을 정하지 못하면 `require.resolve('typescript'): <node 의 첫 줄>` 이다. 세 경우(없는 `main`, 없는 `exports` 대상, "." 없는 `exports`) 모두 node 의 첫 줄에 패키지의 자리가 있다(Node 24.6.0 실측) | 두 판의 `a_package_that_fails_to_resolve_is_reported_the_same_from_any_base`. 하위 폴더에서 찾기 시작한다. 고치기 전 Python 판은 `exports` 두 경우에 `node_modules` 와 하위 폴더를 적었다 |
| 6 | 한 훅에서 node 가 두 번 죽으면 첫 덤프만 뺀다 | 고침. 3번의 줄 단위 규칙이 그런 줄 모두에 적용된다 | `test_diff_cli.py` `test_every_node_line_is_left_out_and_nothing_past_its_line`. 고치기 전에는 둘째 덤프가 차이로 남았다 |

**남은 위험.**

- 3번의 위반 기록 가르기는 모듈 이름이 줄바꿈 뒤에 "  규칙: " 과 "  고치는 법: " 두 줄까지 흉내 내면 그 자리에서 기록을 끝낸다. 그 뒤에 흉내 낸 node 오류 줄이 있으면 그 줄 안의 차이는 비교하지 않는다. 그 줄 밖(뒤의 위반, 건수, 훅 안내)은 비교한다. 출력 꼴이 모듈 이름을 그대로 찍는 한 완전히 막을 수 없다.
- 5번의 경로는 node 의 말에 기대므로, node 가 다른 판에서 첫 줄에 자리를 적지 않으면 자리가 빠진다. 두 판의 문구는 그때도 같다.
- 3번의 접기는 사용자에게 보이는 문구를 바꾼다. 덤프가 " \| " 로 이어진 한 줄이 된다.

## 부록 R. 18차 독립 리뷰 지적 5건 처리

대상은 a01fec1 이다. 리뷰는 Codex(GPT)가 했고 판정은 병합 보류였다. 다섯 건 모두 받아들였다. 1번과 5번은 재현 테스트를 먼저 넣어 실패를 본 뒤 고쳤다. 2~4번은 덧대지 않고 그 부류를 낳은 공통 정규화를 지웠다. 커밋은 9b011f3(1번), a81beb1(5번), 00f424d(2~4번)이다.

| # | 지적 | 처리 | 확인 |
|---|---|---|---|
| 1 | 바이트로 읽는 글이 이스케이프 안 된 제어 문자를 받아 잘못된 응답을 정상으로 처리한다 | 고침. serde_json 은 `deserialize_bytes` 에서만 제어 문자 검사를 끈다(`parse_str_raw`, validate=false). 응답 전체를 `IgnoredAny` 로 먼저 훑는다. 그 경로는 제어 문자를 거르고 서로게이트 이스케이프는 따지지 않는다. Python `json.loads`(strict 기본값)와 같이 U+0000~U+001F 원문은 응답 전체의 꼴 오류다. 다른 JSON 읽기(훅 이벤트, 설정)는 `Value` 로 읽어 검사가 켜져 있다 | `tsc.rs` `a_raw_control_character_in_any_string_is_a_tool_failure`(NUL, 탭, LF, CR, U+001F 를 imports, 서로게이트 옆, diagnostics, error 에. 이스케이프한 것은 정상). 고치기 전에는 `./ok\0x` 를 정상으로 읽었다 |
| 2 | 모듈 이름의 가짜 규칙, 고치는 법 줄 뒤 node 오류 줄이 A08 차이를 숨긴다 | 고침. 출력 글에서 덤프를 찾아 빼는 공통 정규화와 그것을 위한 위반 기록 묶기를 지웠다. 덤프가 실행마다 다른 시나리오 `cli:file-that-crashes-the-compiler` 하나만 정의에 고정 접두사를 적고 그 줄을 접두사까지 비교한다. 다른 시나리오는 글자 그대로다 | `test_diff_cli.py` `NodeDump` 다섯 테스트. 리뷰의 pg 와 mysql 입력, 다른 시나리오의 덤프 차이, 접두사 처리 시나리오의 건수 줄과 빠진 줄 차이. 옛 diff_cli 로 돌리면 다섯 모두 실패한다(실측) |
| 3 | 여러 줄 위반 묶기가 A11, A12 꼬리 자르기와 겹쳐 다음 위반까지 숨긴다 | 고침. 위반 기록은 다시 세 줄 고정이다. 2번과 같은 커밋 | `test_a_violation_does_not_swallow_the_next_one`(리뷰의 src/bad.py, src/other.py) |
| 4 | 덤프가 훅 안내 문구로 끝나면 안내 누락을 못 잡는다 | 고침. 2번에서 덤프 제외가 훅 시나리오에 없어졌다. 훅 출력은 글자 그대로 비교한다 | `test_every_other_output_is_compared_letter_for_letter` 의 안내 두 번과 한 번 |
| 5 | `firstLine` 이 단독 CR 에서 끊지 않는다 | 고침. CR, LF, CRLF, U+2028, U+2029 를 모두 줄 끝으로 본다. 두 판이 같은 스크립트를 돌린다 | `tsc.rs` `a_load_error_is_cut_at_any_line_ending`. 고치기 전에는 CR, U+2028, U+2029 에서 실패했다 |

공통 정규화를 지운 뒤 3층 비교는 macOS 에서 281개 시나리오, 예외 밖의 차이 0, 쓰이지 않은 예외 0 이다(실측). 숨어 있던 차이는 드러나지 않았다. `cli:` 시나리오를 세 번 더 돌려 모두 같았다(실측).

**남은 위험.**

- 접두사 처리는 시나리오 이름에 묶인다. 다른 시나리오에서 node 가 죽으면 그 덤프는 글자 그대로 비교되어 실행마다 차이로 나온다. 숨기지 않고 실패하는 쪽이다.
- 4층(팀 레포 비교)에는 접두사 처리가 없다. 그 레포에서 컴파일러가 죽으면 차이로 나온다.
- 꼬리 자르기(`VIOLATION_TAILS`, `LINE_TAILS`)는 덤프와 무관한 정규화로 남았다. A11, A12 의 상세가 그 문구로 시작하면 그 줄의 뒤는 비교하지 않는다.

## 부록 S. 19차 독립 리뷰 지적 6건 처리

대상은 dbdb631 이다. 리뷰는 Codex(GPT)가 했고 판정은 병합 보류였다. 리뷰는 정상 실행에서 Rust 검사 자체가 덜 막는 사례를 찾지 못했다. 여섯 건 모두 `Parity/diff_cli.py` 의 정규화가 모듈 이름에 끌려 실제 차이를 숨긴다는 것이고, 모두 받아들였다. 17~19차 내내 같은 부류였다. 그 지적들이 공통으로 기댄 전제는 "출력 글을 줄 단위로 해석해 고르게 정규화해도 실제 차이를 숨기지 않게 할 수 있다"이다. 출력이 모듈 이름을 그대로 찍는 한 이 전제는 성립하지 않는다. 그래서 덧대지 않고 구조를 바꿨다. 먼저 281개 시나리오를 바이트로 비교해 정규화가 실제로 필요한 곳을 쟀다. 예외로 설명되는 다섯(훅)을 빼면 여섯 시나리오(fixture 다섯, new-service 하나)뿐이었고 훅의 순서 무시가 필요한 시나리오는 없었다(실측). 공통 정규화를 지우고 그 자리만 시나리오 정의에 머리를 선언했다(9.2절). 여섯 건의 재현 테스트를 먼저 넣어 여섯 모두 실패하는 것을 본 뒤 고쳤다. 커밋은 93b1b7f 다.

| # | 지적 | 처리 | 확인 |
|---|---|---|---|
| 1 | new-service 전용 꼬리 자르기가 A08 모듈 이름의 차이를 숨긴다 | 고침. `LINE_TAILS` 를 지웠다. 그 머리는 `new-service:folder-cannot-be-made` 의 정의에만 있다 | `test_diff_cli.py` `HiddenByNormalization.test_a_new_service_tail_in_a_check_output_is_compared` |
| 2 | 모듈 이름 속 가짜 A12 가 진짜 A08 의 규칙, 고치는 법 줄을 가져가 꼬리 자르기를 받는다 | 고침. `VIOLATION_TAILS` 를 지웠다. 위반 기록은 규칙, 고치는 법 줄이 그 규칙의 문구와 같을 때만 만든다. 기록이 원문을 품어 잘못 묶여도 원문 차이는 남는다 | `test_a_violation_forged_inside_a_module_name_is_compared`, `Records.test_wording_that_is_not_the_rule_is_not_a_violation` |
| 3 | 훅의 순서 무시가 여러 줄 위반의 안쪽 줄까지 섞는다 | 고침. 순서 무시를 지웠다. 훅도 순서까지 본다. 필요한 시나리오가 없었다(실측. 세 번 실행) | `test_a_hook_compares_the_order_of_its_lines` |
| 4 | 모듈 이름 속 빈 줄이 비교에서 사라진다 | 고침. 빈 줄도 기록이다 | `test_an_empty_line_is_compared` |
| 5 | 가짜 위반의 줄 번호를 정수로 바꿔 `01` 과 `1` 이 같아지고, 4,500자리면 비교기가 멈춘다 | 고침. 기록이 원문을 품는다. 줄 번호는 `[1-9]\d{0,8}` 만 숫자로 읽는다 | `test_a_line_number_is_compared_as_written`(01 과 1, 4,500자리 같은 출력은 같다) |
| 6 | 텍스트 모드가 CR, CRLF 를 LF 로 바꿔 차이를 숨긴다 | 고침. 바이트로 받아 줄바꿈을 바꾸지 않고 푼다 | `test_a_carriage_return_is_compared`. 실제 프로세스가 `lib\rpg`, `lib\r\npg` 와 `lib\npg` 를 낸다 |

고친 뒤 3층 비교는 macOS 에서 281개 시나리오, 예외 밖의 차이 0, 쓰이지 않은 예외 0 이다(실측, 세 번 실행).

**남은 위험.**

- 선언한 머리 뒤는 비교하지 않는다. 머리는 파일과 줄 번호까지 적은 고정 글이라 다른 줄에는 걸리지 않지만, 그 fixture 의 입력이 바뀌어 모듈 이름이 그 머리를 흉내 내면 숨길 수 있다. 입력은 레포에 고정돼 있고 바뀌면 리뷰에 보인다.
- Linux CI 에서는 재지 않았다. 운영체제의 오류 문장이 붙는 줄이 Linux 에서만 나오는 시나리오가 있으면 차이로 나온다(추정). 숨기지 않고 실패하는 쪽이다.
- 4층(팀 레포 비교)에는 머리가 없다. 레포에 Python 구문 오류 파일이 있으면 그 A12 줄은 차이로 나온다.

## 부록 T. 20차 독립 리뷰 지적 7건 처리

대상은 6bbf011 이다. 리뷰는 Codex(GPT)가 했고 판정은 병합 보류였다. 일곱 건 모두 받아들였다. 다섯은 `diff_cli.py` 의 정규화가 출력의 차이를 숨긴 것이고 둘은 바이트를 다루다 생긴 오류다. 17차부터 20차까지 리뷰마다 같은 부류가 5~7건씩 나왔다. 19차 뒤에 공통 정규화를 지우고 시나리오별 머리 자르기만 남겼는데도 20차가 다시 찾았다. 실패한 고침들이 공통으로 기댄 전제는 "출력 글을 해석해(줄로 쪼개고 기록으로 묶고 머리를 잘라) 비교해도 실제 차이를 숨기지 않게 할 수 있다"이다. 이 전제를 버렸다. 덧대지 않고 해석하는 자리를 없앴다. 비교는 단계별 (종료 코드, stdout, stderr)의 바이트 그대로이고, 바꾸는 것은 그 시나리오의 임시 폴더 경로 하나다(9.2절). 예외는 두 판의 정확한 출력을 적는다(9.3절). 출력이 실행마다 달라지는 `cli:file-that-crashes-the-compiler` 는 빼고 그 계약을 두 판의 테스트로 옮겼다. 그래서 시나리오는 281개에서 280개다. 잘라 비교하던 여섯 시나리오는 예외(`a12-wording`, `os-error-wording`, 미승인)로 옮겼다. 커밋은 ab1ccdf(충돌 계약 테스트), 9a7b423(바이트 비교)이다.

각 건의 확인은 두 겹이다. `tests/test_diff_cli.py` 의 테스트가 그 입력으로 차이를 잡는다. 그리고 그 건의 원인을 새 `diff_cli.py` 에 일부러 되살리면 테스트가 실패한다(실측. 일곱 모두).

| # | 지적 | 처리 | 확인 |
|---|---|---|---|
| 1 | 예외가 있는 훅에서 마지막 줄바꿈이 맨 앞으로 옮겨 가도 통과한다 | 구조상 생기지 않는다. 줄로 쪼개지 않고 바이트로 견준다. 예외는 출력 전체를 적는다 | `Bytes.test_an_entry_explains_only_the_exact_bytes_it_names`(리뷰의 `"\n" + stderr.removesuffix("\n")`). 앞뒤 줄바꿈을 버리게 되살리면 네 테스트가 실패한다 |
| 2 | 선언된 머리를 자를 때 CRLF 의 CR 까지 사라진다 | 구조상 생기지 않는다. 머리 자르기(`cuts`, `FIXTURE_CUTS`)를 지웠다. 그 머리 뒤가 달랐던 여섯 시나리오는 두 판의 출력 전체를 예외로 적었다 | 같은 테스트(A12 머리 줄만 CRLF). CRLF 를 LF 로 바꾸게 되살리면 세 테스트가 실패한다 |
| 3 | new-service 재실행의 단계별 stdout, stderr 차이가 이어 붙여져 사라진다 | 고침. 단계마다 따로 견주고 예외도 단계별로 적는다 | `NewService.test_every_step_is_compared_on_its_own`(리뷰의 `[V, V]` 와 `["", V+V]`, `["a\n","b\n"]` 과 `["a\nb\n",""]`). 이어 붙이게 되살리면 실패한다 |
| 4 | 줄 번호에 섞인 유니코드 숫자가 예외와 맞는다 | 구조상 생기지 않는다. 줄 번호를 읽지 않는다. 예외는 바이트를 적는다 | `test_an_entry_explains_only_the_exact_bytes_it_names`(`1１`, `1١`). 유니코드 숫자를 ASCII 로 바꾸게 되살리면 실패한다 |
| 5 | UTF-8 로 쓸 수 없는 경로가 든 훅 이벤트에서 비교기가 예외로 죽는다 | 고침. 이벤트를 `surrogateescape` 로 원래 바이트로 만들어 두 판에 보낸다 | `Hook.test_a_path_that_is_not_utf8_reaches_both_sides_as_bytes`(리뷰의 `os.fsdecode(b"/tmp/\xff")`). 받은 stdin 에 `\xff` 가 그대로 있다. 엄격한 UTF-8 로 되살리면 오류로 실패한다 |
| 6 | 원래 출력의 `<DIR>` 이 경로를 바꾼 것과 같아 보인다 | 고침. 토큰은 `<TMP>` 하나이고, 바꾸기 전 출력에 이미 있으면 그 시나리오는 실패다. 바꾸는 것은 그 시나리오가 만든 정확한 경로뿐이다 | `TempPath.test_the_token_already_in_the_output_is_a_problem`(리뷰의 `<TMP>/archcheck.toml`), `test_only_the_scenario_s_temp_folder_becomes_the_token`. 검사를 빼면 실패한다 |
| 7 | UTF-8 이 아닌 출력에서 `--suggest` 가 읽을 수 없는 TOML 을 낸다 | 고침. UTF-8 이 아닌 바이트는 `{ base64 = "..." }` 로, UTF-8 글은 제어 문자를 이스케이프한 한 줄 문자열로 낸다 | `Bytes.test_output_that_is_not_utf8_round_trips_through_the_suggestion`(`\xff`, 인코딩한 서로게이트, NUL, U+001F, U+007F, CR, 탭, 이모지, U+2028). 낸 꼴을 붙이면 그 출력이 그대로 설명된다. 글로 풀게 되살리면 오류로 실패한다 |

고친 뒤 3층 비교는 macOS 에서 280개 시나리오, 예외 밖의 차이 0, 쓰이지 않은 예외 0, 미승인 예외로만 설명되는 것 11 이다. 같은 명령을 세 번 돌려 출력이 바이트까지 같았다(실측).

**남은 위험.**

- 예외가 출력 전체를 적으므로 그 시나리오의 문구가 조금만 바뀌어도 예외를 `--suggest` 로 다시 만들고 다시 승인해야 한다. 숨기는 쪽이 아니라 실패하는 쪽이다.
- Python 판의 `a12-wording` 문장은 `ast` 의 것이라 Python 버전마다 다를 수 있다. 비교는 Python 3.15.0 을 고정한다. 다른 버전으로 돌리면 그 여섯 시나리오가 차이로 나온다(추정).
- Linux CI 에서는 재지 않았다. `os-error-wording` 의 Python 문장(`[Errno 20] Not a directory`)은 Linux 에서도 같다고 보지만 추정이다. 다르면 차이로 나온다.
- 출력이 실행마다 달라지는 시나리오가 새로 생기면 이 비교기는 매번 차이로 낸다. 그 시나리오는 빼고 계약을 두 판의 테스트로 옮겨야 한다. 지금은 컴파일러가 죽는 파일 하나뿐이다(세 번 실행, 실측).
- 4층(팀 레포 비교)에서 Python 구문 오류 파일이 있으면 그 A12 문장은 차이로 나온다. 레포마다 예외를 적어야 한다.

## 부록 U. 21차 독립 리뷰 지적 6건 처리

대상은 d0952f4 이다. 리뷰는 Codex(GPT)가 했고 판정은 병합 보류였다. 여섯 건 모두 받아들였다. 넷은 `diff_cli.py`, 둘은 컴파일러가 죽는 파일의 계약 테스트다. 커밋은 a478aba(크래시 테스트), 1386323(비교기)이다.

각 건의 확인은 두 겹이다. 새 테스트가 리뷰의 입력으로 차이나 오류를 잡는다. 그리고 그 건의 원인을 되살리면 테스트가 실패한다(실측. 여섯 모두).

| # | 지적 | 처리 | 확인 |
|---|---|---|---|
| 1 | 임시 경로 치환이 앞부분만 같은 다른 경로(`repo` 와 `repo-old`)까지 바꾼다 | 고침. 두 판이 같은 임시 폴더에서 차례로 돈다(`new-service` 도). 두 판에 같은 치환이 걸리고 그 치환은 되돌릴 수 있으므로 판끼리의 비교는 바꾸기 전 바이트의 비교와 같다(9.2절). 경로 경계에서만 바꾸는 길은 버렸다. 파일 이름에 `/` 와 NUL 말고 어떤 바이트도 올 수 있어 경계를 정할 수 없다 | `NewService.test_both_sides_work_in_the_same_folder`. 두 판이 받은 경로가 바이트까지 같고, 리뷰의 `<repo>-old/file` 은 두 판에서 같은 바이트이며, `-old2` 를 찍은 판은 차이로 나온다. 판마다 다른 폴더로 되돌리면 실패한다 |
| 2 | `new-service` 의 파일, 폴더, 링크를 마지막 실행 뒤에만 본다 | 고침. 단계마다 그 단계 뒤에 남은 것을 견주고, 다르면 몇 번째 단계 뒤인지 알린다 | `NewService.test_what_was_made_is_compared_after_every_step`(리뷰의 Rust 첫 단계에만 빈 폴더). 마지막 뒤에만 보게 되돌리면 실패한다 |
| 3 | UTF-8 로 쓸 수 없는 파일, 레포 이름에서 비교기가 `UnicodeEncodeError` 로 죽는다 | 고침. 시나리오 이름을 원래 바이트로 다룬다. stdout, stderr 는 `surrogateescape` 로 그 바이트를 쓰고, `--suggest` 는 `scenario = { base64 = "..." }` 로 내며, 예외 파일은 그 꼴을 읽는다 | `NameNotUtf8` 두 테스트(리뷰의 `os.fsdecode(b"test\xff")` 와 같은 이름). 낸 꼴을 붙이면 그 차이가 설명되고, UTF-8 로케일(`PYTHONUTF8=0`)에서 `--unapproved` 가 이름을 `\xff` 바이트 그대로 찍는다. `surrogateescape` 를 빼면 실패한다 |
| 4 | 크래시 테스트가 안내 한 줄 뒤의 추가 출력을 놓친다 | 고침. 두 판의 테스트가 같은 것을 본다. 크래시 뒤 stderr 는 전 stderr 에 안내 한 줄을 붙인 것이고, 그 줄의 LF 는 하나이며 마지막 바이트다 | `a_file_that_crashes_the_compiler_fails_the_run_and_the_rest_is_still_judged`(Rust, Python). 두 판의 안내 뒤에 리뷰의 `\nEXTRA` 를 붙이면 둘 다 실패한다 |
| 5 | 크래시 자체가 실패를 일으키는지 보지 못한다(기존 위반 다섯 건이 가린다) | 고침. 위반 없는 파일(`placeOrder.ts`)만 검사하면 0 이고 출력이 없다. 그 파일과 크래시 파일을 함께 검사하면 1 이고 안내 한 줄만 나온다 | 같은 테스트. 실패 조건에서 도구 오류를 빼면(Python `if found:`, Rust `!report.violations.is_empty()`) 두 판 모두 실패한다 |
| 6 | 예외 파일의 컨테이너와 이름 타입을 보지 않아 traceback 이 나거나 `--unapproved` 가 통과한다 | 고침. `diff` 가 표의 배열인지, `scenario` 가 글이나 `{ base64 }` 인지, `class` 가 글인지 먼저 본다. 형식 오류는 언제나 한 문장과 2 다 | `ExpectedFile.test_a_file_of_the_wrong_shape_stops_with_code_two`(리뷰의 `diff = [42]`, 빈 `[diff]`, `class = []`, `scenario = []`, `scenario = 42` 와 그 밖의 꼴). 수정 전에는 `AttributeError` 로 죽었다 |

고친 뒤 3층 비교는 macOS 에서 280개 시나리오, 예외 밖의 차이 0, 쓰이지 않은 예외 0, 미승인 예외로만 설명되는 것 11 이다. 두 번 돌려 출력이 바이트까지 같았다(실측).

**남은 위험.**

- `new-service` 의 두 판이 같은 폴더를 차례로 쓰므로 앞 판이 실행 폴더(레포의 부모. 판마다 통째로 지운다) 밖에 남긴 것은 지우지 않는다. 지금 두 판 모두 그 밖에 쓰지 않는다고 보지만 추정이다. 쓰게 되면 뒤 판이 그것을 보고 다르게 돌 수 있다(숨기는 쪽이 아니라 차이로 나오는 쪽이다). 22차 리뷰가 이 판단을 반박했다. 뒤 판이 그것이 있을 때만 앞 판과 같게 돌면 차이가 가려진다(부록 V 2번).
- UTF-8 로 쓸 수 없는 이름을 실제 파일로 만든 비교는 macOS 에서 돌리지 못한다(APFS 가 그런 이름을 받지 않는다). 테스트는 이름을 메모리로 만들어 본다. Linux CI 에서 실제 파일로는 재지 않았다.
- 크래시 테스트의 "위반 없는 파일"은 fixture 의 `placeOrder.ts` 다. 그 fixture 가 바뀌어 그 파일에 위반이 생기면 이 테스트가 먼저 실패한다.

## 부록 V. 22차 독립 리뷰 지적 8건 처리

대상은 7a2e350 이다. 리뷰는 Codex(GPT)가 했고 판정은 병합 보류였다. 여덟 건 모두 받아들였다. 여섯은 `diff_cli.py`, 하나는 Python 3.11 에서 읽히지 않는 테스트 문법, 하나는 크래시 계약 테스트다. 커밋은 2d9cc17(3.11 문법과 CI), 2406754(크래시 테스트), 65d4f03(비교기)이다.

각 건은 테스트를 먼저 넣어 수정 전 코드에서 실패하는 것을 보고 고쳤다(실측. 여덟 모두).

| # | 지적 | 처리 | 확인 |
|---|---|---|---|
| 1 | repo 밖의 생성물(`../shared`)과 repo 가 링크로 바뀐 것을 놓친다 | 고침. 판마다 실행 폴더 `sandbox/new-service/<이름>` 을 통째로 새로 만들고, 단계마다 repo 가 아니라 그 폴더 전체를 모은다. 링크는 따라가지 않고 링크로 적는다(9.2절) | `NewService.test_what_was_made_outside_the_repo_is_compared`. 수정 전에는 두 경우 모두 차이 0 이었다 |
| 2 | 실행 폴더의 상위에 앞 판이 남긴 것이 뒤 판의 차이를 가린다 | 고침. 명령은 실행 폴더 안의 `work` 에서 돈다. 그 상위(`../`)도 실행 폴더 안이라 판 사이에 지워지고 차이로도 나온다 | `NewService.test_what_the_first_side_left_above_the_folder_does_not_reach_the_second`(리뷰의 `../cache`. 뒤 판은 캐시가 없으면 1 로 끝난다). 수정 전에는 차이 0 이었다 |
| 3 | 출력 인코딩에 따라 이름 바이트가 바뀌거나(cp949) 비교기가 죽는다(ASCII) | 고침. stdout, stderr 를 UTF-8 과 `surrogateescape` 로 고정한다. 이름은 UTF-8 바이트를 그 방식으로 푼 글이므로 원래 바이트로 돌아간다 | `NameNotUtf8.test_the_bytes_do_not_depend_on_the_output_encoding`. 리뷰의 `ea b0 80 ff` 이름과 깨진 예외 파일을 UTF-8 로케일, `PYTHONIOENCODING=cp949`, `ascii:backslashreplace`, `LANG=C` 에서 돌린다. 수정 전에는 cp949 에서 `b0 a1 ff` 로 바뀌었다 |
| 4 | 예외 파일의 잘못된 UTF-8, 4301자리 정수, 깊은 중첩이 traceback 과 1 을 낸다 | 고침. 읽고 해석하는 동안의 `OSError`, `ValueError`(TOML 문법, UTF-8, 자릿수 한도), `RecursionError` 를 한 문장과 2 로 알린다 | `ExpectedFile.test_a_file_that_cannot_be_parsed_stops_with_code_two`(세 입력. 중첩은 10만 겹). 수정 전에는 `ValueError` 로 죽었다 |
| 5 | 테스트의 f-string 이 Python 3.11 에서 `test_diff_cli.py` 를 못 읽게 한다 | 고침. base64 계산을 f-string 밖으로 옮겼다. 다시 막는 장치로 CI 의 python 작업에 지원 하한 3.11 을 더하고(3.12 와 함께), 레포의 Python 파일 전부를 그 버전으로 `compileall` 한다(fixture, `node_modules`, `target` 제외). 지원 하한은 설치 안내와 `hooks/_load.py` 의 3.11 이다 | 3.11.17 로 수정 전 트리에 같은 `compileall` 을 돌리면 그 줄에서 1 로 끝나고 수정 뒤에는 0 이다. 3.11.17 로 `unittest discover` 전체가 통과한다(실측) |
| 6 | 중간 단계에 남은 FIFO 를 열다 결과 수집이 멈춘다 | 고침. `lstat` 로 종류를 먼저 보고 일반 파일만 `O_NONBLOCK`, `O_NOFOLLOW` 로 열어, 연 것이 일반 파일인지 `fstat` 으로 다시 본 뒤 읽는다. 그 밖의 종류는 종류만 적는다 | `NewService.test_a_pipe_left_between_steps_is_compared_by_its_kind`. 두 판이 같은 FIFO 를 남기면 30초 안에 끝나고 차이 0, 한쪽만 일반 파일이면 차이다. 수정 전에는 30초 안에 끝나지 않았다 |
| 7 | 판 사이의 폴더 정리 실패가 traceback 과 1 로 끝난다 | 고침. 실행 폴더를 지우거나 만들지 못하면 한 문장과 2 로 비교하지 않는다 | `NewService.test_a_folder_that_cannot_be_cleaned_between_sides_stops_the_comparison`(앞 판이 파일 든 읽기 전용 폴더를 남긴다). 수정 전에는 `PermissionError` 였다 |
| 8 | 크래시 계약 테스트가 기존 위반 다섯 건의 출력을 보지 않는다 | 고침. 크래시 전 stderr 의 위반 머리 줄이 정확히 다섯이고, 각각 fixture `expect.toml` 의 규칙과 자리(파일:줄)에 하나씩 맞으며, `archcheck: 위반 5건` 줄로 끝나는지 본다 | `a_file_that_crashes_the_compiler_fails_the_run_and_the_rest_is_still_judged`(Rust, Python). 크래시 전 stderr 를 빈 바이트로 바꾸면 두 판 모두 실패한다 |

고친 뒤 3층 비교는 macOS 에서 280개 시나리오, 예외 밖의 차이 0, 쓰이지 않은 예외 0, 미승인 예외로만 설명되는 것 11 이다(실측).

**남은 위험.**

- `work` 의 두 단계 위(`../../`)는 여러 `new-service` 시나리오가 함께 쓰는 `sandbox/new-service` 다. 그보다 위에 쓰는 생성물은 여전히 보지 못한다. 지금 두 판이 그렇게 쓴다는 증거는 없다(추정).
- 비교기가 끝날 때 임시 폴더를 지우지 못하면(앞 판이 남긴 권한) `TemporaryDirectory` 의 정리에서 traceback 이 날 수 있다. 판 사이의 정리와 달리 판정 뒤의 일이라 결과를 가리지는 않는다(추정. 재현하지 않았다).
- CI 의 python 작업에 3.11 을 더한 것은 러너에서 돌려 보지 않았다. 이 장비에서 3.11.17 로 같은 명령을 돌린 결과만 있다.

## 부록 W. 23차 독립 리뷰 지적 10건 처리

대상은 55ff08a 이다. 리뷰는 Codex(GPT)가 병합 전 브랜치 전체를 보았고 판정은 병합 보류였다. 열 건 모두 제품 코드이고 모두 받아들였다. 기각은 없다. 방침은 두 가지다. 흉내로 덧대지 않고 놓칠 수 있는 꼴을 통째로 막는다. Python 판보다 덜 막지 않는다.

| # | 지적 | Python 판 | 처리 | 확인 |
|---|---|---|---|---|
| 1 | Windows 의 8.3 짧은 이름으로 접근하면 보호(A10), 생성 파일, 소스 루트 판정이 풀린다 | `Path.resolve` 가 긴 이름으로 바꾼다. 막는다 | 고침. 있는 이름인데 폴더 목록에 없으면 같은 파일인 항목의 이름을 쓴다(`resolve::pick`). 끝의 점과 공백처럼 운영체제가 같은 파일로 여는 다른 표기도 같은 길로 풀린다. 같은 파일인 이름이 여럿이면(하드 링크) 고르지 않고 오류다. `unsafe` 와 새 crate 는 쓰지 않았다(`same-file`) | 고르는 규칙은 순수 함수 테스트 둘(`resolve::tests`). Windows 의 동작은 `a_short_name_gives_the_long_name_written_on_disk`(windows 전용. 기대값은 `canonicalize`)가 보는데 macOS 에서는 돌리지 못했다. Windows 대상 clippy 는 통과한다 |
| 2 | git 이 경고와 함께 불완전한 변경 목록을 돌려주면 post-bash 가 그 안의 새 파일을 검사하지 않는다 | stderr 를 보지 않는다. 같은 놓침 | 고침. stderr 에 무엇이든 남긴 실행은 모른다고 답한다. 부르는 쪽이 레포 전체를 검사한다 | `post_bash_checks_the_whole_repo_when_git_warns_about_its_list`(가짜 git 이 경고를 남기고 0 으로 끝난다. 수정 전에는 0 으로 통과했다). `ulimit -n 8` 에서 release 바이너리가 깊은 폴더의 새 파일을 A08 로 막는다(실측) |
| 3 | PowerShell 블록 주석 뒤의 보호 파일 접근을 놓친다 | PowerShell 명령을 판정하지 않는다 | 고침. `<#` 부터 `#>` 까지를 블록 주석으로 읽는다. 두 셸 모두 주석 안의 글을 공백, 연산자, 따옴표에서 갈라 낱말로 낸다. 어디가 주석인지를 셸과 다르게 읽어도 뒤의 경로를 놓치지 않는다. POSIX 에도 같은 꼴이 있었다(`cat ${x:-;#} .env`. Python 판도 놓친다) | `shell::tests` 의 사례, `guard_judges_powershell_commands_too`, `guard_judges_the_words_of_a_comment_too`. `fuzz_guard.py` 에서 Python 판만 막은 것 0 |
| 4 | 받은 산출물이 올린 것과 달라도 출처 증명을 붙일 수 있다 | 해당 없음 | 고침. 빌드 작업이 파일의 SHA-256 을 작업 출력으로 남기고, publish 가 받은 일곱 파일을 그 값과 대조한 뒤에만 증명을 만든다. reproduce 도 같은 해시와 견준다 | `tests/test_release_workflow.py` 의 `Integrity` 넷. 대조 단계의 스크립트를 뽑아 다른 파일, 빠진 파일, 섞인 파일, 빈 해시에서 실패하는지 돌린다 |
| 5 | Python 3.15 의 표준 라이브러리 표를 이전 대상 버전에도 써서 A08, A04 를 놓친다 | 돌리는 Python 의 표를 쓴다. 3.11 로 돌리면 막는다 | 고침. 버전마다 들어온 이름의 표(`PYTHON_STDLIB_ADDED`)를 두고 대상 버전이 그보다 낮으면 표준이 아니다. 3.10 부터는 각 버전의 `sys.stdlib_module_names` 를 견줘 얻었다(실측. 3.10.22, 3.11.17, 3.12.15, 3.13.16, 3.14.8, 3.15.0). 3.9 의 것은 3.8.20 과 3.9.6 의 `find_spec` 로 얻었다 | `a_module_added_to_the_standard_library_is_external_before_that_version`(리뷰의 `profiling` 과 A04 포함). 시나리오 `cli:python-module-newer-than-the-target` |
| 6 | 대상 버전을 생략하면 이미 제거된 문법의 오류까지 버린다 | `ast.parse` 기본. 막는다 | 고침. 버전이 없으면 해석기가 아는 가장 새 문법(3.15)으로 읽고 오류를 버리지 않는다. 대상 3.7 에서도 3.8 에 없어진 문법은 오류다 | `without_a_target_version_the_newest_grammar_is_used` |
| 7 | except 없는 try-else-finally 를 정상으로 읽는다 | 막는다 | 고침. 해석한 뒤 구문 나무에서 거절한다. 줄은 `else` 의 줄이다 | `a_try_with_else_needs_an_except` |
| 8 | BOM 이 두 번 붙은 설정을 정상으로 읽는다 | `utf-8-sig` 가 하나만 떼고 tomllib 이 거절한다 | 고침. 읽은 뒤에도 BOM 이 남은 글은 archcheck.toml, guard 의 generated 읽기, Cargo.toml 에서 오류다. Python 소스도 같은 꼴이었다(ruff 의 렉서가 BOM 을 한 번 더 뗀다) | `a_byte_order_mark_left_after_reading_is_an_error`, guard-outbound 와 python.rs 의 사례. 시나리오 `hook:guard:config-with-two-boms` 는 두 판이 바이트까지 같다 |
| 9 | new-service 되돌리기가 다른 작업자가 제자리에서 저장한 변경까지 지운다 | 경로만 보고 지운다. 같은 손실 | 고침. 쓰려던 내용을 적어 두고, 파일에 든 것이 그 내용(쓰다 실패했으면 그 앞부분)이 아니면 지우지 않고 남았다고 알린다 | `undo_leaves_a_file_that_someone_else_saved_over_in_place`, `undo_removes_a_file_that_holds_only_the_start_of_what_was_being_written` |
| 10 | 태그를 민 뒤 Release 가 실패하면 같은 버전의 재시도가 막힌다 | 해당 없음 | 고침. 배포 커밋의 날짜를 소스 커밋의 것으로 고정해 같은 산출물에서 같은 커밋이 나온다. Release 는 초안으로 만들어 채운 뒤 공개한다. publish 작업만 다시 돌리면(Re-run failed jobs) 멈춘 자리부터 잇는다. 전체를 다시 돌리면 실행 파일이 달라지므로 preflight 가 그대로 막고 이 길을 안내한다 | `Retry` 다섯. 커밋 단계를 두 번 돌려 같은 해시가 나오는지, Release 가 없을 때·초안일 때·공개됐을 때 부르는 명령을 가짜 `gh` 로 본다 |

2, 3, 4, 5, 6, 7, 8, 9, 10번은 테스트를 먼저 넣어 수정 전 코드에서 실패하는 것을 보고 고쳤다(실측). 1번은 이 장비에서 실패를 재현할 수 없어 리뷰의 근거(코드와 문서 대조)로 받아들였다.

**같은 부류를 더 찾았다.** 6번과 7번은 ruff 의 해석기가 받아들이고 CPython 이 거절하는 문법이다. 해석기의 시험 자료(`ruff_python_parser` 의 `resources/`, `.py` 575개)를 두 판에 넣어 Python 판만 거절하는 파일을 모두 찾았다(실측). 리뷰의 둘 외에 넷이 더 나왔고 모두 고쳤다.

| 문법 | 조건 | 처리 |
|---|---|---|
| `;` 로 끝난 줄 뒤의 `match` 문 | 대상 3.10 미만 | 구문 나무의 `match` 문을 버전과 견준다 |
| `*Ts = int`, `**P = int`(타입 매개변수 기본값) | 대상 3.13 미만 | 기본값이 있는 타입 매개변수를 버전과 견준다 |
| `lazy from __future__ import` | 3.15 | 거절한다. 표준 라이브러리 표의 `lazy_future_import.py` 예외가 없어졌다 |
| `f((a)=1)` | 대상 3.7 | 3.15 문법으로 한 번 더 읽어 이 오류만 가져온다 |

고친 뒤 그 자료에서 Python 판만 거절하는 파일은 버전 없음과 3.7~3.15 의 열 묶음 모두 0 이다(실측). `compare.py --not-looser` 와 CI 의 parity 단계가 이것을 계속 본다. 해석기를 올리면 새 놓침이 여기서 드러난다.

**Python 판 대비.** 열 건 모두 같거나 더 엄격하다. 더 엄격해져 새로 생긴 차이는 셋이고 `expected_diffs.toml` 에 미승인으로 올렸다. `hook:guard:bash-comment`(주석에 보호 경로를 적은 명령. 전에는 두 판 모두 통과였다), `hook:guard:bash-hash-inside-parameter-default`(`shell-comment`), `cli:python-module-newer-than-the-target`(`stdlib-table`)이다. 3층 비교는 macOS 에서 284개 시나리오, 같다 270, 예외 밖의 차이 0, 쓰이지 않은 예외 0, 미승인 예외로만 설명되는 것 14 다(실측).

**CI 의 실패 하나.** `tests/test_diff_cli.py` 의 `test_a_path_that_is_not_utf8_reaches_both_sides_as_bytes` 가 Linux 에서만 실패했다. 테스트가 이벤트 경로로 `/tmp/\xff` 를 쓰고 시나리오의 임시 폴더로 시스템 임시 폴더(Linux 는 `/tmp`)를 넘겨, 출력 속 `/tmp` 가 `<TMP>` 로 바뀌었다. 치환 규칙의 결함이 아니다. 실제 시나리오는 `mkdtemp` 가 만든 폴더만 넘긴다. 테스트가 임시 폴더와 겹칠 수 없는 경로를 쓰게 고쳤다. Linux 에서 돌려 보지는 못했다.

**남은 위험.**

- Windows 에서는 아무것도 돌리지 못했다. 1번의 동작, 9번이 파일을 읽기와 쓰기로 여는 것, 3번의 PowerShell 판정은 Windows 대상 clippy 와 macOS 의 테스트까지만 확인했다. GitHub 의 Windows 러너는 임시 폴더 경로에 짧은 이름(`RUNNER~1`)이 들어 있어, 1번 뒤에는 디스크 표기 경로가 긴 이름으로 바뀐다. 임시 폴더의 글자 그대로와 출력을 견주는 테스트가 있으면 거기서 깨질 수 있다(추정).
- 1번은 폴더 목록에 없는 이름마다 그 폴더의 항목을 하나씩 같은 파일인지 묻는다. 항목이 아주 많은 폴더에서 짧은 이름으로 물으면 느리다(추정. 재지 않았다).
- 2번 뒤에는 git 이 해롭지 않은 경고를 남겨도 레포 전체를 검사한다. Windows 의 줄 끝 경고(`LF will be replaced by CRLF`)가 `git diff --name-only` 에서도 나온다면 그 레포의 post-bash 는 늘 전체 검사다(추정. 느려질 뿐 놓치지 않는다).
- 3번 뒤에는 주석에 보호 파일 이름을 적은 명령이 막힌다(`ls # .env 는 건드리지 않는다`). 의도한 것이지만 사용자가 승인할 차이다.
- 5번의 표에 3.8 에 들어온 이름은 없다. 3.7 을 이 장비에 깔 수 없었다. 대상이 3.7 인 루트에서 그 이름들은 Python 판(3.15 로 돌린 것)과 같이 표준으로 본다.
- 6, 7번의 목록은 해석기의 시험 자료에서 나온 것이다. 그 자료가 다루지 않는 문법의 놓침은 여전히 있을 수 있다(추정).
- 9번은 내용을 확인한 뒤 지우기 전에 저장된 것을 가리지 못한다. 확인과 지우기를 한 번에 하는 호출이 운영체제에 없다.
- `release.yml` 은 여전히 한 번도 돌리지 않은 초안이다. 행렬 작업의 출력으로 해시를 넘기는 것, 초안 Release 를 `gh release view` 가 찾는 것은 돌려 보지 않았다(추정). 3단계의 시험판 태그에서 확인한다.

## 부록 X. 24차 독립 리뷰 지적 9건 처리

대상은 ef99b21 이다. 리뷰는 Codex(GPT)가 병합 전 브랜치 전체를 보았고 판정은 병합 보류였다. 아홉 건 모두 받아들였다. 기각은 없다. 넷(1, 3, 4, 5번)은 23차의 고침이 남기거나 새로 만든 결함이다. 23차의 1번과 9번은 흉내였다. 같은 파일인지를 폴더 항목을 하나씩 열어 물었고, 이번 실행이 쓴 파일인지를 내용의 앞부분으로 짐작했다. 둘 다 지우고 운영체제가 아는 사실(항목의 신원, 긴 이름, 크기와 수정 시각)을 쓴다.

| # | 지적 | Python 판 | 처리 | 확인 |
|---|---|---|---|---|
| 1 | 다 쓴 파일을 다른 작업자가 줄이거나 비워 저장해도 되돌리기가 지운다 | 경로만 보고 지운다. 같은 손실 | 고침. 내용의 앞부분 비교를 지웠다. 이번 실행이 마지막으로 손댄 직후의 크기와 수정 시각을 적어 두고, 신원이 같고 둘이 그대로일 때만 지운다. 끝까지 쓴 파일은 내용도 같아야 한다(같은 길이의 저장이 수정 시각의 눈금 안에 끝나는 경우). 하나라도 다르거나 확인하지 못하면 지우지 않고 남았다고 알린다 | `undo_leaves_a_file_that_someone_else_cut_short_or_emptied`, `undo_removes_a_half_written_file_unless_someone_saved_it_since`. 잘못된 동작을 고정하던 23차의 테스트는 지웠다 |
| 2 | 숨김 파일이 섞인 산출물이 해시 검사를 통과하고 증명을 받는다 | 해당 없음 | 고침. 해시 대조 앞에 받은 것의 이름(`find`. 숨김 파일과 하위 폴더 포함)이 기대한 일곱과 정확히 같은지 본다. 일반 파일이 아닌 것이 있어도 멈춘다. 뒤 단계의 개수 확인도 `find` 로 바꿨다 | `test_a_hidden_file_or_a_folder_among_the_downloads_stops_the_check`, `test_no_later_step_counts_files_in_a_way_that_skips_hidden_ones` |
| 3 | Windows 에서 8.3 경로의 해석이 무관한 형제 파일의 권한과 잠금에 의존한다 | `Path.resolve` 가 운영체제에 묻는다 | 고침. 형제 항목을 여는 비교를 지웠다. Windows 에서만(`cfg(windows)`) 목록에 그대로 없는 이름을 `fs::canonicalize` 가 돌려준 경로의 마지막 이름으로 바꾼다. 그 항목만 읽기 권한 없이 연다. 링크는 `canonicalize` 가 따라가 링크 자체의 긴 이름을 얻지 못한다. 닮은 이름이 하나일 때만 그 이름이고 그 밖에는(짧은 이름으로 가리킨 링크) 오류다. 그대로 두면 보호 판정이 풀리기 때문이다. `unsafe` 와 새 crate 는 없고 `core-platform` 은 `same-file` 을 쓰지 않게 됐다 | Windows 전용 테스트 넷(`a_short_name_gives_the_long_name_written_on_disk`, `a_file_asked_by_its_short_name_gives_the_long_name`, `a_name_is_spelled_while_files_in_the_folder_are_locked`, `a_name_is_spelled_next_to_an_entry_that_denies_access`). Windows 대상 clippy 까지만 확인했다. 돌려 보지 못했다 |
| 4 | 새 전체 항목 비교가 macOS 에서 무관한 FIFO 를 열고 멈춘다 | 열지 않는다 | 고침. unix 는 닮은 이름만 `lstat` 의 장치와 inode 로 견준다. 아무것도 열지 않는다. 닮은 이름이 FIFO 인 경우(23차 이전부터 열었다)와 대상 없는 링크(전에는 적힌 이름으로 바꾸지 못했다)도 같은 길로 풀린다 | `spelling_a_name_never_opens_what_is_in_the_folder`(수정 전에는 시간 초과로 실패), `a_name_is_spelled_next_to_an_entry_that_cannot_be_opened` |
| 5 | `${x:-;#}` 뒤의 따옴표 섞인 보호 경로를 놓친다(`.e"nv"`) | 놓친다 | 고침. 어디가 주석인지를 셸만큼 알 수 없다(매개변수 확장, 확장 패턴, `[[ ]]` 안의 연산자 글자). 주석으로 읽은 줄을 실행되는 글로도 읽어, 공백과 연산자에서만 가르고 따옴표와 이스케이프 글자를 지운 낱말을 함께 낸다. 닫히지 않은 따옴표 때문에 공백으로만 가르는 길도 같은 꼴을 더한다. PowerShell 도 같다 | `shell::tests` 의 사례, `guard_judges_the_words_of_a_comment_too`. 시나리오 `hook:guard:bash-quoted-path-after-parameter-default`. `fuzz_guard.py` 의 조각에 이 꼴을 더했고 Python 판만 막은 것 0 |
| 6 | 대상 버전을 생략한 루트에서 이전 Python 으로 돌린 Python 판이 막던 외부 라이브러리를 허용한다 | 돌리는 Python 의 표를 쓴다. 3.11~3.14 로 돌리면 막는다 | 고침. 버전이 없으면 Python 판을 돌릴 수 있던 3.11(`hooks/_load.py`)부터 3.15 까지 모두에 있는 이름만 표준으로 본다. 3.11 뒤에 들어온 이름도, 3.15 에 없는 이름도 표준이 아니다. 어느 Python 으로 돌린 Python 판보다도 덜 막지 않는 가장 좁은 표다 | `a_module_added_to_the_standard_library_is_external_before_that_version`. 시나리오 `cli:python-module-newer-than-the-oldest-runtime` |
| 7 | Release 조회의 통신, 인증 오류를 Release 가 없는 것으로 본다 | 해당 없음 | 고침. `gh release view` 는 없음과 실패를 종료 코드로 가를 수 없다. Release 목록(`gh api --paginate`)을 받아 그 안에서 태그를 찾는다. 없다는 것은 조회가 성공하고 목록에 없을 때만 안다. 조회가 실패하면 멈춘다. 같은 태그의 Release 가 둘이어도 멈춘다 | `test_a_failed_lookup_of_the_release_is_not_read_as_no_release`, `test_two_releases_for_one_tag_are_not_published`. 가짜 `gh` 가 `--jq` 필터를 진짜 `jq` 로 돌린다 |
| 8 | 기존 초안에 남은 예상 밖의 첨부까지 공개한다 | 해당 없음 | 고침. 올린 뒤 초안의 첨부 이름이 이번에 올린 아홉과 정확히 같을 때만 공개한다. 낯선 첨부는 지우지 않고 멈춘다. 무엇인지 모르는 것을 자동으로 지우는 것보다 사람이 초안을 보고 지운 뒤 publish 를 다시 돌리는 쪽이 안전하다 | `test_a_draft_that_holds_a_file_this_run_did_not_upload_is_not_published`, `test_a_rerun_picks_up_where_the_release_stopped`(올리다 만 초안 포함) |
| 9 | except 없는 try-else-finally 가 되풀이되면 구문 검사 시간이 제곱으로 는다 | 해당 없음 | 고침. `else` 토큰을 파일 처음이 아니라 본문 끝의 자리(이분 탐색)에서부터 찾는다 | 그런 블록 4만 개인 파일의 `bcode check` 가 4.75초에서 0.02초, 8만 개는 0.03초다(release, macOS, 실측) |

1, 2, 4, 5, 6, 7, 8번은 테스트를 먼저 넣어 수정 전 코드에서 실패하는 것을 보고 고쳤다(실측). 9번은 수정 전후의 시간을 쟀다. 3번은 이 장비에서 재현할 수 없다. 근거는 리뷰의 코드 추적과 ef99b21 의 Windows CI 다. `crates/app/tests/check.rs` 여섯이 `C:\Users\Default User 에 접근할 권한이 없다` 로 실패했다. 러너의 임시 폴더(`C:\Users\RUNNER~1\...`)의 짧은 이름을 풀다가 `C:\Users` 의 접근이 거부되는 정션을 연 것이다.

**Python 판 대비.** 아홉 건 모두 같거나 더 엄격하다. 더 엄격해져 새로 생긴 차이는 둘이고 `expected_diffs.toml` 에 미승인으로 올렸다. `hook:guard:bash-quoted-path-after-parameter-default`(`shell-comment`)와 `cli:python-module-newer-than-the-oldest-runtime`(`stdlib-table`)이다. 뒤의 것은 3.15 로 돌린 Python 판과의 차이다. 3.12 부터 3.15 사이에 들어온 표준 라이브러리 이름(`profiling`, `annotationlib`, `compression` 과 밑줄로 시작하는 내부 모듈)을 버전을 적지 않은 루트의 domain 이 import 하면 Rust 만 A08 이다. 3.11 로 돌린 Python 판과는 같다. 3층 비교는 macOS 에서 286개 시나리오, 같다 270, 예외 밖의 차이 0, 쓰이지 않은 예외 0, 미승인 예외로만 설명되는 것 16 이다(실측).

**남은 위험.**

- Windows 에서는 아무것도 돌리지 못했다. 3번의 `canonicalize` 가 짧은 이름과 끝의 점을 긴 이름으로 돌려주는 것, 잠긴 파일과 접근이 거부되는 형제 옆에서 실패하지 않는 것은 Windows 전용 테스트 넷이 CI 에서 처음 확인한다(추정). 그 테스트 가운데 하나는 `cmd` 의 `%~sI` 로 짧은 이름을 얻는다. 그 명령줄도 돌려 보지 못했다.
- Windows 에서 짧은 이름이나 끝에 점을 붙인 이름으로 가리킨 심볼릭 링크와 정션은 오류다. 링크 자체의 긴 이름을 `unsafe` 없이 얻는 길이 표준 라이브러리에 없다. 막는 쪽이라 놓치지는 않는다.
- Windows 의 `canonicalize` 는 하드 링크가 여럿인 파일에서 연 이름이 아닌 다른 이름을 돌려줄 수 있다(추정. 확인하지 못했다). Python 판의 `Path.resolve` 도 같은 호출을 쓴다.
- 1번은 쓰다 실패한 파일을 크기와 수정 시각으로만 가린다. 그런 파일을 다른 작업자가 같은 길이로, 수정 시각의 눈금 안에 고쳐 저장하면 가리지 못한다. 확인한 뒤 지우기 전에 저장된 것도 여전히 가리지 못한다. Windows 가 쓰기 직후의 수정 시각을 핸들을 닫을 때 다시 고친다면 되돌리기가 만든 파일을 지우지 않고 남았다고 알린다(추정. 지우지 않는 쪽이라 손실은 없다).
- 5번은 주석으로 읽은 그 줄만 실행되는 글로 다시 읽는다. 주석으로 잘못 읽은 줄에서 열린 따옴표가 다음 줄로 넘어가고 그 뒤의 따옴표가 짝이 맞게 보이도록 적은 명령은 여전히 놓칠 수 있다(추정. 반례를 만들지는 못했다). 명령 전체를 따옴표 없이 읽으면 막을 수 있지만 `git commit -m "fix .env loading"` 같은 명령까지 막는다.
- 5번 뒤에는 주석에 따옴표로 감싼 글이 있으면 따옴표를 벗겨 이은 낱말도 판정한다. 주석의 글이 우연히 보호 경로가 되면 막힌다(23차의 `hook:guard:bash-comment` 와 같은 방향).
- 6번 뒤에는 버전을 적지 않은 루트에서 3.12 뒤에 들어온 표준 라이브러리 모듈을 domain 이 쓰면 A08 이다. 루트에 `python = "3.x"` 를 적으면 그 버전의 표로 본다. 사용자가 승인할 차이다.
- 7, 8번의 `gh api --paginate` 가 쪽마다 `--jq` 를 적용하는 것, 초안이 목록에 나오는 것, `gh release view --json assets` 가 초안을 찾는 것은 돌려 보지 않았다(추정). 가짜 `gh` 는 그렇게 동작한다고 가정한다. 8번은 첨부의 이름만 견주고 내용은 공개 뒤의 `verify_release.sh` 가 본다. `release.yml` 은 여전히 한 번도 돌리지 않은 초안이다.

## 부록 Y. 25차 독립 리뷰 지적 10건 처리

대상은 498b8f8 이다. 리뷰는 Codex(GPT)가 병합 전 브랜치 전체를 보았고 판정은 병합 보류였다. 열 건 모두 받아들였다. 기각은 없다. 둘(1번과 4번)은 같은 부류가 22차부터 차례마다 나온 것이다. 고침을 하나 더하지 않고 그 고침들이 함께 기대던 전제를 버렸다.

- **1번의 전제.** "여럿이 쓰는 폴더에서 이번 실행이 만든 것만 골라 안전하게 지울 수 있다." 신원(22차), 내용의 앞부분(23차), 크기와 수정 시각과 내용(24차)을 차례로 견줬고 그때마다 견주지 못하는 순간이 나왔다. 견주기와 지우기를 한 번에 하는 호출이 없으므로 이 전제는 고칠 수 없다. 지울 일이 없게 했다.
- **4번의 전제.** "따옴표와 주석이 어디서 열리고 닫히는지를 셸만큼 읽을 수 있고, 못 읽는 자리에만 읽기를 하나 더하면 된다." 주석 안의 글(23차), 주석으로 읽은 줄의 따옴표를 벗긴 꼴(24차)을 더했고 25차에 `$'..'` 와 줄 이어쓰기가 나왔다. 고치기 전 코드에서 `` echo `cat .env` ``, `cat {.env,x}`, `cat $'it\'s' .env $'it\'s'` 도 놓치는 것을 확인했다(실측. 셋 다 Bash 는 `.env` 를 넘긴다). 그 자리를 읽지 않는 판정을 더했다.

| # | 지적 | Python 판 | 처리 | 확인 |
|---|---|---|---|---|
| 1 | 쓰기 실패 직후 다른 작업자가 저장한 내용을 이번 실행의 것으로 적고 지운다 | 경로만 보고 지운다. 같은 손실 | 구조를 바꿨다. 임시 폴더에 전부 만든 뒤 제자리에 놓고, 놓은 것은 다시 지우지 않는다(12절). 쓰기 실패는 임시 폴더 안의 일이라 제자리에 아무것도 없다. 신원, 크기, 수정 시각, 내용을 견주던 코드와 그 단위 테스트 열일곱을 지웠다. `libc`, `same-file`, `winapi-util` 의존도 빠졌다 | `a_failure_before_anything_is_placed_leaves_the_folder_as_it_was`, `a_folder_that_does_not_exist_yet_appears_whole`, `files_are_added_next_to_what_the_folder_already_holds`, `a_failure_while_placing_keeps_what_was_placed_and_a_rerun_finishes`, `what_is_placed_has_ordinary_permissions`, `nothing_to_create_touches_nothing` |
| 2 | 파일을 만든 뒤 메타데이터 조회가 실패해도 성공을 돌려준다 | 해당 없음 | 1번으로 없어졌다. 메타데이터를 적어 두는 단계가 없다. 임시 폴더 만들기, 쓰기, 놓기, 임시 폴더 지우기의 실패는 모두 오류로 끝난다. 임시 폴더를 지우지 못하면 파일을 다 놓았어도 1 로 끝나고 그 자리를 알린다 | `files.rs` 에 `.ok()` 로 오류를 버리는 자리가 없다. 임시 폴더 지우기의 실패는 `staging_left` 로 나간다 |
| 3 | Unix 에서 있는 항목인데 닮은 이름으로 찾지 못한 별칭을 그대로 돌려준다(VFAT 의 `keystore.properties.`) | 요청한 이름을 그대로 쓴다. 같은 놓침 | 고침. 닮지 않은 이름도 `lstat` 의 장치와 inode 로 견준다(열지 않는다). 같은 항목인 이름이 하나면 그 이름이고, 없거나 여럿이면(하드 링크) 오류다. 닮은 이름이 같은 항목이면 전과 같이 그 이름이다 | `an_alias_that_does_not_look_like_any_listed_name_is_never_passed_through`(고르는 규칙의 단위 테스트). VFAT 에서 돌려 보지 못했다 |
| 4 | `.e$'nv'` 와 줄 이어쓰기로 적은 보호 경로를 놓친다 | 놓친다 | 고침. 명령 전체를 따옴표와 주석의 자리를 읽지 않고 가른 낱말로도 판정한다(4.5절). 주석과 닫히지 않은 따옴표에만 쓰던 읽기(`comment_words`, `unquoted`)는 이것이 대신해 지웠다. `fuzz_guard.py` 에 Bash 가 기준인 검사를 더했다 | `a_protected_path_is_found_wherever_quotes_and_comments_seem_to_open`, `flat_words_do_not_depend_on_where_quotes_and_comments_open`. fuzz 는 씨앗 1 에서 고치기 전 446개 놓침, 고친 뒤 0개(Bash 가 보호 경로를 넘긴 1565개 가운데. 실측) |
| 5 | 일반 파일인지 보는 `find` 가 실패해도 검사를 통과한다 | 해당 없음 | 고침. 명령 치환을 대괄호 안에 두지 않고 대입문으로 받는다. 같은 꼴 셋을 모두 바꿨다 | `test_a_find_that_fails_stops_the_check`, `test_no_command_substitution_sits_inside_a_test` |
| 6 | 실제 배포 셸(`bash -e`)에서는 파이프 앞쪽의 실패가 가려진다 | 해당 없음 | 고침. 워크플로 `defaults` 에 `shell: bash` 를 두어 모든 단계가 `bash --noprofile --norc -eo pipefail` 로 돈다. 단계마다 적던 `shell` 은 지웠다. 테스트는 워크플로가 고른 옵션으로 단계를 돌린다 | `test_every_run_step_gets_bash_with_pipefail`, `test_an_asset_listing_that_fails_after_printing_every_name_is_not_published`. `defaults` 를 지우면 셋이 실패한다(실측) |
| 7 | 첨부를 검증한 초안과 공개하는 Release 가 같은 것인지 보지 않는다 | 해당 없음 | 고침. 초안을 목록 조회나 생성(`gh api --method POST`)에서 얻은 id 로 붙든다. 올린 뒤 그 id 가 아직 이 태그의 초안인지와 그 id 의 첨부를 보고, 같은 id 를 공개한다(`gh api --method PATCH`) | `test_a_draft_swapped_for_another_under_the_same_tag_is_not_published`. 태그로 다시 찾게 되돌리면 실패한다(실측) |
| 8 | 태그를 jq 식에 끼워 넣어 큰따옴표가 든 태그에서 조회가 깨진다 | 해당 없음 | 고침. `gh api` 의 답을 `jq --arg tag` 로 거른다 | `test_a_tag_with_a_double_quote_is_looked_up_as_text` |
| 9 | Windows 의 짧은 이름 조회 명령이 실패해도 테스트가 성공한다 | 해당 없음 | 고침. `cmd` 의 종료 상태와 빈 출력을 실패로 본다. 접근 거부 회귀 테스트도 없다는 답만 건너뛰는 까닭으로 받는다 | Windows 대상 clippy 까지만 확인했다. 돌려 보지 못했다 |
| 10 | 따옴표로 감싼 보호 경로 하나에 A10 이 두 번 나온다 | 한 낱말에 한 번 | 고침. 4번으로 같은 글을 두 번 읽는 자리가 없어졌다. 따옴표를 읽지 않고 가른 낱말은 이미 걸린 낱말에 들어 있으면 더하지 않는다 | `a_path_is_reported_once_however_many_ways_it_was_read`. 시나리오 `hook:guard:bash-whole-quoted-path-after-parameter-default` |

**`new-service` 계약과 이미 있는 레포.** 부모의 결정은 "결과물을 임시 폴더에 만들고 대상이 없을 때 한 번의 이름 바꾸기로 놓는다"였다. 계약을 확인하니 대상 폴더는 이미 있어도 된다. 기존 소스가 있는 레포에 설정을 더하는 것이 이 명령의 쓰임이고(`skills/new-service/SKILL.md`), 같은 입력으로 다시 돌리면 없는 파일만 만든다. 그래서 둘로 나눴다. 대상이 없으면 폴더째 한 번에 놓는다(전부 놓이거나 아무것도 놓이지 않는다). 대상이 있으면 없는 폴더와 파일을 하나씩, 덮어쓰지 않는 방식으로 놓는다. 이 경우 놓는 도중의 실패는 앞서 놓은 것을 남긴다. 되돌리면 버린 전제로 돌아가기 때문이다. 놓기 전에 걸러지는 실패(폴더 자리에 파일, 링크인 중간 폴더, 이미 있는 파일)에서는 아무것도 놓지 않는다.

**Python 판 대비.** 열 건 모두 같거나 더 엄격하다. 다른 점은 셋이다.

- `new-service` 가 이미 있는 레포에서 놓는 도중에 실패하면 Rust 판은 놓은 것을 남기고 알린다. Python 판은 만든 것을 경로로 지운다. 기존 시나리오 열넷은 두 판이 같다(`new-service:folder-cannot-be-made` 는 전부터 있던 문구 차이 그대로다). 놓는 도중의 실패를 만드는 시나리오는 두지 않았다. 한 폴더만 쓸 수 없게 해야 하고 `expected_diffs.toml` 은 출력만 적는다. 사용자가 승인할 차이다.
- guard 가 더 막는 명령 여덟을 시나리오와 미승인 예외(`shell-flat`)로 올렸다. 3층 비교는 macOS 에서 295개 시나리오, 같다 271, 예외 밖의 차이 0, 쓰이지 않은 예외 0, 미승인 예외로만 설명되는 것 24 다(실측).
- 3번은 Python 판이 통과시키던 별칭 경로를 오류로 막는다. 시나리오는 없다(VFAT 볼륨이 필요하다).

**남은 위험.**

- 4번 뒤 guard 는 따옴표 안의 글에 낱말로 적힌 보호 경로도 막는다. `git commit -m "fix .env loading"`, `echo "see .env"`, `docker run --env-file=.env app`, `git show HEAD:.env` 가 그렇다. 부록 X 가 "막을 수 있지만 이런 명령까지 막는다"며 하지 않은 것을 이번에 했다. 따옴표의 자리를 믿는 한 같은 부류의 놓침이 다시 나오기 때문이다. 덜 막는 쪽을 원하면 이 읽기를 빼고 놓침을 받아들여야 한다. 사용자가 정할 일이다.
- guard 는 값을 계산해야 아는 인자를 보지 않는다. `cat .e*`, `x=.e; cat ${x}nv`, `cat $(printf .env)`, `cat $'\x2eenv'` 는 통과한다(Python 판도 같다). fuzz 의 재료에도 없다.
- 파일 이름에 공백이나 가르는 글자(`{ } , = # :`)가 든 보호 경로는, 셸의 낱말 읽기가 따옴표를 잘못 읽은 자리에서는 조각으로만 판정된다. 지금의 보호 패턴은 모두 `**/` 로 시작해 조각의 끝부분으로도 걸린다(추정. 패턴을 바꾸면 다시 봐야 한다).
- fuzz 의 Bash 기준 검사는 macOS 의 `/bin/bash` 3.2 로만 돌렸다. Linux CI 의 Bash 5 에서 넘기는 인자가 달라지는 명령이 있으면 거기서 처음 드러난다(추정).
- 1번의 새 구조는 Windows 에서 돌려 보지 않았다. 폴더의 이름 바꾸기가 방금 쓴 파일을 든 폴더에서 실패하지 않는지, 하드 링크가 되는지는 CI 가 처음 확인한다(추정). 하드 링크가 없는 파일시스템과 남는 임시 폴더는 12절에 적었다.
- 3번은 VFAT 에서 돌려 보지 못했다. 끝에 점을 붙인 이름의 `lstat` 이 같은 inode 번호를 돌려준다는 것은 리뷰가 든 커널 코드에서 읽은 것이다(추정). 다르면 오류로 막힌다. 놓치지는 않는다.
- 7번의 `gh api --method POST` 로 만든 초안에 `gh release upload <태그>` 가 올리는 것, 초안의 `tag_name` 이 답에 그대로 오는 것, `--paginate` 의 답을 `jq` 가 쪽마다 읽는 것은 돌려 보지 않았다(추정). 가짜 `gh` 는 그렇게 동작한다고 가정한다. 올리기는 여전히 태그로 초안을 찾는다. 그 사이에 초안이 바뀌면 붙든 id 의 검증에서 멈춘다. 검증과 공개 사이에 같은 id 의 첨부가 바뀌는 것은 가리지 못하고 공개 뒤의 `verify_release.sh` 가 본다. `release.yml` 은 여전히 한 번도 돌리지 않은 초안이다.

## 부록 Z. 26차 독립 리뷰 지적 11건 처리

대상은 498b8f8..361f4b9 다. 리뷰는 Codex(GPT)가 보았고 판정은 병합 보류였다. 여덟 건을 고쳤고 셋(1, 2, 9번)은 범위 밖으로 정했다. 5번은 고치지 못해 한계로 적었다. 리뷰에 없던 결함 둘을 함께 고쳤다.

**범위 밖으로 정한 부류.** 1, 2, 9번은 "실행 중에 다른 프로세스가 임시 폴더나 중간 폴더를 바꿔치기한다"는 경합이다. 22차부터 이 부류는 고칠 때마다 다음 지적을 낳았다. `new-service` 는 한 사용자가 한 번 실행하는 생성 명령이고 Python 판에는 동시 작업자에 대한 보호가 없다. 같은 대상 경로를 다른 프로세스가 동시에 바꾸는 상황은 지원하지 않고 그 결과는 정의하지 않는다(12절, `skills/new-service/SKILL.md`). 코드는 바꾸지 않았다. 이미 있는 단순한 보호는 그대로다.

| # | 지적 | Python 판 | 처리 | 확인 |
|---|---|---|---|---|
| 1 | 임시 폴더가 교체되면 다른 작업자의 폴더를 지운다 | 임시 폴더가 없다. 만든 파일을 경로로 지운다 | 범위 밖(위) | 없음 |
| 2 | 중간 폴더의 링크 검사 뒤에 폴더가 링크로 바뀌면 레포 밖에 놓는다 | 링크를 검사하지 않고 따라간다 | 범위 밖(위). 실행 전에 있던 링크는 전처럼 거절한다 | `nothing_is_created_through_a_linked_folder` |
| 3 | 별칭을 디스크 이름으로 바꾸며 Python 판이 막던 보호 경로를 허용한다(`CERTIF~1.pem`) | 요청한 글자의 `.pem` 으로 막는다 | 고침. Python 판 대비 회귀였다. 경로를 디스크 표기와 Python 판의 표기 둘로 풀고(4.2절) guard 가 두 표기 모두로 A10 과 A09 를 판정한다. 하나라도 걸리면 막는다. 보고는 걸린 표기로 한 번 한다. 별칭으로 가리킨 `archcheck.toml` 은 Python 판처럼 설정 파일 자신으로 보지 않는다 | `an_alias_is_judged_by_the_asked_spelling_too`(판정), `the_legacy_spelling_keeps_an_alias_and_takes_an_alike_name`(이름 고르기), `the_legacy_spelling_is_made_relative_to_the_same_config_folder`(설정 폴더 기준 경로). 별칭을 받아 주는 볼륨에서는 돌려 보지 못했다(아래) |
| 4 | Release 의 id 를 검증하기 전에 태그로 첨부를 덮어쓴다 | 해당 없음 | 고침. 올리기 전에 붙든 id 가 아직 이 태그의 초안인지 본다. 같은 이름의 첨부는 그 초안의 목록에서 얻은 첨부 id 로 지우고, 그 Release 의 `upload_url` 로 올린다. 태그로 Release 를 찾는 명령은 publish 작업에 남지 않는다 | `test_a_release_swapped_in_under_the_same_tag_keeps_its_own_files`, `test_no_step_reaches_a_release_by_its_tag`, `test_a_rerun_picks_up_where_the_release_stopped`. 가짜 `gh` 로 돌렸다 |
| 5 | Windows 에서 임시 폴더가 실행자 전용이 아니다 | 임시 폴더가 없다 | 한계로 적었다(아래, 12절) | 없음 |
| 6 | 이미 있는 하위 폴더의 권한 정책이 새 파일에 적용되지 않는다 | 그 폴더에 바로 만들어 그 폴더의 기본값을 따른다 | 고침. 임시 폴더를 레포 루트 하나가 아니라 놓을 자리마다 그 폴더 안에 만든다. 그 폴더가 새 파일에 물려주는 것(그룹, 기본 ACL)이 임시 폴더를 거쳐 내려온다 | `a_file_in_an_existing_folder_inherits_what_that_folder_gives`. 고치기 전에는 그룹이 루트의 것이었다(실측). 기본 ACL 은 재지 않았다(추정) |
| 7 | 닫을 때에야 알려지는 쓰기 오류를 놓치고 성공한다 | `with open` 이 닫으며 오류를 낸다 | 고침. 만든 파일마다 `sync_all` 로 오류를 받는다. 하드 링크가 없어 내용을 옮기는 길도 같다 | 코드로만 확인했다. 닫을 때 실패하는 파일시스템을 만들지 못했다 |
| 8 | 임시 폴더를 레포 루트에만 만들어 하위 마운트에서는 다시 돌려도 끝나지 않는다 | 최종 폴더에 바로 만든다 | 고침. 6번과 같은 변경이다. 임시 폴더가 놓을 자리와 같은 폴더라 같은 파일시스템이다. 쓸 수 없는 폴더에 놓을 것이 있으면 이제 아무것도 놓기 전에 실패한다 | `a_file_is_added_to_a_folder_under_a_root_that_cannot_be_written`, `a_folder_that_cannot_be_written_fails_before_anything_is_placed`. 소스 루트를 다른 볼륨(HFS+ 디스크 이미지)으로 마운트해 쟀다. 고치기 전 실행 파일은 두 번 모두 `Cross-device link` 로 1, 고친 뒤는 0 이다(실측) |
| 9 | 놓기 직전에 생긴 빈 폴더를 갈아 치우며 그 폴더의 권한을 없앤다 | `mkdir(exist_ok=True)` 라 그 폴더를 그대로 쓴다 | 범위 밖(위) | 없음 |
| 10 | 같은 항목인 이름이 닮은 후보 여럿이면 폴더 목록의 순서로 고른다 | 목록에서 먼저 나온 이름을 고른다. 같은 결함 | 고침. 같은 항목인 닮은 이름이 여럿이면 고르지 않고 오류다. guard 는 그 호출을 막고 구조 검사는 경로를 확인하지 못했다고 알린다 | `two_alike_names_for_one_entry_are_not_picked_by_listing_order` |
| 11 | 따옴표 안에 다른 따옴표 글자가 든 경로에 A10 이 두 번 나온다(`cat "team's.pem"`) | 한 번 | 고침. 이미 걸린 낱말에 든 조각인지 견줄 때 따옴표 글자도 뺀다. 막는 판정은 그대로다 | `a_path_is_reported_once_however_many_ways_it_was_read` |

**5번을 고치지 못한 까닭.** 본 길은 셋이고 모두 막혔다.

- 접근 권한을 정해 폴더를 만드는 호출(`CreateDirectoryW` 의 보안 설명자)은 표준 라이브러리에 없다. 쓰려면 `unsafe` 나 그것을 감싼 crate 가 필요하고 workspace 는 `unsafe_code = "forbid"` 다(25차에 `winapi-util` 의존을 뺐다).
- 사용자 프로필 아래(`%TEMP%`)에 만들면 실행자 전용이지만 놓을 자리와 다른 볼륨일 수 있다. 이름 바꾸기와 하드 링크가 볼륨을 넘지 못해 8번이 되돌아온다. 놓을 폴더가 물려주는 권한도 받지 못해 6번이 되돌아온다.
- `icacls` 로 임시 폴더의 상속을 끊으면 그 안에 만든 파일이 실행자 전용 권한을 갖고, 놓아도 바뀌지 않는다(리뷰 6번이 든 `CreateHardLinkW` 문서). 놓을 폴더의 정책보다 좁은 파일이 남아 6번과 어긋난다.

임시 폴더에 쓸 수 있는 사용자는 놓을 폴더에도 쓸 수 있다. 권한을 그 폴더에서 물려받기 때문이다. 그 사용자는 놓인 뒤의 파일도 바꿀 수 있으므로 임시 폴더를 잠가도 막는 것은 놓기 전의 짧은 동안뿐이다. 범위 밖으로 정한 부류와 같다. Windows 에서 돌려 본 것은 없다(추정).

**리뷰에 없던 결함 둘.**

- 하드 링크가 없는 파일시스템에서 `new-service` 가 이미 있는 폴더에 파일을 하나도 놓지 못했다. FAT32 디스크 이미지에서 Python 판은 0, 고치기 전 Rust 판은 `Operation not supported` 로 1 이었다(실측). 부록 Y 는 이것을 남은 위험으로 적었지만 Python 판보다 덜 되는 것이라 고쳤다. 하드 링크가 `AlreadyExists` 가 아닌 까닭으로 실패하면 `create_new` 로 새 파일을 열어 내용을 옮긴다. 있던 파일은 덮어쓰지 않는다. 고친 뒤 같은 이미지에서 0 이고 다시 돌려도 0 이다(실측). 단위 테스트는 `a_file_is_copied_into_place_without_overwriting` 이다.
- Python 판 `scripts/new_service.py` 의 `folder_names()` 가 템플릿에 `## 폴더 이름` 절이 없으면 traceback 을 냈다(89080e7). Rust 판과 같은 한 문장을 내고 1 로 끝난다. `test_a_template_without_the_folder_name_section_is_one_sentence_and_nothing_is_made`.

**테스트가 바뀐 곳.** `a_failure_while_placing_keeps_what_was_placed_and_a_rerun_finishes` 는 `.claude` 를 쓸 수 없게 해 놓는 도중의 실패를 만들었다. 8번 뒤에는 그 폴더에 임시 폴더를 만들지 못해 놓기 전에 실패한다. 그 테스트는 새 동작을 보는 `a_folder_that_cannot_be_written_fails_before_anything_is_placed` 로 바꿨다. 놓는 도중의 실패(놓기 직전에 같은 이름이 생겼다)는 포트 밖에서 만들 수 없어 `files.rs` 의 단위 테스트 `a_failure_while_placing_keeps_what_was_placed_and_overwrites_nothing` 이 본다.

**Python 판 대비.** 고친 여덟 건은 모두 같거나 더 엄격하다. 3층 비교는 macOS 에서 295개 시나리오, 같다 271, 예외 밖의 차이 0, 쓰이지 않은 예외 0, 미승인 예외로만 설명되는 것 24 다(실측. 부록 Y 와 같은 수다). 달라진 점은 둘이다. 10번은 Python 판이 통과시키던 경로를 오류로 막는다. 8번 뒤 쓸 수 없는 폴더에서의 실패는 놓기 전에 일어나 아무것도 남기지 않는다(Python 판은 만든 것을 경로로 지운다. 끝 상태는 같다).

**남은 위험.**

- 3번은 별칭을 받아 주는 볼륨에서 돌려 보지 못했다. macOS 의 FAT32 는 8.3 짧은 이름과 끝의 점으로 파일을 열지 않는다(실측. `CERTIF~1.PEM`, `keystore.properties.` 모두 없다고 답한다). 경로 풀기에서 guard 까지 이어지는 길은 표기를 직접 넣은 테스트 셋으로 나눠 확인했다. Linux 의 VFAT 과 Windows 에서 처음 이어서 돈다(추정).
- 3번의 Python 판 표기는 "닮은 이름이면 디스크의 이름, 아니면 요청한 글자"로 만든다. Python 판은 닮은 이름을 `samefile` 로(링크를 따라가) 견줬고 Rust 판은 `lstat` 으로 견준다. 닮은 이름의 링크에서 두 판의 표기가 다를 수 있다. 그 차이는 대소문자와 정규화뿐이고 보호 패턴은 대소문자를 접어 견준다(추정).
- 10번 뒤, 대소문자만 구분하는 볼륨에서 닮은 이름의 하드 링크 둘을 분해형 이름으로 가리키면 guard 가 그 호출을 막고 구조 검사는 오류로 끝난다. 폴더에 적힌 이름 그대로 가리키면 전과 같다.
- 4번의 `gh api` 가 `upload_url`(`uploads.github.com`)에 인증을 붙여 파일을 올리는 것, 같은 이름의 첨부가 있으면 거절하는 것, 첨부를 id 로 지우는 것은 돌려 보지 않았다(추정). 가짜 `gh` 는 그렇게 동작한다고 가정한다. 붙든 id 가 초안인지 본 뒤 올리기까지의 사이에 같은 id 가 공개되는 것은 가리지 못한다. 올린 뒤의 검증에서 멈춘다. `release.yml` 은 여전히 한 번도 돌리지 않은 초안이다.
- 6번의 기본 ACL 은 Linux 의 규칙(새 폴더는 부모의 기본 ACL 을 물려받고 그 안의 새 파일에 물려준다)에서 읽은 것이다(추정). 잰 것은 그룹뿐이다.
- 7번의 `sync_all` 은 파일마다 디스크에 쓰기를 기다린다. 다섯 파일이라 재지 않았다. `fsync` 를 받지 않는 파일시스템에서는 Python 판이 만들던 파일을 만들지 못할 수 있다(추정).
- 6, 8번 뒤 임시 폴더가 놓을 자리마다 생긴다. 실행이 죽으면 여러 폴더에 `.bcode-new-service-<pid>-<번호>` 가 남는다(12절).

## 부록 AA. 27차 독립 리뷰 지적 9건 처리

대상은 361f4b9..fddf324 다. 리뷰는 Codex(GPT)가 보았고 판정은 병합 보류였다. 아홉 건을 모두 받아들였다. 1, 2번과 3, 4, 7번은 하나씩 막지 않고 그 지적들이 함께 딛고 있던 전제를 버렸다.

**버린 전제 하나. 보호 판정은 경로를 표기 하나로 정규화한 뒤에 한다(1, 2번).** 23차부터 다섯 차례 이 전제 위에서 고쳤고 차례마다 정규화한 표기가 Python 판의 표기와 어긋나는 입력이 나왔다. 26차에 표기를 둘로 늘렸지만 고르는 것은 그대로였다. 이제 고르지 않는다. 파일의 끝마다 얻을 수 있는 표기를 모두 내고 하나라도 걸리면 막는다(4.2절, 4.5절). Python 판의 표기는 `archcheck.py` 의 함수를 그대로 옮겨 얻는다. 그 표기가 언제나 후보에 있으므로 이 판정이 Python 판보다 덜 막으려면 옮긴 절차가 Python 판과 달라야 한다. `Spelled`, `legacy_name`, `FileEnds::legacy_spelling`, `Target::legacy` 와 조각 수를 맞춰 상대 경로를 잘라 내던 계산을 지웠다.

**버린 전제 둘. `new-service` 는 임시 폴더에 만든 뒤 제자리에 놓는다(3, 4, 7번).** 25차에 넣었고 26차에 임시 폴더의 자리를 옮겼다. 27차의 셋이 모두 이 구조에서 나왔다. 4번은 구조의 한계다. 파일이 폴더에서 물려받는 것은 만든 자리에서 정해지고, 하드 링크나 이름 바꾸기는 그것을 다시 계산하지 않는다. Windows 만의 일도 아니다. macOS 에서 재현했다(12절). 표준 라이브러리에는 놓인 파일의 권한을 놓인 폴더 기준으로 다시 계산시키는 호출이 없다. 부모가 든 대안은 "Windows 에서, 이미 있는 폴더에 파일을 놓을 때만 그 자리에 바로 만든다"였다. 모든 운영체제에서, 폴더까지 바로 만드는 쪽을 골랐다. 까닭은 셋이다. macOS 에서도 같은 결함이 재현된다. 새 폴더도 부모가 한 세대만 물려주는 것을 임시 폴더를 거치며 잃는다(추정. 파일로만 쟀다). Windows 에서만 다른 길을 타면 그 길은 이 장비에서 돌려 볼 수 없다. 잃는 것은 둘이다. 쓰기 오류가 나도 제자리에 아무것도 없던 성질, 그리고 새 레포의 폴더가 한 번에 나타나던 성질이다. 만들기 전에 알 수 있는 실패는 먼저 모두 살펴 전처럼 아무것도 남기지 않는다. 임시 폴더, 하드 링크, 대체 복사, `CreateFailure::staging_left` 를 지웠다.

| # | 지적 | Python 판 | 처리 | 확인 |
|---|---|---|---|---|
| 1 | Windows 에서 폴더와 파일을 모두 8.3 별칭으로 적으면 A09 를 놓친다(`GENERA~1/CONFIG~1.TOM`, `generated = ["generated/*.tom"]`) | 폴더는 긴 이름으로 풀고 파일은 요청한 글자로 둔 `generated/CONFIG~1.TOM` 으로 막는다 | 고침(위). 그 표기가 Python 판의 표기로 먼저 나온다 | `a_file_is_blocked_when_any_of_its_spellings_is`(판정), `a_file_asked_by_short_names_keeps_the_spelling_the_python_guard_judged`(`cfg(windows)`. 돌려 보지 못했다) |
| 2 | 대소문자를 구분하지 않는 볼륨에서 대상 없는 링크 `AUTO.ts` 를 `auto.ts` 로 고치면 A09 를 놓친다(`generated = ["[!A]*.ts"]`) | `samefile` 이 실패해 요청한 `auto.ts` 로 막는다 | 고침(위) | 고치기 전에 Python 판 2, Rust 판 0 으로 끝나는 것을 보았다(실측). `a_dangling_link_asked_in_another_case_is_judged_by_the_asked_name_too`(실행 파일), `a_dangling_link_asked_in_another_case_keeps_the_asked_name_too`(표기), `hook:guard:dangling-link-in-other-case`(두 판 비교) |
| 3 | 하드 링크가 지원되지 않는다는 것 밖의 I/O 오류도 복사 성공으로 숨긴다 | 하드 링크를 쓰지 않는다 | 없어졌다(위). 하드 링크도 대체 복사도 없다 | 없음 |
| 4 | Windows 에서 한 세대만 상속하는 ACL 이 최종 파일에 적용되지 않는다 | 최종 폴더에 바로 만든다 | 고침(위). 만들 자리에 바로 만든다 | `a_file_gets_the_acl_its_folder_gives_only_to_its_own_files`(macOS). Windows 에서는 돌려 보지 못했다 |
| 5 | `release.yml` 이 같은 id 의 초안이 공개된 뒤에도 첨부를 지우고 바꾼다 | 해당 없음 | 고침. 첨부를 하나 지우거나 올릴 때마다 바로 앞에서 붙든 id 가 아직 이 태그의 초안인지 본다. 아니면 멈춘다 | `test_a_draft_published_by_someone_else_midway_keeps_its_files`. 가짜 `gh` 가 몇 번째 조회 앞에서 초안을 공개한다. 지우기와 올리기마다 바로 앞에 조회가 있는지는 모든 시나리오에서 본다 |
| 6 | Windows 의 임시 경로에 8.3 이름이 있으면 대소문자 테스트가 실패한다 | 해당 없음 | 없어졌다. 실패한 단언은 `legacy_spelling` 의 것이고 1, 2번으로 지워졌다. 그 자리에 넣은 `every_spelling_of_a_file_is_given` 은 기준 폴더를 디스크 표기로 바꾼 뒤 견준다 | fddf324 의 Windows CI 가 이 단언에서 실패했다. 고친 뒤에는 Windows 에서 돌려 보지 못했다 |
| 7 | 대체 복사가 도중에 실패하면 남은 파일과 안내가 다르다 | 만든 파일을 경로로 지운다 | 고침. 대체 복사는 없어졌다. 같은 일이 쓰기 실패에서 생긴다. 덜 찬 파일을 `CreateFailure::partial` 로 알리고 지운 뒤 다시 돌리라고 적는다 | `a_file_that_could_not_be_filled_is_reported_as_left_partial` |
| 8 | 따옴표 중복 제거가 한 경로를 두 번 보고하고 다른 경로를 합친다 | 낱말마다 한 번 보고한다 | 고침. 낱말이 명령에서 차지한 바이트 범위를 함께 내고 범위가 겹치는 낱말만 같은 것으로 본다. 막는지 여부는 그대로다 | `a_path_is_reported_once_however_many_ways_it_was_read`, `two_protected_paths_at_different_places_are_both_reported`. `fuzz_guard.py` 놓침 0 |
| 9 | 그룹 상속 테스트가 `id` 의 실패를 생략으로 처리한다 | 해당 없음 | 고침. 종료 상태를 보고, 읽을 수 없는 것을 내거나 아무것도 내지 않으면 실패한다 | 테스트 자신 |

**Python 판보다 더 막는 곳.** 모두 표기를 더 보아 생긴다. 승인받지 않았다. 두 판 비교의 시나리오 296개에서는 새 차이가 나오지 않아 예외 파일에 더한 것은 없다(실측).

- 요청한 글자 그대로의 표기로도 판정한다. 링크인 폴더를 거친 경로(`gen -> real` 일 때 `gen/x.ts`)는 Python 판이 링크를 푼 `real/x.ts` 로만 보았다. Rust 판은 `gen/x.ts` 로도 본다. `generated = ["gen/**"]` 이면 막는다. 그 표기의 위에서 찾은 `archcheck.toml` 이 링크를 푼 자리의 것과 다른 파일일 수 있고, 그 파일이 깨져 있으면 A09 로 막는다.
- 표기를 얻다가 난 오류(권한, 그 밖의 I/O)는 호출을 막는다. Python 판은 `disk_name` 안의 오류를 요청한 글자로 바꾸고 판정을 이어 갔다.
- 깨진 `archcheck.toml` 자신을 고치는 호출은 Python 판의 표기가 Python 판의 규칙으로 설정 파일일 때, 그리고 나머지 표기가 설정 파일의 어느 표기와 겹칠 때만 통과한다.

**남은 위험.**

- Windows 쪽 코드는 한 줄도 돌려 보지 못했다(`x86_64-pc-windows-msvc` 대상 clippy 까지). `resolve.rs` 의 `final_path`(Python 의 `Path.resolve` 를 `canonicalize` 로 옮긴 것), `same_target`(파일 번호 대신 최종 경로를 견준다), `unprefixed` 가 그렇다. Python 의 `ntpath.realpath` 는 접근 거부를 "없다"와 같이 다루고 윗 폴더로 넘어간다. Rust 판은 그때 호출을 막는다(추정. Python 의 소스를 기억으로 읽었다).
- Python 판의 표기를 옮긴 절차가 Python 판과 같다는 것은 코드를 맞대어 읽은 것과 두 판 비교(296개 시나리오)로만 확인했다. 대소문자를 접는 법이 볼륨과 다른 이름(`ß` 와 `ss`)에서 두 판이 같은 이름을 고르는지는 돌려 보지 않았다.
- 5번의 확인과 동작 사이에는 틈이 남는다. 본 직후에 초안이 공개되면 그 지우기나 올리기 하나는 공개본에 닿는다. GitHub API 에는 초안일 때만 바꾸는 호출이 없다. `release.yml` 은 여전히 한 번도 돌리지 않은 초안이다.
- `new-service` 가 만드는 도중에 실패하면 덜 만들어진 레포가 남는다(12절). Python 판은 만든 파일을 지운다.
- 8번의 자리 견주기는 따옴표를 읽지 않고 가른 낱말끼리는 쓰지 못한다. 한 자리에서 여러 꼴이 나오기 때문이다. 그 낱말들만으로 걸린 같은 글의 인자 둘은 한 번만 보고한다. 막는 것은 같다.

## 부록 AB. 28차 독립 리뷰 지적 11건 처리

대상은 fddf324..d760626 이다. 리뷰는 Codex(GPT)가 보았고 판정은 병합 보류였다. 열한 건을 모두 받아들였다.

**경로 지적 다섯(1, 2, 3, 4, 10번)이 함께 가리킨 것.** 27차에 넣은 구조(표기를 고르지 않고 모두 낸다)는 맞았다. 다섯 건은 모두 그 구조 안의 어느 단계가 후보를 바꿔치기하거나 버린 자리다. Unix 에서 `\` 를 구분자로 바꿨고(1번), Windows 에서 대상 없는 링크의 대상을 다시 풀어 중간 링크의 이름을 잃었고(2번), 같은 파일인지를 글자로 견줘 하드 링크의 이름을 버렸고(3번), `\\?\` 접두사를 떼어 다른 폴더를 봤고(4번), 순환하는 링크의 대상 표기를 버렸다(10번). 하나씩 막지 않고 규칙 하나를 구조에 넣었다.

> 단계는 후보를 더하기만 한다. Python 판의 표기는 어떤 입력에서도 후보에 있다.

구조로 지키는 곳은 셋이다.

1. **Python 판의 표기는 Python 판의 절차를 옮겨 얻는다(`python.rs`).** 27차까지는 Rust 판의 링크 풀이(`real_path`)에 이름 고르는 규칙만 Python 판의 것을 얹었다. 풀이가 Python 판과 다른 입력마다 표기가 어긋났다. 이제 `archcheck.py` 의 `file_ends` 와 CPython 3.15 의 `posixpath.realpath`, `ntpath.realpath`, `os.path.samefile` 을 줄마다 옮긴다. 더 나은 표기로 고치지 않는다. 고친 표기는 다른 후보다.
2. **후보 모음은 더하기만 된다(`resolve.rs` 의 `Ends`).** `Ends::new` 는 Python 판의 두 표기를 받는다. 그것 없이는 만들 수 없다. 만든 뒤에 쓸 수 있는 것은 `add_here`, `add_there` 와 꺼내기뿐이다. 필드는 따로 둔 모듈 안에 있어 `resolve.rs` 의 다른 코드가 표기를 바꾸거나 뺄 수 없다.
3. **패턴에 댈 글은 한 곳에서 만든다(`core_platform::as_posix`).** Python 의 `as_posix()` 와 같다. `\` 는 Windows 에서만 구분자다. guard-application 의 `slashed` 는 지웠다. 구분자를 한쪽으로 모아 보는 일은 guard-domain 의 `matches` 가 이 글에 더해서 한다.

불변식은 두 가지로 돌려 본다.

- **두 판의 실행(`Parity/diff_cli.py` 의 `pinned-*`).** 나무마다 Python 판의 `file_ends` 를 불러 표기를 얻고, 표기마다 그 표기에만 맞는 `generated` 패턴을 건 설정에서 두 판의 guard 를 돌린다. Python 판은 그 표기로 A09 를 낸다. Rust 판의 후보에 그 표기가 없으면 Rust 판이 통과시켜 시나리오가 어긋난다. 나무는 여섯이고(이름의 `\`, 순환하는 링크를 가리키는 링크, 46단 링크 사슬, 링크인 폴더를 거치는 대상 없는 링크, 마지막 조각 `..`, 대소문자를 접으면 같은 하드 링크 둘) 시나리오는 아홉이다. d760626 의 실행 파일은 넷에서 어긋난다(실측. 셋은 Rust 판이 통과시켰고 하나는 보고한 경로가 달랐다). 지금은 아홉이 모두 같다(실측).
- **CPython 의 기록(`Parity/gen_ntpath_cases.py`).** Windows 쪽은 이 장비에서 돌릴 수 없다. `ntpath.realpath` 가 운영체제에 묻는 것은 둘뿐이다(`_getfinalpathname`, `readlink`). `nt.rs` 는 그 둘만 밖에 두고(`Os`) 나머지를 글자 위에서 한다. 스크립트는 `ntpath.py` 에서 Windows 쪽 `realpath` 의 정의를 꺼내 가짜 운영체제 위에서 돌리고 물음과 답을 모두 적는다. `cargo test` 는 같은 물음에 같은 답을 주고 같은 경로가 나오는지 본다. 기록에 없는 물음을 하면 실패한다. 경로는 24개(2번과 4번의 입력 포함), 글자 위의 함수(`splitroot`, `isabs`, `join`, `split`, `normcase`, `normpath`)는 966건이다(실측. 불일치 0). 옮긴 코드에서 접두사를 언제나 떼게 바꾸면 이 테스트가 실패한다(실측). 맞추는 것은 "같은 답을 받으면 같은 경로를 내는가"다. 가짜가 Windows 와 닮았는지, `fs::canonicalize` 가 `_getfinalpathname` 과 같은 답을 주는지는 보지 못한다.

| # | 지적 | Python 판 | 처리 | 확인 |
|---|---|---|---|---|
| 1 | Unix 에서 파일 이름의 `\` 를 구분자로 바꿔 A09 를 놓친다(`src/\file.ts`, `generated = ["src/[!/]file.ts"]`) | `as_posix()` 가 `\` 를 둔다. 막는다 | 고침. `as_posix` 한 곳에서 글을 만든다. Unix 에서는 바꾸지 않는다 | `a_backslash_in_a_file_name_is_not_read_as_a_separator`(실행 파일), `a_backslash_in_a_name_stays_a_backslash_in_the_text_matched`, `pinned-backslash-name-0` |
| 2 | Windows 에서 대상 없는 링크를 풀 때 중간 폴더의 링크 이름이 사라진다(`entry.txt -> .claude\settings.json`, `.claude -> config`) | `_readlink_deep` 이 마지막 조각의 링크만 글자로 따라가 `.claude\settings.json` 을 돌려준다. A10 | 고침. `ntpath.realpath` 를 옮겼다 | `realpath_gives_what_ntpath_gave_for_the_same_answers` 의 `review-28-2-...`. Unix 의 같은 꼴은 `pinned-dangling-through-linked-folder-*`. Windows 에서는 돌려 보지 못했다 |
| 3 | Windows 의 최종 경로 글자 비교는 `samefile` 의 하드 링크 판정과 다르다(`STRASSE.ts`, `straße.ts`) | 볼륨 일련번호와 파일 번호를 견준다. 폴더 목록에서 먼저 나온 이름을 고른다 | 고침. `winapi-util` 로 같은 둘을 얻어 견준다. 읽기 권한 없이 연다. `unsafe` 는 없다 | Windows 대상 clippy 까지. 같은 판정의 Unix 쪽은 `pinned-hard-links-alike-0` 이 본다(이 장비의 APFS) |
| 4 | 입력의 `\\?\` 접두사까지 떼어 끝에 점이 붙은 폴더를 다른 폴더로 읽는다 | 입력에 접두사가 있으면 둔다. 없으면 뗀 경로가 같은 파일로 풀릴 때만 뗀다 | 고침. 2번과 같은 이식 | 같은 테스트의 `review-28-4-...`, `a-link-into-the-dotted-folder-keeps-the-prefix`. Windows 에서는 돌려 보지 못했다 |
| 5 | `release.yml` 이 공개 PATCH 직전에 초안과 태그를 다시 보지 않는다 | 해당 없음 | 고침. 확인을 첨부 목록의 diff 뒤, PATCH 바로 앞으로 옮겼다 | `test_a_draft_retagged_while_its_files_were_counted_is_not_published`. "바로 앞의 호출이 그 Release 의 조회다"를 공개에도 건다. 고치기 전 워크플로에서 다섯 테스트가 실패한다(실측) |
| 6 | `--root src/`, `--root app/./src` 가 같은 폴더를 두 번 만들다 실패한다 | 처리한다 | 고침. `RelPath` 가 만들어질 때 빈 조각과 `.` 을 버린다 | `a_root_written_with_empty_or_dot_parts_plans_the_same_file_as_the_plain_one`, `a_root_written_with_a_trailing_slash_or_a_dot_is_created_in_one_run`(실행 파일) |
| 7 | `--root archcheck.toml` 처럼 계획 안에서 파일과 폴더가 자리를 다투면 다시 돌려도 끝나지 않는 레포가 남는다 | 만들다 실패하고 만든 파일을 지운다 | 고침. `FilePlan` 은 어느 파일도 다른 파일의 자리나 그 아래에 두지 않는다. 어긴 계획은 디스크를 건드리기 전에 입력 오류다. 대소문자만 다른 이름도 같은 자리로 본다 | `a_root_that_sits_on_a_file_to_create_is_rejected_before_anything_is_made`, `a_root_that_sits_on_a_file_to_create_leaves_the_folder_empty`(실행 파일) |
| 8 | 줄 이어쓰기의 모든 부분 조합을 낱말로 내 없는 보호 경로를 보고하고 비용이 급증한다 | 이어쓰기를 읽지 않는다 | 고침. 적힌 그대로 한 번, 줄 끝의 이스케이프와 개행을 모두 지우고 한 번 읽는다 | `a_word_continued_over_lines_is_read_whole_and_never_in_part`. 이어쓰기 200개(601바이트)가 3.9초(리뷰의 실측)에서 0.03초가 됐다(실측. release, 이 장비, 한 번). `fuzz_guard.py` 놓침 0 |
| 9 | PowerShell 의 `-Path:값` 이 같은 자리에서 A10 을 두 번 낸다 | 해당 없음 | 고침. 자리가 겹치는 낱말을 한 번만 더하는 규칙을 셸 낱말에도 건다 | `a_powershell_named_argument_is_reported_once` |
| 10 | 순환하는 링크를 가리키는 링크에서 대상 표기를 버린다(`notes.txt -> .env`, `.env -> .env`) | Python 3.13 부터 `realpath` 가 순환하는 링크의 경로를 돌려준다. `.env` 로 A10 | 고침. `posixpath.realpath` 를 옮겼다. 따라가는 횟수의 한도도 없다 | `a_link_to_a_looping_link_is_judged_by_the_looping_name`(실행 파일), `a_link_to_a_looping_link_keeps_the_target_the_python_guard_judged`, `pinned-loop-target-*`, `pinned-long-chain-*` |
| 11 | 대소문자 떠보기의 모든 오류를 테스트 생략으로 읽는다 | 해당 없음 | 고침. 없다는 답만 생략한다. 짚은 두 곳과 같은 꼴의 여덟 곳을 함께 고쳤다 | 테스트 자신 |

**Python 판보다 더 막는 곳.** 승인받지 않았다. 두 판 비교의 시나리오 305개에서는 새 차이가 나오지 않아 예외 파일에 더한 것은 없다(실측).

- `new-service` 가 계획 안의 충돌을 입력 오류로 거절한다(7번). Python 판은 만들다 실패하고 만든 파일을 지운다. 끝은 같고(아무 파일도 남지 않는다) 글이 다르다. 대소문자만 다른 이름(`--root claude.md`)은 대소문자를 구분하는 볼륨에서 Python 판이 만들던 것이다.
- Python 판의 표기를 얻다가 운영체제가 "없다"와 순환 밖의 까닭(권한, 공유 위반, 그 밖의 I/O)으로 답하지 못하면 호출을 막는다. `ntpath.realpath` 와 `posixpath.realpath` 는 그때 그 이름을 풀지 않고 넘어간다.

**남은 위험.**

- Windows 쪽 코드는 여전히 한 줄도 돌려 보지 못했다(`x86_64-pc-windows-msvc` 대상 clippy 까지). 이번에 달라진 것은 `nt.rs` 의 글자 위 절차가 CPython 의 기록과 맞는다는 것까지다. 운영체제에 닿는 곳(`nt::Windows` 의 `fs::canonicalize`, `fs::read_link`, `python.rs` 의 `same_target`)은 추정이다. 알고 있는 차이가 둘 있다. Rust 의 `read_link` 는 절대 경로 대상의 `\\?\` 를 떼어 돌려줄 수 있고 Python 의 `readlink` 는 붙여 돌려준다. 대상 없는 절대 경로 링크에서 두 판의 표기가 접두사만큼 다를 수 있다. Rust 의 `is_symlink` 는 정션도 참이고 Python 의 `islink` 는 거짓이다. 정션의 대상은 절대 경로라 `_readlink_deep` 의 그 갈래에 닿지 않는다(추정).
- 순환하는 링크에서 Python 3.15 는 Windows 의 `_findfirstfile` 로 폴더에 적힌 이름을 얻는다. `nt.rs` 는 요청한 글자를 둔다. 폴더에 적힌 이름은 디스크 표기가 후보로 낸다(추정).
- `ntpath_cases.json` 은 CPython 3.15.0 의 것이다. Windows 의 CPython 은 `normpath` 를 C 로 구현한 것을 쓴다. 기록은 Python 구현의 것이다. 두 구현이 다른 입력이 있으면 그만큼 어긋난다(확인하지 못했다).
- Python 3.12 이하에서 Python 판은 순환하는 링크에서 놓인 자리만 판정한다. Rust 판은 3.15 의 표기를 낸다. 더 막는 쪽이다.
- UTF-8 이 아닌 이름은 패턴에 댈 글을 만들 때 U+FFFD 로 바뀐다. Python 판은 바이트마다 대리 문자 하나로 둔다. `?` 가 든 패턴에서 글자 수가 달라질 수 있다. 훅 이벤트의 경로는 JSON 의 글이라 링크의 대상에 그런 이름이 있을 때만 생긴다. 이번에 고치지 않았다.
- 5번의 확인과 PATCH 사이의 틈은 남는다(부록 AA 와 같다). `release.yml` 은 여전히 한 번도 돌리지 않은 초안이다.
- 8번. 따옴표를 읽지 않는 읽기는 이어쓰기를 모두 잇거나 하나도 잇지 않는다. 인자 하나 안에서 일부는 진짜 이어쓰기고 일부는 작은따옴표 안의 글자인 경우는 인자에 개행이 들어가므로 보호 경로가 되지 않는다고 보았다(추론. `fuzz_guard.py` 의 Bash 명령 6000개에서 놓침 0 은 실측).
- Windows CI(run 50949091339)에서 `a_file_asked_by_short_names_keeps_the_spelling_the_python_guard_judged` 가 실패했다. 긴 이름이 놓인 자리에 없었다. 표기가 빠진 것이 아니다. 같은 실행에서 짧은 이름 경로가 긴 이름으로 풀리는 `a_file_asked_by_its_short_name_gives_the_long_name` 은 통과했다(실측). 긴 이름은 Python 판의 링크를 푼 자리와 글자가 같아 `Ends` 가 그 끝에 한 번만 담았다. 보호 판정은 두 끝을 모두 보므로 막는 것은 같고, 끝의 나눔도 Python 판과 같다. 테스트가 끝을 가리지 않고 후보 전체를 보게 고쳤다. `Spellings::there` 의 "링크가 아니면 비어 있다"는 틀린 설명이라 고쳤다(단위 테스트 `a_spelling_both_ends_share_stays_where_the_python_guard_put_it`. Windows 에서 다시 돌려 보기 전까지 원인은 추론이다).

**29차 독립 리뷰 지적 4건.**

| # | 지적 | 처리 | 확인 |
|---|---|---|---|
| 1 | 공개 직전 조회에서 첨부가 바뀐 것을 볼 수 있는데도 공개한다 | 고침. 올리기 응답의 첨부 id 와 이름을 모으고, 공개 직전 조회의 `assets` 가 그것과 정확히 같을 때만 PATCH 한다. 첨부 내용은 새 id 로만 바뀌므로 같은 이름으로 바꿔 올린 것도 잡는다 | `test_a_draft_whose_files_changed_after_they_were_counted_is_not_published`(더하기, 지우기, 같은 이름 교체). 고치기 전 워크플로에서 실패했다(실측) |
| 2 | Windows 가 끝의 점을 지워 한 자리로 여는 `CLAUDE.md.` 와 `CLAUDE.md` 를 계획이 다른 자리로 본다 | 고침. 계획 충돌은 조각의 끝 점과 공백을 지우고 대소문자를 가리지 않고 견준다. 모든 OS 에서 같다 | `a_root_that_differs_from_a_file_to_create_only_by_trailing_dots_is_rejected`. 고치기 전에 실패했다(실측) |
| 3 | 한 번에 만드는지 보는 테스트가 두 번째 실행 뒤에만 파일을 본다 | 고침. 첫 실행 직후에 보고, 다시 돌린 뒤 파일 목록이 같은지 본다 | 테스트 자신 |
| 4 | 테스트 도우미 `text_of` 가 계획 오류를 빈 글로 바꾼다 | 고침. `Result` 를 돌려주고 오류를 전파한다 | 테스트 자신 |

2번은 Python 판보다 더 막는다. 대소문자와 끝의 점을 그대로 두는 볼륨에서 Python 판은 `--root CLAUDE.md.` 로 레포를 만든다. 1번의 마지막 조회와 PATCH 사이의 틈은 남는다(5번과 같다).
