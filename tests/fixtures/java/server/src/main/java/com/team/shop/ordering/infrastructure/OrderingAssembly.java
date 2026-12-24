package com.team.shop.ordering.infrastructure;

import com.team.shop.ordering.adapter.inbound.OrderController;
import com.team.shop.ordering.adapter.outbound.JdbcOrders;
import com.team.shop.ordering.application.OrderRepository;

public class OrderingAssembly {
    OrderRepository orders = new JdbcOrders();
}
