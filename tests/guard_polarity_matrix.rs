#![cfg(feature = "experimental")]

use suspect::frontend::{cosmwasm, foundry, move_lang, vyper};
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

#[test]
fn foundry_guard_exclusion_and_mapping_neq() {
    let src = r#"
pragma solidity ^0.8.20;
contract Vault {
    address public owner;
    mapping(address => uint256) public roles;
    uint256 public total;

    function ownerOnly(address payable to) external {
        require(msg.sender == owner);
        total = 0;
        to.transfer(1);
    }

    function excludeOwnerPositive(address payable to) external {
        require(msg.sender != owner);
        total = 1;
        to.transfer(1);
    }

    function excludeOwnerNegated(address payable to) external {
        if (msg.sender == owner) revert();
        total = 2;
        to.transfer(1);
    }

    function roleMappingNeq(address payable to) external {
        require(roles[msg.sender] != 0);
        total = 3;
        to.transfer(1);
    }
}
"#;
    let prog = foundry::parse_files(&[("src/Vault.sol".into(), src.into())], None);
    let m = map::build(&prog);

    let excl_pos = find_ins(&m, "excludeOwnerPositive");
    assert!(
        excl_pos.no_signer.is_some(),
        "require(msg.sender != owner) must not authorize caller"
    );
    assert!(!has_constraint(
        excl_pos,
        "self",
        "self.owner == msg_sender.key()"
    ));

    let excl_neg = find_ins(&m, "excludeOwnerNegated");
    assert!(
        excl_neg.no_signer.is_some(),
        "if (msg.sender == owner) revert() must not authorize caller"
    );
    assert!(!has_constraint(
        excl_neg,
        "self",
        "self.owner == msg_sender.key()"
    ));

    let role_neq = find_ins(&m, "roleMappingNeq");
    assert!(
        role_neq.no_signer.is_none(),
        "require(roles[msg.sender] != 0) must still authorize caller"
    );
    assert!(!has_constraint(
        role_neq,
        "self",
        "self.roles == msg_sender.key()"
    ));
    assert!(
        role_neq
            .accounts
            .iter()
            .flat_map(|a| &a.guards)
            .any(|g| g.detail.contains("roles") && g.detail.contains("msg_sender")),
        "the lookup itself is still listed"
    );
}

#[test]
fn vyper_if_raise_demorgan_polarity_and_combinators() {
    let src = r#"
# pragma version ^0.4.0
owner: public(address)
admin: public(address)
paused: public(bool)
is_open: public(bool)
roles: public(HashMap[address, uint256])
total: public(uint256)

@external
def pos_eq(to: address):
    assert msg.sender == self.owner
    self.total = 0
    send(to, 1)

@external
def pos_neq_excl(to: address):
    assert msg.sender != self.owner
    self.total = 1
    send(to, 1)

@external
def pos_and(to: address):
    assert msg.sender == self.owner and not self.paused
    self.total = 2
    send(to, 1)

@external
def pos_or_bypass(to: address):
    assert msg.sender == self.owner or self.is_open
    self.total = 3
    send(to, 1)

@external
def pos_or_all_sender(to: address):
    assert msg.sender == self.owner or msg.sender == self.admin
    self.total = 4
    send(to, 1)

@external
def neg_neq(to: address):
    if msg.sender != self.owner: raise
    self.total = 5
    send(to, 1)

@external
def neg_eq_excl(to: address):
    if msg.sender == self.owner: raise
    self.total = 6
    send(to, 1)

@external
def neg_and_bypass(to: address):
    if msg.sender != self.owner and not self.is_open: raise
    self.total = 7
    send(to, 1)

@external
def neg_and_all_sender(to: address):
    if msg.sender != self.owner and msg.sender != self.admin: raise
    self.total = 8
    send(to, 1)

@external
def neg_or_demorgan(to: address):
    if msg.sender != self.owner or self.paused: raise
    self.total = 9
    send(to, 1)

@external
def neg_not_eq(to: address):
    if not (msg.sender == self.owner): raise
    self.total = 10
    send(to, 1)

@external
def pos_double_neg(to: address):
    assert not (msg.sender != self.owner)
    self.total = 11
    send(to, 1)

@external
def role_mapping_neq(to: address):
    assert self.roles[msg.sender] != 0
    self.total = 12
    send(to, 1)
"#;
    let prog = vyper::parse_files(&[("src/Vault.vy".into(), src.into())], None);
    let m = map::build(&prog);

    for (name, exp_no_signer, exp_owner_bound) in [
        ("pos_eq", false, true),
        ("pos_neq_excl", true, false),
        ("pos_and", false, true),
        ("pos_or_bypass", true, false),
        ("pos_or_all_sender", false, false),
        ("neg_neq", false, true),
        ("neg_eq_excl", true, false),
        ("neg_and_bypass", true, false),
        ("neg_and_all_sender", false, false),
        ("neg_or_demorgan", false, true),
        ("neg_not_eq", false, true),
        ("pos_double_neg", false, true),
    ] {
        let ins = find_ins(&m, name);
        assert_eq!(
            ins.no_signer.is_some(),
            exp_no_signer,
            "vyper {name} no_signer"
        );
        assert_eq!(
            has_constraint(ins, "self", "self.owner == msg_sender.key()"),
            exp_owner_bound,
            "vyper {name} owner_bound"
        );
    }

    let neg_neq = find_ins(&m, "neg_neq");
    let self_acct = neg_neq.accounts.iter().find(|a| a.name == "self").unwrap();
    assert!(
        self_acct
            .guards
            .iter()
            .any(|g| g.detail == "msg_sender == self.owner"),
        "expected inverted guard detail, got {:?}",
        self_acct.guards
    );
    assert!(
        !self_acct.guards.iter().any(|g| g.detail.contains("!=")),
        "must not print raw != guard for if !=: raise, got {:?}",
        self_acct.guards
    );

    let role_neq = find_ins(&m, "role_mapping_neq");
    assert!(role_neq.no_signer.is_none());
    assert!(!has_constraint(
        role_neq,
        "self",
        "self.roles == msg_sender.key()"
    ));
}

#[test]
fn move_boolean_combinators_and_demorgan_polarity() {
    let src = r#"
module matrix::vault {
    use sui::tx_context::TxContext;
    use sui::transfer;

    struct Vault has key {
        owner: address,
        admin: address,
        paused: bool,
        is_open: bool,
        total: u64,
    }

    public entry fun pos_eq(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        assert!(ctx.sender() == vault.owner, 1);
        vault.total = 0;
        transfer::public_transfer(to, to);
    }

    public entry fun pos_neq_excl(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        assert!(ctx.sender() != vault.owner, 1);
        vault.total = 1;
        transfer::public_transfer(to, to);
    }

    public entry fun pos_and(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        assert!(ctx.sender() == vault.owner && to != @0x0, 1);
        vault.total = 2;
        transfer::public_transfer(to, to);
    }

    public entry fun pos_or_bypass(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        assert!(ctx.sender() == vault.owner || vault.is_open, 1);
        vault.total = 3;
        transfer::public_transfer(to, to);
    }

    public entry fun pos_or_all_sender(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        assert!(ctx.sender() == vault.owner || ctx.sender() == vault.admin, 1);
        vault.total = 4;
        transfer::public_transfer(to, to);
    }

    public entry fun neg_neq(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        if (ctx.sender() != vault.owner) abort 1;
        vault.total = 5;
        transfer::public_transfer(to, to);
    }

    public entry fun neg_eq_excl(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        if (ctx.sender() == vault.owner) abort 1;
        vault.total = 6;
        transfer::public_transfer(to, to);
    }

    public entry fun neg_and_bypass(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        if (ctx.sender() != vault.owner && !vault.is_open) abort 1;
        vault.total = 7;
        transfer::public_transfer(to, to);
    }

    public entry fun neg_and_all_sender(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        if (ctx.sender() != vault.owner && ctx.sender() != vault.admin) abort 1;
        vault.total = 8;
        transfer::public_transfer(to, to);
    }

    public entry fun neg_or_demorgan(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        if (ctx.sender() != vault.owner || vault.paused) abort 1;
        vault.total = 9;
        transfer::public_transfer(to, to);
    }

    public entry fun neg_not_eq(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        if (!(ctx.sender() == vault.owner)) abort 1;
        vault.total = 10;
        transfer::public_transfer(to, to);
    }

    public entry fun pos_double_neg(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        assert!(!(ctx.sender() != vault.owner), 1);
        vault.total = 11;
        transfer::public_transfer(to, to);
    }
}
"#;
    let prog = move_lang::parse_files(&[("sources/vault.move".into(), src.into())], None);
    let m = map::build(&prog);

    for (name, exp_no_signer, exp_owner_bound) in [
        ("pos_eq", false, true),
        ("pos_neq_excl", true, false),
        ("pos_and", false, true),
        ("pos_or_bypass", true, false),
        ("pos_or_all_sender", false, false),
        ("neg_neq", false, true),
        ("neg_eq_excl", true, false),
        ("neg_and_bypass", true, false),
        ("neg_and_all_sender", false, false),
        ("neg_or_demorgan", false, true),
        ("neg_not_eq", false, true),
        ("pos_double_neg", false, true),
    ] {
        let ins = find_ins(&m, name);
        assert_eq!(
            ins.no_signer.is_some(),
            exp_no_signer,
            "move {name} no_signer"
        );
        assert_eq!(
            has_constraint(ins, "vault", "vault.owner == tx_sender.key()"),
            exp_owner_bound,
            "move {name} owner_bound"
        );
    }

    let pos_and = find_ins(&m, "pos_and");
    assert!(!pos_and.unbound_accounts.contains(&"to".to_string()));
}

#[test]
fn cosmwasm_boolean_combinators_and_demorgan_polarity() {
    let src = r#"
use cosmwasm_std::{entry_point, ensure, BankMsg, DepsMut, Env, MessageInfo, Response, StdError, StdResult};
use cw_storage_plus::Item;

pub struct Config {
    pub owner: String,
    pub admin: String,
    pub paused: bool,
    pub is_open: bool,
    pub total: u64,
}

pub const CONFIG: Item<Config> = Item::new("config");

pub enum ExecuteMsg {
    PosEq { to: String },
    PosNeqExcl { to: String },
    PosAnd { to: String },
    PosOrBypass { to: String },
    PosOrAllSender { to: String },
    NegNeq { to: String },
    NegEqExcl { to: String },
    NegAndBypass { to: String },
    NegAndAllSender { to: String },
    NegOrDemorgan { to: String },
    NegNotEq { to: String },
    PosDoubleNeg { to: String },
}

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> StdResult<Response> {
    match msg {
        ExecuteMsg::PosEq { to } => h_pos_eq(deps, info, to),
        ExecuteMsg::PosNeqExcl { to } => h_pos_neq_excl(deps, info, to),
        ExecuteMsg::PosAnd { to } => h_pos_and(deps, info, to),
        ExecuteMsg::PosOrBypass { to } => h_pos_or_bypass(deps, info, to),
        ExecuteMsg::PosOrAllSender { to } => h_pos_or_all_sender(deps, info, to),
        ExecuteMsg::NegNeq { to } => h_neg_neq(deps, info, to),
        ExecuteMsg::NegEqExcl { to } => h_neg_eq_excl(deps, info, to),
        ExecuteMsg::NegAndBypass { to } => h_neg_and_bypass(deps, info, to),
        ExecuteMsg::NegAndAllSender { to } => h_neg_and_all_sender(deps, info, to),
        ExecuteMsg::NegOrDemorgan { to } => h_neg_or_demorgan(deps, info, to),
        ExecuteMsg::NegNotEq { to } => h_neg_not_eq(deps, info, to),
        ExecuteMsg::PosDoubleNeg { to } => h_pos_double_neg(deps, info, to),
    }
}

fn h_pos_eq(deps: DepsMut, info: MessageInfo, to: String) -> StdResult<Response> {
    let mut cfg = CONFIG.load(deps.storage)?;
    ensure!(info.sender == cfg.owner, StdError::generic_err("unauth"));
    cfg.total = 0;
    CONFIG.save(deps.storage, &cfg)?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn h_pos_neq_excl(deps: DepsMut, info: MessageInfo, to: String) -> StdResult<Response> {
    let mut cfg = CONFIG.load(deps.storage)?;
    ensure!(info.sender != cfg.owner, StdError::generic_err("unauth"));
    cfg.total = 1;
    CONFIG.save(deps.storage, &cfg)?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn h_pos_and(deps: DepsMut, info: MessageInfo, to: String) -> StdResult<Response> {
    let mut cfg = CONFIG.load(deps.storage)?;
    ensure!(info.sender == cfg.owner && to != "bad", StdError::generic_err("unauth"));
    cfg.total = 2;
    CONFIG.save(deps.storage, &cfg)?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn h_pos_or_bypass(deps: DepsMut, info: MessageInfo, to: String) -> StdResult<Response> {
    let mut cfg = CONFIG.load(deps.storage)?;
    ensure!(info.sender == cfg.owner || cfg.is_open, StdError::generic_err("unauth"));
    cfg.total = 3;
    CONFIG.save(deps.storage, &cfg)?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn h_pos_or_all_sender(deps: DepsMut, info: MessageInfo, to: String) -> StdResult<Response> {
    let mut cfg = CONFIG.load(deps.storage)?;
    ensure!(info.sender == cfg.owner || info.sender == cfg.admin, StdError::generic_err("unauth"));
    cfg.total = 4;
    CONFIG.save(deps.storage, &cfg)?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn h_neg_neq(deps: DepsMut, info: MessageInfo, to: String) -> StdResult<Response> {
    let mut cfg = CONFIG.load(deps.storage)?;
    if info.sender != cfg.owner { return Err(StdError::generic_err("unauth")); }
    cfg.total = 5;
    CONFIG.save(deps.storage, &cfg)?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn h_neg_eq_excl(deps: DepsMut, info: MessageInfo, to: String) -> StdResult<Response> {
    let mut cfg = CONFIG.load(deps.storage)?;
    if info.sender == cfg.owner { return Err(StdError::generic_err("unauth")); }
    cfg.total = 6;
    CONFIG.save(deps.storage, &cfg)?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn h_neg_and_bypass(deps: DepsMut, info: MessageInfo, to: String) -> StdResult<Response> {
    let mut cfg = CONFIG.load(deps.storage)?;
    if info.sender != cfg.owner && !cfg.is_open { return Err(StdError::generic_err("unauth")); }
    cfg.total = 7;
    CONFIG.save(deps.storage, &cfg)?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn h_neg_and_all_sender(deps: DepsMut, info: MessageInfo, to: String) -> StdResult<Response> {
    let mut cfg = CONFIG.load(deps.storage)?;
    if info.sender != cfg.owner && info.sender != cfg.admin { return Err(StdError::generic_err("unauth")); }
    cfg.total = 8;
    CONFIG.save(deps.storage, &cfg)?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn h_neg_or_demorgan(deps: DepsMut, info: MessageInfo, to: String) -> StdResult<Response> {
    let mut cfg = CONFIG.load(deps.storage)?;
    if info.sender != cfg.owner || cfg.paused { return Err(StdError::generic_err("unauth")); }
    cfg.total = 9;
    CONFIG.save(deps.storage, &cfg)?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn h_neg_not_eq(deps: DepsMut, info: MessageInfo, to: String) -> StdResult<Response> {
    let mut cfg = CONFIG.load(deps.storage)?;
    if !(info.sender == cfg.owner) { return Err(StdError::generic_err("unauth")); }
    cfg.total = 10;
    CONFIG.save(deps.storage, &cfg)?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn h_pos_double_neg(deps: DepsMut, info: MessageInfo, to: String) -> StdResult<Response> {
    let mut cfg = CONFIG.load(deps.storage)?;
    ensure!(!(info.sender != cfg.owner), StdError::generic_err("unauth"));
    cfg.total = 11;
    CONFIG.save(deps.storage, &cfg)?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let prog = cosmwasm::parse_files(&[("src/contract.rs".into(), src.into())], None);
    let m = map::build(&prog);

    for (name, exp_no_signer, exp_owner_bound) in [
        ("pos_eq", false, true),
        ("pos_neq_excl", true, false),
        ("pos_and", false, true),
        ("pos_or_bypass", true, false),
        ("pos_or_all_sender", false, false),
        ("neg_neq", false, true),
        ("neg_eq_excl", true, false),
        ("neg_and_bypass", true, false),
        ("neg_and_all_sender", false, false),
        ("neg_or_demorgan", false, true),
        ("neg_not_eq", false, true),
        ("pos_double_neg", false, true),
    ] {
        let ins = find_ins(&m, name);
        assert_eq!(
            ins.no_signer.is_some(),
            exp_no_signer,
            "cosmwasm {name} no_signer"
        );
        assert_eq!(
            has_constraint(ins, "config", "config.owner == info_sender.key()"),
            exp_owner_bound,
            "cosmwasm {name} owner_bound"
        );
    }

    let pos_and = find_ins(&m, "pos_and");
    assert!(!pos_and.unbound_accounts.contains(&"to".to_string()));
}
