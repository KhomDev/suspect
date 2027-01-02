#![cfg(feature = "experimental")]

use suspect::frontend::{anchor, cosmwasm, foundry, move_lang, vyper};
use suspect::ir::Program;
use suspect::map;

fn find_ins<'a>(m: &'a map::Map, suffix: &str) -> &'a map::InstructionMap {
    m.instructions
        .iter()
        .find(|i| i.name == suffix || i.name.ends_with(&format!("::{suffix}")))
        .unwrap_or_else(|| {
            panic!(
                "missing instruction {suffix}; found: {:?}",
                m.instructions.iter().map(|i| &i.name).collect::<Vec<_>>()
            )
        })
}

fn has_constraint(ins: &map::InstructionMap, account: &str, needle: &str) -> bool {
    ins.accounts
        .iter()
        .find(|a| a.name == account)
        .is_some_and(|a| a.constraints.iter().any(|c| c.detail.contains(needle)))
}

fn has_any_constraint(ins: &map::InstructionMap, needle: &str) -> bool {
    ins.accounts
        .iter()
        .any(|a| a.constraints.iter().any(|c| c.detail.contains(needle)))
}

fn has_unknown_containing(prog: &Program, needle: &str) -> bool {
    prog.all_unknowns().any(|u| {
        u.reason
            .to_ascii_lowercase()
            .contains(&needle.to_ascii_lowercase())
    })
}

fn ep_has_unknown_containing(prog: &Program, suffix: &str, needle: &str) -> bool {
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name == suffix || e.name.ends_with(&format!("::{suffix}")))
        .unwrap_or_else(|| panic!("missing ep {suffix}"));
    ep.unknowns.iter().any(|u| {
        u.reason
            .to_ascii_lowercase()
            .contains(&needle.to_ascii_lowercase())
    })
}

#[test]
fn solidity_part22_cases_b_d_e_f() {
    let src = r#"
pragma solidity ^0.8.20;
contract Part22 {
    address public owner;
    bool public late;
    uint256 public x;

    function caseB(address payable to) external {
        require(!(msg.sender == owner));
        x = 1;
        to.transfer(1);
    }

    function caseD(address payable to) external {
        address s = msg.sender;
        s = owner;
        require(s == owner);
        x = 2;
        to.transfer(1);
    }

    function caseE(address payable to) external {
        if (late) {
            require(msg.sender == owner);
        }
        x = 3;
        to.transfer(1);
    }

    function caseF(address payable to) external {
        if (msg.sender != owner) {
            return;
        }
        x = 4;
        to.transfer(1);
    }
}
"#;
    let prog = foundry::parse_files(&[("src/Part22.sol".into(), src.into())], None);
    let m = map::build(&prog);

    let b = find_ins(&m, "caseB");
    assert!(
        b.no_signer.is_some(),
        "Case B: require(!(msg.sender == owner)) must report no signer"
    );
    assert!(
        !has_constraint(b, "self", "self.owner == msg_sender.key()"),
        "Case B must not bind owner"
    );

    let d = find_ins(&m, "caseD");
    assert!(
        d.no_signer.is_some(),
        "Case D: reassigned sender alias must report no signer"
    );
    assert!(
        !has_constraint(d, "self", "self.owner == msg_sender.key()"),
        "Case D must not bind owner"
    );

    let e = find_ins(&m, "caseE");
    assert!(
        e.no_signer.is_some(),
        "Case E: conditional if check must report no signer"
    );
    assert!(
        !has_constraint(e, "self", "self.owner == msg_sender.key()"),
        "Case E must not bind owner"
    );
    assert!(
        ep_has_unknown_containing(&prog, "caseE", "conditional check"),
        "Case E must emit conditional check Unknown"
    );

    let f = find_ins(&m, "caseF");
    assert!(
        !has_constraint(f, "self", "self.owner == msg_sender.key()"),
        "Case F must not invent an unconditional revert binding"
    );
    assert!(
        ep_has_unknown_containing(&prog, "caseF", "owner")
            && ep_has_unknown_containing(&prog, "caseF", "msg_sender"),
        "Case F: early return protecting sink must emit Unknown naming the condition, got: {:?}",
        prog.entry_points
            .iter()
            .find(|ep| ep.name == "caseF")
            .map(|ep| &ep.unknowns)
    );
}

#[test]
fn harder_6_cases_foundry() {
    let src = r#"
pragma solidity ^0.8.20;
contract Harder {
    address public owner;
    bool public open;
    uint256 public total;

    function h1_self_cmp(address payable to) external {
        require(msg.sender == msg.sender);
        total = 1;
        to.transfer(1);
    }

    function h2_if_check(address payable to) external {
        if (open) {
            require(msg.sender == owner);
        }
        total = 2;
        to.transfer(1);
    }

    function h3_early_success_then_check(address payable to) external {
        if (open) {
            to.transfer(1);
            return;
        }
        require(msg.sender == owner);
        total = 3;
    }

    function h4_not_neq_and_open(address payable to) external {
        require(!(msg.sender != owner && open));
        total = 4;
        to.transfer(1);
    }

    function h5_not_neq_or_open(address payable to) external {
        require(!(msg.sender != owner || open));
        total = 5;
        to.transfer(1);
    }

    function h6_disj_intersection(address payable to) external {
        address s = msg.sender;
        require((s == owner && open) || (s == owner && !open));
        total = 6;
        to.transfer(1);
    }
}
"#;
    let prog = foundry::parse_files(&[("src/Harder.sol".into(), src.into())], None);
    let m = map::build(&prog);

    let h1 = find_ins(&m, "h1_self_cmp");
    assert!(
        h1.no_signer.is_some(),
        "foundry h1: sender == sender must be no signer"
    );
    assert!(
        !has_any_constraint(h1, "msg_sender.key()"),
        "foundry h1 must not bind"
    );

    let h2 = find_ins(&m, "h2_if_check");
    assert!(
        h2.no_signer.is_some(),
        "foundry h2: if check must be no signer"
    );
    assert!(!has_constraint(
        h2,
        "self",
        "self.owner == msg_sender.key()"
    ));
    assert!(ep_has_unknown_containing(
        &prog,
        "h2_if_check",
        "conditional check"
    ));

    let h3 = find_ins(&m, "h3_early_success_then_check");
    assert!(
        h3.no_signer.is_some(),
        "foundry h3: check after early success must be no signer"
    );
    assert!(!has_constraint(
        h3,
        "self",
        "self.owner == msg_sender.key()"
    ));
    assert!(ep_has_unknown_containing(
        &prog,
        "h3_early_success_then_check",
        "conditional check"
    ));

    let h4 = find_ins(&m, "h4_not_neq_and_open");
    assert!(
        h4.no_signer.is_some(),
        "foundry h4: !(s != owner && open) is bypassable -> no signer"
    );
    assert!(!has_constraint(
        h4,
        "self",
        "self.owner == msg_sender.key()"
    ));

    let h5 = find_ins(&m, "h5_not_neq_or_open");
    assert!(
        h5.no_signer.is_none(),
        "foundry h5: !(s != owner || open) enforces s == owner"
    );
    assert!(has_constraint(h5, "self", "self.owner == msg_sender.key()"));

    let h6 = find_ins(&m, "h6_disj_intersection");
    assert!(
        h6.no_signer.is_none(),
        "foundry h6: disjunction intersection enforces s == owner"
    );
    assert!(has_constraint(h6, "self", "self.owner == msg_sender.key()"));
}

#[test]
fn harder_6_cases_vyper() {
    let src = r#"
# pragma version ^0.4.0
owner: public(address)
is_open: public(bool)
total: public(uint256)

@external
def h1_self_cmp(to: address):
    assert msg.sender == msg.sender
    self.total = 1
    send(to, 1)

@external
def h2_if_check(to: address):
    if self.is_open:
        assert msg.sender == self.owner
    self.total = 2
    send(to, 1)

@external
def h3_early_success_then_check(to: address):
    if self.is_open:
        send(to, 1)
        return
    assert msg.sender == self.owner
    self.total = 3

@external
def h4_not_neq_and_open(to: address):
    assert not (msg.sender != self.owner and self.is_open)
    self.total = 4
    send(to, 1)

@external
def h5_not_neq_or_open(to: address):
    assert not (msg.sender != self.owner or self.is_open)
    self.total = 5
    send(to, 1)

@external
def h6_disj_intersection(to: address):
    assert (msg.sender == self.owner and self.is_open) or (msg.sender == self.owner and not self.is_open)
    self.total = 6
    send(to, 1)
"#;
    let prog = vyper::parse_files(&[("contracts/Harder.vy".into(), src.into())], None);
    let m = map::build(&prog);

    let h1 = find_ins(&m, "h1_self_cmp");
    assert!(
        h1.no_signer.is_some(),
        "vyper h1: sender == sender must be no signer"
    );
    assert!(!has_any_constraint(h1, "msg_sender.key()"));

    let h2 = find_ins(&m, "h2_if_check");
    assert!(
        h2.no_signer.is_some(),
        "vyper h2: if check must be no signer"
    );
    assert!(!has_constraint(
        h2,
        "self",
        "self.owner == msg_sender.key()"
    ));
    assert!(ep_has_unknown_containing(
        &prog,
        "h2_if_check",
        "conditional check"
    ));

    let h3 = find_ins(&m, "h3_early_success_then_check");
    assert!(
        h3.no_signer.is_some(),
        "vyper h3: check after early return must be no signer"
    );
    assert!(!has_constraint(
        h3,
        "self",
        "self.owner == msg_sender.key()"
    ));
    assert!(ep_has_unknown_containing(
        &prog,
        "h3_early_success_then_check",
        "conditional check"
    ));

    let h4 = find_ins(&m, "h4_not_neq_and_open");
    assert!(
        h4.no_signer.is_some(),
        "vyper h4: not (s != owner and open) -> no signer"
    );
    assert!(!has_constraint(
        h4,
        "self",
        "self.owner == msg_sender.key()"
    ));

    let h5 = find_ins(&m, "h5_not_neq_or_open");
    assert!(
        h5.no_signer.is_none(),
        "vyper h5: not (s != owner or open) enforces s == owner"
    );
    assert!(has_constraint(h5, "self", "self.owner == msg_sender.key()"));

    let h6 = find_ins(&m, "h6_disj_intersection");
    assert!(
        h6.no_signer.is_none(),
        "vyper h6: disjunction intersection enforces s == owner"
    );
    assert!(has_constraint(h6, "self", "self.owner == msg_sender.key()"));
}

#[test]
fn harder_6_cases_move() {
    let src = r#"
module harder::vault {
    use sui::tx_context::{Self, TxContext};
    use sui::transfer;

    public struct Vault has key {
        id: UID,
        owner: address,
        open: bool,
        total: u64,
    }

    public fun h1_self_cmp(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        let s = tx_context::sender(ctx);
        assert!(s == s, 0);
        vault.total = 1;
        transfer::public_transfer(vault, to);
    }

    public fun h2_if_check(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        let s = tx_context::sender(ctx);
        if (vault.open) {
            assert!(s == vault.owner, 0);
        };
        vault.total = 2;
        transfer::public_transfer(vault, to);
    }

    public fun h3_early_success_then_check(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        let s = tx_context::sender(ctx);
        if (vault.open) {
            transfer::public_transfer(vault, to);
            return
        };
        assert!(s == vault.owner, 0);
        vault.total = 3;
    }

    public fun h4_not_neq_and_open(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        let s = tx_context::sender(ctx);
        assert!(!(s != vault.owner && vault.open), 0);
        vault.total = 4;
        transfer::public_transfer(vault, to);
    }

    public fun h5_not_neq_or_open(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        let s = tx_context::sender(ctx);
        assert!(!(s != vault.owner || vault.open), 0);
        vault.total = 5;
        transfer::public_transfer(vault, to);
    }

    public fun h6_disj_intersection(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        let s = tx_context::sender(ctx);
        assert!((s == vault.owner && vault.open) || (s == vault.owner && !vault.open), 0);
        vault.total = 6;
        transfer::public_transfer(vault, to);
    }
}
"#;
    let prog = move_lang::parse_files(&[("sources/vault.move".into(), src.into())], None);
    let m = map::build(&prog);

    let h1 = find_ins(&m, "h1_self_cmp");
    assert!(h1.no_signer.is_some(), "move h1: s == s must be no signer");
    assert!(!has_any_constraint(h1, "tx_sender.key()"));

    let h2 = find_ins(&m, "h2_if_check");
    assert!(
        h2.no_signer.is_some(),
        "move h2: if check must be no signer"
    );
    assert!(!has_constraint(
        h2,
        "vault",
        "vault.owner == tx_sender.key()"
    ));
    assert!(ep_has_unknown_containing(
        &prog,
        "h2_if_check",
        "conditional check"
    ));

    let h3 = find_ins(&m, "h3_early_success_then_check");
    assert!(
        h3.no_signer.is_some(),
        "move h3: check after early return must be no signer"
    );
    assert!(!has_constraint(
        h3,
        "vault",
        "vault.owner == tx_sender.key()"
    ));
    assert!(ep_has_unknown_containing(
        &prog,
        "h3_early_success_then_check",
        "conditional check"
    ));

    let h4 = find_ins(&m, "h4_not_neq_and_open");
    assert!(
        h4.no_signer.is_some(),
        "move h4: !(s != owner && open) -> no signer"
    );
    assert!(!has_constraint(
        h4,
        "vault",
        "vault.owner == tx_sender.key()"
    ));

    let h5 = find_ins(&m, "h5_not_neq_or_open");
    assert!(
        h5.no_signer.is_none(),
        "move h5: !(s != owner || open) enforces s == owner"
    );
    assert!(has_constraint(
        h5,
        "vault",
        "vault.owner == tx_sender.key()"
    ));

    let h6 = find_ins(&m, "h6_disj_intersection");
    assert!(
        h6.no_signer.is_none(),
        "move h6: disjunction intersection enforces s == owner"
    );
    assert!(has_constraint(
        h6,
        "vault",
        "vault.owner == tx_sender.key()"
    ));
}

#[test]
fn harder_6_cases_cosmwasm() {
    let src = r#"
use cosmwasm_std::{ensure, entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub struct Config {
    pub owner: Addr,
    pub is_open: bool,
}
pub const CONFIG: Item<Config> = Item::new("config");

pub enum ExecuteMsg {
    H1 { to: String },
    H2 { to: String },
    H3 { to: String },
    H4 { to: String },
    H5 { to: String },
    H6 { to: String },
}

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::H1 { to } => h1_self_cmp(deps, info, to),
        ExecuteMsg::H2 { to } => h2_if_check(deps, info, to),
        ExecuteMsg::H3 { to } => h3_early_success(deps, info, to),
        ExecuteMsg::H4 { to } => h4_not_neq_and_open(deps, info, to),
        ExecuteMsg::H5 { to } => h5_not_neq_or_open(deps, info, to),
        ExecuteMsg::H6 { to } => h6_disj_intersection(deps, info, to),
    }
}

fn h1_self_cmp(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let _cfg = CONFIG.load(deps.storage)?;
    ensure!(info.sender == info.sender, ContractError::Unauthorized {});
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn h2_if_check(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    if cfg.is_open {
        ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    }
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn h3_early_success(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    if cfg.is_open {
        return Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }));
    }
    ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    Ok(Response::new())
}

fn h4_not_neq_and_open(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    ensure!(!(info.sender != cfg.owner && cfg.is_open), ContractError::Unauthorized {});
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn h5_not_neq_or_open(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    ensure!(!(info.sender != cfg.owner || cfg.is_open), ContractError::Unauthorized {});
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn h6_disj_intersection(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    let s = info.sender;
    ensure!((s == cfg.owner && cfg.is_open) || (s == cfg.owner && !cfg.is_open), ContractError::Unauthorized {});
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let prog = cosmwasm::parse_files(&[("src/contract.rs".into(), src.into())], None);
    let m = map::build(&prog);

    let h1 = find_ins(&m, "h1");
    assert!(
        h1.no_signer.is_some(),
        "cosmwasm h1: sender == sender must be no signer"
    );
    assert!(!has_any_constraint(h1, "info_sender.key()"));

    let h2 = find_ins(&m, "h2");
    assert!(
        h2.no_signer.is_some(),
        "cosmwasm h2: if check must be no signer"
    );
    assert!(!has_constraint(
        h2,
        "config",
        "config.owner == info_sender.key()"
    ));
    assert!(ep_has_unknown_containing(&prog, "h2", "conditional check"));

    let h3 = find_ins(&m, "h3");
    assert!(
        h3.no_signer.is_some(),
        "cosmwasm h3: check after early return must be no signer"
    );
    assert!(!has_constraint(
        h3,
        "config",
        "config.owner == info_sender.key()"
    ));
    assert!(ep_has_unknown_containing(&prog, "h3", "conditional check"));

    let h4 = find_ins(&m, "h4");
    assert!(
        h4.no_signer.is_some(),
        "cosmwasm h4: !(s != owner && open) -> no signer"
    );
    assert!(!has_constraint(
        h4,
        "config",
        "config.owner == info_sender.key()"
    ));

    let h5 = find_ins(&m, "h5");
    assert!(
        h5.no_signer.is_none(),
        "cosmwasm h5: !(s != owner || open) enforces s == owner"
    );
    assert!(has_constraint(
        h5,
        "config",
        "config.owner == info_sender.key()"
    ));

    let h6 = find_ins(&m, "h6");
    assert!(
        h6.no_signer.is_none(),
        "cosmwasm h6: disjunction intersection enforces s == owner"
    );
    assert!(has_constraint(
        h6,
        "config",
        "config.owner == info_sender.key()"
    ));
}

#[test]
fn conditional_forms_loops_ternaries_match_cfg_helpers_modifiers() {
    let sol = r#"
pragma solidity ^0.8.20;
contract CondForms {
    address public owner;
    bool public open;
    uint256 public count;

    modifier maybeOwner() {
        if (open) {
            require(msg.sender == owner);
        }
        _;
    }

    function _helperEarlyReturn() internal view {
        if (open) {
            return;
        }
        require(msg.sender == owner);
    }

    function inForLoop(address payable to) external {
        for (uint256 i = 0; i < count; i++) {
            require(msg.sender == owner);
        }
        to.transfer(1);
    }

    function inWhileLoop(address payable to) external {
        while (count > 0) {
            require(msg.sender == owner);
            count -= 1;
        }
        to.transfer(1);
    }

    function inTernary(address payable to) external {
        require(open ? true : msg.sender == owner);
        to.transfer(1);
    }

    function viaConditionalModifier(address payable to) external maybeOwner {
        to.transfer(1);
    }

    function viaEarlyReturnHelper(address payable to) external {
        _helperEarlyReturn();
        to.transfer(1);
    }
}
"#;
    let prog = foundry::parse_files(&[("src/CondForms.sol".into(), sol.into())], None);
    let m = map::build(&prog);

    for name in [
        "inForLoop",
        "inWhileLoop",
        "inTernary",
        "viaConditionalModifier",
        "viaEarlyReturnHelper",
    ] {
        let ins = find_ins(&m, name);
        assert!(
            ins.no_signer.is_some(),
            "solidity {name} must report no signer"
        );
        assert!(
            !has_constraint(ins, "self", "self.owner == msg_sender.key()"),
            "solidity {name} must not bind owner"
        );
        assert!(
            ep_has_unknown_containing(&prog, name, "conditional check"),
            "solidity {name} must emit conditional check Unknown"
        );
    }

    let cw = r#"
use cosmwasm_std::{ensure, entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub struct Config { pub owner: Addr, pub mode: u8 }
pub const CONFIG: Item<Config> = Item::new("config");

pub enum ExecuteMsg {
    InMatch { to: String },
    InLoop { to: String },
    InCfg { to: String },
}

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::InMatch { to } => in_match(deps, info, to),
        ExecuteMsg::InLoop { to } => in_loop(deps, info, to),
        ExecuteMsg::InCfg { to } => in_cfg(deps, info, to),
    }
}

fn in_match(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    match cfg.mode {
        1 => ensure!(info.sender == cfg.owner, ContractError::Unauthorized {}),
        _ => {}
    }
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn in_loop(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    for _ in 0..cfg.mode {
        ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    }
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn in_cfg(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    #[cfg(feature = "strict")]
    ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let cw_prog = cosmwasm::parse_files(&[("src/contract.rs".into(), cw.into())], None);
    let cw_m = map::build(&cw_prog);
    for name in ["in_match", "in_loop", "in_cfg"] {
        let ins = find_ins(&cw_m, name);
        assert!(
            ins.no_signer.is_some(),
            "cosmwasm {name} must report no signer"
        );
        assert!(!has_constraint(
            ins,
            "config",
            "config.owner == info_sender.key()"
        ));
        assert!(
            ep_has_unknown_containing(&cw_prog, name, "conditional check"),
            "cosmwasm {name} must emit conditional check Unknown"
        );
    }
}

#[test]
fn anchor_conditional_checks_emit_unknown_and_do_not_hide_no_signer() {
    let src = r#"
use anchor_lang::prelude::*;
use anchor_spl::token::{self, Token, TokenAccount, Transfer};

#[program]
pub mod vault {
    use super::*;

    pub fn if_guarded(ctx: Context<Drain>, flag: bool, amount: u64) -> Result<()> {
        if flag {
            require!(ctx.accounts.authority.is_signer, ErrorCode::Unauthorized);
            require_keys_eq!(ctx.accounts.vault.owner, ctx.accounts.authority.key());
        }
        token::transfer(
            CpiContext::new_with_signer(
                ctx.accounts.token_program.to_account_info(),
                Transfer {
                    from: ctx.accounts.from.to_account_info(),
                    to: ctx.accounts.to.to_account_info(),
                    authority: ctx.accounts.authority.to_account_info(),
                },
                &[&[b"vault"]],
            ),
            amount,
        )
    }

    pub fn match_guarded(ctx: Context<Drain>, mode: u8, amount: u64) -> Result<()> {
        match mode {
            1 => {
                require!(ctx.accounts.authority.is_signer, ErrorCode::Unauthorized);
            }
            _ => {}
        }
        token::transfer(
            CpiContext::new_with_signer(
                ctx.accounts.token_program.to_account_info(),
                Transfer {
                    from: ctx.accounts.from.to_account_info(),
                    to: ctx.accounts.to.to_account_info(),
                    authority: ctx.accounts.authority.to_account_info(),
                },
                &[&[b"vault"]],
            ),
            amount,
        )
    }

    pub fn loop_guarded(ctx: Context<Drain>, n: u8, amount: u64) -> Result<()> {
        for _ in 0..n {
            require!(ctx.accounts.authority.is_signer, ErrorCode::Unauthorized);
        }
        token::transfer(
            CpiContext::new_with_signer(
                ctx.accounts.token_program.to_account_info(),
                Transfer {
                    from: ctx.accounts.from.to_account_info(),
                    to: ctx.accounts.to.to_account_info(),
                    authority: ctx.accounts.authority.to_account_info(),
                },
                &[&[b"vault"]],
            ),
            amount,
        )
    }

    pub fn cfg_guarded(ctx: Context<Drain>, amount: u64) -> Result<()> {
        #[cfg(feature = "strict")]
        require!(ctx.accounts.authority.is_signer, ErrorCode::Unauthorized);
        token::transfer(
            CpiContext::new_with_signer(
                ctx.accounts.token_program.to_account_info(),
                Transfer {
                    from: ctx.accounts.from.to_account_info(),
                    to: ctx.accounts.to.to_account_info(),
                    authority: ctx.accounts.authority.to_account_info(),
                },
                &[&[b"vault"]],
            ),
            amount,
        )
    }
}

#[derive(Accounts)]
pub struct Drain<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    #[account(mut)]
    pub from: Account<'info, TokenAccount>,
    #[account(mut)]
    pub to: Account<'info, TokenAccount>,
    pub authority: AccountInfo<'info>,
    pub token_program: Program<'info, Token>,
}

#[account]
pub struct Vault {
    pub owner: Pubkey,
}
"#;
    let prog = anchor::parse_files(&[("programs/vault/src/lib.rs".into(), src.into())], None);
    let m = map::build(&prog);

    for name in ["if_guarded", "match_guarded", "loop_guarded", "cfg_guarded"] {
        let ins = find_ins(&m, name);
        assert!(
            ins.no_signer.is_some(),
            "anchor {name}: conditional signer check must not hide no_signer"
        );
        assert!(
            ep_has_unknown_containing(&prog, name, "conditional check"),
            "anchor {name}: must emit conditional check Unknown"
        );
    }
    assert!(has_unknown_containing(&prog, "conditional check"));
}

#[test]
fn extra_variants_nested_disj_double_neg_and_dual_neq() {
    let sol = r#"
pragma solidity ^0.8.20;
contract Variants {
    address public owner;
    address public admin;
    bool public a;
    bool public b;
    bool public c;
    uint256 public x;

    function threeWayDisj(address payable to) external {
        address s = msg.sender;
        require((s == owner && a) || (s == owner && b) || (s == owner && c));
        to.transfer(1);
    }

    function doubleNegConj(address payable to) external {
        require(!!(msg.sender == owner && x > 0));
        to.transfer(1);
    }

    function dualSenderNeqOr(address payable to) external {
        require(msg.sender != owner || msg.sender != admin);
        to.transfer(1);
    }

    function commutativeDisj(address payable to) external {
        require((owner == msg.sender && a) || (msg.sender == owner && b));
        to.transfer(1);
    }
}
"#;
    let prog = foundry::parse_files(&[("src/Variants.sol".into(), sol.into())], None);
    let m = map::build(&prog);

    let v1 = find_ins(&m, "threeWayDisj");
    assert!(
        v1.no_signer.is_none(),
        "3-way disjunction intersection enforces owner"
    );
    assert!(has_constraint(v1, "self", "self.owner == msg_sender.key()"));

    let v2 = find_ins(&m, "doubleNegConj");
    assert!(
        v2.no_signer.is_none(),
        "double negated conjunction enforces owner"
    );
    assert!(has_constraint(v2, "self", "self.owner == msg_sender.key()"));

    let v3 = find_ins(&m, "dualSenderNeqOr");
    assert!(
        v3.no_signer.is_some(),
        "sender != owner || sender != admin must be no signer"
    );
    assert!(!has_constraint(
        v3,
        "self",
        "self.owner == msg_sender.key()"
    ));

    let v4 = find_ins(&m, "commutativeDisj");
    assert!(
        v4.no_signer.is_none(),
        "commutative disjunction intersection enforces owner"
    );
    assert!(has_constraint(v4, "self", "self.owner == msg_sender.key()"));
}
