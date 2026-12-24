# Node.js 백엔드

이 페이지는 주문하기 API 하나로 Node.js 서버의 폴더를 설명합니다. 언어는 TypeScript, HTTP는 Express 5를 기준으로 합니다. NestJS나 Fastify를 써도 폴더는 같습니다.

React 화면과 서버 코드를 한 레포에서 함께 만드는 Next.js는 [Next.js 웹](next.md)을 봅니다.

## 먼저 알아둘 말

| Node.js 말 | 뜻 | 다른 언어로 치면 |
|---|---|---|
| Node.js | JavaScript와 TypeScript를 서버에서 실행하는 프로그램 | JVM, Python 해석기 |
| `package.json` | 쓰는 패키지와 명령을 적은 파일 | `Cargo.toml`, `build.gradle.kts` |
| Express | 요청을 주소에 맞는 함수로 보내 주는 패키지 | axum, FastAPI |
| `interface` | 구현 없이 약속만 적은 타입 | trait, protocol |
| `Promise` | 나중에 끝나는 일의 결과. `await`로 기다린다 | Rust의 `Future` |

## 폴더

```text
src/
├── ordering/
│   ├── domain/
│   │   ├── order.ts                      주문 규칙
│   │   └── orderRepository.ts            저장소 약속
│   ├── application/
│   │   └── placeOrder.ts                 주문하기 유스케이스
│   ├── adapter/
│   │   ├── inbound/
│   │   │   └── orderRoutes.ts            HTTP 핸들러
│   │   └── outbound/
│   │       └── pgOrderRepository.ts      PostgreSQL 저장소
│   └── infrastructure/
│       └── assembly.ts                   조립
├── app/
│   └── main.ts                           실행 시작점
└── core/                                 공통 기본 타입 (필요할 때 만든다)
```

- **업무 이름이 계층보다 위에 옵니다.** `src/domain/ordering/`이 아니라 `src/ordering/domain/`입니다. 계층을 맨 위에 두면 주문 기능 하나를 고칠 때 폴더 네 곳을 오가게 됩니다.
- **`controllers/`, `services/`, `repositories/` 폴더를 만들지 않습니다.** 컨트롤러는 그 업무의 adapter/inbound에, 서비스는 application에, DB 코드는 adapter/outbound에 둡니다. 저장소의 약속은 domain에 둡니다.
- **시작 파일은 `src/app/main.ts`입니다.** `src/index.ts`나 `src/server.ts`처럼 `src/` 바로 아래에 코드 파일을 두면 [A01](../harness/rules.md#a01) 위반입니다.

## 코드

### domain: 업무 규칙

수량이 0인 주문은 만들 수 없습니다. 생성자를 감춰서, 이 규칙을 거치지 않고는 주문을 만들지 못하게 합니다.

```ts title="src/ordering/domain/order.ts"
export class InvalidQuantity extends Error {}

export class Order {
  readonly id: string;
  readonly productId: string;
  readonly quantity: number;

  private constructor(id: string, productId: string, quantity: number) {
    this.id = id;
    this.productId = productId;
    this.quantity = quantity;
  }

  static place(id: string, productId: string, quantity: number): Order {
    if (!Number.isInteger(quantity) || quantity <= 0) throw new InvalidQuantity("수량은 1개 이상이어야 합니다");
    return new Order(id, productId, quantity);
  }
}
```

저장이 필요하다는 약속만 적고, 어디에 저장하는지는 적지 않습니다. 저장하지 못했을 때 무엇을 던지는지도 약속에 넣습니다.

```ts title="src/ordering/domain/orderRepository.ts"
import type { Order } from "./order.ts";

export class OrderNotSaved extends Error {}

export interface OrderRepository {
  /** 저장하지 못하면 OrderNotSaved 를 던진다. */
  save(order: Order): Promise<void>;
}
```

### application: 일의 순서

```ts title="src/ordering/application/placeOrder.ts"
import { randomUUID } from "node:crypto";
import { Order } from "../domain/order.ts";
import type { OrderRepository } from "../domain/orderRepository.ts";

export type PlaceOrder = (productId: string, quantity: number) => Promise<string>;

export function createPlaceOrder(orders: OrderRepository): PlaceOrder {
  return async (productId, quantity) => {
    const order = Order.place(randomUUID(), productId, quantity);
    await orders.save(order);
    return order.id;
  };
}
```

### adapter/inbound: 바깥이 먼저 부르는 코드

HTTP 요청을 유스케이스 입력으로 바꾸고, 결과를 응답으로 바꿉니다. React, Next.js, Swift, Kotlin 예제가 보내는 요청(`productId`, `quantity`)과 받는 응답(`orderId`)이 이 모양입니다.

```ts title="src/ordering/adapter/inbound/orderRoutes.ts"
import { json, Router } from "express";
import type { PlaceOrder } from "../../application/placeOrder.ts";
import { InvalidQuantity } from "../../domain/order.ts";
import { OrderNotSaved } from "../../domain/orderRepository.ts";

export function orderRoutes(placeOrder: PlaceOrder): Router {
  const routes = Router();
  routes.post("/orders", json(), async (request, response) => {
    const { productId, quantity } = request.body ?? {};
    if (typeof productId !== "string" || typeof quantity !== "number") {
      response.sendStatus(422);
      return;
    }
    try {
      response.status(201).json({ orderId: await placeOrder(productId, quantity) });
    } catch (error) {
      if (error instanceof InvalidQuantity) response.sendStatus(422);
      else if (error instanceof OrderNotSaved) response.sendStatus(503);
      else throw error;
    }
  });
  return routes;
}
```

모르는 오류는 삼키지 않고 다시 던집니다. Express 5는 핸들러가 던진 오류를 받아 500으로 답합니다.

### adapter/outbound: 바깥을 부르는 코드

domain의 약속(`OrderRepository`)을 PostgreSQL로 지킵니다.

```ts title="src/ordering/adapter/outbound/pgOrderRepository.ts"
import type { Pool } from "pg";
import { OrderNotSaved, type OrderRepository } from "../../domain/orderRepository.ts";

export function pgOrderRepository(pool: Pool): OrderRepository {
  return {
    async save(order) {
      try {
        await pool.query("INSERT INTO orders (id, product_id, quantity) VALUES ($1, $2, $3)", [
          order.id,
          order.productId,
          order.quantity,
        ]);
      } catch (cause) {
        throw new OrderNotSaved("주문을 저장하지 못했습니다", { cause });
      }
    },
  };
}
```

### infrastructure와 app: 조립과 시작

어떤 저장소를 꽂고 어떻게 연결할지는 infrastructure만 압니다.

```ts title="src/ordering/infrastructure/assembly.ts"
import type { Router } from "express";
import { Pool } from "pg";
import { orderRoutes } from "../adapter/inbound/orderRoutes.ts";
import { pgOrderRepository } from "../adapter/outbound/pgOrderRepository.ts";
import { createPlaceOrder } from "../application/placeOrder.ts";

export function orderingRoutes(databaseUrl: string): Router {
  const pool = new Pool({ connectionString: databaseUrl });
  pool.on("error", (error) => console.error("쉬고 있던 DB 연결이 끊겼습니다", error));
  return orderRoutes(createPlaceOrder(pgOrderRepository(pool)));
}
```

`pool.on("error", ...)`가 없으면 DB가 잠깐 끊겼을 때 서버가 꺼질 수 있습니다.

```ts title="src/app/main.ts"
import express from "express";
import { orderingRoutes } from "../ordering/infrastructure/assembly.ts";

const databaseUrl = process.env.DATABASE_URL;
if (!databaseUrl) throw new Error("DATABASE_URL이 없습니다");

const server = express();
server.use(orderingRoutes(databaseUrl));
server.listen(8080);
```

### 실행과 빌드

Node.js 24는 TypeScript 파일을 바로 실행합니다. 개발할 때는 `npm run dev`로 켜고, 배포할 때는 `npm run build`로 `dist/`를 만들어 `npm start`로 켭니다. 쓰는 패키지는 아래처럼 설치합니다.

```bash
npm install express pg
npm install -D typescript @types/node @types/express @types/pg
```

```json title="package.json"
{
  "name": "backend-node-shop-order",
  "private": true,
  "type": "module",
  "scripts": {
    "dev": "node --watch src/app/main.ts",
    "build": "tsc",
    "start": "node dist/app/main.js"
  }
}
```

`import`에는 실제 파일 이름인 `.ts`를 적습니다. `rewriteRelativeImportExtensions`가 `dist/`를 만들 때 `.js`로 바꿉니다. `erasableSyntaxOnly`는 Node.js가 바로 실행하지 못하는 문법(`enum` 등)을 막습니다.

```json title="tsconfig.json"
{
  "compilerOptions": {
    "target": "es2024",
    "module": "nodenext",
    "types": ["node"],
    "rootDir": "src",
    "outDir": "dist",
    "strict": true,
    "verbatimModuleSyntax": true,
    "erasableSyntaxOnly": true,
    "rewriteRelativeImportExtensions": true
  },
  "include": ["src"]
}
```

## NestJS와 Fastify를 쓸 때

NestJS 프로젝트는 이 명령으로 만듭니다.

```bash
npx @nestjs/cli@latest new backend-node-shop-order --skip-skills --no-observe
```

- **`--skip-skills`는 꼭 붙입니다.** 빼면 NestJS가 AI용 안내를 `.claude/skills/`와 `.agents/skills/`에 넣습니다. 거기에는 작은 앱이면 포트와 어댑터를 나누지 말라고 적혀 있어 우리 구조와 부딪힙니다.
- `--no-observe`는 NestJS의 모니터링 서비스(Observe)를 붙이지 않습니다. 쓰기로 했으면 뺍니다.

처음 만들어지는 파일은 모두 `src/` 바로 아래에 있습니다. 아래 자리로 옮기고 다음을 고칩니다.

- `nest-cli.json`: `"entryFile": "app/main"`을 더합니다.
- `package.json`: `start:prod`를 `node dist/app/main`으로 바꿉니다.
- `test/app.e2e-spec.ts`: import를 새 자리로 바꿉니다.
- `AGENTS.md`: 적혀 있는 파일 자리를 새 자리로 바꿉니다. Observe를 쓰지 않으면 `Production data` 절은 지웁니다.
- `CLAUDE.md`: 이 파일을 두면 끝에 `@AGENTS.md`를 한 줄 적습니다. 적지 않으면 Claude Code가 `AGENTS.md`를 읽지 않습니다.

| NestJS | 자리 |
|---|---|
| `main.ts`, `app.module.ts` | `src/app/` |
| `@Controller` 클래스와 요청·응답 타입 | adapter/inbound |
| 유스케이스 클래스 | application |
| DB와 외부 API를 부르는 클래스 | adapter/outbound |
| 업무마다 하나씩 두는 `@Module` 클래스 | infrastructure |

Fastify의 라우트와 플러그인도 요청을 받는 코드이므로 adapter/inbound에 둡니다.

## 잘못된 의존을 막는 방법

TypeScript 컴파일러는 폴더 사이의 import를 막지 않습니다. 그래서 bcode가 `import` 문과 `require`를 읽어 막습니다. 핸들러가 `pgOrderRepository`를 바로 import하면 [A05](../harness/rules.md#a05), domain이 `pg`를 import하면 [A08](../harness/rules.md#a08) 위반입니다. `node:fs`처럼 Node.js에 들어 있는 모듈도 domain에서는 쓸 수 없습니다. 빌드도 실패하게 하려면 [설치 문서](../harness/install.md)의 "빌드에서도 막기"를 따릅니다.

## bcode 설정

언어는 `typescript`로 적습니다. `@/`나 `#src/`처럼 줄임 경로를 쓰면 `alias`에도 적습니다. 이 페이지의 예제처럼 상대 경로만 쓰면 적지 않습니다.

`npm install -D typescript`는 TypeScript 7을 설치합니다. 7에는 bcode가 코드를 읽을 때 쓰는 파서가 없으므로 6을 `typescript6`라는 이름으로 함께 설치합니다. 이때 빌드에 쓰는 `tsc`가 6으로 바뀌므로, 둘째 명령으로 7로 되돌립니다.

```bash
npm install -D typescript6@npm:typescript@6
npm rebuild typescript
```

```toml title="archcheck.toml"
contexts = ["ordering"]

[[root]]
path = "src"
lang = "typescript"
```
