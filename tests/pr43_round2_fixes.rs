#![cfg(feature = "experimental")]

use suspect::frontend::{cosmwasm, foundry, move_lang, vyper};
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

fn has_any_constraint(ins: &map::InstructionMap, needle: &str) -> bool {
    ins.accounts
        .iter()
        .any(|a| a.constraints.iter().any(|c| c.detail.contains(needle)))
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

fn ep_unknowns(prog: &Program, suffix: &str) -> Vec<String> {
    prog.entry_points
        .iter()
        .find(|e| e.name == suffix || e.name.ends_with(&format!("::{suffix}")))
        .map(|e| e.unknowns.iter().map(|u| u.reason.clone()).collect())
        .unwrap_or_default()
}

#[test]
fn step4a_solidity_all_paths_check_caller() {
    let src = r#"
pragma solidity ^0.8.20;
contract Vault {
    address public owner;
    address public admin;
    address public guardian;
    bool public open;
    bool public paused;
    uint256 public n;

    function p1_if_not_owner_require_admin(address payable to) external {
        if (msg.sender != owner) {
            require(msg.sender == admin);
        }
        n = 1;
        to.transfer(1);
    }

    function p2_if_else_different_roles(address payable to) external {
        if (open) {
            require(msg.sender == owner);
        } else {
            require(msg.sender == admin);
        }
        n = 2;
        to.transfer(1);
    }

    function p3_if_else_same_role(address payable to) external {
        if (open) {
            n = 2;
            require(msg.sender == owner);
        } else {
            require(msg.sender == owner);
        }
        to.transfer(1);
    }

    function p4_nested_if_revert(address payable to) external {
        if (msg.sender != owner) {
            if (msg.sender != admin) revert();
        }
        n = 4;
        to.transfer(1);
    }

    function v1_else_if_three_roles(address payable to) external {
        if (open) {
            require(msg.sender == owner);
        } else if (paused) {
            require(msg.sender == admin);
        } else {
            require(msg.sender == guardian);
        }
        n = 5;
        to.transfer(1);
    }

    function v2_else_if_missing_else_check(address payable to) external {
        if (open) {
            require(msg.sender == owner);
        } else if (paused) {
            require(msg.sender == admin);
        } else {
            n = 6;
        }
        to.transfer(1);
    }

    function v3_if_else_same_owner_plus_extra(uint256 amount, address payable to) external {
        if (open) {
            require(msg.sender == owner && amount > 0);
        } else {
            require(msg.sender == owner);
        }
        n = 7;
        to.transfer(1);
    }

    function v4_nested_if_with_unguarded_subpath(address payable to) external {
        if (msg.sender != owner) {
            if (open) {
                require(msg.sender == admin);
            }
        }
        n = 8;
        to.transfer(1);
    }
}
"#;
    let prog = foundry::parse_files(&[("src/Vault.sol".into(), src.into())], None);
    let m = map::build(&prog);

    let p1 = find_ins(&m, "p1_if_not_owner_require_admin");
    assert!(p1.no_signer.is_none(), "p1 must not flag no_signer");
    assert!(!has_any_constraint(p1, "owner"), "p1 must not bind owner");
    assert!(!has_any_constraint(p1, "admin"), "p1 must not bind admin");
    assert!(
        ep_has_unknown_containing(&prog, "p1_if_not_owner_require_admin", "owner")
            && ep_has_unknown_containing(&prog, "p1_if_not_owner_require_admin", "admin"),
        "p1 must emit Unknown with whole condition, got {:?}",
        ep_unknowns(&prog, "p1_if_not_owner_require_admin")
    );

    let p2 = find_ins(&m, "p2_if_else_different_roles");
    assert!(p2.no_signer.is_none(), "p2 must not flag no_signer");
    assert!(!has_any_constraint(p2, "owner"), "p2 must not bind owner");
    assert!(!has_any_constraint(p2, "admin"), "p2 must not bind admin");
    assert!(
        ep_has_unknown_containing(&prog, "p2_if_else_different_roles", "owner")
            && ep_has_unknown_containing(&prog, "p2_if_else_different_roles", "admin"),
        "p2 must emit Unknown with whole condition, got {:?}",
        ep_unknowns(&prog, "p2_if_else_different_roles")
    );

    let p3 = find_ins(&m, "p3_if_else_same_role");
    assert!(p3.no_signer.is_none(), "p3 must not flag no_signer");
    assert!(
        has_any_constraint(p3, "self.owner == msg_sender.key()"),
        "p3 must bind owner, got {:?}",
        p3.accounts
    );

    let p4 = find_ins(&m, "p4_nested_if_revert");
    assert!(p4.no_signer.is_none(), "p4 must not flag no_signer");
    assert!(!has_any_constraint(p4, "owner"), "p4 must not bind owner");
    assert!(!has_any_constraint(p4, "admin"), "p4 must not bind admin");
    assert!(
        ep_has_unknown_containing(&prog, "p4_nested_if_revert", "owner")
            && ep_has_unknown_containing(&prog, "p4_nested_if_revert", "admin"),
        "p4 must emit Unknown with whole condition, got {:?}",
        ep_unknowns(&prog, "p4_nested_if_revert")
    );

    let v1 = find_ins(&m, "v1_else_if_three_roles");
    assert!(v1.no_signer.is_none(), "v1 must not flag no_signer");
    assert!(!has_any_constraint(v1, "owner"), "v1 must not bind owner");
    assert!(!has_any_constraint(v1, "admin"), "v1 must not bind admin");
    assert!(
        !has_any_constraint(v1, "guardian"),
        "v1 must not bind guardian"
    );

    let v2 = find_ins(&m, "v2_else_if_missing_else_check");
    assert!(v2.no_signer.is_some(), "v2 must keep no_signer");
    assert!(!has_any_constraint(v2, "owner"), "v2 must not bind owner");
    assert!(!has_any_constraint(v2, "admin"), "v2 must not bind admin");

    let v3 = find_ins(&m, "v3_if_else_same_owner_plus_extra");
    assert!(v3.no_signer.is_none(), "v3 must not flag no_signer");
    assert!(
        has_any_constraint(v3, "self.owner == msg_sender.key()"),
        "v3 must bind owner"
    );

    let v4 = find_ins(&m, "v4_nested_if_with_unguarded_subpath");
    assert!(v4.no_signer.is_some(), "v4 must keep no_signer");
    assert!(!has_any_constraint(v4, "owner"), "v4 must not bind owner");
    assert!(!has_any_constraint(v4, "admin"), "v4 must not bind admin");
}

#[test]
fn step4a_vyper_all_paths_check_caller() {
    let src = r#"
owner: public(address)
admin: public(address)
open: public(bool)
n: public(uint256)

@external
def p1_if_not_owner_assert_admin(to: address):
    if msg.sender != self.owner:
        assert msg.sender == self.admin
    self.n = 1
    send(to, 1)

@external
def p2_if_else_different_roles(to: address):
    if self.open:
        assert msg.sender == self.owner
    else:
        assert msg.sender == self.admin
    self.n = 2
    send(to, 1)

@external
def p3_if_else_same_role(to: address):
    if self.open:
        self.n = 2
        assert msg.sender == self.owner
    else:
        assert msg.sender == self.owner
    send(to, 1)

@external
def p4_nested_if_raise(to: address):
    if msg.sender != self.owner:
        if msg.sender != self.admin:
            raise "unauth"
    self.n = 4
    send(to, 1)
"#;
    let prog = vyper::parse_files(&[("contracts/Vault.vy".into(), src.into())], None);
    let m = map::build(&prog);

    let p1 = find_ins(&m, "p1_if_not_owner_assert_admin");
    assert!(p1.no_signer.is_none(), "vyper p1 must not flag no_signer");
    assert!(
        !has_any_constraint(p1, "owner"),
        "vyper p1 must not bind owner"
    );
    assert!(
        !has_any_constraint(p1, "admin"),
        "vyper p1 must not bind admin"
    );

    let p2 = find_ins(&m, "p2_if_else_different_roles");
    assert!(p2.no_signer.is_none(), "vyper p2 must not flag no_signer");
    assert!(
        !has_any_constraint(p2, "owner"),
        "vyper p2 must not bind owner"
    );
    assert!(
        !has_any_constraint(p2, "admin"),
        "vyper p2 must not bind admin"
    );

    let p3 = find_ins(&m, "p3_if_else_same_role");
    assert!(p3.no_signer.is_none(), "vyper p3 must not flag no_signer");
    assert!(
        has_any_constraint(p3, "self.owner == msg_sender.key()"),
        "vyper p3 must bind owner, got {:?}",
        p3.accounts
    );

    let p4 = find_ins(&m, "p4_nested_if_raise");
    assert!(p4.no_signer.is_none(), "vyper p4 must not flag no_signer");
    assert!(
        !has_any_constraint(p4, "owner"),
        "vyper p4 must not bind owner"
    );
    assert!(
        !has_any_constraint(p4, "admin"),
        "vyper p4 must not bind admin"
    );
}

#[test]
fn step4a_move_all_paths_check_caller() {
    let src = r#"
module vault::pool {
    use sui::tx_context::{Self, TxContext};
    use sui::transfer;

    public struct Vault has key {
        id: UID,
        owner: address,
        admin: address,
        open: bool,
        n: u64,
    }

    public entry fun p1_if_not_owner_assert_admin(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        if (tx_context::sender(ctx) != vault.owner) {
            assert!(tx_context::sender(ctx) == vault.admin, 1);
        };
        vault.n = 1;
        transfer::public_transfer(vault, to);
    }

    public entry fun p2_if_else_different_roles(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        if (vault.open) {
            assert!(tx_context::sender(ctx) == vault.owner, 1);
        } else {
            assert!(tx_context::sender(ctx) == vault.admin, 2);
        };
        vault.n = 2;
        transfer::public_transfer(vault, to);
    }

    public entry fun p3_if_else_same_role(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        if (vault.open) {
            vault.n = 2;
            assert!(tx_context::sender(ctx) == vault.owner, 1);
        } else {
            assert!(tx_context::sender(ctx) == vault.owner, 2);
        };
        vault.n = 3;
        transfer::public_transfer(vault, to);
    }

    public entry fun p4_nested_if_abort(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        if (tx_context::sender(ctx) != vault.owner) {
            if (tx_context::sender(ctx) != vault.admin) {
                abort 1
            };
        };
        vault.n = 4;
        transfer::public_transfer(vault, to);
    }
}
"#;
    let prog = move_lang::parse_files(&[("sources/pool.move".into(), src.into())], None);
    let m = map::build(&prog);

    let p1 = find_ins(&m, "p1_if_not_owner_assert_admin");
    assert!(p1.no_signer.is_none(), "move p1 must not flag no_signer");
    assert!(
        !has_any_constraint(p1, "owner"),
        "move p1 must not bind owner"
    );
    assert!(
        !has_any_constraint(p1, "admin"),
        "move p1 must not bind admin"
    );

    let p2 = find_ins(&m, "p2_if_else_different_roles");
    assert!(p2.no_signer.is_none(), "move p2 must not flag no_signer");
    assert!(
        !has_any_constraint(p2, "owner"),
        "move p2 must not bind owner"
    );
    assert!(
        !has_any_constraint(p2, "admin"),
        "move p2 must not bind admin"
    );

    let p3 = find_ins(&m, "p3_if_else_same_role");
    assert!(p3.no_signer.is_none(), "move p3 must not flag no_signer");
    assert!(
        has_any_constraint(p3, "vault.owner"),
        "move p3 must bind owner, got {:?}",
        p3.accounts
    );

    let p4 = find_ins(&m, "p4_nested_if_abort");
    assert!(p4.no_signer.is_none(), "move p4 must not flag no_signer");
    assert!(
        !has_any_constraint(p4, "owner"),
        "move p4 must not bind owner"
    );
    assert!(
        !has_any_constraint(p4, "admin"),
        "move p4 must not bind admin"
    );
}

#[test]
fn step4a_cosmwasm_all_paths_check_caller() {
    let src = r#"
use cosmwasm_std::{ensure, entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub struct Config { pub owner: Addr, pub admin: Addr, pub open: bool, pub n: u64 }
pub const CONFIG: Item<Config> = Item::new("config");

pub enum ExecuteMsg {
    P1 { to: String },
    P2 { to: String },
    P3 { to: String },
    P4 { to: String },
}

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::P1 { to } => exec_p1(deps, info, to),
        ExecuteMsg::P2 { to } => exec_p2(deps, info, to),
        ExecuteMsg::P3 { to } => exec_p3(deps, info, to),
        ExecuteMsg::P4 { to } => exec_p4(deps, info, to),
    }
}

fn exec_p1(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    if info.sender != cfg.owner {
        ensure!(info.sender == cfg.admin, ContractError::Unauthorized {});
    }
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn exec_p2(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    if cfg.open {
        ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    } else {
        ensure!(info.sender == cfg.admin, ContractError::Unauthorized {});
    }
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn exec_p3(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let mut cfg = CONFIG.load(deps.storage)?;
    if cfg.open {
        cfg.n = 2;
        ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    } else {
        ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    }
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn exec_p4(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    if info.sender != cfg.owner {
        if info.sender != cfg.admin {
            return Err(ContractError::Unauthorized {});
        }
    }
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let prog = cosmwasm::parse_files(&[("src/contract.rs".into(), src.into())], None);
    let m = map::build(&prog);

    let p1 = find_ins(&m, "p1");
    assert!(p1.no_signer.is_none(), "cw p1 must not flag no_signer");
    assert!(
        !has_any_constraint(p1, "owner"),
        "cw p1 must not bind owner"
    );
    assert!(
        !has_any_constraint(p1, "admin"),
        "cw p1 must not bind admin"
    );

    let p2 = find_ins(&m, "p2");
    assert!(p2.no_signer.is_none(), "cw p2 must not flag no_signer");
    assert!(
        !has_any_constraint(p2, "owner"),
        "cw p2 must not bind owner"
    );
    assert!(
        !has_any_constraint(p2, "admin"),
        "cw p2 must not bind admin"
    );

    let p3 = find_ins(&m, "p3");
    assert!(p3.no_signer.is_none(), "cw p3 must not flag no_signer");
    assert!(
        has_any_constraint(p3, "config.owner == info_sender.key()"),
        "cw p3 must bind owner, got {:?}",
        p3.accounts
    );

    let p4 = find_ins(&m, "p4");
    assert!(p4.no_signer.is_none(), "cw p4 must not flag no_signer");
    assert!(
        !has_any_constraint(p4, "owner"),
        "cw p4 must not bind owner"
    );
    assert!(
        !has_any_constraint(p4, "admin"),
        "cw p4 must not bind admin"
    );
}

#[test]
fn step4b_move_check_after_if_on_same_line() {
    let src = r#"
module vault::sameline {
    use sui::tx_context::TxContext;
    use sui::transfer;

    public struct Vault has key {
        id: UID,
        owner: address,
        open: bool,
        flag: bool,
        n: u64,
    }

    public entry fun same_line_after_if(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        if (vault.open) { vault.n = 2; }; assert!(ctx.sender() == vault.owner, 1);
        transfer::public_transfer(vault, to);
    }

    public entry fun v1_two_ifs_then_assert(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        if (vault.open) { vault.n = 1; }; if (vault.flag) { vault.n = 2; }; assert!(ctx.sender() == vault.owner, 1);
        transfer::public_transfer(vault, to);
    }

    public entry fun v2_if_else_then_assert(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        if (vault.open) { vault.n = 1; } else { vault.n = 2; }; assert!(ctx.sender() == vault.owner, 1);
        transfer::public_transfer(vault, to);
    }

    public entry fun v3_assert_inside_same_line_if(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        if (vault.open) { assert!(ctx.sender() == vault.owner, 1); }; vault.n = 2;
        transfer::public_transfer(vault, to);
    }

    public entry fun v4_if_no_semi_then_assert(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        if (vault.open) { vault.n = 2; } assert!(ctx.sender() == vault.owner, 1);
        transfer::public_transfer(vault, to);
    }
}
"#;
    let prog = move_lang::parse_files(&[("sources/sameline.move".into(), src.into())], None);
    let m = map::build(&prog);

    let main_case = find_ins(&m, "same_line_after_if");
    assert!(
        main_case.no_signer.is_none(),
        "same_line_after_if must not flag no_signer"
    );
    assert!(
        has_any_constraint(main_case, "vault.owner"),
        "same_line_after_if must bind owner"
    );

    let v1 = find_ins(&m, "v1_two_ifs_then_assert");
    assert!(v1.no_signer.is_none(), "v1 must not flag no_signer");
    assert!(has_any_constraint(v1, "vault.owner"), "v1 must bind owner");

    let v2 = find_ins(&m, "v2_if_else_then_assert");
    assert!(v2.no_signer.is_none(), "v2 must not flag no_signer");
    assert!(has_any_constraint(v2, "vault.owner"), "v2 must bind owner");

    let v3 = find_ins(&m, "v3_assert_inside_same_line_if");
    assert!(
        v3.no_signer.is_some(),
        "v3 assert inside same-line if must keep no_signer"
    );
    assert!(
        !has_any_constraint(v3, "vault.owner"),
        "v3 must not bind owner"
    );

    let v4 = find_ins(&m, "v4_if_no_semi_then_assert");
    assert!(v4.no_signer.is_none(), "v4 must not flag no_signer");
    assert!(has_any_constraint(v4, "vault.owner"), "v4 must bind owner");
}

#[test]
fn step4c_solidity_try_catch_short_circuit_and_else_revert() {
    let src = r#"
pragma solidity ^0.8.20;
contract EdgeCases {
    address public owner;
    bool public open;
    uint256 public x;

    function ping() external pure returns (bool) {
        return true;
    }

    function _c() internal view returns (bool) {
        require(msg.sender == owner);
        return true;
    }

    function c1_try_catch(address payable to) external {
        try this.ping() {
            x = 1;
        } catch {
            require(msg.sender == owner);
        }
        to.transfer(1);
    }

    function v1_try_success_body(address payable to) external {
        try this.ping() {
            require(msg.sender == owner);
        } catch {
            x = 1;
        }
        to.transfer(1);
    }

    function c2_short_circuit_or(address payable to) external {
        open || _c();
        x = 2;
        to.transfer(1);
    }

    function v2_short_circuit_and_and_ternary(address payable to) external {
        bool ok = open && _c();
        bool ok2 = open ? _c() : ok;
        require(ok2 || true);
        x = 3;
        to.transfer(1);
    }

    function c6_if_empty_else_revert(address payable to) external {
        if (msg.sender == owner) {
        } else {
            revert();
        }
        x = 6;
        to.transfer(1);
    }
}
"#;
    let prog = foundry::parse_files(&[("src/EdgeCases.sol".into(), src.into())], None);
    let m = map::build(&prog);

    let c1 = find_ins(&m, "c1_try_catch");
    assert!(c1.no_signer.is_some(), "c1 try/catch must keep no_signer");
    assert!(!has_any_constraint(c1, "owner"), "c1 must not bind owner");
    assert!(
        ep_has_unknown_containing(&prog, "c1_try_catch", "conditional"),
        "c1 must emit conditional Unknown, got {:?}",
        ep_unknowns(&prog, "c1_try_catch")
    );

    let v1 = find_ins(&m, "v1_try_success_body");
    assert!(v1.no_signer.is_some(), "v1 try body must keep no_signer");
    assert!(!has_any_constraint(v1, "owner"), "v1 must not bind owner");

    let c2 = find_ins(&m, "c2_short_circuit_or");
    assert!(
        c2.no_signer.is_some(),
        "c2 open || _c() must keep no_signer"
    );
    assert!(!has_any_constraint(c2, "owner"), "c2 must not bind owner");
    assert!(
        ep_has_unknown_containing(&prog, "c2_short_circuit_or", "conditional"),
        "c2 must emit conditional Unknown, got {:?}",
        ep_unknowns(&prog, "c2_short_circuit_or")
    );

    let v2 = find_ins(&m, "v2_short_circuit_and_and_ternary");
    assert!(
        v2.no_signer.is_some(),
        "v2 short-circuit/ternary must keep no_signer"
    );
    assert!(!has_any_constraint(v2, "owner"), "v2 must not bind owner");

    let c6 = find_ins(&m, "c6_if_empty_else_revert");
    assert!(
        c6.no_signer.is_none(),
        "c6 if(owner) {{}} else {{ revert; }} must not flag no_signer"
    );
    assert!(
        has_any_constraint(c6, "self.owner == msg_sender.key()"),
        "c6 must bind owner, got {:?}",
        c6.accounts
    );
}

#[test]
fn step4c_move_while_reassignment_and_else_abort() {
    let src = r#"
module vault::edges {
    use sui::tx_context::{Self, TxContext};
    use sui::transfer;

    public struct Vault has key {
        id: UID,
        owner: address,
        admin: address,
        n: u64,
    }

    public entry fun c3_while_single_line(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        while (vault.n > 3) { assert!(ctx.sender() == vault.owner, 1); vault.n = vault.n - 1; };
        vault.n = 0;
        transfer::public_transfer(vault, to);
    }

    public entry fun c3_while_multiline(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        while (vault.n > 3) {
            assert!(ctx.sender() == vault.owner, 1);
            vault.n = vault.n - 1;
        };
        vault.n = 0;
        transfer::public_transfer(vault, to);
    }

    public entry fun c4_reassigned_sender_self_cmp(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        let mut s = tx_context::sender(ctx);
        s = vault.owner;
        assert!(s == vault.owner, 1);
        vault.n = 1;
        transfer::public_transfer(vault, to);
    }

    public entry fun v3_reassigned_sender_to_other_field(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        let mut s = ctx.sender();
        s = vault.admin;
        assert!(s == vault.owner, 1);
        vault.n = 2;
        transfer::public_transfer(vault, to);
    }

    public entry fun c6_if_empty_else_abort(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        if (ctx.sender() == vault.owner) {
        } else {
            abort 1
        };
        vault.n = 3;
        transfer::public_transfer(vault, to);
    }
}
"#;
    let prog = move_lang::parse_files(&[("sources/edges.move".into(), src.into())], None);
    let m = map::build(&prog);

    let c3s = find_ins(&m, "c3_while_single_line");
    assert!(
        c3s.no_signer.is_some(),
        "c3 single-line while must keep no_signer"
    );
    assert!(
        !has_any_constraint(c3s, "vault.owner"),
        "c3 single-line while must not bind owner"
    );

    let c3m = find_ins(&m, "c3_while_multiline");
    assert!(
        c3m.no_signer.is_some(),
        "c3 multiline while must keep no_signer"
    );
    assert!(
        !has_any_constraint(c3m, "vault.owner"),
        "c3 multiline while must not bind owner"
    );

    let c4 = find_ins(&m, "c4_reassigned_sender_self_cmp");
    assert!(
        c4.no_signer.is_some(),
        "c4 reassigned sender must keep no_signer"
    );
    assert!(
        !has_any_constraint(c4, "vault.owner"),
        "c4 must not bind owner"
    );

    let v3 = find_ins(&m, "v3_reassigned_sender_to_other_field");
    assert!(
        v3.no_signer.is_some(),
        "v3 reassigned sender to admin must keep no_signer"
    );
    assert!(!has_any_constraint(v3, "sender"), "v3 must not bind sender");

    let c6 = find_ins(&m, "c6_if_empty_else_abort");
    assert!(
        c6.no_signer.is_none(),
        "c6 if(owner) {{}} else {{ abort }} must not flag no_signer"
    );
    assert!(has_any_constraint(c6, "vault.owner"), "c6 must bind owner");
}

#[test]
fn step4c_cosmwasm_discarded_result_and_bool_helpers() {
    let src = r#"
use cosmwasm_std::{ensure, entry_point, Addr, BankMsg, Deps, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub struct Config { pub owner: Addr, pub admins: Vec<Addr> }
pub const CONFIG: Item<Config> = Item::new("config");

pub enum ExecuteMsg {
    C5Discard { to: String },
    V4DiscardNamed { to: String },
    V4BareCall { to: String },
    C7IfNotHelper { to: String },
    C7EnsureHelper { to: String },
    C7ExternalBoolHelper { to: String },
    V5HelperIgnoresSender { to: String },
    V5BoolHelperResultIgnored { to: String },
}

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::C5Discard { to } => exec_c5_discard(deps, info, to),
        ExecuteMsg::V4DiscardNamed { to } => exec_v4_discard_named(deps, info, to),
        ExecuteMsg::V4BareCall { to } => exec_v4_bare_call(deps, info, to),
        ExecuteMsg::C7IfNotHelper { to } => exec_c7_if_not_helper(deps, info, to),
        ExecuteMsg::C7EnsureHelper { to } => exec_c7_ensure_helper(deps, info, to),
        ExecuteMsg::C7ExternalBoolHelper { to } => exec_c7_external_bool_helper(deps, info, to),
        ExecuteMsg::V5HelperIgnoresSender { to } => exec_v5_helper_ignores_sender(deps, info, to),
        ExecuteMsg::V5BoolHelperResultIgnored { to } => exec_v5_bool_helper_result_ignored(deps, info, to),
    }
}

fn chk(cfg: &Config, info: &MessageInfo) -> Result<(), ContractError> {
    ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    Ok(())
}

fn can_execute(deps: Deps, sender: &Addr) -> bool {
    let cfg = CONFIG.load(deps.storage).unwrap();
    cfg.admins.iter().any(|a| a == sender)
}

fn always_ok(_sender: &Addr) -> bool {
    true
}

fn exec_c5_discard(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    let _ = chk(&cfg, &info);
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn exec_v4_discard_named(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    let _res = chk(&cfg, &info);
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn exec_v4_bare_call(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    chk(&cfg, &info);
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn exec_c7_if_not_helper(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    if !can_execute(deps.as_ref(), &info.sender) {
        return Err(ContractError::Unauthorized {});
    }
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn exec_c7_ensure_helper(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    ensure!(can_execute(deps.as_ref(), &info.sender), ContractError::Unauthorized {});
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn exec_c7_external_bool_helper(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    if !ext::is_allowed(deps.as_ref(), &info.sender) {
        return Err(ContractError::Unauthorized {});
    }
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn exec_v5_helper_ignores_sender(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    if !always_ok(&info.sender) {
        return Err(ContractError::Unauthorized {});
    }
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn exec_v5_bool_helper_result_ignored(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let _ = can_execute(deps.as_ref(), &info.sender);
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let prog = cosmwasm::parse_files(&[("src/contract.rs".into(), src.into())], None);
    let m = map::build(&prog);

    let c5 = find_ins(&m, "c5_discard");
    assert!(
        c5.no_signer.is_some(),
        "c5 let _ = chk(...) must keep no_signer"
    );
    assert!(!has_any_constraint(c5, "owner"), "c5 must not bind owner");

    let v4n = find_ins(&m, "v4_discard_named");
    assert!(
        v4n.no_signer.is_some(),
        "v4 let _res = chk(...) must keep no_signer"
    );
    assert!(!has_any_constraint(v4n, "owner"), "v4n must not bind owner");

    let v4b = find_ins(&m, "v4_bare_call");
    assert!(
        v4b.no_signer.is_some(),
        "v4 bare chk(...); without ? must keep no_signer"
    );
    assert!(!has_any_constraint(v4b, "owner"), "v4b must not bind owner");

    let c7i = find_ins(&m, "c7_if_not_helper");
    assert!(
        c7i.no_signer.is_none(),
        "c7 if !can_execute(...) must not flag no_signer"
    );

    let c7e = find_ins(&m, "c7_ensure_helper");
    assert!(
        c7e.no_signer.is_none(),
        "c7 ensure!(can_execute(...)) must not flag no_signer"
    );

    let c7ext = find_ins(&m, "c7_external_bool_helper");
    assert!(
        c7ext.no_signer.is_none(),
        "c7 unreadable external bool helper must not flag no_signer"
    );
    assert!(
        ep_has_unknown_containing(&prog, "c7_external_bool_helper", "is_allowed"),
        "c7 external helper must emit Unknown naming helper, got {:?}",
        ep_unknowns(&prog, "c7_external_bool_helper")
    );

    let v5i = find_ins(&m, "v5_helper_ignores_sender");
    assert!(
        v5i.no_signer.is_some(),
        "v5 helper ignoring sender must keep no_signer"
    );

    let v5r = find_ins(&m, "v5_bool_helper_result_ignored");
    assert!(
        v5r.no_signer.is_some(),
        "v5 ignored bool helper return must keep no_signer"
    );
}

#[test]
fn step4_extra_edge_cases_across_all_frontends() {
    let sol = r#"
pragma solidity ^0.8.20;
contract ExtraSol {
    address public owner;
    address public admin;
    bool public open;
    uint256 public n;

    function _chk() internal view returns (bool) {
        require(msg.sender == owner);
        return true;
    }

    function revert_in_nested_loop_not_unconditional(address payable to) external {
        if (msg.sender != owner) {
            for (uint256 i = 0; i < n; i++) {
                revert();
            }
        }
        to.transfer(1);
    }

    function try_returns_and_catch_error(address payable to) external {
        try this.revert_in_nested_loop_not_unconditional(to) {
            require(msg.sender == owner);
        } catch Error(string memory) {
            require(msg.sender == admin);
        }
        to.transfer(1);
    }

    function unconditional_helper_still_binds(address payable to) external {
        _chk();
        to.transfer(1);
    }
}
"#;
    let sp = foundry::parse_files(&[("src/ExtraSol.sol".into(), sol.into())], None);
    let sm = map::build(&sp);
    assert!(
        find_ins(&sm, "revert_in_nested_loop_not_unconditional")
            .no_signer
            .is_some()
    );
    let every_way_out_tests_the_caller = find_ins(&sm, "try_returns_and_catch_error");
    assert!(every_way_out_tests_the_caller.no_signer.is_none());
    assert!(!has_any_constraint(every_way_out_tests_the_caller, "owner"));
    let uh = find_ins(&sm, "unconditional_helper_still_binds");
    assert!(uh.no_signer.is_none());
    assert!(has_any_constraint(uh, "self.owner == msg_sender.key()"));

    let vy = r#"
owner: public(address)
admin: public(address)
guardian: public(address)
a: public(bool)
b: public(bool)

@external
def elif_three_roles(to: address):
    if self.a:
        assert msg.sender == self.owner
    elif self.b:
        assert msg.sender == self.admin
    else:
        assert msg.sender == self.guardian
    send(to, 1)

@external
def if_empty_else_raise(to: address):
    if msg.sender == self.owner:
        pass
    else:
        raise "no"
    send(to, 1)

@external
def inline_if_raise(to: address):
    if msg.sender != self.owner: raise "no"
    send(to, 1)
"#;
    let vp = vyper::parse_files(&[("contracts/ExtraVy.vy".into(), vy.into())], None);
    let vm = map::build(&vp);
    assert!(find_ins(&vm, "elif_three_roles").no_signer.is_none());
    assert!(!has_any_constraint(
        find_ins(&vm, "elif_three_roles"),
        "owner"
    ));
    let ier = find_ins(&vm, "if_empty_else_raise");
    assert!(ier.no_signer.is_none());
    assert!(has_any_constraint(ier, "self.owner == msg_sender.key()"));
    let iir = find_ins(&vm, "inline_if_raise");
    assert!(iir.no_signer.is_none());
    assert!(has_any_constraint(iir, "self.owner == msg_sender.key()"));

    let mv = r#"
module vault::extra_mv {
    use sui::tx_context::{Self, TxContext};
    use sui::transfer;

    public struct Vault has key {
        id: UID,
        owner: address,
        admin: address,
        open: bool,
        n: u64,
    }

    public entry fun reassigned_back_to_sender(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        let mut s = vault.owner;
        // reassign back to sender
        s = tx_context::sender(ctx);
        /* block comment */
        assert!(s == vault.owner, 1);
        transfer::public_transfer(vault, to);
    }

    public entry fun loop_check_is_conditional(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        loop {
            assert!(ctx.sender() == vault.owner, 1);
            break
        };
        transfer::public_transfer(vault, to);
    }

    public entry fun else_if_three_roles(vault: &mut Vault, to: address, ctx: &mut TxContext) {
        if (vault.open) {
            assert!(ctx.sender() == vault.owner, 1);
        } else if (vault.n > 0) {
            assert!(ctx.sender() == vault.admin, 2);
        } else {
            assert!(ctx.sender() == vault.owner, 3);
        };
        transfer::public_transfer(vault, to);
    }
}
"#;
    let mp = move_lang::parse_files(&[("sources/extra_mv.move".into(), mv.into())], None);
    let mm = map::build(&mp);
    let rbs = find_ins(&mm, "reassigned_back_to_sender");
    assert!(rbs.no_signer.is_none());
    assert!(has_any_constraint(rbs, "vault.owner"));
    assert!(
        find_ins(&mm, "loop_check_is_conditional")
            .no_signer
            .is_some()
    );
    assert!(find_ins(&mm, "else_if_three_roles").no_signer.is_none());

    let cw = r#"
use cosmwasm_std::{ensure, ensure_eq, entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub struct Config { pub owner: Addr, pub admin: Addr, pub open: bool }
pub const CONFIG: Item<Config> = Item::new("config");

pub enum ExecuteMsg {
    PropagatedTry { to: String },
    PropagatedUnwrap { to: String },
    IfElseEnsureEq { to: String },
    IfElseBail { to: String },
    MethodHelperUnknown { to: String },
}

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::PropagatedTry { to } => exec_try(deps, info, to),
        ExecuteMsg::PropagatedUnwrap { to } => exec_unwrap(deps, info, to),
        ExecuteMsg::IfElseEnsureEq { to } => exec_ensure_eq(deps, info, to),
        ExecuteMsg::IfElseBail { to } => exec_bail(deps, info, to),
        ExecuteMsg::MethodHelperUnknown { to } => exec_method_unknown(deps, info, to),
    }
}

fn chk(config: &Config, info: &MessageInfo) -> Result<(), ContractError> {
    ensure!(info.sender == config.owner, ContractError::Unauthorized {});
    Ok(())
}

fn exec_try(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    chk(&cfg, &info)?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn exec_unwrap(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    chk(&cfg, &info).unwrap();
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn exec_ensure_eq(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    if cfg.open {
        ensure_eq!(info.sender, cfg.owner, ContractError::Unauthorized {});
    } else {
        ensure_eq!(info.sender, cfg.owner, ContractError::Unauthorized {});
    }
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn exec_bail(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    if info.sender == cfg.owner {
    } else {
        bail!("unauth");
    }
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn exec_method_unknown(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    if !cfg.custom_auth(&info.sender) {
        return Err(ContractError::Unauthorized {});
    }
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let cp = cosmwasm::parse_files(&[("src/contract.rs".into(), cw.into())], None);
    let cm = map::build(&cp);
    assert!(find_ins(&cm, "propagated_try").no_signer.is_none());
    assert!(has_any_constraint(
        find_ins(&cm, "propagated_try"),
        "config.owner == info_sender.key()"
    ));
    assert!(find_ins(&cm, "propagated_unwrap").no_signer.is_none());
    assert!(has_any_constraint(
        find_ins(&cm, "propagated_unwrap"),
        "config.owner == info_sender.key()"
    ));
    assert!(find_ins(&cm, "if_else_ensure_eq").no_signer.is_none());
    assert!(has_any_constraint(
        find_ins(&cm, "if_else_ensure_eq"),
        "config.owner == info_sender.key()"
    ));
    assert!(find_ins(&cm, "if_else_bail").no_signer.is_none());
    assert!(has_any_constraint(
        find_ins(&cm, "if_else_bail"),
        "config.owner == info_sender.key()"
    ));
    assert!(find_ins(&cm, "method_helper_unknown").no_signer.is_none());
    assert!(ep_has_unknown_containing(
        &cp,
        "method_helper_unknown",
        "custom_auth"
    ));
}

#[test]
fn step4_cosmwasm_mutant_kills() {
    let cw = r#"
use cosmwasm_std::{ensure, entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub struct Config { pub owner: Addr, pub open: bool }
pub const CONFIG: Item<Config> = Item::new("config");

pub enum ExecuteMsg {
    AfterUnwrapDiscard { to: String },
    AfterEarlyReturnDiscard { to: String },
    AfterBlockTailDiscard { to: String },
    VoidHelperCalledBare { to: String },
    EarlyOkThenEnsure { to: String },
}

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::AfterUnwrapDiscard { to } => exec_after_unwrap(deps, info, to),
        ExecuteMsg::AfterEarlyReturnDiscard { to } => exec_after_return(deps, info, to),
        ExecuteMsg::AfterBlockTailDiscard { to } => exec_after_block(deps, info, to),
        ExecuteMsg::VoidHelperCalledBare { to } => exec_void_helper(deps, info, to),
        ExecuteMsg::EarlyOkThenEnsure { to } => exec_early_ok(deps, info, to),
    }
}

fn chk(config: &Config, info: &MessageInfo) -> Result<(), ContractError> {
    ensure!(info.sender == config.owner, ContractError::Unauthorized {});
    Ok(())
}

fn void_chk(config: &Config, info: &MessageInfo) {
    assert!(info.sender == config.owner);
}

fn exec_after_unwrap(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage).unwrap();
    let _ = chk(&cfg, &info);
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn exec_after_return(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    if cfg.open {
        return Ok(Response::new());
    }
    let _ = chk(&cfg, &info);
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn exec_after_block(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = {
        let loaded = CONFIG.load(deps.storage)?;
        loaded
    };
    let _ = chk(&cfg, &info);
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn exec_void_helper(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    void_chk(&cfg, &info);
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn exec_early_ok(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    if cfg.open {
        return Ok(Response::new());
    }
    ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let prog = cosmwasm::parse_files(&[("src/contract.rs".into(), cw.into())], None);
    let m = map::build(&prog);

    assert!(find_ins(&m, "after_unwrap_discard").no_signer.is_some());
    assert!(
        find_ins(&m, "after_early_return_discard")
            .no_signer
            .is_some()
    );
    assert!(find_ins(&m, "after_block_tail_discard").no_signer.is_some());
    let vh = find_ins(&m, "void_helper_called_bare");
    assert!(vh.no_signer.is_none());
    assert!(has_any_constraint(vh, "config.owner == info_sender.key()"));
    assert!(find_ins(&m, "early_ok_then_ensure").no_signer.is_some());
}
