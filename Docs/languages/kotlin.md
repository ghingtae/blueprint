# Kotlin Android 앱

이 페이지는 주문하기 화면 하나로 Android 앱의 폴더를 설명합니다. 화면은 Jetpack Compose로 만듭니다.

## 먼저 알아둘 말

| Kotlin, Android 말 | 뜻 | 다른 언어로 치면 |
|---|---|---|
| Gradle 모듈 | 따로 빌드되는 코드 묶음 하나 | crate, Swift target |
| 패키지 | 파일 맨 위에 적는 주소. 폴더 경로와 같게 둔다 | 네임스페이스 |
| `@Composable` | 화면 조각을 그리는 함수라는 표시 | React 컴포넌트, SwiftUI `View` |
| `interface` | 구현 없이 약속만 적은 타입 | trait, protocol |
| Activity | Android가 앱을 열 때 띄우는 시작점 | `main` |

## 폴더

Android 프로젝트는 회사와 앱 이름이 앞에 붙어 경로가 깁니다. `com/team/shop/`까지는 Android가 정한 자리이고, 그 아래가 다른 언어의 `src/` 아래와 같습니다.

```text
app/src/main/java/com/team/shop/
├── ordering/
│   ├── domain/
│   │   ├── OrderDraft.kt                 화면에 필요한 타입과 입력 규칙
│   │   └── PlaceOrderResult.kt           주문 결과의 종류
│   ├── application/
│   │   ├── OrderApiPort.kt               "주문을 보내 달라"는 약속
│   │   └── PlaceOrderUseCase.kt          주문하기 유스케이스
│   ├── adapter/
│   │   ├── inbound/
│   │   │   ├── CheckoutScreen.kt         화면
│   │   │   └── CheckoutViewModel.kt      화면의 상태와 동작
│   │   └── outbound/
│   │       └── RetrofitOrderApi.kt       백엔드 API 호출
│   └── infrastructure/
│       └── OrderingAssembly.kt           조립
├── app/
│   └── MainActivity.kt                   실행 시작점, 화면 이동
├── shared/
│   └── ui/
│       └── PrimaryButton.kt              디자인 시스템 부품
└── core/                                 공통 기본 타입 (필요할 때 만든다)
```

- **`app`이 두 번 나옵니다.** 맨 앞의 `app/`은 Android Studio가 만든 Gradle 모듈 이름입니다. `shop/` 아래의 `app/`이 여러 컨텍스트를 모으는 자리입니다.
- **`ui/`, `data/` 폴더를 만들지 않습니다.** Android 공식 가이드의 UI 계층은 adapter/inbound, 데이터 계층은 adapter/outbound에 해당합니다.
- **`package` 줄과 폴더가 같아야 합니다.** 다르면 bcode가 [A01](../harness/rules.md#a01)로 막습니다.

## 코드

### domain: 업무 규칙

```kotlin title="app/src/main/java/com/team/shop/ordering/domain/OrderDraft.kt"
package com.team.shop.ordering.domain

class OrderDraft private constructor(val productId: String, val quantity: Int) {
    companion object {
        fun of(productId: String, quantity: Int): OrderDraft? =
            if (quantity > 0) OrderDraft(productId, quantity) else null
    }
}
```

```kotlin title="app/src/main/java/com/team/shop/ordering/domain/PlaceOrderResult.kt"
package com.team.shop.ordering.domain

sealed interface PlaceOrderResult {
    data class Placed(val orderId: String) : PlaceOrderResult
    data object InvalidQuantity : PlaceOrderResult
    data object Unavailable : PlaceOrderResult
}
```

### application: 일의 순서

```kotlin title="app/src/main/java/com/team/shop/ordering/application/OrderApiPort.kt"
package com.team.shop.ordering.application

import com.team.shop.ordering.domain.OrderDraft
import com.team.shop.ordering.domain.PlaceOrderResult

interface OrderApiPort {
    suspend fun place(draft: OrderDraft): PlaceOrderResult
}
```

```kotlin title="app/src/main/java/com/team/shop/ordering/application/PlaceOrderUseCase.kt"
package com.team.shop.ordering.application

import com.team.shop.ordering.domain.OrderDraft
import com.team.shop.ordering.domain.PlaceOrderResult

class PlaceOrderUseCase(private val api: OrderApiPort) {
    suspend fun execute(productId: String, quantity: Int): PlaceOrderResult {
        val draft = OrderDraft.of(productId, quantity) ?: return PlaceOrderResult.InvalidQuantity
        return api.place(draft)
    }
}
```

### adapter/inbound: 화면과 상태

```kotlin title="app/src/main/java/com/team/shop/ordering/adapter/inbound/CheckoutViewModel.kt"
package com.team.shop.ordering.adapter.inbound

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.team.shop.ordering.application.PlaceOrderUseCase
import com.team.shop.ordering.domain.PlaceOrderResult
import kotlinx.coroutines.launch

class CheckoutViewModel(private val placeOrder: PlaceOrderUseCase) : ViewModel() {
    var message by mutableStateOf("")
        private set

    fun submit(productId: String, quantity: Int) {
        viewModelScope.launch {
            message = when (val result = placeOrder.execute(productId, quantity)) {
                is PlaceOrderResult.Placed -> "주문 번호 ${result.orderId}"
                PlaceOrderResult.InvalidQuantity -> "수량은 1개 이상이어야 합니다"
                PlaceOrderResult.Unavailable -> "주문하지 못했습니다"
            }
        }
    }
}
```

```kotlin title="app/src/main/java/com/team/shop/ordering/adapter/inbound/CheckoutScreen.kt"
package com.team.shop.ordering.adapter.inbound

import androidx.compose.foundation.layout.Column
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import com.team.shop.shared.ui.PrimaryButton

@Composable
fun CheckoutScreen(viewModel: CheckoutViewModel) {
    Column {
        PrimaryButton(label = "주문하기", onClick = { viewModel.submit("coffee", 1) })
        Text(viewModel.message)
    }
}
```

```kotlin title="app/src/main/java/com/team/shop/shared/ui/PrimaryButton.kt"
package com.team.shop.shared.ui

import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable

@Composable
fun PrimaryButton(label: String, onClick: () -> Unit) {
    Button(onClick = onClick) { Text(label) }
}
```

### adapter/outbound: 백엔드 호출

통신 오류를 빈 값으로 숨기지 않고 `Unavailable`이라는 결과로 돌려줍니다.

```kotlin title="app/src/main/java/com/team/shop/ordering/adapter/outbound/RetrofitOrderApi.kt"
package com.team.shop.ordering.adapter.outbound

import com.team.shop.ordering.application.OrderApiPort
import com.team.shop.ordering.domain.OrderDraft
import com.team.shop.ordering.domain.PlaceOrderResult
import java.io.IOException
import retrofit2.HttpException
import retrofit2.http.Body
import retrofit2.http.POST

data class OrderRequest(val productId: String, val quantity: Int)

data class OrderResponse(val orderId: String)

interface OrderService {
    @POST("orders")
    suspend fun place(@Body request: OrderRequest): OrderResponse
}

class RetrofitOrderApi(private val service: OrderService) : OrderApiPort {
    override suspend fun place(draft: OrderDraft): PlaceOrderResult =
        try {
            val response = service.place(OrderRequest(draft.productId, draft.quantity))
            PlaceOrderResult.Placed(response.orderId)
        } catch (_: IOException) {
            PlaceOrderResult.Unavailable
        } catch (_: HttpException) {
            PlaceOrderResult.Unavailable
        }
}
```

### infrastructure와 app: 조립과 시작

```kotlin title="app/src/main/java/com/team/shop/ordering/infrastructure/OrderingAssembly.kt"
package com.team.shop.ordering.infrastructure

import com.team.shop.ordering.adapter.inbound.CheckoutViewModel
import com.team.shop.ordering.adapter.outbound.OrderService
import com.team.shop.ordering.adapter.outbound.RetrofitOrderApi
import com.team.shop.ordering.application.PlaceOrderUseCase
import retrofit2.Retrofit

fun checkoutViewModel(retrofit: Retrofit): CheckoutViewModel {
    val api = RetrofitOrderApi(retrofit.create(OrderService::class.java))
    return CheckoutViewModel(PlaceOrderUseCase(api))
}
```

```kotlin title="app/src/main/java/com/team/shop/app/MainActivity.kt"
package com.team.shop.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.viewModels
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import com.team.shop.ordering.adapter.inbound.CheckoutScreen
import com.team.shop.ordering.adapter.inbound.CheckoutViewModel
import com.team.shop.ordering.infrastructure.checkoutViewModel
import retrofit2.Retrofit
import retrofit2.converter.gson.GsonConverterFactory

class MainActivity : ComponentActivity() {
    private val viewModel: CheckoutViewModel by viewModels {
        viewModelFactory { initializer { checkoutViewModel(retrofit()) } }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent { CheckoutScreen(viewModel) }
    }

    private fun retrofit(): Retrofit =
        Retrofit.Builder()
            .baseUrl("https://api.example.com/")
            .addConverterFactory(GsonConverterFactory.create())
            .build()
}
```

## 잘못된 의존을 막는 방법

모듈이 하나면 Kotlin 컴파일러는 계층 사이의 import를 막지 않습니다. bcode가 `import` 줄을 읽어 막습니다. domain에서 `androidx.*`를 import하면 [A08](../harness/rules.md#a08) 위반입니다.

컴파일러도 막게 하려면 domain을 Android가 없는 Gradle 모듈로 뗍니다. 폴더 앞부분만 `domain/src/main/kotlin/com/team/shop/`으로 바뀌고 `ordering/domain/`부터는 같습니다. 이때 `archcheck.toml`에 `[[root]]`를 하나 더 적습니다.

## bcode 설정

`path`에는 회사와 앱 이름까지 적습니다.

```toml title="archcheck.toml"
contexts = ["ordering"]

[[root]]
path = "app/src/main/java/com/team/shop"
lang = "kotlin"
```
