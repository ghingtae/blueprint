# Java 백엔드

이 페이지는 주문하기 API 하나로 Java 서버의 폴더를 설명합니다. HTTP와 DB는 Spring Boot 4를 기준으로 합니다.

Java로 쓴 Android 앱은 [Kotlin Android 앱](kotlin.md)의 폴더를 따르고, `archcheck.toml`의 `lang`만 `java`로 적습니다.

## 먼저 알아둘 말

| Java, Spring 말 | 뜻 | 다른 언어로 치면 |
|---|---|---|
| 패키지 | 파일 맨 위에 적는 주소. 폴더 경로와 같게 둔다 | 네임스페이스 |
| `record` | 값만 담는 클래스. 만든 뒤에는 바뀌지 않는다 | Kotlin의 `data class` |
| `interface` | 구현 없이 약속만 적은 타입 | trait, protocol |
| `@RestController`, `@Bean` | 클래스나 함수에 붙이는 표시. Spring이 읽고 할 일을 정한다 | Python의 데코레이터 |
| 빈(bean) | Spring이 만들어 두고 필요한 곳에 넣어 주는 객체 | - |

## 폴더

Java는 회사와 앱 이름이 앞에 붙어 경로가 깁니다. `com/team/shop/`까지는 Spring Initializr가 만들어 주는 자리를 그대로 쓰고, 그 아래가 다른 언어의 `src/` 아래와 같습니다.

```text
src/main/java/com/team/shop/
├── ordering/
│   ├── domain/
│   │   ├── Order.java                    주문 규칙
│   │   └── OrderRepository.java          저장소 약속
│   ├── application/
│   │   └── PlaceOrder.java               주문하기 유스케이스
│   ├── adapter/
│   │   ├── inbound/
│   │   │   └── OrderController.java      HTTP 핸들러
│   │   └── outbound/
│   │       └── JdbcOrderRepository.java  PostgreSQL 저장소
│   └── infrastructure/
│       └── OrderingAssembly.java         조립
├── app/
│   └── ShopApplication.java              실행 시작점
└── core/                                 공통 기본 타입 (필요할 때 만든다)
```

- **`controller/`, `service/`, `repository/` 폴더를 만들지 않습니다.** 컨트롤러는 그 업무의 adapter/inbound에, 서비스는 application에, DB 코드는 adapter/outbound에 둡니다. 저장소의 약속은 domain에 둡니다.
- **시작 클래스는 `app/`으로 옮깁니다.** Spring Initializr는 `ShopApplication.java`를 `shop/` 바로 아래에 만듭니다. 그대로 두면 [A01](../harness/rules.md#a01) 위반입니다. 함께 만들어진 테스트 `ShopApplicationTests.java`도 `src/test/java/com/team/shop/app/`으로 옮깁니다. `@SpringBootTest`, `@WebMvcTest`, `@DataJpaTest`를 붙인 테스트도 여기에 둡니다. 이런 테스트는 자기 패키지와 그 위에서만 시작 클래스를 찾습니다. `@WebMvcTest`는 DB 연결을 만들지 않으므로, 조립 클래스가 받는 것을 `@MockitoBean JdbcClient jdbc;`처럼 테스트에 적어 대역으로 채웁니다.
- **`package` 줄의 끝은 폴더와 같아야 합니다.** `ordering/domain/`의 파일은 package가 `ordering.domain`으로 끝나야 합니다. 다르면 bcode가 [A01](../harness/rules.md#a01)로 막습니다. 앞부분 `com.team.shop`이 맞는지는 bcode가 보지 않습니다.

## 코드

### domain: 업무 규칙

수량이 0인 주문은 만들 수 없습니다. 생성자에서 확인하므로, 이 규칙을 거치지 않고는 주문을 만들지 못합니다.

```java title="src/main/java/com/team/shop/ordering/domain/Order.java"
package com.team.shop.ordering.domain;

public record Order(String id, String productId, int quantity) {
    public Order {
        if (quantity <= 0) throw new InvalidQuantity();
    }

    public static class InvalidQuantity extends RuntimeException {
        InvalidQuantity() {
            super("수량은 1개 이상이어야 합니다");
        }
    }
}
```

저장이 필요하다는 약속만 적고, 어디에 저장하는지는 적지 않습니다. 저장하지 못했을 때 무엇을 던지는지도 약속에 넣습니다.

```java title="src/main/java/com/team/shop/ordering/domain/OrderRepository.java"
package com.team.shop.ordering.domain;

public interface OrderRepository {
    /** 저장하지 못하면 NotSaved 를 던진다. */
    void save(Order order);

    class NotSaved extends RuntimeException {
        public NotSaved(Throwable cause) {
            super("주문을 저장하지 못했습니다", cause);
        }
    }
}
```

### application: 일의 순서

```java title="src/main/java/com/team/shop/ordering/application/PlaceOrder.java"
package com.team.shop.ordering.application;

import com.team.shop.ordering.domain.Order;
import com.team.shop.ordering.domain.OrderRepository;
import java.util.UUID;

public class PlaceOrder {
    private final OrderRepository orders;

    public PlaceOrder(OrderRepository orders) {
        this.orders = orders;
    }

    public String execute(String productId, int quantity) {
        var order = new Order(UUID.randomUUID().toString(), productId, quantity);
        orders.save(order);
        return order.id();
    }
}
```

### adapter/inbound: 바깥이 먼저 부르는 코드

HTTP 요청을 유스케이스 입력으로 바꾸고, 결과를 응답으로 바꿉니다. React, Next.js, Swift, Kotlin 예제가 보내는 요청(`productId`, `quantity`)과 받는 응답(`orderId`)이 이 모양입니다.

```java title="src/main/java/com/team/shop/ordering/adapter/inbound/OrderController.java"
package com.team.shop.ordering.adapter.inbound;

import com.team.shop.ordering.application.PlaceOrder;
import com.team.shop.ordering.domain.Order;
import com.team.shop.ordering.domain.OrderRepository;
import org.springframework.http.ResponseEntity;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RequestBody;
import org.springframework.web.bind.annotation.RestController;

@RestController
public class OrderController {
    public record OrderRequest(String productId, Integer quantity) {}

    public record OrderResponse(String orderId) {}

    private final PlaceOrder placeOrder;

    public OrderController(PlaceOrder placeOrder) {
        this.placeOrder = placeOrder;
    }

    @PostMapping("/orders")
    public ResponseEntity<OrderResponse> place(@RequestBody OrderRequest request) {
        if (request.productId() == null || request.quantity() == null) return ResponseEntity.status(422).build();
        try {
            var orderId = placeOrder.execute(request.productId(), request.quantity());
            return ResponseEntity.status(201).body(new OrderResponse(orderId));
        } catch (Order.InvalidQuantity e) {
            return ResponseEntity.status(422).build();
        } catch (OrderRepository.NotSaved e) {
            return ResponseEntity.status(503).build();
        }
    }
}
```

다른 오류는 잡지 않습니다. Spring이 받아 기록하고 500으로 답합니다.

### adapter/outbound: 바깥을 부르는 코드

domain의 약속(`OrderRepository`)을 PostgreSQL로 지킵니다. Spring이 던지는 DB 오류는 여기서 domain의 말로 바꿉니다.

```java title="src/main/java/com/team/shop/ordering/adapter/outbound/JdbcOrderRepository.java"
package com.team.shop.ordering.adapter.outbound;

import com.team.shop.ordering.domain.Order;
import com.team.shop.ordering.domain.OrderRepository;
import org.springframework.dao.DataAccessException;
import org.springframework.jdbc.core.simple.JdbcClient;

public class JdbcOrderRepository implements OrderRepository {
    private final JdbcClient jdbc;

    public JdbcOrderRepository(JdbcClient jdbc) {
        this.jdbc = jdbc;
    }

    @Override
    public void save(Order order) {
        try {
            jdbc.sql("INSERT INTO orders (id, product_id, quantity) VALUES (?, ?, ?)")
                .params(order.id(), order.productId(), order.quantity())
                .update();
        } catch (DataAccessException cause) {
            throw new NotSaved(cause);
        }
    }
}
```

### infrastructure와 app: 조립과 시작

어떤 저장소를 꽂고 어떻게 연결할지는 infrastructure만 압니다. `JdbcClient`는 Spring Boot가 만들어 넣어 줍니다.

```java title="src/main/java/com/team/shop/ordering/infrastructure/OrderingAssembly.java"
package com.team.shop.ordering.infrastructure;

import com.team.shop.ordering.adapter.inbound.OrderController;
import com.team.shop.ordering.adapter.outbound.JdbcOrderRepository;
import com.team.shop.ordering.application.PlaceOrder;
import org.springframework.context.annotation.Bean;
import org.springframework.context.annotation.Configuration;
import org.springframework.jdbc.core.simple.JdbcClient;

@Configuration
public class OrderingAssembly {
    @Bean
    OrderController orderController(JdbcClient jdbc) {
        return new OrderController(new PlaceOrder(new JdbcOrderRepository(jdbc)));
    }
}
```

Spring은 시작 클래스가 있는 패키지와 그 아래에서만 클래스를 저절로 찾습니다. 시작 클래스가 `app/`에 있으므로 다른 폴더의 `@Service`, `@Repository`는 찾지 못합니다. 유스케이스와 저장소에는 이런 표시를 붙이지 않고, 조립 클래스를 `@Import`에 적어 불러옵니다. 업무를 더하면 그 업무의 조립 클래스도 `@Import`에 더합니다.

```java title="src/main/java/com/team/shop/app/ShopApplication.java"
package com.team.shop.app;

import com.team.shop.ordering.infrastructure.OrderingAssembly;
import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.context.annotation.Import;

@SpringBootApplication
@Import(OrderingAssembly.class)
public class ShopApplication {
    public static void main(String[] args) {
        SpringApplication.run(ShopApplication.class, args);
    }
}
```

### 실행과 빌드

Spring Initializr에서 Spring Web, JDBC API, PostgreSQL Driver를 고릅니다. DB 주소는 `src/main/resources/application.properties`에서 환경 변수로 받습니다. Java는 `jdbc:postgresql://`로 시작하는 주소를 씁니다.

```properties title="application.properties"
spring.datasource.url=${DATABASE_URL}
```

개발할 때는 `./gradlew bootRun`으로 켜고, 배포할 때는 `./gradlew bootJar`로 실행 파일을 만듭니다.

## Spring Data JPA를 쓸 때

`@Entity`를 붙인 클래스와 `JpaRepository`를 상속한 인터페이스는 adapter/outbound에 둡니다. domain의 `Order`에 `@Entity`를 붙이면 [A08](../harness/rules.md#a08) 위반입니다. 저장소 구현이 `Order`를 `@Entity` 객체로 바꿔 저장합니다.

이 클래스들도 Spring이 저절로 찾지 못합니다. 조립 클래스에 `@EntityScan`과 `@EnableJpaRepositories`를 붙이고, 괄호에 `basePackageClasses`로 그 폴더의 클래스를 하나 적습니다. Spring Boot 4의 `@EntityScan`은 `org.springframework.boot.persistence.autoconfigure`에 있습니다.

## 잘못된 의존을 막는 방법

Java 컴파일러는 한 모듈 안의 패키지 사이를 막지 않습니다. 그래서 bcode가 `import` 문을 읽어 막습니다. 컨트롤러가 `JdbcOrderRepository`를 바로 import하면 [A05](../harness/rules.md#a05), domain이 `org.springframework`를 import하면 [A08](../harness/rules.md#a08) 위반입니다. import하지 않고 `com.team.shop.payment.domain.Money`처럼 전체 이름을 적어도 같게 봅니다.

`java.`으로 시작하는 패키지는 `java.sql`이라도 domain에서 막지 않습니다. 문자열로 적은 클래스 이름도 읽지 못합니다. 이 둘은 리뷰에서 봅니다.

`javax.`로 시작하는 패키지, Lombok, JSpecify는 domain에서 막습니다. 값만 담는 클래스는 Lombok 대신 `record`로 쓰고, `@NullMarked` 같은 null 표시는 domain에 달지 않습니다.

Gradle 빌드도 실패하게 하려면 [설치 문서](../harness/install.md)의 "빌드에서도 막기"를 따릅니다. Maven 빌드는 아직 막지 못합니다. 커밋 전 검사와 CI로 막습니다.

## bcode 설정

`path`에는 회사와 앱 이름까지 적습니다. Gradle 모듈이 여럿이면 모듈마다 `[[root]]`를 하나씩 둡니다. 같은 폴더에 Kotlin 파일이 섞여 있으면 함께 검사합니다.

```toml title="archcheck.toml"
contexts = ["ordering"]

[[root]]
path = "src/main/java/com/team/shop"
lang = "java"
```
