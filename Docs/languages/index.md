# 언어별 폴더 구조

컨텍스트 안의 계층은 모든 언어에서 같습니다. 언어마다 달라지는 것은 **맨 위 폴더 이름**과 **파일을 묶는 단위**입니다. 자기 언어 페이지 하나만 읽어도 되도록 썼습니다.

| 만드는 것 | 언어 | 맨 위 폴더 | 계층 하나는 | 읽을 곳 |
|---|---|---|---|---|
| 백엔드 | Rust | `crates/` | crate | [Rust 백엔드](rust.md) |
| 백엔드 | Node.js (TypeScript) | `src/` | 폴더 | [Node.js 백엔드](node.md) |
| 백엔드 | Java | `src/main/java/<회사>/<앱>/` | 폴더 | [Java 백엔드](java.md) |
| AI | Python | `src/` | 폴더 | [Python AI 서비스](python.md) |
| 웹 | React (TypeScript) | `src/` | 폴더 | [React 웹](react.md) |
| 웹 | Next.js (TypeScript) | `src/` | 폴더 | [Next.js 웹](next.md) |
| iOS 앱 | Swift | `Sources/` | target | [Swift iOS 앱](swift.md) |
| Android 앱 | Kotlin | `app/src/main/java/<회사>/<앱>/` | 폴더 (domain만 Gradle 모듈) | [Kotlin Android 앱](kotlin.md) |

## 레포가 Node.js 서버인지 Next.js 웹인지 아는 법

둘 다 TypeScript로 쓰지만 같은 층의 말이 아닙니다. Node.js는 JavaScript를 서버에서 실행하는 프로그램이고, Next.js는 그 위에서 도는 React 프레임워크입니다. `package.json`의 `dependencies`를 보면 압니다.

| `dependencies`에 있는 것 | 만드는 것 | 읽을 곳 |
|---|---|---|
| `next` | 화면과 서버 코드를 함께 두는 웹 | [Next.js 웹](next.md) |
| `next` 없이 `react` | 화면만 만드는 웹 | [React 웹](react.md) |
| 둘 다 없고 `express`, `fastify`, `@nestjs/core` 같은 것 | API를 제공하는 서버 | [Node.js 백엔드](node.md) |

## 같은 자리, 다른 파일

맨 위 폴더를 빼면 같은 역할의 파일이 같은 자리에 있습니다. Python은 상품 추천, 나머지는 주문하기가 예제입니다.

| 언어 | `domain/` | `application/` | `adapter/inbound/` | `adapter/outbound/` |
|---|---|---|---|---|
| Rust | 주문 규칙 | 주문하기 | HTTP 핸들러 | PostgreSQL 저장소 |
| Node.js | 주문 규칙 | 주문하기 | HTTP 핸들러 | PostgreSQL 저장소 |
| Java | 주문 규칙 | 주문하기 | HTTP 핸들러 | PostgreSQL 저장소 |
| Python | 입력 특징, 순위 규칙 | 추천하기 | HTTP 라우터 | 모델 추론 |
| React | 입력 규칙 | 주문하기 | 화면, 훅 | 백엔드 호출 |
| Next.js | 입력 규칙 | 주문하기 | 화면, 입력 처리 | 백엔드 호출 |
| Swift | 입력 규칙 | 주문하기 | 화면, ViewModel | 백엔드 호출 |
| Kotlin | 입력 규칙 | 주문하기 | 화면, ViewModel | 백엔드 호출 |

`infrastructure/`는 모든 언어에서 조립을 맡습니다. 어느 약속에 어느 구현을 꽂을지 정합니다.

Rust는 계층 폴더와 파일 사이에 `src/`가 하나 더 있습니다. 이유는 [Rust 백엔드](rust.md#_2)에 있습니다.

## 잘못된 의존을 누가 막나

| 언어 | 컴파일러 | bcode |
|---|---|---|
| Rust | 막는다. `Cargo.toml`에 적은 crate만 쓸 수 있다 | `Cargo.toml`의 의존 목록을 본다 |
| Swift | 의존 방향이 거꾸로면 막는다. 목록에 없는 target은 옵션을 켜야 확실히 막고, SwiftUI 같은 기본 모듈은 막지 못한다 | `import` 줄을 본다 |
| Kotlin | domain은 막는다. 별도 모듈이라 Android를 쓸 수 없다. 나머지 계층 사이는 막지 않는다 | `import` 줄을 본다 |
| Java | 막지 않는다 | `import` 문과 코드에 적은 전체 이름을 본다 |
| Python | 막지 않는다 | `import` 문을 본다 |
| React, Next.js, Node.js | 막지 않는다 | `import` 문을 본다 |

## 아직 없는 언어

Go, C#, Vue처럼 위 표에 없는 언어와 프레임워크는 아직 이 책과 bcode가 다루지 않습니다.
