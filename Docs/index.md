# blueprint

팀의 모든 서비스(AI, 프론트, 백엔드, 앱)가 같은 설계도로 지어지게 하는 곳입니다. 여기에는 세 가지가 있습니다.

1. **같은 구조**: 어떤 언어, 어떤 서비스든 폴더와 의존 방향이 같습니다.
2. **같은 작업 방법**: 업무를 나누는 법(DDD), 명세와 일정(SDD, WBS), 화면 규칙(디자인 시스템)을 함께 씁니다.
3. **지키게 하는 도구 bcode**: 사람이든 AI든 구조를 어기면 저장하는 순간 알려 주고, CI에서 머지를 막습니다.

처음이라면 [0편 들어가며](methodology/00-prologue.md)부터 읽으세요. 컴퓨터가 원래 사람의 직업 이름이었던 이야기에서 출발해, 왜 모든 서비스가 같은 설계도를 써야 하는지까지 이어집니다.

## 한 장으로 보는 구조

모든 서비스의 최상위 폴더는 **업무 경계(컨텍스트)**로 나누고, 각 컨텍스트 안에 같은 계층을 둡니다. 의존은 바깥에서 안쪽으로만 향합니다.

```text
src/
├── ordering/              주문 컨텍스트
│   ├── domain/            업무 규칙. 프레임워크, DB, HTTP를 모른다
│   ├── application/       유스케이스와 포트(인터페이스)
│   ├── adapter/
│   │   ├── inbound/       바깥이 먼저 부르는 코드(API 핸들러, 화면, ViewModel)
│   │   └── outbound/      바깥을 부르는 코드(DB, 외부 API, ML 추론)
│   └── infrastructure/    프레임워크 설정과 조립
├── payment/               결제 컨텍스트 (같은 구성)
├── app/                   실행 시작점. 여러 컨텍스트를 모은다
├── shared/ui/             디자인 시스템 부품 (웹, 앱)
└── core/                  공통 기본 타입. core/platform 은 공통 절차
```

맨 위 폴더 이름과 파일을 묶는 단위는 언어마다 다릅니다. Rust는 `src/` 대신 `crates/`를 쓰고, Swift는 `Sources/`를 씁니다. 컨텍스트 안의 계층은 모두 같습니다. 쓰는 언어의 페이지를 보세요.

[Rust 백엔드](languages/rust.md) · [Node.js 백엔드](languages/node.md) · [Java 백엔드](languages/java.md) · [Python AI 서비스](languages/python.md) · [React 웹](languages/react.md) · [Next.js 웹](languages/next.md) · [Swift iOS 앱](languages/swift.md) · [Kotlin Android 앱](languages/kotlin.md)

```mermaid
flowchart LR
  inbound["adapter/inbound"] --> application
  outbound["adapter/outbound"] --> application
  application --> domain
  infrastructure --> inbound
  infrastructure --> outbound
  infrastructure --> application
```

컨텍스트끼리는 서로 import하지 않습니다. 여러 컨텍스트를 함께 쓰는 코드는 `app/`에만 둡니다. 자세한 근거는 [1편 클린 아키텍처](methodology/01-clean-architecture.md)에 있습니다.

## 서비스마다 같은 자리, 다른 두께

| 서비스 | 두꺼운 곳 | adapter/inbound | adapter/outbound |
|---|---|---|---|
| 백엔드 (Rust, Node.js) | domain, application (가격, 주문 규칙의 주인) | API 핸들러 | DB, 외부 API |
| 웹 (React, Next.js) | adapter/inbound | 화면, 상태 | API 클라이언트 |
| 앱 (Swift, Kotlin) | adapter/inbound | SwiftUI·Compose 화면, ViewModel | API 클라이언트, 로컬 저장 |
| ML (Python) | domain (입력 특징, 후처리 규칙) | 추론 요청 핸들러 | 학습된 모델 불러 추론 |

웹과 앱의 domain은 서버의 계산을 다시 하지 않습니다. 화면에 보일 타입과 표시 규칙만 둡니다.

## 규칙을 막는 순서

| 순서 | 장치 | 언제 |
|---|---|---|
| 1 | 권한 거부 (비밀 파일, 배포) | AI가 도구를 쓰기 전 |
| 2 | 저장 전 훅 (생성 코드, 금지 경로) | AI가 도구를 쓰기 전 |
| 3 | 저장 후 훅 (계층·컨텍스트 위반) | 파일을 고친 직후 |
| 4 | 컴파일 (Rust, Swift, Kotlin) | 빌드 |
| 5 | CI | PR, 머지 필수 조건 |
| 6 | 독립 리뷰 (다른 회사 모델, Codex) | PR |

같은 지적을 두 번 하게 되면 그 규칙을 한 칸 위로 옮깁니다. 전체 표는 [5편 AI 하네스](methodology/05-ai-harness.md#4)에 있습니다.

## 어디부터 읽을까

| 궁금한 것 | 읽을 곳 |
|---|---|
| 왜 같은 설계도가 필요한가 (역사와 어원부터) | [0편 들어가며](methodology/00-prologue.md) |
| 내 언어에서는 폴더가 어떻게 생기나 | [언어별 폴더 구조](languages/index.md) |
| 왜 이 구조인가, 폴더는 어떻게 두나 | [1편 클린 아키텍처](methodology/01-clean-architecture.md) |
| 업무 경계(컨텍스트)는 어떻게 나누나 | [2편 도메인 주도 설계](methodology/02-ddd.md) |
| 명세와 일정은 어떻게 쓰고 추적하나 | [3편 명세 주도 개발과 WBS](methodology/03-sdd-wbs.md) |
| 화면, 토큰, 디자인 승인 | [4편 디자인 시스템](methodology/04-design-system.md) |
| AI가 구조를 어기지 못하게 하는 법 | [5편 AI 하네스](methodology/05-ai-harness.md) |
| 내 레포에서 bcode 켜기 | [bcode 설치와 사용](harness/install.md) |
| 검사기가 실제로 막는 규칙 | [규칙 목록](harness/rules.md) |

이해가 안 되거나 틀린 곳이 있으면 [고치는 방법](contributing.md)을 보세요.
