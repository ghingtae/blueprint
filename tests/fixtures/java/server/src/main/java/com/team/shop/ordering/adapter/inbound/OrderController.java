package com.team.shop.ordering.adapter.inbound;

import com.team.shop.ordering.adapter.outbound.JdbcOrders;
import com.team.shop.ordering.application.PlaceOrder;

class OrderController {
    void place(PlaceOrder placeOrder) {
        try {
            placeOrder.execute(null);
        }
        catch (RuntimeException ignored) {
            // 넘어간다
        }
    }
}
