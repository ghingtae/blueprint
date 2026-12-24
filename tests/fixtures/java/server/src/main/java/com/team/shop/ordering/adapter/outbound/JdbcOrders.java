package com.team.shop.ordering.adapter.outbound;

import com.team.shop.ordering.application.*;
import org.springframework.jdbc.core.simple.JdbcClient;

public class JdbcOrders implements OrderRepository {
    public static final String TABLE = "orders";
}
