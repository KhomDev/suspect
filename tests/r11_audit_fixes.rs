#![cfg(feature = "experimental")]

use suspect::frontend::{cosmwasm, foundry, move_lang, vyper};
use suspect::map;

#[test]
fn issue_38_6_foundry_passes_sender_modifier_not_auth() {
    let src = r#"
contract A {
    uint256 public x; event Seen(address who);
    modifier logs(address who) { emit Seen(who); _; }
    function drain(address payable to) external logs(msg.sender) { x = 1; to.transfer(1); }
}
"#;
    let prog = foundry::parse_files(&[("src/A.sol".into(), src.into())], None);
    let m = map::build(&prog);
    let rendered = map::text(&m);
    let drain = m
        .instructions
        .iter()
        .find(|i| i.name == "drain" || i.name.ends_with("::drain"))
        .expect("A::drain");
    assert!(
        drain.no_signer.is_some(),
        "38.6: modifier logs(msg.sender) only emits an event; expected no_signer. Map:\n{rendered}"
    );
    assert!(
        !rendered.contains("modifier logs checks msg_sender"),
        "38.6: must not invent modifier logs checks msg_sender. Map:\n{rendered}"
    );
}

#[test]
fn issue_38_7_foundry_resolved_only_modifier_not_trusted_by_name() {
    let src = r#"
contract A {
    uint256 public x; bool public open;
    modifier onlyWhenOpen() { require(open); _; }
    function drain(address payable to) external onlyWhenOpen { x = 1; to.transfer(1); }
}
"#;
    let prog = foundry::parse_files(&[("src/A.sol".into(), src.into())], None);
    let m = map::build(&prog);
    let rendered = map::text(&m);
    let drain = m
        .instructions
        .iter()
        .find(|i| i.name == "drain" || i.name.ends_with("::drain"))
        .expect("A::drain");
    assert!(
        drain.no_signer.is_some(),
        "38.7: onlyWhenOpen only checks open, not msg.sender; expected no_signer. Map:\n{rendered}"
    );
    assert!(
        !rendered.contains("modifier onlyWhenOpen checks msg_sender"),
        "38.7: must not invent modifier onlyWhenOpen checks msg_sender. Map:\n{rendered}"
    );
    assert!(
        rendered.contains("open"),
        "38.7: expected the open guard to remain visible. Map:\n{rendered}"
    );
}

#[test]
fn issue_38_8_foundry_computed_from_msg_sender_not_alias() {
    let src = r#"
contract A {
    mapping(address => uint256) public hits; uint256 public x;
    function drain(address payable to) external { uint256 n = hits[msg.sender]; require(n < 100); x = 1; to.transfer(1); }
}
"#;
    let prog = foundry::parse_files(&[("src/A.sol".into(), src.into())], None);
    let m = map::build(&prog);
    let rendered = map::text(&m);
    let drain = m
        .instructions
        .iter()
        .find(|i| i.name == "drain" || i.name.ends_with("::drain"))
        .expect("A::drain");
    assert!(
        drain.no_signer.is_some(),
        "38.8: hits[msg.sender] < 100 is not caller auth; expected no_signer. Map:\n{rendered}"
    );
    assert!(
        !drain
            .accounts
            .iter()
            .any(|a| a.name == "msg_sender" && a.signer),
        "38.8: must not mark msg_sender as Signer. Map:\n{rendered}"
    );
}

#[test]
fn issue_38_9_foundry_computed_from_param_not_alias() {
    let src = r#"
contract A {
    uint256 public x;
    function drain(address to) external { uint256 size = to.code.length + 1; require(size > 0); x = 1; payable(to).transfer(1); }
}
"#;
    let prog = foundry::parse_files(&[("src/A.sol".into(), src.into())], None);
    let m = map::build(&prog);
    let rendered = map::text(&m);
    let drain = m
        .instructions
        .iter()
        .find(|i| i.name == "drain" || i.name.ends_with("::drain"))
        .expect("A::drain");
    assert!(
        drain.unbound_accounts.iter().any(|u| u == "to"),
        "38.9: size = to.code.length + 1 is not a plain alias of to; to must stay unbound. Map:\n{rendered}"
    );
    assert!(
        !rendered.contains("checked(to)"),
        "38.9: must not print checked(to). Map:\n{rendered}"
    );
}

#[test]
fn issue_38_10_move_tx_context_sender_as_recipient_not_auth() {
    let src = r#"
module demo::vault {
    public struct Vault has key { id: UID, bal: Balance<SUI>, owner: address }
    public entry fun drain(v: &mut Vault, ctx: &mut TxContext) {
        let c = coin::take(&mut v.bal, 1, ctx);
        transfer::public_transfer(c, tx_context::sender(ctx));
    }
}
"#;
    let prog = move_lang::parse_files(&[("sources/vault.move".into(), src.into())], None);
    let m = map::build(&prog);
    let rendered = map::text(&m);
    let drain = m
        .instructions
        .iter()
        .find(|i| i.name == "drain" || i.name.ends_with("::drain"))
        .expect("vault::drain");
    assert!(
        drain.no_signer.is_some(),
        "38.10: tx_context::sender(ctx) is only the transfer recipient; expected no_signer. Map:\n{rendered}"
    );
    assert!(
        !drain
            .accounts
            .iter()
            .any(|a| a.name == "tx_sender" && a.signer),
        "38.10: must not mark tx_sender as Signer. Map:\n{rendered}"
    );
}

#[test]
fn issue_38_11_move_unresolved_assert_helper_not_trusted() {
    let src = r#"
module demo::vault {
    public struct Vault has key { id: UID, bal: Balance<SUI>, owner: address }
    public entry fun drain(v: &mut Vault, ctx: &mut TxContext) {
        debug::assert_logged(v, tx_context::sender(ctx));
        let c = coin::take(&mut v.bal, 1, ctx);
        transfer::public_transfer(c, tx_context::sender(ctx));
    }
}
"#;
    let prog = move_lang::parse_files(&[("sources/vault.move".into(), src.into())], None);
    let m = map::build(&prog);
    let rendered = map::text(&m);
    let drain = m
        .instructions
        .iter()
        .find(|i| i.name == "drain" || i.name.ends_with("::drain"))
        .expect("vault::drain");
    assert!(
        drain.no_signer.is_some(),
        "38.11: unresolved debug::assert_logged must not create a signer or hide no_signer. Map:\n{rendered}"
    );
    assert!(
        !rendered.contains("guard: assert_logged"),
        "38.11: unresolved assert_* helper must not print as a guard. Map:\n{rendered}"
    );
    assert!(
        prog.all_unknowns()
            .any(|u| u.reason.contains("assert_logged")),
        "38.11: unresolved assert_* helper must emit an Unknown. Unknowns: {:?}\nMap:\n{rendered}",
        prog.all_unknowns().collect::<Vec<_>>()
    );
}

#[test]
fn issue_38_12_move_two_signers_keep_real_param_names() {
    let src = r#"
module demo::vault {
    struct Vault has key { owner: address, admin: address }
    public entry fun move_it(payer: &signer, admin: &signer, v: &mut Vault) {
        assert!(v.owner == signer::address_of(payer), 1);
    }
}
"#;
    let prog = move_lang::parse_files(&[("sources/vault.move".into(), src.into())], None);
    let m = map::build(&prog);
    let rendered = map::text(&m);
    let mv = m
        .instructions
        .iter()
        .find(|i| i.name == "move_it" || i.name.ends_with("::move_it"))
        .expect("vault::move_it");
    let acct_names: Vec<&str> = mv.accounts.iter().map(|a| a.name.as_str()).collect();
    assert!(
        acct_names.contains(&"payer") && acct_names.contains(&"admin"),
        "38.12: both payer and admin must appear with real parameter names; got {acct_names:?}. Map:\n{rendered}"
    );
    assert!(
        !acct_names.contains(&"signer"),
        "38.12: must not merge signers into synthetic 'signer'; got {acct_names:?}. Map:\n{rendered}"
    );
}

#[test]
fn issue_38_13_cosmwasm_no_invented_vm_runtime_guard_and_ibc_not_exempt() {
    let src = r#"
use cosmwasm_std::{entry_point, DepsMut, Env, Response, StdResult, IbcPacketReceiveMsg, IbcReceiveResponse, BankMsg, Coin, Reply};

#[entry_point]
pub fn sudo(_deps: DepsMut, _env: Env, _msg: SudoMsg) -> StdResult<Response> {
    Ok(Response::new().add_message(BankMsg::Send { to_address: "a".into(), amount: vec![Coin::new(1u128, "uatom")] }))
}

#[entry_point]
pub fn reply(_deps: DepsMut, _env: Env, _msg: Reply) -> StdResult<Response> {
    Ok(Response::new().add_message(BankMsg::Send { to_address: "a".into(), amount: vec![Coin::new(1u128, "uatom")] }))
}

#[entry_point]
pub fn ibc_packet_receive(_deps: DepsMut, _env: Env, _msg: IbcPacketReceiveMsg) -> StdResult<IbcReceiveResponse> {
    Ok(IbcReceiveResponse::new().add_message(BankMsg::Send { to_address: "a".into(), amount: vec![Coin::new(1u128, "uatom")] }))
}
"#;
    let prog = cosmwasm::parse_files(&[("src/contract.rs".into(), src.into())], None);
    let m = map::build(&prog);
    let rendered = map::text(&m);
    assert!(
        !rendered.contains("vm_runtime.is_signer"),
        "38.13: must not invent vm_runtime.is_signer guard. Map:\n{rendered}"
    );
    let ibc = m
        .instructions
        .iter()
        .find(|i| i.name == "ibc_packet_receive")
        .expect("ibc_packet_receive");
    assert!(
        ibc.no_signer.is_some(),
        "38.13: ibc_packet_receive receives cross-chain packet data and has no checks; must show no_signer. Map:\n{rendered}"
    );
}

#[test]
fn issue_38_14_foundry_or_and_revert_logic() {
    let src = r#"
contract A {
    address public owner;
    bool public isOpen;
    address public deployer;
    uint256 public deadline;
    uint256 public x;

    function orBypass(address payable to) external {
        require(msg.sender == owner || isOpen);
        x = 1;
        to.transfer(1);
    }

    function deployAfterDeadline(address payable to) external {
        if (msg.sender != deployer && block.timestamp <= deadline) {
            revert();
        }
        x = 2;
        to.transfer(1);
    }
}
"#;
    let prog = foundry::parse_files(&[("src/A.sol".into(), src.into())], None);
    let m = map::build(&prog);
    let rendered = map::text(&m);
    assert!(
        !rendered.contains("self.owner == msg_sender.key()"),
        "38.14: require(msg.sender == owner || isOpen) must not emit self.owner == msg_sender.key(). Map:\n{rendered}"
    );
    assert!(
        !rendered.contains("self.deployer == msg_sender.key()"),
        "38.14: if (msg.sender != deployer && block.timestamp <= deadline) revert() must not emit self.deployer == msg_sender.key(). Map:\n{rendered}"
    );
}

#[test]
fn issue_38_15_vyper_staticcall_emits_unknown() {
    let src = r#"
interface IERC20:
    def balanceOf(who: address) -> uint256: view

@external
def read_only(token: address) -> uint256:
    bal: uint256 = staticcall IERC20(token).balanceOf(self)
    return bal
"#;
    let prog = vyper::parse_files(&[("contracts/Read.vy".into(), src.into())], None);
    let m = map::build(&prog);
    let rendered = map::text(&m);
    assert!(
        prog.all_unknowns().any(|u| u.reason.contains("staticcall")),
        "38.15: Vyper staticcall must emit an Unknown rather than vanishing silently. Unknowns: {:?}\nMap:\n{rendered}",
        prog.all_unknowns().collect::<Vec<_>>()
    );
}

#[test]
fn mutant_kill_foundry_two_level_super_chain() {
    let src = r#"
contract Base {
    address public owner;
    uint256 public x;
    function step2() internal virtual {
        require(msg.sender == owner);
        x = 1;
    }
    function step1() public virtual {
        super.step2();
    }
}
contract Child is Base {
    function step1() public override {
        super.step1();
    }
}
"#;
    let prog = foundry::parse_files(&[("src/Chain.sol".into(), src.into())], None);
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name == "Child::step1")
        .expect("Child::step1 entry point");
    assert!(
        ep.writes.iter().any(|w| w.field == "x"),
        "two-level super chain must inherit Base::step2 write to x: {:?}",
        ep.writes
    );
}

#[test]
fn mutant_kill_foundry_non_reverting_braced_if_before_revert() {
    let src = r#"
contract A {
    address public owner;
    uint256 public x;
    function act(address payable to) external {
        if (msg.sender != owner) {
            x = 1;
        }
        revert();
    }
}
"#;
    let prog = foundry::parse_files(&[("src/Branch.sol".into(), src.into())], None);
    let m = map::build(&prog);
    let rendered = map::text(&m);
    assert!(
        !rendered.contains("self.owner == msg_sender.key()"),
        "non-reverting braced if followed by revert() must not invert into owner == msg_sender. Map:
{rendered}"
    );
}

#[test]
fn mutant_kill_foundry_plain_sender_copy_rejects_member_access() {
    let src = r#"
contract A {
    uint256 public x;
    function viaMsgSenderBalance(address payable to) external {
        uint256 b = msg.sender.balance;
        require(b > 0);
        x = 1;
        to.transfer(1);
    }
    function viaMetaSenderBalance(address payable to) external {
        uint256 b = _msgSender().balance;
        require(b > 0);
        x = 1;
        to.transfer(1);
    }
}
"#;
    let prog = foundry::parse_files(&[("src/Copy.sol".into(), src.into())], None);
    let m = map::build(&prog);
    let rendered = map::text(&m);
    assert!(
        !rendered.contains("msg_sender Signer"),
        "msg.sender.balance / _msgSender().balance must not count as plain sender copy. Map:
{rendered}"
    );
}

#[test]
fn mutant_kill_vyper_bracket_balance_ignores_parens_in_string_literal() {
    let src = r#"
owner: public(address)
x: public(uint256)

@external
def set_x():
    assert msg.sender == self.owner, "unbalanced ("
    self.x = 1
"#;
    let prog = vyper::parse_files(&[("contracts/StrParen.vy".into(), src.into())], None);
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("set_x"))
        .expect("set_x entry point");
    assert!(
        ep.writes.iter().any(|w| w.field == "x"),
        "unbalanced paren inside string literal must not swallow self.x = 1: {:?}",
        ep.writes
    );
}

#[test]
fn mutant_kill_move_bare_unresolved_assert_helper_and_signer_constraint_and_shadowed_addr() {
    let bare_assert_src = r#"
module demo::vault {
    public struct Vault has key { id: UID, owner: address, recipient: address }
    public entry fun act(v: &mut Vault, to: address, expected: address, payer: &signer) {
        assert_external(v);
        assert!(v.owner == signer::address_of(payer), 0);
        let v_ref = borrow_global_mut<Vault>(to);
        assert!(v_ref.recipient == expected, 1);
        v_ref.recipient = expected;
    }
}
"#;
    let prog = move_lang::parse_files(
        &[("sources/vault.move".into(), bare_assert_src.into())],
        None,
    );
    assert!(
        prog.all_unknowns()
            .any(|u| u.reason.contains("assert_external")),
        "bare unresolved assert_external must emit an Unknown: {:?}",
        prog.all_unknowns().collect::<Vec<_>>()
    );
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("act"))
        .expect("act entry point");
    let vault_acc = ep
        .accounts
        .iter()
        .find(|a| a.name == "v")
        .expect("v account");
    let has_signer_constraint = vault_acc.constraints.iter().any(|c| {
        matches!(c, suspect::ir::Constraint::Constraint { expr } if expr == "v.owner == payer.key()")
    });
    assert!(
        has_signer_constraint,
        "v account must carry signer constraint v.owner == payer.key(): {:?}",
        vault_acc.constraints
    );
    let to_acc = ep
        .accounts
        .iter()
        .find(|a| a.name == "to")
        .expect("to account");
    let to_checked = to_acc.constraints.iter().any(|c| {
        matches!(c, suspect::ir::Constraint::Constraint { expr } if expr.contains("checked(to)"))
    });
    assert!(
        to_checked,
        "shadowed borrow_global_mut param v_ref checked on one side must mark to as checked: {:?}",
        to_acc.constraints
    );
}
