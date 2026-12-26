module fuzz::sui_vault {
    use sui::tx_context::{Self, TxContext};
    use sui::transfer;
    use sui::coin::Coin;
    use sui::sui::SUI;

    public struct AdminCap has key, store { id: UID }
    public struct Vault has key { id: UID, admin: address, fee: u64 }

    public entry fun update_fee(_cap: &AdminCap, v: &mut Vault, fee: u64, ctx: &mut TxContext) {
        assert!(tx_context::sender(ctx) == v.admin, 1);
        v.fee = fee;
    }

    public entry fun drain(v: &mut Vault, c: Coin<SUI>, to: address) {
        v.fee = 0;
        transfer::public_transfer(c, to);
    }
}
