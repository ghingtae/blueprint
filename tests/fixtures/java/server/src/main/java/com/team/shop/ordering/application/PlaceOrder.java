package com.team.shop.ordering.application;

import com.team.shop.core.Ids;
import com.team.shop.ordering.domain.Order;
import org.springframework.transaction.annotation.Transactional;

public class PlaceOrder {
    static final String HELP = """
        import com.team.shop.payment.domain.Money;
        """;

    @Transactional
    public Order execute(com.team.shop.payment.domain.Money price) {
        return new Order("import com.team.shop.payment.domain.Money;", java.util.List.of());
    }
}
