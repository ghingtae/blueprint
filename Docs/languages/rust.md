# Rust 백엔드

이 페이지는 주문하기 API 하나로 Rust 서비스의 폴더를 설명합니다. Rust를 몰라도 폴더를 읽을 수 있게, 필요한 말부터 풉니다.

## 먼저 알아둘 말

| Rust 말 | 뜻 | 다른 언어로 치면 |
|---|---|---|
| crate | 따로 컴파일되는 코드 묶음 하나 | npm 패키지, Gradle 모듈, Swift target |
| `Cargo.toml` | crate의 이름과, 이 crate가 쓸 수 있는 다른 crate 목록 | `package.json` |
| `src/lib.rs` | crate의 입구 파일. 밖에 공개할 것을 정한다 | `index.ts` |
| 워크스페이스 | crate 여러 개를 함께 빌드하는 묶음 | 모노레포의 workspaces |
| trait | 구현 없이 약속만 적은 타입 | interface, protocol |

## 폴더

```text
crates/
├── ordering/
│   ├── domain/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── order.rs                      주문 규칙
│   │       └── order_repository.rs           저장소 약속(trait)
│   ├── application/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       └── place_order.rs                주문하기 유스케이스
│   ├── adapter/
│   │   ├── inbound/
│   │   │   ├── Cargo.toml
│   │   │   └── src/
│   │   │       └── lib.rs                    HTTP 핸들러
│   │   └── outbound/
│   │       ├── Cargo.toml
│   │       └── src/
│   │           └── lib.rs                    PostgreSQL 저장소
│   └── infrastructure/
│       ├── Cargo.toml
│       └── src/
│           └── lib.rs                        조립
├── app/
│   ├── Cargo.toml
│   └── src/
│       └── main.rs                           실행 시작점
└── core/
    ├── types/                                공통 기본 타입 (필요할 때 만든다)
    └── platform/                             공통 절차 (필요할 때 만든다)
```

다른 언어와 다르게 보이는 곳은 두 군데입니다.

- **맨 위가 `src/`가 아니라 `crates/`입니다.** Rust는 crate마다 자기 `src/`를 가집니다. 맨 위까지 `src/`로 지으면 `src/ordering/domain/src/order.rs`처럼 같은 이름이 겹칩니다.
- **계층 폴더마다 `Cargo.toml`이 있습니다.** 계층 하나가 crate 하나이기 때문입니다. `src/`를 빼고 읽으면 `ordering/domain/order.rs`가 되어 다른 언어와 같습니다.

## 코드

### domain: 업무 규칙

수량이 0인 주문은 만들 수 없습니다. 이 규칙은 HTTP도 데이터베이스도 모릅니다.

```rust title="crates/ordering/domain/src/order.rs"
#[derive(Debug)]
pub struct Order {
    id: String,
    product_id: String,
    quantity: i32,
}

#[derive(Debug, PartialEq)]
pub enum OrderError {
    InvalidQuantity,
}

impl Order {
    pub fn place(id: String, product_id: String, quantity: i32) -> Result<Order, OrderError> {
        if quantity <= 0 {
            return Err(OrderError::InvalidQuantity);
        }
        Ok(Order { id, product_id, quantity })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn product_id(&self) -> &str {
        &self.product_id
    }

    pub fn quantity(&self) -> i32 {
        self.quantity
    }
}
```

저장이 필요하다는 약속만 적고, 어디에 저장하는지는 적지 않습니다.

```rust title="crates/ordering/domain/src/order_repository.rs"
use std::future::Future;

use crate::Order;

#[derive(Debug)]
pub struct SaveError(pub String);

pub trait OrderRepository: Send + Sync + 'static {
    fn save(&self, order: &Order) -> impl Future<Output = Result<(), SaveError>> + Send;
}
```

```rust title="crates/ordering/domain/src/lib.rs"
mod order;
mod order_repository;

pub use order::{Order, OrderError};
pub use order_repository::{OrderRepository, SaveError};
```

### application: 일의 순서

```rust title="crates/ordering/application/src/place_order.rs"
use ordering_domain::{Order, OrderError, OrderRepository, SaveError};
use uuid::Uuid;

#[derive(Debug)]
pub enum PlaceOrderError {
    Rejected(OrderError),
    NotSaved(SaveError),
}

pub struct PlaceOrderUseCase<R> {
    orders: R,
}

impl<R: OrderRepository> PlaceOrderUseCase<R> {
    pub fn new(orders: R) -> Self {
        Self { orders }
    }

    pub async fn execute(&self, product_id: String, quantity: i32) -> Result<String, PlaceOrderError> {
        let id = Uuid::new_v4().to_string();
        let order = Order::place(id, product_id, quantity).map_err(PlaceOrderError::Rejected)?;
        self.orders.save(&order).await.map_err(PlaceOrderError::NotSaved)?;
        Ok(order.id().to_string())
    }
}
```

```rust title="crates/ordering/application/src/lib.rs"
mod place_order;

pub use place_order::{PlaceOrderError, PlaceOrderUseCase};
```

### adapter/inbound: 바깥이 먼저 부르는 코드

HTTP 요청을 유스케이스 입력으로 바꾸고, 결과를 응답으로 바꿉니다. React, Swift, Kotlin 예제가 보내는 요청(`productId`, `quantity`)과 받는 응답(`orderId`)이 이 모양입니다.

```rust title="crates/ordering/adapter/inbound/src/lib.rs"
use std::sync::Arc;

use axum::{Json, Router, extract::State, http::StatusCode, routing::post};
use ordering_application::{PlaceOrderError, PlaceOrderUseCase};
use ordering_domain::OrderRepository;
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlaceOrderRequest {
    product_id: String,
    quantity: i32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PlaceOrderResponse {
    order_id: String,
}

pub fn routes<R: OrderRepository>(place_order: PlaceOrderUseCase<R>) -> Router {
    Router::new()
        .route("/orders", post(handle::<R>))
        .with_state(Arc::new(place_order))
}

async fn handle<R: OrderRepository>(
    State(place_order): State<Arc<PlaceOrderUseCase<R>>>,
    Json(request): Json<PlaceOrderRequest>,
) -> Result<(StatusCode, Json<PlaceOrderResponse>), StatusCode> {
    match place_order.execute(request.product_id, request.quantity).await {
        Ok(order_id) => Ok((StatusCode::CREATED, Json(PlaceOrderResponse { order_id }))),
        Err(PlaceOrderError::Rejected(_)) => Err(StatusCode::UNPROCESSABLE_ENTITY),
        Err(PlaceOrderError::NotSaved(_)) => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}
```

### adapter/outbound: 바깥을 부르는 코드

domain의 약속(`OrderRepository`)을 PostgreSQL로 지킵니다.

```rust title="crates/ordering/adapter/outbound/src/lib.rs"
use ordering_domain::{Order, OrderRepository, SaveError};
use sqlx::PgPool;

pub struct PgOrderRepository {
    pool: PgPool,
}

impl PgOrderRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl OrderRepository for PgOrderRepository {
    async fn save(&self, order: &Order) -> Result<(), SaveError> {
        sqlx::query("INSERT INTO orders (id, product_id, quantity) VALUES ($1, $2, $3)")
            .bind(order.id())
            .bind(order.product_id())
            .bind(order.quantity())
            .execute(&self.pool)
            .await
            .map(|_| ())
            .map_err(|e| SaveError(e.to_string()))
    }
}
```

### infrastructure와 app: 조립과 시작

어떤 저장소를 꽂고 어떻게 연결할지는 infrastructure만 압니다.

```rust title="crates/ordering/infrastructure/src/lib.rs"
use axum::Router;
use ordering_application::PlaceOrderUseCase;
use ordering_outbound::PgOrderRepository;
use sqlx::PgPool;

pub async fn ordering_routes(database_url: &str) -> Result<Router, sqlx::Error> {
    let pool = PgPool::connect(database_url).await?;
    Ok(ordering_inbound::routes(PlaceOrderUseCase::new(PgOrderRepository::new(pool))))
}
```

```rust title="crates/app/src/main.rs"
use ordering_infrastructure::ordering_routes;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let routes = ordering_routes(&std::env::var("DATABASE_URL")?).await?;
    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
    axum::serve(listener, routes).await?;
    Ok(())
}
```

## 잘못된 의존을 막는 방법

`Cargo.toml`에 적지 않은 crate는 쓸 수 없습니다. domain의 목록은 비어 있으므로, domain에서 `sqlx`를 부르면 컴파일되지 않습니다. 목록에 `sqlx`를 적어 넣으면 bcode가 [A08](../harness/rules.md#a08)로 막습니다.

```toml title="crates/ordering/domain/Cargo.toml"
[package]
name = "ordering-domain"
version = "0.1.0"
edition = "2024"

[dependencies]
```

```toml title="crates/ordering/application/Cargo.toml"
[package]
name = "ordering-application"
version = "0.1.0"
edition = "2024"

[dependencies]
ordering-domain = { path = "../domain" }
uuid = { version = "1", features = ["v4"] }
```

??? note "나머지 Cargo.toml"

    ```toml title="Cargo.toml"
    [workspace]
    resolver = "3"
    members = [
        "crates/ordering/domain",
        "crates/ordering/application",
        "crates/ordering/adapter/inbound",
        "crates/ordering/adapter/outbound",
        "crates/ordering/infrastructure",
        "crates/app",
    ]
    ```

    ```toml title="crates/ordering/adapter/inbound/Cargo.toml"
    [package]
    name = "ordering-inbound"
    version = "0.1.0"
    edition = "2024"

    [dependencies]
    ordering-domain = { path = "../../domain" }
    ordering-application = { path = "../../application" }
    axum = "0.8"
    serde = { version = "1", features = ["derive"] }
    ```

    ```toml title="crates/ordering/adapter/outbound/Cargo.toml"
    [package]
    name = "ordering-outbound"
    version = "0.1.0"
    edition = "2024"

    [dependencies]
    ordering-domain = { path = "../../domain" }
    sqlx = { version = "0.8", features = ["postgres", "runtime-tokio"] }
    ```

    ```toml title="crates/ordering/infrastructure/Cargo.toml"
    [package]
    name = "ordering-infrastructure"
    version = "0.1.0"
    edition = "2024"

    [dependencies]
    ordering-application = { path = "../application" }
    ordering-inbound = { path = "../adapter/inbound" }
    ordering-outbound = { path = "../adapter/outbound" }
    axum = "0.8"
    sqlx = { version = "0.8", features = ["postgres", "runtime-tokio"] }
    ```

    ```toml title="crates/app/Cargo.toml"
    [package]
    name = "app"
    version = "0.1.0"
    edition = "2024"

    [dependencies]
    ordering-infrastructure = { path = "../ordering/infrastructure" }
    axum = "0.8"
    tokio = { version = "1", features = ["macros", "net", "rt-multi-thread"] }
    ```

## bcode 설정

crate 이름은 `<컨텍스트>-<계층>`으로 짓습니다. bcode는 `Cargo.toml`의 의존 목록을 읽어 방향을 판정합니다. 위반이 있으면 빌드도 실패하게 하려면 [설치 문서](../harness/install.md)의 "빌드에서도 막기"를 따릅니다.

```toml title="archcheck.toml"
contexts = ["ordering"]

[[root]]
path = "crates"
lang = "rust"
```
