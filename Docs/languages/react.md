# React 웹

이 페이지는 주문하기 화면 하나로 React 웹의 폴더를 설명합니다. 빌드 도구는 Vite, 언어는 TypeScript를 기준으로 합니다.

## 먼저 알아둘 말

| React 말 | 뜻 | 다른 언어로 치면 |
|---|---|---|
| 컴포넌트 | 화면 조각을 돌려주는 함수. 파일은 `.tsx` | SwiftUI `View`, Compose 함수 |
| 훅 | 화면의 상태를 다루는 함수. 이름이 `use`로 시작한다 | ViewModel |
| `interface` | 구현 없이 약속만 적은 타입 | trait, protocol |
| `@/` | `src/`를 가리키게 정한 줄임 경로 | 해당 없음 |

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
│   │   │   ├── CheckoutScreen.tsx        화면
│   │   │   └── useCheckoutViewModel.ts   화면의 상태와 동작
│   │   └── outbound/
│   │       └── httpOrderApi.ts           백엔드 API 호출
│   └── infrastructure/
│       └── assembly.ts                   조립
├── app/
│   └── main.tsx                          실행 시작점, 라우팅
├── shared/
│   └── ui/
│       └── PrimaryButton.tsx             디자인 시스템 부품
└── core/                                 공통 기본 타입 (필요할 때 만든다)
```

- **`components/`, `hooks/`, `services/` 폴더를 만들지 않습니다.** 화면과 훅은 그 업무의 adapter/inbound에, API 호출은 adapter/outbound에 둡니다. 여러 업무가 함께 쓰는 버튼만 `shared/ui/`에 둡니다.
- **`main.tsx`는 `src/app/`에 둡니다.** Vite가 처음 만들어 주는 자리는 `src/main.tsx`입니다. 파일을 옮기고 `index.html`의 경로를 `/src/app/main.tsx`로 바꿉니다. `src/App.tsx`처럼 함께 생긴 예시 파일은 지웁니다. `src/` 바로 아래에 코드 파일이 남으면 [A01](../harness/rules.md#a01) 위반입니다. `vite-env.d.ts` 같은 타입 선언 파일은 남겨도 됩니다.
- **서버의 계산을 다시 하지 않습니다.** 최종 금액은 서버가 정합니다. 웹의 domain에는 입력 규칙과 표시 규칙만 둡니다.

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

export type PlaceOrder = (draft: OrderDraft) => Promise<string>;

export function createPlaceOrder(api: OrderApiPort): PlaceOrder {
  return async (draft) => {
    if (!canPlace(draft)) throw new Error("수량은 1개 이상이어야 합니다");
    return api.place(draft);
  };
}
```

### adapter/inbound: 화면과 상태

```ts title="src/ordering/adapter/inbound/useCheckoutViewModel.ts"
import { useState } from "react";
import type { PlaceOrder } from "@/ordering/application/placeOrder";

export function useCheckoutViewModel(placeOrder: PlaceOrder) {
  const [message, setMessage] = useState("");
  const [submitting, setSubmitting] = useState(false);

  async function submit(productId: string, quantity: number) {
    if (submitting) return;
    setSubmitting(true);
    try {
      const orderId = await placeOrder({ productId, quantity });
      setMessage(`주문 번호 ${orderId}`);
    } catch (error) {
      setMessage(error instanceof Error ? error.message : "주문하지 못했습니다");
    } finally {
      setSubmitting(false);
    }
  }

  return { message, submit };
}
```

```tsx title="src/ordering/adapter/inbound/CheckoutScreen.tsx"
import { useCheckoutViewModel } from "@/ordering/adapter/inbound/useCheckoutViewModel";
import type { PlaceOrder } from "@/ordering/application/placeOrder";
import { PrimaryButton } from "@/shared/ui/PrimaryButton";

export function CheckoutScreen({ placeOrder }: { placeOrder: PlaceOrder }) {
  const { message, submit } = useCheckoutViewModel(placeOrder);
  return (
    <main>
      <PrimaryButton label="주문하기" onClick={() => submit("coffee", 1)} />
      <p>{message}</p>
    </main>
  );
}
```

```tsx title="src/shared/ui/PrimaryButton.tsx"
export function PrimaryButton({ label, onClick }: { label: string; onClick: () => void }) {
  return (
    <button type="button" onClick={onClick}>
      {label}
    </button>
  );
}
```

### adapter/outbound: 백엔드 호출

```ts title="src/ordering/adapter/outbound/httpOrderApi.ts"
import type { OrderApiPort } from "@/ordering/application/orderApiPort";

export const httpOrderApi: OrderApiPort = {
  async place(draft) {
    const response = await fetch("/orders", {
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
```

예제는 짧게 보이려고 요청과 응답 타입을 손으로 적었습니다. 실제 서비스는 서버의 OpenAPI 명세에서 생성해 `adapter/outbound/generated/`에 두고, `archcheck.toml` 맨 위에 `generated = ["src/*/adapter/outbound/generated/**"]`를 적습니다. 끝의 `/**`까지 적어야 bcode가 그 안의 파일을 보호합니다. 근거는 [1편 8.4절](../methodology/01-clean-architecture.md)에 있습니다.

### infrastructure와 app: 조립과 시작

```ts title="src/ordering/infrastructure/assembly.ts"
import { httpOrderApi } from "@/ordering/adapter/outbound/httpOrderApi";
import { createPlaceOrder } from "@/ordering/application/placeOrder";

export const placeOrder = createPlaceOrder(httpOrderApi);
```

```tsx title="src/app/main.tsx"
import { createRoot } from "react-dom/client";
import { CheckoutScreen } from "@/ordering/adapter/inbound/CheckoutScreen";
import { placeOrder } from "@/ordering/infrastructure/assembly";

const root = document.getElementById("root");
if (!root) throw new Error("index.html에 #root가 없습니다");
createRoot(root).render(<CheckoutScreen placeOrder={placeOrder} />);
```

## 잘못된 의존을 막는 방법

TypeScript 컴파일러는 폴더 사이의 import를 막지 않습니다. 그래서 bcode가 `import` 문을 읽어 막습니다. 화면이 `httpOrderApi`를 바로 import하면 [A05](../harness/rules.md#a05), domain이 `react`를 import하면 [A08](../harness/rules.md#a08) 위반입니다. 빌드도 실패하게 하려면 [설치 문서](../harness/install.md)의 "빌드에서도 막기"를 따릅니다.

## bcode 설정

React도 언어는 `typescript`로 적습니다. `@/`는 `src/`를 가리키게 세 곳에 적습니다. TypeScript는 `tsconfig.app.json`의 `compilerOptions`에 `"paths": { "@/*": ["./src/*"] }`로, Vite는 `vite.config.ts`의 `resolve.alias`에, bcode는 아래처럼 적습니다. Vite가 만든 `tsconfig.json`은 다른 설정 파일을 가리키기만 하므로 거기에 적으면 적용되지 않습니다.

Vite가 만드는 새 프로젝트는 TypeScript 7을 씁니다. 7에는 bcode가 코드를 읽을 때 쓰는 파서가 없으므로 6을 `typescript6`라는 이름으로 함께 설치합니다. 이때 빌드에 쓰는 `tsc`가 6으로 바뀌므로, 둘째 명령으로 7로 되돌립니다.

```bash
npm install -D typescript6@npm:typescript@6
npm rebuild typescript
```

```toml title="archcheck.toml"
contexts = ["ordering"]

[[root]]
path = "src"
lang = "typescript"
alias = { "@/" = "" }
```
