module aptos_vault::vault {
    use std::signer;
    use aptos_framework::aptos_coin::AptosCoin;
    use aptos_framework::coin;

    const E_NOT_ADMIN: u64 = 1;
    const E_ZERO_RECIPIENT: u64 = 2;
    const E_FEE_TOO_HIGH: u64 = 3;
    const E_INSUFFICIENT_BALANCE: u64 = 4;

    struct Vault has key {
        admin: address,
        fee_recipient: address,
        fee_bps: u64,
        total_deposited: u64,
    }

    public entry fun initialize(admin: &signer) {
        let admin_addr = signer::address_of(admin);
        move_to(admin, Vault {
            admin: admin_addr,
            fee_recipient: admin_addr,
            fee_bps: 0,
            total_deposited: 0,
        });
    }

    public entry fun deposit(
        user: &signer,
        vault_addr: address,
        amount: u64,
    ) acquires Vault {
        let vault = borrow_global_mut<Vault>(vault_addr);
        coin::transfer<AptosCoin>(user, vault_addr, amount);
        vault.total_deposited = vault.total_deposited + amount;
    }

    public entry fun set_fee_recipient(
        admin: &signer,
        vault_addr: address,
        recipient: address,
    ) acquires Vault {
        assert!(recipient != @0x0, E_ZERO_RECIPIENT);
        let vault = borrow_global_mut<Vault>(vault_addr);
        assert!(signer::address_of(admin) == vault.admin, E_NOT_ADMIN);
        vault.fee_recipient = recipient;
    }

    public entry fun withdraw(
        admin: &signer,
        vault_addr: address,
        amount: u64,
        recipient: address,
    ) acquires Vault {
        assert!(recipient != @0x0, E_ZERO_RECIPIENT);
        let vault = borrow_global_mut<Vault>(vault_addr);
        assert!(signer::address_of(admin) == vault.admin, E_NOT_ADMIN);
        assert!(vault.total_deposited >= amount, E_INSUFFICIENT_BALANCE);
        vault.total_deposited = vault.total_deposited - amount;
        coin::transfer<AptosCoin>(admin, recipient, amount);
    }

    public entry fun set_fee_bps(
        admin: &signer,
        vault_addr: address,
        bps: u64,
    ) acquires Vault {
        let vault = borrow_global_mut<Vault>(vault_addr);
        assert!(signer::address_of(admin) == vault.admin, E_NOT_ADMIN);
        assert!(bps <= 1_000, E_FEE_TOO_HIGH);
        vault.fee_bps = bps;
    }
}
