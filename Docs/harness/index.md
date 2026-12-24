# 규칙을 지키게 하는 도구

팀의 모든 서비스가 같은 클린 아키텍처를 쓰게 하는 Claude Code 플러그인 bcode 이다. 설치는 [bcode 설치와 사용](install.md)에 있다. 구조를 어긴 코드는 AI가 파일을 저장하는 순간 검사기가 알려 주고, CI에서 머지를 막는다. 근거와 설계는 개발 방법론 [1편(클린 아키텍처)](../methodology/01-clean-architecture.md)과 [5편(AI 하네스)](../methodology/05-ai-harness.md)에 있다.

## 들어 있는 것

| 경로 | 하는 일 |
|---|---|
| `rules/rules.toml` | 규칙 목록. 검사기 메시지, 훅, 스킬이 모두 이 파일을 읽는다 |
| `bin/bcode` | 구조 검사기, 훅, 문서 만들기, 새 서비스 시작을 모두 하는 실행 파일. 소스는 `crates/` 에 있고 배포할 때 만들어 넣는다. TypeScript 는 Node.js 와 `typescript` 패키지로 읽는다 |
| `hooks/hooks.json` | 언제 무엇을 부를지 적은 훅 목록. 비밀 파일과 생성 코드 수정 차단, 파일 저장과 셸 명령 뒤 구조 검사, 세션 시작 안내 |
| `libraries/` | 구조를 어기면 빌드가 실패하게 하는 라이브러리. Vite, npm, Rust, Swift, Gradle, pytest 용이 있고 모두 `bin/` 의 실행 파일을 부른다 |
| `agents/` | 읽기 전용 탐색 에이전트(`explorer`)와 구조 검토 에이전트(`arch-reviewer`) |
| `scripts/git_hooks.sh`, `templates/githooks/` | 커밋·푸시 전 검사(pre-commit, pre-push)를 만들고 켠다 |
| `skills/` | 판단이 필요한 절차. 진입점은 `mode` |
| `scripts/evidence.sh` | 실행해서 확인한 것과 통과한 리뷰를 커밋의 내용에 묶어 남기고, 기록이 있을 때만 PR 을 합친다. 이것을 거치지 않고 합치려 하면 훅이 사람에게 묻는다 |
| `templates/` | 새 서비스 설정 파일의 원본 |
| `.github/workflows/arch.yml` | 서비스 레포가 부르는 재사용 CI 워크플로 |
| `tests/` | 언어별 위반 사례와 검사기, 훅 테스트 |

## 검사하는 규칙

검사하는 규칙과 고치는 법은 [규칙 목록](rules.md)에 있다. 언어는 Rust, Python, TypeScript(React, Next.js, Node.js 서버), Java, Kotlin, Swift 를 지원한다. 언어마다 폴더를 두는 법은 [언어별 폴더 구조](../languages/index.md)에 있다.

## 서비스에 적용하기

1. `<blueprint>/bin/bcode new-service` 로 설정 파일을 만든다. 자세한 순서는 `new` 스킬에 있다. `.claude/settings.json` 은 보호 파일이라 사람이 `--with-claude-settings` 를 붙여 직접 만든다.
2. 레포 최상위에서 검사기를 돌린다.
   ```bash
   <blueprint>/bin/bcode check
   ```
3. 팀원마다 한 번 `claude plugin marketplace add ghingtae/tool-rust-blueprint-bcode#stable` 과 `claude plugin install bcode@blueprint --scope project` 로 플러그인을 설치한다. 설정을 커밋해도 플러그인이 저절로 내려받아지지는 않는다. 자세한 순서는 [bcode 설치와 사용](install.md)에 있다.

플러그인은 권한 규칙을 담을 수 없다. 팀 공통 deny 규칙은 서비스 레포의 `.claude/settings.json` 과 각자의 사용자 설정에 함께 둔다.

Claude 는 `.env` 와 `.env.*` 를 모두 읽지 못한다. 환경 변수 견본이 필요하면 점 없이 `env.example` 로 둔다.

## 규칙을 바꾸기

규칙을 더하거나 고칠 때는 그 규칙이 막는 실제 위반 사례를 `tests/fixtures/` 에 넣고, 기대하는 위반을 `expect.toml` 에 적는다. 테스트는 검사기 규칙마다 사례가 하나 이상 있는지도 확인한다.

```bash
sh .githooks/run.sh pre-push
```

## 알려진 한계

- Python 은 구문 해석기, TypeScript 는 TypeScript 컴파일러의 구문 트리, Rust 는 각 crate 의 `Cargo.toml` 의존 목록, Java 는 `import` 문과 코드에 적은 전체 이름, Kotlin·Swift 는 줄 처음의 `import` 문으로 의존을 읽는다. 동적 import 와 문자열 경로는 잡지 못한다. `mode` 스킬이 이런 우회를 금지한다.
- Kotlin, Swift 의 import 는 줄 처음에서 시작할 때만 인정한다. 줄 중간에서 시작한 블록 주석 안에 import 줄이 있으면 실제 import 로 보고 막는다. `import /* 주석 */ X` 처럼 import 문 안에 주석을 넣으면 읽지 못한다.
- Java 코드에 import 하지 않고 적은 라이브러리의 전체 이름은, 클래스 이름이 관례대로 대문자로 시작하고 소문자가 섞여 있을 때만 알아본다. Kotlin 코드에 적은 전체 이름은 아직 읽지 않는다.
- Java 에서 전체 이름의 첫 낱말이 같은 파일의 변수나 메서드, static import 한 이름과 같으면(`org.x.Foo` 와 변수 `org`), `new`, `@`, `extends`, `implements`, `throws`, `instanceof` 바로 뒤이거나 `org.x.Foo name` 처럼 이름이 바로 이어질 때만 라이브러리로 본다. 캐스트, 제네릭 안, `org.x.Foo.call()` 은 그 값에 딸린 이름으로 보고 지나간다. `import` 문은 늘 판정한다.
- Java 에서 상속받은 필드나 `import static ….*` 로 들여온 필드에 대문자로 시작하는 이름이 딸려 있으면(`params.Reset()`) 라이브러리로 잘못 본다. `this.params.Reset()` 이나 `Defaults.params.Reset()` 처럼 앞을 붙여 적는다.
- TypeScript 검사에는 Node.js 와 `typescript` 패키지가 필요하다. blueprint 의 것(`npm ci`)을 먼저 쓰고, 없으면 서비스 레포의 `node_modules` 를 쓴다. 그래서 새 문법을 읽으려면 blueprint 의 `typescript` 버전을 올린다. 둘 다 없으면 검사가 실패를 알린다. 서비스가 TypeScript 7 을 쓰면 `npm install -D typescript6@npm:typescript@6` 으로 6 을 별명으로 함께 설치하고, 이어서 `npm rebuild typescript` 를 실행한다. 7 의 패키지에는 검사기가 쓰는 파서가 없다. 별명을 더하면 `tsc` 명령이 6 으로 바뀌므로 둘째 명령으로 7 로 되돌린다.
- JSDoc 주석의 의존(`import("x")`, `@import`)은 TypeScript 컴파일러가 읽는 자리만 읽는다. 설명 글이나 `@example` 에 적은 것은 의존으로 보지 않는다.
- A06(outbound 는 포트만 import)은 이름 단위 import 에서만 판정한다. Rust crate 의존과 Swift 모듈 import 는 application 전체를 가져오므로 판정하지 않는다.
- inbound 의 파일이 포트를 구현하는 오용(1편 3.3절)은 아직 검사하지 않는다.
- TypeScript 에서 `core/platform.ts` 파일과 `core/platform/` 폴더가 함께 있으면 `core/platform` import 를 폴더(공통 절차)로 본다. 둘을 함께 두지 않는다.
- TypeScript alias 경로 중간에서 소스 루트 밖으로 나갔다 들어오는 import(`@/../<루트 이름>/...`)는 루트 밖으로 보고 검사하지 않는다.
- `archcheck.toml` 하나는 서비스 하나를 뜻한다. 서비스 여러 개를 설정 하나에 넣으면 `core` 폴더 판정이 서로 섞일 수 있다.
- Python 은 실행 파일에 담긴 문법과 표준 라이브러리 목록으로 판정한다. `archcheck.toml` 의 `python` 에 적은 버전을 따른다. 적지 않으면 문법은 3.15, 표준 라이브러리는 3.11 부터 3.15 까지 모두에 있는 것만 인정한다. 서비스 버전에서만 생기는 문법 오류와 없는 모듈은 서비스 자체 테스트가 잡는다.
- Kotlin 의 중첩 블록 주석(`/* ( /* */ ) */`)이 `@file:` 어노테이션 줄에 있으면 package 선언을 잘못 읽을 수 있다.
- 셸 명령은 문자열을 완전히 해석할 수 없다. 보호 파일 이름이 명령에 그대로 나올 때만 막고, 파일 내용 변경은 명령이 끝난 뒤 git 변경 목록으로 검사한다. git 정보를 얻지 못하면 레포 전체를 검사한다.
- 설정 파일을 고치기 전에 묻는 보호(A13)는 셸에서 흔한 쓰기(`>`, `tee`, `rm`, `mv`, `cp`, `sed -i`, 명령에 적은 스크립트의 `write`)만 알아본다. 파일 이름이 명령에 나오지 않는 `npm install`, 공백이 든 경로, 다른 폴더에서 `cd` 로 들어간 뒤의 쓰기, `echo $(rm …)` 처럼 읽는 명령 안에 숨긴 쓰기는 묻지 않는다. bcode 를 끈 도구도 묻지 않는다. 그래서 이 파일이 바뀐 PR 은 사람이 본다.
- TypeScript 는 소스 루트 밖의 코드를 경로로 import 하면 A01 이다. JSON, 마크다운, 이미지, 소리 같은 자료는 된다. 모르는 확장자는 코드로 본다. `/` 로 시작하는 경로는 소스 루트의 위 폴더 가운데 하나를 프로젝트 폴더로 보고 푼다. `import.meta.glob` 의 경로와, 패키지로 설치한 로컬 폴더(`file:`, workspace)는 보지 않는다. 다른 언어도 아직 보지 않는다.
- 병합 전에 보는 기록(`scripts/evidence.sh`)은 이 컴퓨터의 `.git` 안에만 있고, AI가 셸 명령에 적은 `gh pr merge` 와 `gh api` 의 병합만 알아본다. `curl`, 변수에 담은 명령, 해석기의 표준 입력으로 넘긴 프로그램(`python3 - <<EOF`), 스크립트 파일 안에서 부르는 병합, GitHub 화면에서 사람이 하는 병합, 거짓으로 적은 기록은 막지 못한다.
- 문서 비교(`bcode docs check`)는 bcode 가 만든 `Docs/structure.md` 나 API 문서가 있는 레포에서만 한다. 모두 지우면 검사도 꺼진다. `openapi.json` 이 서버 코드와 같은지는 서비스 레포의 시험이 본다. 응답 헤더와 예시, `callbacks` 는 문서로 옮기지 않는다. 글로 쓴 업무 규칙이 맞는지는 사람과 리뷰가 본다.
- 로컬 훅은 끌 수 있으므로 최종 관문은 CI 다. git 의 pre-commit 과 pre-push 도 `--no-verify` 로 건너뛸 수 있고, 받은 컴퓨터마다 한 번 켜야 한다. 검사하는 것은 지금 폴더의 파일이라, 푸시할 때 커밋하지 않은 파일이 있으면 멈춘다. CI 를 머지 필수 조건으로 건다.
- 대소문자를 구분하지 않는 볼륨(macOS 기본)에서 `archcheck.toml` 의 `generated` 패턴을 실제 폴더와 다른 대소문자로 적으면(`Sources` 를 `sources` 로) 생성 코드 보호(A09)가 그 패턴에 걸리지 않는다. 패턴은 실제 폴더 표기 그대로 적는다. CI(Linux)는 대소문자를 구분하므로 같은 오타가 CI 에서도 드러나지 않는다는 점에 주의한다.
