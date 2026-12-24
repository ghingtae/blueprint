package com.team.shop.ordering.domain;

import jakarta.persistence.Entity;
import java.util.List;
import static com.team.shop.ordering.adapter.outbound.JdbcOrders.TABLE;

/* import com.team.shop.payment.domain.Money; */
@Entity
@org.hibernate.annotations.Immutable
public record Order(String id, List<String> lines) {}
