#![cfg(feature = "experimental")]

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;
use suspect::frontend::{cosmwasm, foundry, move_lang, vyper};
use suspect::ir::{Constraint, SinkKind};
use suspect::map;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn suspect_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_suspect"))
}

fn norm_path(p: &str) -> String {
    p.replace('\\', "/")
}

#[test]
fn r11_fix01_cosmwasm_cfg_attr_entry_point_polarity() {
    let src = r#"
use cosmwasm_std::{entry_point, DepsMut, Env, MessageInfo, Response, StdResult};

#[cfg_attr(not(feature = "library"), entry_point)]
pub fn instantiate(deps: DepsMut, _env: Env, _info: MessageInfo, _msg: InstantiateMsg) -> StdResult<Response> {
    Ok(Response::new())
}

#[cfg_attr(not(feature = "library"), cosmwasm_std::entry_point)]
pub fn migrate(deps: DepsMut, _env: Env, _msg: MigrateMsg) -> StdResult<Response> {
    Ok(Response::new())
}

#[cfg_attr(not(feature = "library"), allow(dead_code))]
pub fn ignored_helper(_deps: DepsMut) {}

pub fn plain_helper(_deps: DepsMut) {}
"#;
    let prog = cosmwasm::parse_files(&[("src/lib.rs".into(), src.into())], None);
    let m = map::build(&prog);
    let names: Vec<&str> = m.instructions.iter().map(|i| i.name.as_str()).collect();

    assert!(
        names.contains(&"instantiate"),
        "missing instantiate: {names:?}"
    );
    assert!(names.contains(&"migrate"), "missing migrate: {names:?}");
    assert!(
        !names.contains(&"ignored_helper"),
        "allow(dead_code) cfg_attr must not be an entry point: {names:?}"
    );
    assert!(
        !names.contains(&"plain_helper"),
        "unannotated fn must not be an entry point: {names:?}"
    );
}

#[test]
fn r11_fix02_cosmwasm_cross_file_helper_span_file_preservation() {
    let lib_src = r#"
use cosmwasm_std::{entry_point, DepsMut, Env, MessageInfo, Response, StdResult};
use cw_storage_plus::Item;

pub const LOCAL_STATE: Item<u64> = Item::new("local_state");

#[cfg_attr(not(feature = "library"), entry_point)]
pub fn instantiate(deps: DepsMut, env: Env, info: MessageInfo, msg: InstantiateMsg) -> StdResult<Response> {
    LOCAL_STATE.save(deps.storage, &1u64)?;
    _instantiate(deps, env, info, msg)
}
"#;
    let contract_src = r#"
use cosmwasm_std::{DepsMut, Env, MessageInfo, Response, StdResult};
use cw_storage_plus::Item;

pub const CONFIG: Item<Config> = Item::new("config");

pub fn _instantiate(deps: DepsMut, _env: Env, _info: MessageInfo, _msg: InstantiateMsg) -> StdResult<Response> {
    CONFIG.save(deps.storage, &Config {})?;
    Ok(Response::new())
}
"#;
    let prog = cosmwasm::parse_files(
        &[
            ("src/lib.rs".into(), lib_src.into()),
            ("src/contract.rs".into(), contract_src.into()),
        ],
        None,
    );
    let m = map::build(&prog);
    let inst = m
        .instructions
        .iter()
        .find(|i| i.name == "instantiate")
        .expect("instantiate instruction");

    let cfg = inst
        .accounts
        .iter()
        .find(|a| a.name == "config")
        .expect("config account");
    assert_eq!(
        norm_path(&cfg.span.file),
        "src/contract.rs",
        "cross-file helper account must preserve callee file path"
    );

    let local = inst
        .accounts
        .iter()
        .find(|a| a.name == "local_state")
        .expect("local_state account");
    assert_eq!(
        norm_path(&local.span.file),
        "src/lib.rs",
        "caller-local account must keep caller file path"
    );
}

#[test]
fn r11_fix03_cosmwasm_vm_callbacks_excluded_from_no_signer_polarity() {
    let src = r#"
use cosmwasm_std::{entry_point, BankMsg, Coin, DepsMut, Env, MessageInfo, Reply, Response, StdError, StdResult};
use cw_storage_plus::Item;

pub const ADMIN: Item<String> = Item::new("admin");

#[cfg_attr(not(feature = "library"), entry_point)]
pub fn reply(_deps: DepsMut, _env: Env, _msg: Reply) -> StdResult<Response> {
    Ok(Response::new().add_message(BankMsg::Send {
        to_address: "a".into(),
        amount: vec![Coin::new(1u128, "uatom")],
    }))
}

#[cfg_attr(not(feature = "library"), entry_point)]
pub fn sudo(_deps: DepsMut, _env: Env, msg: SudoMsg) -> StdResult<Response> {
    match msg {
        SudoMsg::Drain {} => Ok(Response::new().add_message(BankMsg::Send {
            to_address: "a".into(),
            amount: vec![Coin::new(1u128, "uatom")],
        })),
    }
}

#[cfg_attr(not(feature = "library"), entry_point)]
pub fn ibc_packet_receive(_deps: DepsMut, _env: Env, _msg: IbcMsg) -> StdResult<Response> {
    Ok(Response::new().add_message(BankMsg::Send {
        to_address: "a".into(),
        amount: vec![Coin::new(1u128, "uatom")],
    }))
}

#[cfg_attr(not(feature = "library"), entry_point)]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> StdResult<Response> {
    match msg {
        ExecuteMsg::UnprotectedWithdraw {} => execute_unprotected_withdraw(deps, info),
        ExecuteMsg::ProtectedWithdraw {} => execute_protected_withdraw(deps, info),
    }
}

fn execute_unprotected_withdraw(deps: DepsMut, _info: MessageInfo) -> StdResult<Response> {
    let _admin = ADMIN.load(deps.storage)?;
    Ok(Response::new().add_message(BankMsg::Send {
        to_address: "a".into(),
        amount: vec![Coin::new(1u128, "uatom")],
    }))
}

fn execute_protected_withdraw(deps: DepsMut, info: MessageInfo) -> StdResult<Response> {
    let admin = ADMIN.load(deps.storage)?;
    if info.sender.as_str() != admin {
        return Err(StdError::generic_err("unauthorized"));
    }
    Ok(Response::new().add_message(BankMsg::Send {
        to_address: "a".into(),
        amount: vec![Coin::new(1u128, "uatom")],
    }))
}
"#;
    let prog = cosmwasm::parse_files(&[("src/contract.rs".into(), src.into())], None);
    let m = map::build(&prog);

    for cb in ["reply", "sudo::drain"] {
        let ins = m
            .instructions
            .iter()
            .find(|i| i.name == cb)
            .unwrap_or_else(|| panic!("missing {cb}"));
        assert!(ins.called_by_chain, "{cb} must be marked called_by_chain");
        assert!(
            ins.no_signer.is_none(),
            "chain-invoked {cb} must NOT flag no_signer: {:?}",
            ins.no_signer
        );
    }
    let ibc = m
        .instructions
        .iter()
        .find(|i| i.name == "ibc_packet_receive")
        .expect("missing ibc_packet_receive");
    assert!(!ibc.called_by_chain);
    assert!(
        ibc.no_signer.is_some(),
        "ibc_packet_receive must still show no_signer when unchecked"
    );

    let unprot = m
        .instructions
        .iter()
        .find(|i| i.name == "execute::unprotected_withdraw")
        .expect("execute::unprotected_withdraw");
    assert!(
        unprot.no_signer.is_some(),
        "normal execute with BankMsg::Send and no sender check MUST flag no_signer"
    );

    let prot = m
        .instructions
        .iter()
        .find(|i| i.name == "execute::protected_withdraw")
        .expect("execute::protected_withdraw");
    assert!(
        prot.no_signer.is_none(),
        "execute with sender check must NOT flag no_signer: {:?}",
        prot.no_signer
    );
}

#[test]
fn r11_fix04_move_share_object_excluded_from_sinks_polarity() {
    let src = r#"
module demo::vault {
    public struct Vault has key { id: UID, owner: address }

    public entry fun create_shared(ctx: &mut TxContext) {
        let v = Vault { id: object::new(ctx), owner: tx_context::sender(ctx) };
        transfer::share_object(v);
        transfer::public_share_object(v);
    }

    public entry fun send_coin(coin: Coin<SUI>, recipient: address) {
        transfer::public_transfer(coin, recipient);
    }
}
"#;
    let prog = move_lang::parse_files(&[("sources/vault.move".into(), src.into())], None);
    let m = map::build(&prog);

    let create = m
        .instructions
        .iter()
        .find(|i| i.name == "create_shared")
        .expect("create_shared");
    assert!(
        create.sinks.is_empty(),
        "share_object / public_share_object must NOT emit invoke sinks: {:?}",
        create.sinks
    );
    let create_ep = prog
        .entry_points
        .iter()
        .find(|e| e.name == "create_shared")
        .expect("create_shared ep");
    assert!(
        !create_ep.sinks.iter().any(|s| s.kind == SinkKind::Invoke),
        "share_object IR must NOT contain Invoke sink: {:?}",
        create_ep.sinks
    );

    let send = m
        .instructions
        .iter()
        .find(|i| i.name == "send_coin")
        .expect("send_coin");
    assert!(
        !send.sinks.is_empty(),
        "public_transfer MUST still emit a map sink: {:?}",
        send.sinks
    );
    let send_ep = prog
        .entry_points
        .iter()
        .find(|e| e.name == "send_coin")
        .expect("send_coin ep");
    assert!(
        send_ep
            .sinks
            .iter()
            .any(|s| matches!(s.kind, SinkKind::TokenTransfer | SinkKind::Invoke)),
        "public_transfer IR MUST still emit a transfer/invoke sink: {:?}",
        send_ep.sinks
    );
}

#[test]
fn r11_fix05_move_semantic_signer_and_cap_normalization_polarity() {
    let sui_clean = r#"
module demo::sale {
    public struct Sale has key { id: UID, owner: address }
    public struct AdminCap has key { id: UID }

    public entry fun admin_a(_cap: &AdminCap, sale: &mut Sale) {
        sale.owner = @0x1;
    }

    public entry fun admin_b(_admin_cap: &AdminCap, sale: &mut Sale) {
        sale.owner = @0x2;
    }
}
"#;
    let p_clean = move_lang::parse_files(&[("sources/sale.move".into(), sui_clean.into())], None);
    let m_clean = map::build(&p_clean);
    assert!(
        m_clean.disagreements.is_empty(),
        "differing AdminCap param names must normalize and not disagree: {:?}",
        m_clean.disagreements
    );

    let sui_bug = r#"
module demo::sale {
    public struct Sale has key { id: UID, owner: address }
    public struct AdminCap has key { id: UID }

    public entry fun admin_a(_cap: &AdminCap, sale: &mut Sale) {
        sale.owner = @0x1;
    }

    public entry fun unguarded(sale: &mut Sale) {
        sale.owner = @0x2;
    }
}
"#;
    let p_bug = move_lang::parse_files(&[("sources/sale.move".into(), sui_bug.into())], None);
    let m_bug = map::build(&p_bug);
    assert!(
        m_bug
            .disagreements
            .iter()
            .any(|d| d.missing_in.iter().any(|x| x.instruction == "unguarded")),
        "missing AdminCap MUST still trigger a disagreement: {:?}",
        m_bug.disagreements
    );

    let aptos_clean = r#"
module demo::deployer {
    struct CodeRepo has key { owner: address }

    public entry fun update_a(creator: &signer) acquires CodeRepo {
        let r = borrow_global_mut<CodeRepo>(signer::address_of(creator));
        r.owner = signer::address_of(creator);
    }

    public entry fun update_b(code_owner: &signer) acquires CodeRepo {
        let r = borrow_global_mut<CodeRepo>(signer::address_of(code_owner));
        r.owner = signer::address_of(code_owner);
    }
}
"#;
    let p_aptos = move_lang::parse_files(
        &[("sources/deployer.move".into(), aptos_clean.into())],
        None,
    );
    let m_aptos = map::build(&p_aptos);
    assert!(
        m_aptos.disagreements.is_empty(),
        "Aptos creator vs code_owner must normalize to signer role: {:?}",
        m_aptos.disagreements
    );
}

#[test]
fn r11_fix06_move_tx_context_sender_outside_assert_polarity() {
    let src = r#"
module demo::swap {
    public entry fun via_tx_context(coin: Coin<SUI>, ctx: &mut TxContext) {
        let me = tx_context::sender(ctx);
        transfer::public_transfer(coin, me);
    }

    public entry fun via_method_sender(coin: Coin<SUI>, ctx: &mut TxContext) {
        let me = ctx.sender();
        transfer::public_transfer(coin, me);
    }

    public entry fun no_sender_used(coin: Coin<SUI>, recipient: address, _ctx: &mut TxContext) {
        transfer::public_transfer(coin, recipient);
    }
}
"#;
    let prog = move_lang::parse_files(&[("sources/swap.move".into(), src.into())], None);
    let m = map::build(&prog);

    for bad_fn in ["via_tx_context", "via_method_sender"] {
        let ins = m
            .instructions
            .iter()
            .find(|i| i.name == bad_fn)
            .unwrap_or_else(|| panic!("missing {bad_fn}"));
        assert!(
            ins.no_signer.is_some(),
            "{bad_fn} using sender(ctx) only as transfer recipient MUST flag no_signer"
        );
    }

    let bad = m
        .instructions
        .iter()
        .find(|i| i.name == "no_sender_used")
        .expect("no_sender_used");
    assert!(
        bad.no_signer.is_some(),
        "function with public_transfer and no sender call MUST flag no_signer"
    );
}

#[test]
fn r11_fix07_move_by_value_struct_not_writable_polarity() {
    let src = r#"
module demo::math {
    public struct UD30x9 has copy, drop { v: u64 }
    public struct Pool has key { id: UID, total: u64 }

    public fun inspect(val: UD30x9, ro: &Pool, rw: &mut Pool): u64 {
        rw.total = ro.total + val.v;
        val.v
    }
}
"#;
    let prog = move_lang::parse_files(&[("sources/math.move".into(), src.into())], None);
    let m = map::build(&prog);
    let ins = m
        .instructions
        .iter()
        .find(|i| i.name == "inspect")
        .expect("inspect");

    let val = ins.accounts.iter().find(|a| a.name == "val").expect("val");
    assert!(!val.writable, "by-value struct must NOT be writable");

    let ro = ins.accounts.iter().find(|a| a.name == "ro").expect("ro");
    assert!(!ro.writable, "immutable ref must NOT be writable");

    let rw = ins.accounts.iter().find(|a| a.name == "rw").expect("rw");
    assert!(rw.writable, "mutable ref &mut Pool MUST be writable");

    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name == "inspect")
        .expect("inspect ep");
    let val_ep = ep
        .accounts
        .iter()
        .find(|a| a.name == "val")
        .expect("val ep");
    assert!(
        !val_ep
            .constraints
            .iter()
            .any(|c| matches!(c, Constraint::Mut)),
        "by-value struct must NOT have Constraint::Mut: {:?}",
        val_ep.constraints
    );
}

#[test]
fn r11_fix08_move_module_qualified_state_types_and_generic_params_polarity() {
    let src = r#"
module demo::timelock {
    public struct Params has store { delay: u64 }
    public fun schedule_with<Params: store + drop>(p: Params) {
        let _ = p;
    }
}

module demo::vesting {
    public struct Params has store { owner: address, start: u64 }
    public fun update_checked(p: &mut Params, ctx: &mut TxContext) {
        assert!(tx_context::sender(ctx) == p.owner, 1);
        p.start = 1;
    }
    public fun update_unchecked(p: &mut Params) {
        p.start = 2;
    }
}
"#;
    let prog = move_lang::parse_files(&[("sources/multi.move".into(), src.into())], None);
    let m = map::build(&prog);

    let sched = prog
        .entry_points
        .iter()
        .find(|e| e.name == "timelock::schedule_with")
        .expect("timelock::schedule_with");
    assert!(
        sched.accounts.is_empty(),
        "generic type param Params must be skipped: {:?}",
        sched.accounts
    );

    assert!(
        !m.disagreements
            .iter()
            .any(|d| d.state_type.starts_with("timelock::")),
        "timelock generic Params must NOT produce disagreement: {:?}",
        m.disagreements
    );

    assert!(
        m.disagreements
            .iter()
            .any(|d| d.state_type == "vesting::Params"
                && d.missing_in
                    .iter()
                    .any(|x| x.instruction == "vesting::update_unchecked")),
        "same-module vesting::Params mismatch MUST still be flagged with qualified type: {:?}",
        m.disagreements
    );
}

#[test]
fn r11_fix09_move_borrow_global_shadowing_and_cross_module_assert_helpers_polarity() {
    let aptos_src = r#"
module demo::deployer {
    struct ResourceAccountAuthority has key { owner_address: address }

    public entry fun publish_checked(creator: &signer, resource_account: address) acquires ResourceAccountAuthority {
        let resource_account = borrow_global<ResourceAccountAuthority>(resource_account);
        assert!(resource_account.owner_address == signer::address_of(creator), 1);
    }

    public entry fun publish_unchecked(creator: &signer, stray_addr: address) acquires ResourceAccountAuthority {
        let _ = signer::address_of(creator);
        let _ = stray_addr;
    }
}
"#;
    let ap = move_lang::parse_files(&[("sources/deployer.move".into(), aptos_src.into())], None);
    let am = map::build(&ap);

    let checked = am
        .instructions
        .iter()
        .find(|i| i.name == "publish_checked")
        .expect("publish_checked");
    assert!(
        !checked
            .unbound_accounts
            .contains(&"resource_account".to_string()),
        "shadowed borrow_global param must be bound: {:?}",
        checked.unbound_accounts
    );

    let unchecked = am
        .instructions
        .iter()
        .find(|i| i.name == "publish_unchecked")
        .expect("publish_unchecked");
    assert!(
        unchecked
            .unbound_accounts
            .contains(&"stray_addr".to_string()),
        "unguarded address param MUST remain unbound: {:?}",
        unchecked.unbound_accounts
    );

    let sui_src = r#"
module demo::trader {
    public entry fun cancel_with_assert_helper(delegator: address, ctx: &mut TxContext) {
        let sender = tx_context::sender(ctx);
        vault::assert_trader_is_authorized_for_account(sender, delegator);
    }

    public entry fun cancel_with_log_only(delegator: address, ctx: &mut TxContext) {
        let sender = tx_context::sender(ctx);
        vault::log_event(sender, delegator);
    }
}
"#;
    let sp = move_lang::parse_files(&[("sources/trader.move".into(), sui_src.into())], None);
    let sm = map::build(&sp);

    let with_helper = sm
        .instructions
        .iter()
        .find(|i| i.name == "cancel_with_assert_helper")
        .expect("cancel_with_assert_helper");
    assert!(
        with_helper
            .unbound_accounts
            .contains(&"delegator".to_string()),
        "unresolved cross-module assert_* helper must NOT bind delegator: {:?}",
        with_helper.unbound_accounts
    );
    assert!(
        sp.all_unknowns()
            .any(|u| u.reason.contains("assert_trader_is_authorized_for_account")),
        "unresolved cross-module assert_* helper must emit Unknown"
    );

    let log_only = sm
        .instructions
        .iter()
        .find(|i| i.name == "cancel_with_log_only")
        .expect("cancel_with_log_only");
    assert!(
        log_only.unbound_accounts.contains(&"delegator".to_string()),
        "non-assert helper must NOT bind delegator: {:?}",
        log_only.unbound_accounts
    );
}

#[test]
fn r11_fix10_vyper_ellipsis_interface_stubs_skipped_polarity() {
    let iface = r#"
@external
def transferFrom(_from: address, _to: address, _tokenId: uint256):
    ...

@external
def approve(approved: address, tokenId: uint256): ...
"#;
    let concrete = r#"
owner: public(address)

@external
def set_owner(new_owner: address):
    assert msg.sender == self.owner
    self.owner = new_owner
"#;
    let prog = vyper::parse_files(
        &[
            ("contracts/IERC721.vy".into(), iface.into()),
            ("contracts/Vault.vy".into(), concrete.into()),
        ],
        None,
    );
    let m = map::build(&prog);
    let names: Vec<&str> = m.instructions.iter().map(|i| i.name.as_str()).collect();

    assert_eq!(
        names,
        vec!["Vault::set_owner"],
        "ellipsis interface stubs must be skipped while concrete fn is kept: {names:?}"
    );
}

#[test]
fn r11_fix11_vyper_staticcall_excluded_from_sinks_polarity() {
    let src = r#"
@external
def read_only(token: address):
    bal: uint256 = staticcall IERC20(token).balanceOf(self)
    raw_call(token, b"", is_static_call=True)

@external
def mutating_calls(token: address, to: address, amt: uint256):
    extcall IERC20(token).transfer(to, amt)
    raw_call(token, b"")
"#;
    let prog = vyper::parse_files(&[("contracts/Calls.vy".into(), src.into())], None);
    let m = map::build(&prog);

    let ro = m
        .instructions
        .iter()
        .find(|i| i.name == "read_only")
        .expect("read_only");
    assert!(
        ro.sinks.is_empty(),
        "staticcall and raw_call(is_static_call=True) must NOT emit sinks: {:?}",
        ro.sinks
    );

    let mut_fn = m
        .instructions
        .iter()
        .find(|i| i.name == "mutating_calls")
        .expect("mutating_calls");
    assert!(
        mut_fn.sinks.len() >= 2,
        "extcall and mutating raw_call MUST still emit sinks: {:?}",
        mut_fn.sinks
    );
}

#[test]
fn r11_fix12_vyper_multiline_parenthesized_bracketed_assert_polarity() {
    let src = r#"
vault: public(address)
revoker: public(address)

@external
def configure(yield_recipient: address, unchecked_addr: address):
    assert yield_recipient not in [
        empty(address),
        self,
        self.vault,
        self.revoker
    ], "bad recipient"
    assert (
        msg.sender == self.vault
        or msg.sender == self.revoker
    ), "unauthorized"
    self.vault = yield_recipient
"#;
    let prog = vyper::parse_files(&[("contracts/Escrow.vy".into(), src.into())], None);
    let m = map::build(&prog);
    let cfg = m
        .instructions
        .iter()
        .find(|i| i.name == "configure")
        .expect("configure");

    assert!(
        !cfg.unbound_accounts
            .contains(&"yield_recipient".to_string()),
        "multiline bracketed assert must bind yield_recipient: {:?}",
        cfg.unbound_accounts
    );
    assert!(
        cfg.no_signer.is_none(),
        "multiline parenthesized msg.sender assert must authorize caller"
    );
    assert!(
        cfg.unbound_accounts.contains(&"unchecked_addr".to_string()),
        "unreferenced parameter MUST remain unbound: {:?}",
        cfg.unbound_accounts
    );
}

#[test]
fn r11_fix13_foundry_msg_sender_two_hop_and_cross_file_inherited_modifier_polarity() {
    let ownable = r#"
abstract contract Ownable {
    address private _owner;
    modifier onlyOwner() {
        _checkOwner();
        _;
    }
    function _checkOwner() internal view virtual {
        if (_owner != _msgSender()) revert();
    }
    modifier onlyOperator(address owner, address caller) {
        if (caller != owner) revert();
        _;
    }
}
"#;
    let child = r#"
contract Child is Ownable {
    uint256 public x;

    function protectedSet(uint256 v, address payable to) external onlyOwner {
        x = v;
        to.transfer(1);
    }

    function operatorDeposit(address controller, address payable to) external onlyOperator(controller, _msgSender()) {
        x = 2;
        to.transfer(1);
    }

    function unprotectedDrain(address payable to) external {
        x = 3;
        to.transfer(1);
    }
}
"#;
    let prog = foundry::parse_files(
        &[
            ("src/Ownable.sol".into(), ownable.into()),
            ("src/Child.sol".into(), child.into()),
        ],
        None,
    );
    let m = map::build(&prog);

    let prot = m
        .instructions
        .iter()
        .find(|i| i.name == "Child::protectedSet")
        .expect("Child::protectedSet");
    assert!(
        prot.no_signer.is_none(),
        "2-hop cross-file inherited onlyOwner -> _checkOwner -> _msgSender() must authorize caller"
    );
    let self_a = prot
        .accounts
        .iter()
        .find(|a| a.name == "self")
        .expect("self account");
    assert!(
        self_a.bound_to.iter().any(|b| b.account == "msg_sender"),
        "self must be bound to msg_sender: {:?}",
        self_a.bound_to
    );

    let dep = m
        .instructions
        .iter()
        .find(|i| i.name == "Child::operatorDeposit")
        .expect("Child::operatorDeposit");
    assert!(
        dep.no_signer.is_some(),
        "passing _msgSender() into a modifier without resolving caller check must NOT invent auth"
    );

    let drain = m
        .instructions
        .iter()
        .find(|i| i.name == "Child::unprotectedDrain")
        .expect("Child::unprotectedDrain");
    assert!(
        drain.no_signer.is_some(),
        "unprotected sibling function with transfer sink MUST flag no_signer"
    );
}

#[test]
fn r11_fix14_foundry_local_storage_and_value_aliases_polarity() {
    let src = r#"
contract Permit {
    mapping(address => mapping(address => uint256)) public allowance;
    address public owner;

    function transferWithAlias(address from, address token, uint256 amount, address to) external {
        uint256 storage allowed = allowance[from][msg.sender];
        if (allowed < amount) revert();
        allowed -= amount;
        IERC20(token).transferFrom(from, to, amount);
    }

    function transferWithoutAlias(address from, address token, uint256 amount, address to) external {
        IERC20(token).transferFrom(from, to, amount);
    }

    function setWithValueAlias(address target, address unguarded) external {
        address req = target;
        if (req == address(0)) revert();
        owner = target;
    }
}
"#;
    let prog = foundry::parse_files(&[("src/Permit.sol".into(), src.into())], None);
    let m = map::build(&prog);

    let with_alias = m
        .instructions
        .iter()
        .find(|i| i.name == "transferWithAlias")
        .expect("transferWithAlias");
    assert!(
        with_alias.no_signer.is_none(),
        "storage pointer alias over msg.sender must suppress no_signer"
    );

    let without_alias = m
        .instructions
        .iter()
        .find(|i| i.name == "transferWithoutAlias")
        .expect("transferWithoutAlias");
    assert!(
        without_alias.no_signer.is_some(),
        "transferFrom without msg.sender alias MUST flag no_signer"
    );

    let val_alias = m
        .instructions
        .iter()
        .find(|i| i.name == "setWithValueAlias")
        .expect("setWithValueAlias");
    assert!(
        !val_alias.unbound_accounts.contains(&"target".to_string()),
        "value alias guard must bind target: {:?}",
        val_alias.unbound_accounts
    );
    assert!(
        val_alias
            .unbound_accounts
            .contains(&"unguarded".to_string()),
        "unaliased unguarded address param MUST remain unbound: {:?}",
        val_alias.unbound_accounts
    );
}

#[test]
fn r11_fix15_foundry_revert_with_library_guards_polarity() {
    let src = r#"
contract Guarded {
    address public owner;

    function withRevertWith(address payable to) external {
        if (msg.sender != owner) Unauthorized.selector.revertWith();
        to.transfer(1);
    }

    function withNonRevertingBranch(address payable to) external {
        if (msg.sender != owner) emit Warning();
        to.transfer(1);
    }
}
"#;
    let prog = foundry::parse_files(&[("src/Guarded.sol".into(), src.into())], None);
    let m = map::build(&prog);

    let rw = m
        .instructions
        .iter()
        .find(|i| i.name == "withRevertWith")
        .expect("withRevertWith");
    assert!(
        rw.no_signer.is_none(),
        ".revertWith() library call must count as reverting guard"
    );
    let self_a = rw.accounts.iter().find(|a| a.name == "self").expect("self");
    assert!(
        self_a.bound_to.iter().any(|b| b.account == "msg_sender"),
        ".revertWith() guard must bind self to msg_sender: {:?}",
        self_a.bound_to
    );

    let nr = m
        .instructions
        .iter()
        .find(|i| i.name == "withNonRevertingBranch")
        .expect("withNonRevertingBranch");
    assert!(
        nr.no_signer.is_some(),
        "non-reverting emit branch MUST still flag no_signer"
    );
}

#[test]
fn r11_fix16_foundry_super_call_resolution_polarity() {
    let src = r#"
contract BaseERC20 {
    mapping(address => mapping(address => uint256)) public allowance;
    function transferFrom(address src, address dst, uint256 wad) public virtual {
        allowance[src][msg.sender] -= wad;
    }
}

contract SubERC20 is BaseERC20 {
    function transferFrom(address src, address dst, uint256 wad) public override {
        super.transferFrom(src, dst, wad);
        IERC20(dst).transfer(src, wad);
    }

    function unprotectedTransfer(address src, address dst, uint256 wad) public {
        IERC20(dst).transfer(src, wad);
    }
}
"#;
    let prog = foundry::parse_files(&[("src/Token.sol".into(), src.into())], None);
    let m = map::build(&prog);

    let sub_tf = m
        .instructions
        .iter()
        .find(|i| i.name == "SubERC20::transferFrom")
        .expect("SubERC20::transferFrom");
    assert!(
        sub_tf.no_signer.is_none(),
        "super.transferFrom must propagate parent signer check"
    );

    let sub_unprot = m
        .instructions
        .iter()
        .find(|i| i.name == "SubERC20::unprotectedTransfer")
        .expect("SubERC20::unprotectedTransfer");
    assert!(
        sub_unprot.no_signer.is_some(),
        "function without super call or signer check MUST flag no_signer"
    );
}

#[test]
fn r11_fix17_foundry_direct_comparison_and_duplicate_contract_names_polarity() {
    let compound = r#"
contract Deployer {
    address public deployer;
    address public admin;
    uint256 public exclusiveDeployDeadline;

    function deployCompound(address payable to) external {
        if (msg.sender != deployer && block.timestamp <= exclusiveDeployDeadline) revert();
        to.transfer(1);
    }

    function adminDirect(address payable to) external {
        if (msg.sender != admin) revert();
        to.transfer(1);
    }
}
"#;
    let p_comp = foundry::parse_files(&[("src/Deployer.sol".into(), compound.into())], None);
    let deploy_ep = p_comp
        .entry_points
        .iter()
        .find(|e| e.name == "deployCompound")
        .expect("deployCompound");
    let self_deploy = deploy_ep
        .accounts
        .iter()
        .find(|a| a.name == "self")
        .expect("self");
    assert!(
        !self_deploy
            .constraints
            .iter()
            .any(|c| matches!(c, Constraint::Constraint { expr } if expr.contains("exclusiveDeployDeadline"))),
        "&& sibling clause must NOT bind exclusiveDeployDeadline: {:?}",
        self_deploy.constraints
    );
    assert!(
        !self_deploy
            .constraints
            .iter()
            .any(|c| matches!(c, Constraint::Constraint { expr } if expr.contains("deployer"))),
        "if (a && b) revert() enforces neither side alone so deployer must NOT be bound: {:?}",
        self_deploy.constraints
    );

    let admin_ep = p_comp
        .entry_points
        .iter()
        .find(|e| e.name == "adminDirect")
        .expect("adminDirect");
    let self_admin = admin_ep
        .accounts
        .iter()
        .find(|a| a.name == "self")
        .expect("self");
    assert!(
        self_admin
            .constraints
            .iter()
            .any(|c| matches!(c, Constraint::Constraint { expr } if expr.contains("admin"))),
        "direct comparison MUST bind admin: {:?}",
        self_admin.constraints
    );

    let dup_a = "contract ERC20 { uint256 public total; function mint() external { total += 1; } }";
    let dup_b = "contract ERC20 { uint256 public total; function mint() external { total += 1; } }";
    let uniq = "contract UniqueVault { uint256 public v; function bump() external { v += 1; } }";
    let p_dup = foundry::parse_files(
        &[
            ("src/ERC20.sol".into(), dup_a.into()),
            ("test/MockERC20.sol".into(), dup_b.into()),
            ("src/UniqueVault.sol".into(), uniq.into()),
        ],
        None,
    );
    let st_names: Vec<String> = p_dup
        .state_types
        .iter()
        .map(|s| norm_path(&s.name))
        .collect();
    assert!(
        st_names.contains(&"src/ERC20::ERC20".to_string()),
        "duplicate contract must be path-qualified: {st_names:?}"
    );
    assert!(
        st_names.contains(&"test/MockERC20::ERC20".to_string()),
        "duplicate contract must be path-qualified: {st_names:?}"
    );
    assert!(
        st_names.contains(&"UniqueVault".to_string()),
        "unique contract name must NOT be path-prefixed: {st_names:?}"
    );
}

#[test]
fn r11_fuzz_corpus_seeds_parse_and_map_without_panics() {
    type ParseFn = fn(&[(String, String)], Option<String>) -> suspect::ir::Program;
    let targets: &[(&str, ParseFn, &str)] = &[
        ("cosmwasm_parse", cosmwasm::parse_files, "src/contract.rs"),
        ("move_parse", move_lang::parse_files, "sources/vault.move"),
        ("vyper_parse", vyper::parse_files, "contracts/vault.vy"),
        ("foundry_parse", foundry::parse_files, "src/Contract.sol"),
    ];

    let mut r11_seed_count = 0usize;
    for &(dir_name, parse_fn, virtual_path) in targets {
        let dir = repo().join("fuzz/corpus").join(dir_name);
        let mut entries: Vec<PathBuf> = fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
            .map(|r| r.expect("dir entry").path())
            .filter(|p| p.is_file())
            .collect();
        entries.sort();

        for path in entries {
            let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if fname.starts_with("r11_") {
                r11_seed_count += 1;
            }
            let bytes = fs::read(&path).expect("read seed");
            if let Ok(src) = std::str::from_utf8(&bytes) {
                let prog = parse_fn(&[(virtual_path.to_string(), src.to_string())], None);
                let _ = map::build(&prog);
            }
        }
    }

    assert_eq!(
        r11_seed_count, 16,
        "expected 16 r11_* fuzz seeds across all 4 frontends"
    );
}

fn run_map_json(rel_dir: &str) -> Value {
    let dir = repo().join(rel_dir);
    let out = Command::new(suspect_bin())
        .args(["map", "--json", dir.to_str().expect("utf8 path")])
        .output()
        .expect("run suspect map --json");
    assert!(
        out.status.success(),
        "suspect map failed on {rel_dir}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("valid map json")
}

fn total_missing_in(v: &Value) -> usize {
    ["disagreements", "minority_relations"]
        .iter()
        .filter_map(|list| v[list].as_array())
        .flatten()
        .map(|d| d["missing_in"].as_array().map_or(0, Vec::len))
        .sum()
}

fn total_no_signer(v: &Value) -> usize {
    v["instructions"]
        .as_array()
        .map(|arr| arr.iter().filter(|i| !i["no_signer"].is_null()).count())
        .unwrap_or(0)
}

#[test]
fn r11_example_vault_pairs_flip_polarity() {
    let authority_pairs = [
        ("examples/vault-anchor", "examples/vault-anchor-fixed"),
        (
            "examples/evm-foundry-vault",
            "examples/evm-foundry-vault-fixed",
        ),
        ("examples/evm-vyper-vault", "examples/evm-vyper-vault-fixed"),
        ("examples/move-sui-vault", "examples/move-sui-vault-fixed"),
        (
            "examples/move-aptos-vault",
            "examples/move-aptos-vault-fixed",
        ),
        ("examples/cosmwasm-vault", "examples/cosmwasm-vault-fixed"),
        (
            "examples/sx21-authority-lifecycle",
            "examples/sx21-authority-lifecycle-fixed",
        ),
    ];

    for (vuln_dir, fixed_dir) in authority_pairs {
        let vuln = run_map_json(vuln_dir);
        let fixed = run_map_json(fixed_dir);
        let v_score = total_missing_in(&vuln) + total_no_signer(&vuln);
        let f_score = total_missing_in(&fixed) + total_no_signer(&fixed);
        assert!(
            f_score < v_score,
            "{vuln_dir} -> {fixed_dir} must reduce missing_in + no_signer (vuln={v_score}, fixed={f_score})"
        );
    }

    let other_pairs = [
        ("examples/sx07-rounding", "examples/sx07-rounding-fixed"),
        ("examples/sx08-lifecycle", "examples/sx08-lifecycle-fixed"),
        ("examples/sx22-mutability", "examples/sx22-mutability-fixed"),
    ];

    for (vuln_dir, fixed_dir) in other_pairs {
        let vuln = run_map_json(vuln_dir);
        let fixed = run_map_json(fixed_dir);
        assert_ne!(
            vuln["instructions"], fixed["instructions"],
            "{vuln_dir} -> {fixed_dir} must differ in map instructions"
        );
    }
}
