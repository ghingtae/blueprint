# 언어별 폴더 구조

컨텍스트 안의 계층은 모든 언어에서 같습니다. 언어마다 달라지는 것은 **맨 위 폴더 이름**과 **파일을 묶는 단위**입니다. 자기 언어 페이지 하나만 읽어도 되도록 썼습니다.

| 만드는 것 | 언어 | 맨 위 폴더 | 계층 하나는 | 읽을 곳 |
|---|---|---|---|---|
| 백엔드 | Rust | `crates/` | crate | [Rust 백엔드](rust.md) |
| AI | Python | `src/` | 폴더 | [Python AI 서비스](python.md) |
| 웹 | React (TypeScript) | `src/` | 폴더 | [React 웹](react.md) |
| iOS 앱 | Swift | `Sources/` | target | [Swift iOS 앱](swift.md) |
| Android 앱 | Kotlin | `app/src/main/java/<회사>/<앱>/` | 폴더 | [Kotlin Android 앱](kotlin.md) |

## 같은 자리, 다른 파일

맨 위 폴더를 빼면 같은 역할의 파일이 같은 자리에 있습니다. Python은 상품 추천, 나머지는 주문하기가 예제입니다.

| 자리 | Rust | Python | React | Swift | Kotlin |
|---|---|---|---|---|---|
| `domain/` | `order.rs` | `features.py` | `order.ts` | `OrderDraft.swift` | `OrderDraft.kt` |
| `application/` | `place_order.rs` | `recommend.py` | `placeOrder.ts` | `PlaceOrderUseCase.swift` | `PlaceOrderUseCase.kt` |
| `adapter/inbound/` | HTTP 핸들러 | HTTP 라우터 | 화면, 훅 | 화면, ViewModel | 화면, ViewModel |
| `adapter/outbound/` | PostgreSQL 저장소 | 모델 추론 | 백엔드 호출 | 백엔드 호출 | 백엔드 호출 |
| `infrastructure/` | 조립 | 조립 | 조립 | 조립 | 조립 |

Rust는 계층 폴더와 파일 사이에 `src/`가 하나 더 있습니다. 이유는 [Rust 백엔드](rust.md#_2)에 있습니다.

## 잘못된 의존을 누가 막나

| 언어 | 컴파일러 | bcode |
|---|---|---|
| Rust | 막는다. `Cargo.toml`에 적은 crate만 쓸 수 있다 | `Cargo.toml`의 의존 목록을 본다 |
| Swift | target 사이는 막는다. SwiftUI 같은 기본 모듈은 막지 못한다 | `import` 줄을 본다 |
| Kotlin | domain을 별도 모듈로 떼면 막는다 | `import` 줄을 본다 |
| Python | 막지 않는다 | `import` 문을 본다 |
| React | 막지 않는다 | `import` 문을 본다 |

## 아직 없는 언어

Next.js, Node.js 서버, Java는 아직 이 책과 bcode가 다루지 않습니다. 하나씩 더합니다.

Next.js와 Node.js는 같은 층의 말이 아닙니다. Node.js는 JavaScript를 서버에서 실행하는 프로그램이고, Next.js는 주로 그 위에서 도는 React 프레임워크입니다. 폴더 규칙은 프레임워크가 정하므로 페이지를 따로 둡니다.

- **Next.js**는 React로 화면을 만들면서 서버 코드도 함께 두는 웹입니다.
- **Node.js 서버**는 화면 없이 API만 제공하는 백엔드입니다. NestJS나 Fastify를 쓰는 서비스가 여기에 해당합니다.
