module fuzz::comments_strings {
    /* outer /* nested block comment with assert!(false, 1) and public entry fun fake() */ still comment */
    const LABEL: vector<u8> = b"public entry fun spoof(cap: &AdminCap) { assert!(tx_context::sender(ctx) == admin, 0); }";
    const HEX: vector<u8> = x"deadbeef0123456789abcdef";

    // single line comment with borrow_global_mut<Vault>(addr)
    public fun real_fn(x: &mut u64) {
        *x = *x + 1;
    }
}
