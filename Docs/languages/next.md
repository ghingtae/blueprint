# Next.js 웹

이 페이지는 주문하기 화면 하나로 Next.js 웹의 폴더를 설명합니다. App Router를 쓰는 Next.js 16과 TypeScript를 기준으로 합니다.

Next.js는 React로 화면을 만들면서 서버 코드도 함께 두는 프레임워크입니다. 화면 없이 API만 제공하면 [Node.js 백엔드](node.md)를, 서버 코드 없이 화면만 만들면 [React 웹](react.md)을 봅니다.

## 먼저 알아둘 말

| Next.js 말 | 뜻 | 다른 언어로 치면 |
|---|---|---|
| App Router | `src/app/` 안의 폴더가 그대로 주소가 되는 방식. `src/app/orders/page.tsx`가 `/orders` 화면이다 | 라우팅 설정 |
| 서버 컴포넌트 | 서버에서 그리고 결과만 브라우저로 보내는 화면. 따로 적지 않으면 모두 이것이다 | 서버 템플릿 |
| 클라이언트 컴포넌트 | 입력과 버튼처럼 브라우저에서 움직이는 화면. 파일 맨 위에 `"use client"`를 적는다 | SwiftUI `View`, Compose 함수 |
| 서버 액션 | 화면이 부르면 서버에서 실행되는 함수. 파일 맨 위에 `"use server"`를 적는다 | API 핸들러 |
| `route.ts` | 화면 없이 응답만 돌려주는 주소 | API 핸들러 |

## 폴더

```text
src/
├── ordering/
│   ├── domain/
│   │   └── order.ts                      화면에 필요한 타입과 입력 규칙
│   ├── application/
│   │   ├── orderApiPort.ts               "주문을 보내 달라"는 약속
│   │   └── placeOrder.ts                 주문하기 유스케이스
│   ├── adapter/
│   │   ├── inbound/
│   │   │   ├── CheckoutForm.tsx          화면
│   │   │   └── submitOrder.ts            화면이 보낸 값을 유스케이스에 넘긴다
│   │   └── outbound/
│   │       └── httpOrderApi.ts           백엔드 API 호출
│   └── infrastructure/
│       └── assembly.ts                   조립
├── app/
│   ├── layout.tsx                        모든 화면을 감싸는 틀
│   └── orders/
│       ├── actions.ts                    서버 액션
│       └── page.tsx                      /orders 화면
├── shared/
│   └── ui/
│       └── PrimaryButton.tsx             디자인 시스템 부품
├── proxy.ts                              화면보다 먼저 요청을 받는 코드 (필요할 때 만든다)
└── core/                                 공통 기본 타입 (필요할 때 만든다)
```

- **`src/app/`은 Next.js가 정한 자리이면서 우리 구조의 `app/`입니다.** 주소와 조립만 둡니다. `page.tsx`, `route.ts`, `actions.ts`는 업무 폴더의 코드를 부르는 얇은 파일로 씁니다. 화면과 입력 처리를 여기에 쓰면 어느 업무의 코드인지 알 수 없게 됩니다.
- **`src/` 바로 아래에는 Next.js가 정한 파일만 둡니다.** `proxy.ts`(16 이전 이름은 `middleware.ts`), `instrumentation.ts`, `instrumentation-client.ts`, `mdx-components.tsx`입니다. 다른 코드 파일을 두면 [A01](../harness/rules.md#a01) 위반입니다. 이 파일들이 부르는 코드는 `src/app/`에 둡니다. `sentry.server.config.ts`처럼 도구가 레포 맨 위에 만든 파일을 `src/`에서 부르면 이것도 A01이므로 `src/app/`으로 옮깁니다.
- **`src/pages/`는 쓰지 않습니다.** 옛 방식인 Pages Router는 지원하지 않습니다.
- **서버의 계산을 다시 하지 않습니다.** 최종 금액은 백엔드가 정합니다. 웹의 domain에는 입력 규칙과 표시 규칙만 둡니다.

## 코드

### domain: 업무 규칙

```ts title="src/ordering/domain/order.ts"
export type OrderDraft = {
  productId: string;
  quantity: number;
};

export function canPlace(draft: OrderDraft): boolean {
  return Number.isInteger(draft.quantity) && draft.quantity > 0;
}
```

### application: 일의 순서

```ts title="src/ordering/application/orderApiPort.ts"
import type { OrderDraft } from "@/ordering/domain/order";

export interface OrderApiPort {
  place(draft: OrderDraft): Promise<string>;
}
```

```ts title="src/ordering/application/placeOrder.ts"
import type { OrderApiPort } from "@/ordering/application/orderApiPort";
import { canPlace, type OrderDraft } from "@/ordering/domain/order";

export class OrderRejected extends Error {}

export type PlaceOrder = (draft: OrderDraft) => Promise<string>;

export function createPlaceOrder(api: OrderApiPort): PlaceOrder {
  return async (draft) => {
    if (!canPlace(draft)) throw new OrderRejected("수량은 1개 이상이어야 합니다");
    return api.place(draft);
  };
}
```

### adapter/inbound: 화면과 입력 처리

화면은 서버 액션을 직접 import하지 않고 prop으로 받습니다. 서버 액션은 `src/app/`에 있고, 업무 폴더는 `src/app/`을 모르기 때문입니다.

```tsx title="src/ordering/adapter/inbound/CheckoutForm.tsx"
"use client";

import { useActionState } from "react";
import type { SubmitOrder } from "@/ordering/adapter/inbound/submitOrder";
import { PrimaryButton } from "@/shared/ui/PrimaryButton";

export function CheckoutForm({ submitOrderAction }: { submitOrderAction: SubmitOrder }) {
  const [message, submit, submitting] = useActionState(submitOrderAction, "");
  return (
    <form action={submit}>
      <input type="hidden" name="productId" value="coffee" />
      <label>
        수량 <input type="number" name="quantity" defaultValue={1} />
      </label>
      <PrimaryButton label="주문하기" disabled={submitting} />
      <p>{message}</p>
    </form>
  );
}
```

브라우저가 보낸 값은 믿지 않고 서버에서 다시 확인합니다. 사용자가 고칠 수 있는 오류만 화면에 알리고, 나머지는 기록한 뒤 짧게 답합니다.

```ts title="src/ordering/adapter/inbound/submitOrder.ts"
import { OrderRejected, type PlaceOrder } from "@/ordering/application/placeOrder";

export type SubmitOrder = (previous: string, form: FormData) => Promise<string>;

export function createSubmitOrder(placeOrder: PlaceOrder): SubmitOrder {
  return async (_previous, form) => {
    const productId = form.get("productId");
    if (typeof productId !== "string") return "상품을 골라 주세요";
    try {
      return `주문 번호 ${await placeOrder({ productId, quantity: Number(form.get("quantity")) })}`;
    } catch (error) {
      if (error instanceof OrderRejected) return error.message;
      console.error(error);
      return "주문하지 못했습니다";
    }
  };
}
```

```tsx title="src/shared/ui/PrimaryButton.tsx"
export function PrimaryButton({ label, disabled }: { label: string; disabled?: boolean }) {
  return (
    <button type="submit" disabled={disabled}>
      {label}
    </button>
  );
}
```

### adapter/outbound: 백엔드 호출

```ts title="src/ordering/adapter/outbound/httpOrderApi.ts"
import type { OrderApiPort } from "@/ordering/application/orderApiPort";

export function httpOrderApi(baseUrl: () => string): OrderApiPort {
  return {
    async place(draft) {
      const response = await fetch(new URL("/orders", baseUrl()), {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(draft),
      });
      if (!response.ok) throw new Error(`주문 요청이 실패했습니다 (${response.status})`);
      const body: { orderId?: unknown } = await response.json();
      if (typeof body.orderId !== "string") throw new Error("응답에 주문 번호가 없습니다");
      return body.orderId;
    },
  };
}
```

예제는 짧게 보이려고 요청과 응답 타입을 손으로 적었습니다. 실제 서비스는 서버의 OpenAPI 명세에서 생성해 `adapter/outbound/generated/`에 두고, `archcheck.toml` 맨 위에 `generated = ["src/*/adapter/outbound/generated/**"]`를 적습니다.

### infrastructure와 app: 조립과 시작

```ts title="src/ordering/infrastructure/assembly.ts"
import "server-only";
import { createSubmitOrder } from "@/ordering/adapter/inbound/submitOrder";
import { httpOrderApi } from "@/ordering/adapter/outbound/httpOrderApi";
import { createPlaceOrder } from "@/ordering/application/placeOrder";

function orderApiUrl(): string {
  const url = process.env.ORDER_API_URL;
  if (!url) throw new Error("ORDER_API_URL이 없습니다");
  return url;
}

export const submitOrder = createSubmitOrder(createPlaceOrder(httpOrderApi(orderApiUrl)));
```

- **`import "server-only"`는 이 파일이 브라우저로 나가지 않게 막습니다.** 클라이언트 컴포넌트가 이 파일을 import하면 빌드가 실패합니다. 서버 주소와 비밀 값을 아는 파일에는 꼭 적습니다. Next.js가 알아보는 이름이라 따로 설치하지 않아도 됩니다.
- **주소는 주문할 때 읽습니다.** `next build`도 이 파일을 한 번 실행합니다. 파일 맨 위에서 바로 읽으면 빌드하는 컴퓨터에도 `ORDER_API_URL`이 있어야 합니다.

```ts title="src/app/orders/actions.ts"
"use server";

import { submitOrder } from "@/ordering/infrastructure/assembly";

export async function submitOrderAction(previous: string, form: FormData): Promise<string> {
  return submitOrder(previous, form);
}
```

```tsx title="src/app/orders/page.tsx"
import { submitOrderAction } from "@/app/orders/actions";
import { CheckoutForm } from "@/ordering/adapter/inbound/CheckoutForm";

export default function OrdersPage() {
  return <CheckoutForm submitOrderAction={submitOrderAction} />;
}
```

```tsx title="src/app/layout.tsx"
import type { ReactNode } from "react";

export default function RootLayout({ children }: { children: ReactNode }) {
  return (
    <html lang="ko">
      <body>{children}</body>
    </html>
  );
}
```

`proxy.ts`는 모든 요청보다 먼저 실행됩니다. 여러 업무에 걸친 일이므로 `app/`처럼 다룹니다. 여기서는 첫 화면을 `/orders`로 보냅니다.

```ts title="src/proxy.ts"
import { type NextRequest, NextResponse } from "next/server";

export function proxy(request: NextRequest) {
  return NextResponse.redirect(new URL("/orders", request.url));
}

export const config = { matcher: "/" };
```

## 잘못된 의존을 막는 방법

TypeScript 컴파일러는 폴더 사이의 import를 막지 않습니다. 그래서 bcode가 `import` 문을 읽어 막습니다. 화면이 `httpOrderApi`를 바로 import하면 [A05](../harness/rules.md#a05), 서버 액션을 바로 import하면 [A07](../harness/rules.md#a07), domain이 `next/headers`를 import하면 [A08](../harness/rules.md#a08) 위반입니다. 빌드도 실패하게 하려면 [설치 문서](../harness/install.md)의 "빌드에서도 막기"를 따릅니다.

## bcode 설정

언어는 `typescript`로 적고 `framework = "next"`를 더합니다. 이 줄이 있어야 `src/proxy.ts`처럼 Next.js가 자리를 정한 파일을 둘 수 있습니다. `@/`는 `src/`를 가리키게 두 곳에 적습니다. TypeScript는 `tsconfig.json`의 `compilerOptions`에 `"paths": { "@/*": ["./src/*"] }`로, bcode는 아래처럼 적습니다. 새 프로젝트를 만들 때 `src/` 폴더를 쓰겠다고 고르면 TypeScript 쪽은 이미 적혀 있습니다.

```bash
npx create-next-app@latest frontend-next-shop-web --typescript --app --src-dir --import-alias "@/*"
```

이 명령은 `AGENTS.md`도 만듭니다. AI에게 이 버전의 Next.js 문서부터 읽으라고 알리는 파일이라 그대로 커밋합니다. `CLAUDE.md`를 함께 두면 그 끝에 `@AGENTS.md`를 한 줄 적습니다. 적지 않으면 Claude Code가 `AGENTS.md`를 읽지 않습니다.

`npx tsc -v`가 7이면 TypeScript 6을 `typescript6`라는 이름으로 함께 설치합니다. 7에는 bcode가 코드를 읽을 때 쓰는 파서가 없습니다. 이때 `tsc`가 6으로 바뀌므로, 둘째 명령으로 7로 되돌립니다.

```bash
npm install -D typescript6@npm:typescript@6
npm rebuild typescript
```

ESLint를 쓰는 프로젝트는 TypeScript를 7로 올리지 않고 처음 깔린 버전을 그대로 씁니다. Next.js의 ESLint 설정(`eslint-config-next`)이 6까지만 지원합니다. 7로 올리면 `npm run lint`가 돌지 않고 위의 설치도 실패합니다.

```toml title="archcheck.toml"
contexts = ["ordering"]

[[root]]
path = "src"
lang = "typescript"
framework = "next"
alias = { "@/" = "" }
```
