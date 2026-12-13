---
name: new-service
description: 새 서비스나 새 레포를 팀 공통 구조로 시작한다. archcheck.toml, CLAUDE.md, .claude/settings.json, CI 워크플로를 만든다. 레포에 archcheck.toml 이 없을 때도 쓴다.
---

# new-service

작은 서비스도 같은 구조로 시작한다. 작은 서비스는 커지고, 나중에 구조를 맞추는 비용이 더 크다.

## 순서

1. 언어와 소스 루트를 정한다.

   | 언어 | 루트 예 |
   |---|---|
   | Rust | `contexts` (컨텍스트와 계층마다 crate) |
   | Python | `src` |
   | React | `src` |
   | Kotlin | `app/src/main/java/<회사>/<앱>` |
   | Swift | `Sources` (컨텍스트와 계층마다 SwiftPM target) |

2. 첫 컨텍스트를 정한다. place-feature 스킬의 기준을 쓴다. 처음에는 하나나 둘이면 충분하다.
3. 템플릿을 복사하고 채운다. 템플릿은 `../../templates/` 에 있다.
   - `archcheck.toml` 은 레포 최상위에 둔다.
   - `CLAUDE.md` 는 100줄을 넘기지 않는다. 서비스 이름, 컨텍스트 목록, 빌드와 테스트 명령만 쓴다.
   - `settings.json` 은 `.claude/settings.json` 으로 둔다.
   - `arch.yml` 은 `.github/workflows/arch.yml` 로 둔다. 계약 코드를 생성하는 서비스는 `contract_generate` 에 생성 명령을 적는다. dev-harness 가 비공개 레포면 `DEV_HARNESS_TOKEN` 비밀 값을 레포에 등록한다.
4. 계층 폴더는 그 계층에 코드가 생길 때 만든다. 빈 폴더를 미리 만들지 않는다.
5. Rust, Swift, Kotlin 은 빌드 단위로도 막는다. Rust 는 `<컨텍스트>-<계층>` crate 의 `Cargo.toml` 에 허용한 crate 만 적고, Swift 는 `<Context><Layer>` target 의 `dependencies` 에 허용한 target 만 적는다. Kotlin 은 domain 을 순수 JVM 모듈로 뗀다.
6. 검사기를 돌려 위반이 없는지 확인한다.
