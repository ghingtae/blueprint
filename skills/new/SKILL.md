---
name: new
description: 새 프로젝트나 새 레포를 팀 공통 구조로 시작한다. 구조 설정, 안내 문서, 커밋 전 검사, 빌드에서 막기, CI 까지 한 번에 만든다. "새 프로젝트 시작해 줘", "주문 서비스를 새로 만들어 줘"에 쓴다. 레포에 archcheck.toml 이 없을 때도 쓴다.
---

# new

작은 서비스도 같은 구조로 시작한다. 작은 서비스는 커지고, 나중에 구조를 맞추는 비용이 더 크다.

## 순서

레포 이름부터 정한다. `종류-기술-제품-이름` 이고 모두 영문 소문자다(`backend-rust-shop-order`). 자리마다 쓰는 말은 `../../Docs/harness/conventions.md` 의 "레포 이름"에 있다. 사용자가 준 이름이 맞지 않으면 맞는 이름을 하나 제안하고 확인받는다. 제품을 모르면 묻는다. 이미 있는 레포의 이름은 바꾸지 않는다.

1. 언어와 소스 루트를 정하고, 그 언어의 문서를 읽는다. 문서는 mode 스킬의 언어 문서 표에 있다. 표에 없는 언어면 만들지 말고 사람에게 알린다.

   | 언어 | 루트 예 |
   |---|---|
   | Rust | `crates` (컨텍스트와 계층마다 crate) |
   | Python | `src` |
   | Node.js 서버 | `src` |
   | React | `src` |
   | Next.js | `src` (`--framework next` 를 준다) |
   | Java | `src/main/java/<회사>/<앱>` |
   | Kotlin | `app/src/main/java/<회사>/<앱>` |
   | Swift | `Sources` (컨텍스트와 계층마다 SwiftPM target) |

2. 첫 컨텍스트를 정한다. `../mode/references/placement.md` 의 기준을 쓴다. 처음에는 하나나 둘이면 충분하다.
3. 프로젝트를 만들어 주는 도구를 쓰면 그것부터 돌린다. Next.js 는 `create-next-app`, React 는 `npm create vite`, NestJS 는 `nest new`, Java 는 Spring Initializr 다. 명령과 옵션은 언어 문서에 적힌 대로 쓴다. `create-next-app` 은 파일이 이미 있는 폴더에서는 멈춘다. 도구가 만든 코드는 언어 문서의 자리로 옮긴다. 도구가 만든 `AGENTS.md` 는 커밋하고, 옮긴 파일의 자리가 적혀 있으면 고친다. 도구가 AI 용 스킬(`.claude/skills/`, `.agents/skills/`)을 넣었으면 읽어 보고, 코드를 우리 구조와 다르게 두라고 하는 것은 지운다.
4. 스크립트로 설정 파일을 만든다. 손으로 복사하지 않는다.
   ```bash
   "${CLAUDE_PLUGIN_ROOT}/bin/bcode" new-service <레포 경로> --name <레포 이름> --summary "<한 문장>" \
     --lang <언어> --root <소스 루트> --context <이름>=<설명> [--context ...] [--org <blueprint 레포 소유자>] \
     [--framework next] [--python 3.12] [--alias @/=] [--generated "<생성 파일 glob>"] [--harness-ref <버전>]
   ```
   `archcheck.toml`, `CLAUDE.md`, `.github/workflows/arch.yml` 을 만들고 소스 루트에 `.gitkeep` 을 둔다. 코드가 없는 새 레포도 CI 의 구조 검사를 통과하게 하기 위해서다. 이 파일들이 다른 내용으로 이미 있으면 아무것도 만들지 않고 멈춘다. 3번의 도구가 `CLAUDE.md` 를 만들어 두었으면 이름을 바꿔 두고 돌린다. 그 내용은 `--with-claude-settings` 까지 돌린 뒤에 새 `CLAUDE.md` 끝에 옮긴다. `AGENTS.md` 가 있으면 그때 `@AGENTS.md` 한 줄도 적는다(이미 있으면 그대로 둔다). Claude Code 는 `CLAUDE.md` 가 있는 레포에서 `AGENTS.md` 를 읽지 않아서, 이 줄이 없으면 Next.js 와 NestJS 가 AI 에게 남긴 안내를 놓친다. 같은 대상 경로를 다른 프로세스가 동시에 바꾸는 상황은 지원하지 않는다. 그런 경우의 결과는 정의하지 않는다. `--org` 는 blueprint 레포를 가진 GitHub 계정이고 기본값은 `ghingtae` 다. blueprint 를 포크해 쓰는 경우에만 그 계정을 넣는다. 생성된 파일을 하나라도 고치면 스크립트를 다시 돌릴 수 없다. 그래서 아래의 수정은 사람이 `--with-claude-settings` 로 돌린 뒤에 한다. 이미 고쳤다면 사람이 `templates/settings.json` 을 `.claude/settings.json` 으로 복사하고, `<조직>` 을 `arch.yml` 에 적힌 계정으로 바꾼다. `ref` 는 `stable` 그대로 둔다. 계약 코드를 생성하는 서비스는 `arch.yml` 의 `contract_generate` 에 생성 명령을 적는다.
   `.claude/settings.json`(플러그인 활성화와 deny 규칙)은 보호 파일(A10)이라 만들지 않는다. 사람에게 `--with-claude-settings` 를 붙여 스크립트를 직접 돌려 달라고 요청한다.
   Kotlin 은 domain 모듈의 루트를 더한다. `domain/src/main/kotlin/<회사>/<앱>/.gitkeep` 을 만들고 `archcheck.toml` 에 그 경로의 `[[root]]` 를 하나 더 적는다. 빠뜨리면 domain 이 검사되지 않는다. `CLAUDE.md` 의 소스 루트 문장도 두 루트로 고친다. domain 계층은 domain 모듈에만 두고 나머지는 app 모듈에 둔다고 적는다. domain 파일을 app 모듈에 두어도 검사기는 막지 못한다.
5. 계층 폴더는 그 계층에 코드가 생길 때 만든다. 빈 폴더를 미리 만들지 않는다.
6. Rust, Swift, Kotlin 은 빌드 단위로도 막는다. Rust 는 `<컨텍스트>-<계층>` crate 의 `Cargo.toml` 에 허용한 crate 만 적고, Swift 는 `<Context><Layer>` target 의 `dependencies` 에 허용한 target 만 적는다. 공통 target 이름은 `CoreTypes`(기본 타입)와 `CorePlatform`(공통 절차)으로 짓는다. Kotlin 은 domain 을 순수 JVM 모듈로 뗀다.
7. React, Next.js, Node.js 가 TypeScript 7 을 쓰면 `npm install -D typescript6@npm:typescript@6` 을 하고 이어서 `npm rebuild typescript` 를 한다. 7 에는 검사기가 쓰는 파서가 없고, 별명을 더하면 `tsc` 가 6 으로 바뀐다. `npx tsc -v` 가 7 인지 확인한다. `@typescript/typescript6` 을 npm 으로 깔면 `tsc` 가 6 으로 바뀌므로 쓰지 않는다. ESLint 를 쓰는 Next.js 는 7 로 올리지 않는다(`eslint-config-next` 가 6 까지만 지원한다).
8. docs 스킬의 "처음 켤 때"를 한다. 아직 코드가 없으면 `bcode docs write` 로 `Docs/structure.md` 만 만들고, 도메인 문서와 API 문서는 첫 기능과 함께 만든다.
9. 설정을 다 고친 뒤 구조 검사를 다시 돌려 결과가 "위반 없음"인지 확인한다.
10. **setup 스킬로 커밋·푸시 전 검사, 빌드에서 막기, CI, 배포를 설정한다.** 새 레포면 `git init` 을 먼저 한다. 여기서 만든 `arch.yml` 은 구조와 문서만 검사한다. 빠뜨리지 않는다.
