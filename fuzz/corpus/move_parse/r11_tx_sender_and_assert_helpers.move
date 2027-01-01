module demo::helpers_edge {
    public entry fun f(delegator: address, coin: Coin<SUI>, ctx: &mut TxContext) {
        let s = ctx.sender();
        let s2 = tx_context::sender(ctx);
        deep::mod::assert_authorized(s, delegator, s2);
        transfer::public_transfer(coin, s);
    }
    public entry fun truncated(ctx: &mut TxContext) {
        let s = tx_context::sender(ctx
        vault::assert_ok(s,
    }
}
