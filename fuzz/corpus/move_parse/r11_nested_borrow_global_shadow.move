module demo::shadow {
    struct Auth has key { owner: address }
    public entry fun nested(creator: &signer, acc: address) acquires Auth {
        let acc = borrow_global<Auth>(acc);
        let acc = borrow_global_mut<Auth>(borrow_global<Auth>(acc).owner);
        assert!(acc.owner == signer::address_of(creator), 1);
    }
    public entry fun broken_generics<T: key + store(x: &mut T) {
        let x = borrow_global<T(x);
    }
}
