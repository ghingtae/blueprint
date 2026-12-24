package com.team.shop.app;

import com.team.shop.ordering.infrastructure.OrderingAssembly;
import org.springframework.boot.autoconfigure.SpringBootApplication;

@SpringBootApplication(scanBasePackages = "com.team.shop")
class ShopApplication {
    OrderingAssembly ordering;
}
