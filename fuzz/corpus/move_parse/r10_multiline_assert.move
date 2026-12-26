module fuzz::multiline {
    use sui::tx_context::{Self, TxContext};

    struct State has key { admin: address, val: u64 }

    public entry fun set_val(s: &mut State, v: u64, ctx: &mut TxContext) {
        assert!(
            /* sender check */
            tx_context::sender(ctx) // caller address
                == /* compare against */ s.admin,
            /* error code */
            401
        );
        s.val = v;
    }
}
