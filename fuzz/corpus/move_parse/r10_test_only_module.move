#[test_only]
module fuzz::vault_tests {
    use std::signer;

    struct Dummy has key { admin: address }

    #[test(admin = @0x1)]
    public fun test_init(admin: &signer) {
        let _ = signer::address_of(admin);
    }

    #[test]
    #[expected_failure(abort_code = 1)]
    fun test_fail() {
        abort 1
    }
}

module fuzz::prod_with_test_fn {
    struct State has key { val: u64 }

    #[test_only]
    public entry fun test_helper(s: &mut State) {
        s.val = 999;
    }

    #[test]
    fun unit_case() {}

    public entry fun live_entry(s: &mut State, v: u64) {
        s.val = v;
    }
}
