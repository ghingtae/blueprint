# dev-harness

팀의 모든 서비스가 같은 클린 아키텍처를 쓰게 하는 Claude Code 플러그인이다. 구조를 어긴 코드는 AI가 파일을 저장하는 순간 검사기가 알려 주고, CI에서 머지를 막는다. 근거와 설계는 개발 방법론 1편(클린 아키텍처)과 5편(AI 하네스)에 있다.

## 들어 있는 것

| 경로 | 하는 일 |
|---|---|
| `rules/rules.toml` | 규칙 목록. 검사기 메시지, 훅, 스킬이 모두 이 파일을 읽는다 |
| `archcheck/archcheck.py` | 구조 검사기. Python 3.11 이상. TypeScript 는 Node.js 와 `typescript` 패키지로 읽는다 |
| `hooks/` | 비밀 파일과 생성 코드 수정 차단, 파일 저장과 셸 명령 뒤 구조 검사, 세션 시작 안내 |
| `agents/` | 읽기 전용 탐색 에이전트(`explorer`)와 구조 검토 에이전트(`arch-reviewer`) |
| `skills/` | 판단이 필요한 절차. 진입점은 `arch` |
| `templates/` | 새 서비스 설정 파일의 원본 |
| `scripts/new_service.py` | 템플릿을 채워 새 서비스 레포를 시작한다 |
| `.github/workflows/arch.yml` | 서비스 레포가 부르는 재사용 CI 워크플로 |
| `tests/` | 언어별 위반 사례와 검사기, 훅 테스트 |

## 검사하는 규칙

| ID | 규칙 | 막는 곳 |
|---|---|---|
| A01 | 파일은 `<컨텍스트>/<계층>/`, `app/`, `core/`, `shared/ui/` 에만 둔다 | 훅, CI |
| A02 | 컨텍스트는 `archcheck.toml` 에 선언한 것만 쓴다 | 훅, CI |
| A03 | 의존은 안쪽으로만 향한다 | 훅, CI, 컴파일(Rust, Swift, Kotlin) |
| A04 | 컨텍스트끼리 import 하지 않는다 | 훅, CI |
| A05 | inbound 와 outbound 는 서로 import 하지 않는다 | 훅, CI |
| A06 | outbound 는 application 의 포트만 import 한다 | 훅, CI |
| A07 | `core/`, `shared/ui/` 는 업무 코드를 모른다 | 훅, CI |
| A08 | domain 은 프레임워크, DB, HTTP 라이브러리를 import 하지 않는다 | 훅, CI |
| A09 | 생성된 계약 코드는 손으로 고치지 않는다 | 훅 |
| A10 | 비밀 파일과 Claude Code 설정은 AI가 읽거나 쓰지 않는다 | 훅, 권한 |
| A11 | `archcheck.toml` 에 예외를 두지 않는다 | 훅, CI |
| A12 | 검사기가 해석할 수 없는 파일을 두지 않는다(Python, TypeScript) | 훅, CI |
| L01 | 실패를 빈 값으로 삼키지 않는다 | 훅, CI(TypeScript 빈 `catch`), Ruff(Python) |

언어는 Rust, Python, TypeScript(React), Kotlin, Swift 를 지원한다.

## 서비스에 적용하기

1. `scripts/new_service.py` 로 설정 파일을 만든다. 자세한 순서는 `new-service` 스킬에 있다. `.claude/settings.json` 은 보호 파일이라 사람이 `--with-claude-settings` 를 붙여 직접 만든다.
2. 레포 최상위에서 검사기를 돌린다.
   ```bash
   python3 <dev-harness>/archcheck/archcheck.py
   ```
3. 팀원이 레포 폴더를 신뢰한다고 승인하면 `.claude/settings.json` 에 적은 플러그인이 켜진다.

플러그인은 권한 규칙을 담을 수 없다. 팀 공통 deny 규칙은 서비스 레포의 `.claude/settings.json` 과 각자의 사용자 설정에 함께 둔다.

Claude 는 `.env` 와 `.env.*` 를 모두 읽지 못한다. 환경 변수 견본이 필요하면 점 없이 `env.example` 로 둔다.

## 규칙을 바꾸기

규칙을 더하거나 고칠 때는 그 규칙이 막는 실제 위반 사례를 `tests/fixtures/` 에 넣고, 기대하는 위반을 `expect.toml` 에 적는다. 테스트는 검사기 규칙마다 사례가 하나 이상 있는지도 확인한다.

```bash
python3 -m unittest discover -s tests -v
```

## 알려진 한계

- Python 은 `ast`, TypeScript 는 TypeScript 컴파일러의 구문 트리, Rust 는 각 crate 의 `Cargo.toml` 의존 목록, Kotlin·Swift 는 줄 처음의 `import` 문으로 의존을 읽는다. 동적 import 와 문자열 경로는 잡지 못한다. `fix-violation` 스킬이 이런 우회를 금지한다.
- Kotlin, Swift 의 import 는 줄 처음에서 시작할 때만 인정한다. 줄 중간에서 시작한 블록 주석 안에 import 줄이 있으면 실제 import 로 보고 막는다. `import /* 주석 */ X` 처럼 import 문 안에 주석을 넣으면 읽지 못한다.
- TypeScript 검사에는 Node.js 와 `typescript` 패키지가 필요하다. 서비스 레포의 `node_modules` 를 먼저 쓰고, 없으면 dev-harness 의 것을 쓴다(`npm ci`). 둘 다 없으면 검사가 실패를 알린다.
- A06(outbound 는 포트만 import)은 이름 단위 import 에서만 판정한다. Rust crate 의존과 Swift 모듈 import 는 application 전체를 가져오므로 판정하지 않는다.
- inbound 의 파일이 포트를 구현하는 오용(1편 3.3절)은 아직 검사하지 않는다.
- TypeScript 에서 `core/platform.ts` 파일과 `core/platform/` 폴더가 함께 있으면 `core/platform` import 를 폴더(공통 절차)로 본다. 둘을 함께 두지 않는다.
- TypeScript alias 경로 중간에서 소스 루트 밖으로 나갔다 들어오는 import(`@/../<루트 이름>/...`)는 루트 밖으로 보고 검사하지 않는다.
- `archcheck.toml` 하나는 서비스 하나를 뜻한다. 서비스 여러 개를 설정 하나에 넣으면 `core` 폴더 판정이 서로 섞일 수 있다.
- Python 은 검사기를 돌리는 Python 의 문법과 표준 라이브러리 목록으로 판정한다. `archcheck.toml` 의 `python` 은 더 낮은 버전 문법으로 읽게 할 뿐이다. 서비스 버전에서만 생기는 문법 오류와 없는 모듈은 서비스 자체 테스트가 잡는다.
- Kotlin 의 중첩 블록 주석(`/* ( /* */ ) */`)이 `@file:` 어노테이션 줄에 있으면 package 선언을 잘못 읽을 수 있다.
- 셸 명령은 문자열을 완전히 해석할 수 없다. 보호 파일 이름이 명령에 그대로 나올 때만 막고, 파일 내용 변경은 명령이 끝난 뒤 git 변경 목록으로 검사한다. git 정보를 얻지 못하면 레포 전체를 검사한다.
- 로컬 훅은 끌 수 있으므로 최종 관문은 CI 다. CI 를 머지 필수 조건으로 건다.
