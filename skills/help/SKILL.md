---
name: help
description: bcode 를 어떻게 쓰는지 알려 준다. 지금 레포의 상태를 보고 다음에 할 일 하나를 짚어 준다. "bcode 어떻게 써", "뭘 할 수 있어", "사용법" 같은 질문과 bcode 를 처음 쓰는 사람에게 쓴다.
---

# help

쓰는 사람은 스킬 이름을 외울 필요가 없다. 하고 싶은 일을 평소 말로 하면 된다. 이 스킬은 그것을 알려 주고, 지금 레포에서 다음에 할 일을 하나 짚어 준다.

아무 파일도 고치지 않는다. 확인하고 설명만 한다.

## 순서

1. 지금 레포의 상태를 확인한다.

   | 확인할 것 | 방법 |
   |---|---|
   | bcode 를 쓰는 레포인가 | 레포 최상위에 `archcheck.toml` 이 있는가 |
   | 언어와 컨텍스트 | `archcheck.toml` 의 `[[root]]` 와 `contexts` |
   | 지금 위반이 있는가 | `python3 "${CLAUDE_PLUGIN_ROOT}/archcheck/archcheck.py"` 를 레포 최상위에서 돌린다 |
   | CI 에서도 막는가 | `.github/workflows/arch.yml` 이 있는가 |
   | 팀원도 같은 버전을 쓰는가 | `.claude/settings.json` 이 있는가. 내용은 읽지 않는다 |

2. 상태에 맞는 다음 할 일을 하나만 고른다. 위에서부터 처음 맞는 것이다.

   | 상태 | 다음 할 일 |
   |---|---|
   | `archcheck.toml` 이 없고 코드도 없다 | "새 서비스 시작해 줘"라고 말한다 (`new-service`) |
   | `archcheck.toml` 이 없고 코드가 있다 | "이 서비스를 우리 구조로 다시 만들어 줘"라고 말한다 (`rebuild-service`). 문서나 설정만 있는 레포라면 bcode 가 필요 없다고 알려 준다 |
   | 위반이 있다 | "위반을 고쳐 줘"라고 말한다 (`fix-violation`) |
   | CI 나 팀 설정이 없다 | 빠진 파일을 알려 준다. `.claude/settings.json` 은 보호 파일이라 사람이 만든다 |
   | 모두 갖췄다 | 만들고 싶은 기능을 그대로 말한다 |

3. 아래 형식으로 짧게 답한다. 사용자가 특정한 것을 물었으면 그 답을 먼저 한다.

## 답의 형식

- **지금 상태**: 한두 문장.
- **다음 할 일**: 그대로 따라 말할 수 있는 문장 하나.
- **평소에 쓰는 법**: 아래 표에서 이 레포에 맞는 것만.
- **저절로 되는 일**: 아래 세 가지를 짧게.

처음 쓰는 사람에게는 컨텍스트를 "업무 단위(주문, 결제처럼)", 계층을 "그 안에서 코드가 맡은 역할"이라고 풀어 말한다.

## 이렇게 말하면 된다

| 하고 싶은 일 | 말하는 예 | 쓰이는 스킬 |
|---|---|---|
| 새 서비스를 시작한다 | "주문 서비스를 Rust 로 새로 시작해 줘" | `new-service` |
| 기능을 만든다 | "쿠폰 적용 기능을 만들어 줘" | `arch` |
| 코드를 둘 자리를 정한다 | "환율 계산은 어디에 둬야 해?" | `place-feature` |
| 구조 위반을 고친다 | "위반 [A03] 을 고쳐 줘" | `fix-violation` |
| API 나 메시지의 모양을 바꾼다 | "주문 응답에 배송일을 넣어 줘" | `change-contract` |
| 있던 서비스를 우리 구조로 옮긴다 | "이 서비스를 우리 구조로 다시 만들어 줘" | `rebuild-service` |
| 머지 전에 리뷰를 받는다 | "독립 리뷰 돌려 줘" | `independent-review` |

이름으로 바로 부를 수도 있다. `/bcode:new-service` 처럼 `/bcode:` 뒤에 스킬 이름을 적는다.

## 저절로 되는 일

- AI 가 파일을 저장하면 구조를 검사하고, 위반이 있으면 바로 알려 준다. `archcheck.toml` 이 있는 레포에서만 돈다.
- `.env` 와 키 파일처럼 AI 가 보면 안 되는 파일을 막는다. 모든 레포에서 돈다.
- `.github/workflows/arch.yml` 이 있으면 PR 에서도 같은 검사를 한다. 머지까지 막으려면 GitHub 의 브랜치 보호 규칙에서 필수 검사로 지정한다.

더 읽을 것: [설치와 사용](https://ghingtae.github.io/blueprint-book/harness/install/), [규칙 목록](https://ghingtae.github.io/blueprint-book/harness/rules/), [언어별 폴더 구조](https://ghingtae.github.io/blueprint-book/languages/)
