module sui_vault::vault {
    use sui::balance::{Self, Balance};
    use sui::coin::{Self, Coin};
    use sui::object::{Self, UID};
    use sui::sui::SUI;
    use sui::transfer;
    use sui::tx_context::{Self, TxContext};

    const ENotAdmin: u64 = 1;
    const EZeroRecipient: u64 = 2;
    const EFeeTooHigh: u64 = 3;
    const EInsufficientBalance: u64 = 4;

    public struct AdminCap has key, store {
        id: UID,
    }

    public struct Vault has key {
        id: UID,
        admin: address,
        fee_recipient: address,
        fee_bps: u64,
        balance: Balance<SUI>,
    }

    fun init(ctx: &mut TxContext) {
        let sender = tx_context::sender(ctx);
        transfer::transfer(
            AdminCap { id: object::new(ctx) },
            sender,
        );
        transfer::share_object(Vault {
            id: object::new(ctx),
            admin: sender,
            fee_recipient: sender,
            fee_bps: 0,
            balance: balance::zero<SUI>(),
        });
    }

    public entry fun deposit(vault: &mut Vault, payment: Coin<SUI>) {
        let incoming = coin::into_balance(payment);
        balance::join(&mut vault.balance, incoming);
    }

    public entry fun set_fee_recipient(
        _cap: &AdminCap,
        vault: &mut Vault,
        recipient: address,
        ctx: &mut TxContext,
    ) {
        assert!(tx_context::sender(ctx) == vault.admin, ENotAdmin);
        assert!(recipient != @0x0, EZeroRecipient);
        vault.fee_recipient = recipient;
    }

    public entry fun withdraw(
        _cap: &AdminCap,
        vault: &mut Vault,
        amount: u64,
        recipient: address,
        ctx: &mut TxContext,
    ) {
        assert!(tx_context::sender(ctx) == vault.admin, ENotAdmin);
        assert!(recipient != @0x0, EZeroRecipient);
        assert!(balance::value(&vault.balance) >= amount, EInsufficientBalance);
        let taken = balance::split(&mut vault.balance, amount);
        let payout = coin::from_balance(taken, ctx);
        transfer::public_transfer(payout, recipient);
    }

    public entry fun set_fee_bps(
        _cap: &AdminCap,
        vault: &mut Vault,
        bps: u64,
        ctx: &mut TxContext,
    ) {
        assert!(tx_context::sender(ctx) == vault.admin, ENotAdmin);
        assert!(bps <= 1_000, EFeeTooHigh);
        vault.fee_bps = bps;
    }
}
