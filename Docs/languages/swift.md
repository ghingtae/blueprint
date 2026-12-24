# Swift iOS 앱

이 페이지는 주문하기 화면 하나로 iOS 앱의 폴더를 설명합니다. 화면은 SwiftUI로 만들고, 코드는 Swift Package 하나에 둡니다.

## 먼저 알아둘 말

| Swift 말 | 뜻 | 다른 언어로 치면 |
|---|---|---|
| Swift Package | 코드 묶음. `Package.swift`에 구성을 적는다 | npm 패키지, Cargo 워크스페이스 |
| target | 패키지 안에서 따로 컴파일되는 묶음 하나 | crate, Gradle 모듈 |
| `import` | 파일이 아니라 target 이름을 적는다 | crate 이름 |
| protocol | 구현 없이 약속만 적은 타입 | interface, trait |
| `public` | 다른 target에서도 쓸 수 있다는 표시 | `export`, `pub` |

## 폴더

```text
Sources/
├── ordering/
│   ├── domain/                               target OrderingDomain
│   │   └── OrderDraft.swift                  화면에 필요한 타입과 입력 규칙
│   ├── application/                          target OrderingApplication
│   │   ├── OrderApiPort.swift                "주문을 보내 달라"는 약속
│   │   └── PlaceOrderUseCase.swift           주문하기 유스케이스
│   ├── adapter/
│   │   ├── inbound/                          target OrderingInbound
│   │   │   ├── CheckoutScreen.swift          화면
│   │   │   └── CheckoutViewModel.swift       화면의 상태와 동작
│   │   └── outbound/                         target OrderingOutbound
│   │       └── URLSessionOrderApi.swift      백엔드 API 호출
│   └── infrastructure/                       target OrderingInfrastructure
│       └── OrderingAssembly.swift            조립
├── app/                                      target App
│   └── RootScreen.swift                      첫 화면, 탭과 이동
├── shared/
│   └── ui/                                   target SharedUI
│       └── PrimaryButton.swift               디자인 시스템 부품
└── core/                                     공통 기본 타입 (필요할 때 만든다)
```

- **맨 위가 `src/`가 아니라 `Sources/`입니다.** Swift Package가 정한 이름이라 그대로 따릅니다. 그 아래 폴더는 다른 언어와 똑같이 소문자로 짓습니다.
- **계층 폴더 하나가 target 하나입니다.** 폴더는 `ordering/domain`이고 target 이름은 `OrderingDomain`입니다. `import`에는 target 이름을 씁니다.
- **Xcode 프로젝트는 얇게 둡니다.** 앱 아이콘, 서명, `@main` 파일만 Xcode 프로젝트에 두고, `@main`은 이 패키지의 `RootScreen`을 띄우기만 합니다.

## 코드

### domain: 업무 규칙

```swift title="Sources/ordering/domain/OrderDraft.swift"
public struct OrderDraft: Sendable {
    public let productId: String
    public let quantity: Int

    public init?(productId: String, quantity: Int) {
        guard quantity > 0 else { return nil }
        self.productId = productId
        self.quantity = quantity
    }
}
```

### application: 일의 순서

```swift title="Sources/ordering/application/OrderApiPort.swift"
import OrderingDomain

public protocol OrderApiPort: Sendable {
    func place(_ draft: OrderDraft) async throws -> String
}
```

```swift title="Sources/ordering/application/PlaceOrderUseCase.swift"
import OrderingDomain

public enum PlaceOrderError: Error {
    case invalidQuantity
}

public struct PlaceOrderUseCase: Sendable {
    private let api: any OrderApiPort

    public init(api: any OrderApiPort) {
        self.api = api
    }

    public func execute(productId: String, quantity: Int) async throws -> String {
        guard let draft = OrderDraft(productId: productId, quantity: quantity) else {
            throw PlaceOrderError.invalidQuantity
        }
        return try await api.place(draft)
    }
}
```

### adapter/inbound: 화면과 상태

```swift title="Sources/ordering/adapter/inbound/CheckoutViewModel.swift"
import Observation
import OrderingApplication

@MainActor
@Observable
public final class CheckoutViewModel {
    public private(set) var message = ""
    private var submitting = false
    private let placeOrder: PlaceOrderUseCase

    public init(placeOrder: PlaceOrderUseCase) {
        self.placeOrder = placeOrder
    }

    func submit(productId: String, quantity: Int) async {
        guard !submitting else { return }
        submitting = true
        defer { submitting = false }
        do {
            let orderId = try await placeOrder.execute(productId: productId, quantity: quantity)
            message = "주문 번호 \(orderId)"
        } catch PlaceOrderError.invalidQuantity {
            message = "수량은 1개 이상이어야 합니다"
        } catch {
            message = "주문하지 못했습니다"
        }
    }
}
```

```swift title="Sources/ordering/adapter/inbound/CheckoutScreen.swift"
import SharedUI
import SwiftUI

public struct CheckoutScreen: View {
    @State private var viewModel: CheckoutViewModel

    public init(viewModel: CheckoutViewModel) {
        _viewModel = State(initialValue: viewModel)
    }

    public var body: some View {
        VStack {
            PrimaryButton(label: "주문하기") {
                Task { await viewModel.submit(productId: "coffee", quantity: 1) }
            }
            Text(viewModel.message)
        }
    }
}
```

```swift title="Sources/shared/ui/PrimaryButton.swift"
import SwiftUI

public struct PrimaryButton: View {
    private let label: String
    private let action: () -> Void

    public init(label: String, action: @escaping () -> Void) {
        self.label = label
        self.action = action
    }

    public var body: some View {
        Button(label, action: action).buttonStyle(.borderedProminent)
    }
}
```

### adapter/outbound: 백엔드 호출

```swift title="Sources/ordering/adapter/outbound/URLSessionOrderApi.swift"
import Foundation
import OrderingApplication
import OrderingDomain

public struct URLSessionOrderApi: OrderApiPort {
    private struct OrderRequest: Encodable {
        let productId: String
        let quantity: Int
    }

    private struct OrderResponse: Decodable {
        let orderId: String
    }

    private let baseURL: URL

    public init(baseURL: URL) {
        self.baseURL = baseURL
    }

    public func place(_ draft: OrderDraft) async throws -> String {
        var request = URLRequest(url: baseURL.appending(path: "orders"))
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONEncoder().encode(
            OrderRequest(productId: draft.productId, quantity: draft.quantity)
        )
        let (data, response) = try await URLSession.shared.data(for: request)
        guard let http = response as? HTTPURLResponse, http.statusCode == 201 else {
            throw URLError(.badServerResponse)
        }
        return try JSONDecoder().decode(OrderResponse.self, from: data).orderId
    }
}
```

예제는 짧게 보이려고 요청과 응답 타입을 손으로 적었습니다. 실제 서비스는 서버의 OpenAPI 명세에서 생성해 `adapter/outbound/generated/`에 두고, `archcheck.toml` 맨 위에 `generated = ["Sources/*/adapter/outbound/generated/**"]`를 적습니다. 끝의 `/**`까지 적어야 bcode가 그 안의 파일을 보호합니다. 근거는 [1편 8.4절](../methodology/01-clean-architecture.md)에 있습니다.

### infrastructure와 app: 조립과 시작

```swift title="Sources/ordering/infrastructure/OrderingAssembly.swift"
import Foundation
import OrderingApplication
import OrderingInbound
import OrderingOutbound

@MainActor
public func makeCheckoutScreen(baseURL: URL) -> CheckoutScreen {
    let placeOrder = PlaceOrderUseCase(api: URLSessionOrderApi(baseURL: baseURL))
    return CheckoutScreen(viewModel: CheckoutViewModel(placeOrder: placeOrder))
}
```

```swift title="Sources/app/RootScreen.swift"
import Foundation
import OrderingInfrastructure
import SwiftUI

public struct RootScreen: View {
    private let baseURL: URL

    public init(baseURL: URL) {
        self.baseURL = baseURL
    }

    public var body: some View {
        makeCheckoutScreen(baseURL: baseURL)
    }
}
```

## 잘못된 의존을 막는 방법

`Package.swift`에서 target마다 쓸 수 있는 target을 적습니다. `OrderingDomain`의 목록은 비워 둡니다. domain에서 `import OrderingOutbound`를 쓰면 의존 방향이 거꾸로라 빌드가 실패합니다.

화면이 `import OrderingOutbound`를 쓰는 경우는 다릅니다. 목록에 없어도 그 target이 먼저 빌드되어 있으면 기본 `swift build`가 통과할 수 있습니다. CI에서는 `swift build --explicit-target-dependency-import-check error`로 빌드합니다. bcode는 이 import를 [A05](../harness/rules.md#a05)로 막습니다.

`SwiftUI`는 Apple이 기본으로 주는 모듈이라 목록에 없어도 import됩니다. 이 경우는 컴파일러가 막지 못하고 bcode가 [A08](../harness/rules.md#a08)로 막습니다.

```swift title="Package.swift"
// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "Shop",
    platforms: [.iOS(.v17), .macOS(.v14)],
    products: [.library(name: "App", targets: ["App"])],
    targets: [
        .target(name: "OrderingDomain", path: "Sources/ordering/domain"),
        .target(
            name: "OrderingApplication",
            dependencies: ["OrderingDomain"],
            path: "Sources/ordering/application"
        ),
        .target(
            name: "OrderingInbound",
            dependencies: ["OrderingDomain", "OrderingApplication", "SharedUI"],
            path: "Sources/ordering/adapter/inbound"
        ),
        .target(
            name: "OrderingOutbound",
            dependencies: ["OrderingDomain", "OrderingApplication"],
            path: "Sources/ordering/adapter/outbound"
        ),
        .target(
            name: "OrderingInfrastructure",
            dependencies: ["OrderingApplication", "OrderingInbound", "OrderingOutbound"],
            path: "Sources/ordering/infrastructure"
        ),
        .target(name: "SharedUI", path: "Sources/shared/ui"),
        .target(name: "App", dependencies: ["OrderingInfrastructure"], path: "Sources/app"),
    ]
)
```

## bcode 설정

target 이름은 `<컨텍스트><계층>`으로 짓습니다. bcode는 이 이름으로 어느 계층을 import했는지 압니다. 공통 코드의 target 이름은 `CoreTypes`, `CorePlatform`입니다. 위반이 있으면 빌드도 실패하게 하려면 [설치 문서](../harness/install.md)의 "빌드에서도 막기"를 따릅니다.

```toml title="archcheck.toml"
contexts = ["ordering"]

[[root]]
path = "Sources"
lang = "swift"
```
