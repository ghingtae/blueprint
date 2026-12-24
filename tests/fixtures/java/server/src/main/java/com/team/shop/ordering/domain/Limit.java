package com.team.shop.ordering.domain;

/** 대문자로 시작하는 필드와 수. 라이브러리가 아니다. */
final class Limit {
    static final double RATE = 0x1.Fp-2, MOST = 1.E5f;
    private final int Count;

    Limit(int Count) {
        this.Count = Count;
    }

    boolean over(Limit that) {
        return this.Count * RATE > that.Count;
    }
}
