module fuzz::aptos_vault {
    use std::signer;

    struct Vault has key { admin: address, paused: bool }

    public entry fun pause(caller: &signer, addr: address) acquires Vault {
        let v = borrow_global_mut<Vault>(addr);
        assert!(signer::address_of(caller) == v.admin, 100);
        v.paused = true;
    }

    public entry fun unpause(_anyone: &signer, addr: address) acquires Vault {
        let v = borrow_global_mut<Vault>(addr);
        v.paused = false;
    }
}
