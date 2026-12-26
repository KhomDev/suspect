module fuzz::generics {
    use std::signer;

    public struct Pool<phantom CoinA, phantom CoinB, Extra: store + drop> has key, store {
        admin: address,
        reserve_a: u64,
        reserve_b: u64,
        extra: Extra,
    }

    public(package) fun internal_rebalance<A, B, E: store + drop>(
        pool: &mut Pool<A, B, E>,
        delta: u64,
    ) {
        pool.reserve_a = pool.reserve_a + delta;
    }

    public(friend) fun friend_sync<A, B, E: store + drop>(
        admin: &signer,
        addr: address,
    ) acquires Pool {
        let p = borrow_global_mut<Pool<A, B, E>>(addr);
        assert!(signer::address_of(admin) == p.admin, 7);
        p.reserve_b = 0;
    }
}
