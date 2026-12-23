---
name: arch
description: 팀 공통 아키텍처를 쓰는 레포(archcheck.toml 이 있는 레포)에서 코드를 쓰거나 고치기 전에 읽는다. 규칙의 원천, 작업 순서, 상황별 스킬을 안내한다. 새 기능, 구조 질문("어디에 둘까", "이 계층이 맞나")에도 쓴다.
---

# arch

팀의 모든 서비스는 같은 구조를 쓴다. 서비스 크기와 관계없이 같은 규칙을 적용한다.

규칙의 원천은 `../../rules/rules.toml` 이다. 근거는 개발 방법론 1편(클린 아키텍처)과 5편(AI 하네스)에 있다. 규칙을 여기에 다시 적지 않는다.

## 지킬 것

- 예외를 두지 않는다. 검사기가 막으면 코드를 고친다. `archcheck.toml` 에 무시 목록을 넣지 않는다.
- 검사 실패를 숨기지 않는다. 훅이 위반을 돌려주면 다음 파일로 넘어가기 전에 고친다.
- 생성된 계약 코드는 손으로 고치지 않는다. 스키마를 고친다.
- 실패를 빈 값으로 삼키지 않는다(L01).
- 머지 전 독립 리뷰는 Codex 가 한다. Codex 가 돌지 못하면 `BLOCKED: independent review` 로 두고 사람에게 알린다.

## 작업 순서

1. git-flow 스킬로 작업 브랜치를 정한다. `main` 과 `develop` 에서 바로 고치지 않는다.
2. `archcheck.toml` 의 `[[root]]` 에 적힌 `lang` 을 보고 아래 언어 문서를 읽는다. 폴더와 파일 배치, 계층마다 두는 코드의 예가 있다.
3. 기능이 속할 컨텍스트와 계층을 정한다. 판단이 서지 않으면 place-feature 스킬을 쓴다.
4. 안쪽부터 쓴다. domain, application(유스케이스와 포트), adapter, infrastructure(조립) 순서다.
5. 파일을 저장하면 훅이 그 파일을 검사한다. 위반은 fix-violation 스킬로 고친다.
6. 끝내기 전에 레포 전체를 검사하고 테스트를 돌린다.
   ```bash
   python3 <blueprint>/archcheck/archcheck.py
   ```
7. independent-review 스킬로 리뷰를 받고, git-flow 스킬로 PR 을 연다.

## 언어 문서

| `lang` | 문서 |
|---|---|
| `rust` | `../../Docs/languages/rust.md` |
| `python` | `../../Docs/languages/python.md` |
| `typescript` (React) | `../../Docs/languages/react.md` |
| `swift` | `../../Docs/languages/swift.md` |
| `kotlin` | `../../Docs/languages/kotlin.md` |

Next.js, Node.js 서버, Java 는 아직 문서가 없다. 비슷한 언어의 구조를 옮겨 짓지 말고 사람에게 알린다.

## 상황별 스킬

| 상황 | 스킬 |
|---|---|
| 새 기능이 어느 컨텍스트, 어느 계층에 속하나 | place-feature |
| 훅이나 CI 가 구조 위반을 알렸다 | fix-violation |
| API 나 작업 메시지의 모양을 바꾼다 | change-contract |
| 새 서비스나 새 레포를 만든다 | new-service |
| 기존 서비스를 같은 구조로 다시 만든다 | rebuild-service |
| 머지 전 독립 리뷰 | independent-review |
| 브랜치를 따고, PR 을 올리고, 배포한다 | git-flow |
| CI 와 배포 워크플로를 만든다 | workflow |
| bcode 를 쓰는 법을 묻는다 | help |

## 에이전트

- 많이 읽고 짧게 답할 질문은 `explorer` 에이전트에 맡긴다.
- 배치 판단을 다른 눈으로 보고 싶으면 `arch-reviewer` 에이전트에 맡긴다.
- 두 에이전트 모두 파일을 고치지 못한다.

레포를 넘나드는 변경(계약 변경, 여러 서비스의 동시 수정)은 계획을 먼저 쓰고 사람의 승인을 받는다.
