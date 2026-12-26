module fuzz::truncated {
    struct Pool<T, U: store + key {
        admin: address,
    }

    public entry fun broken<T: drop>(
        pool: &mut Pool<T,
        ctx: &mut TxContext
    {
        assert!(tx_context::sender(ctx) == pool.admin
        pool.admin = @0x0;
