package com.team.shop.core;

import com.team.shop.ordering.domain.Order;

public final class Ids {
    static String of(Order order) {
        return order.id();
    }
}
