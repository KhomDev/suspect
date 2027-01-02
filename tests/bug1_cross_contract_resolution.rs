#![cfg(feature = "experimental")]

use std::fs;
use std::path::Path;

use suspect::frontend::{anchor, cosmwasm, foundry, move_lang, native, vyper};
use suspect::ir::Framework;
use suspect::map;
use suspect::scan::{FrameworkChoice, load_program};

fn write_files(root: &Path, files: &[(&str, &str)]) {
    for (rel, content) in files {
        let full = root.join(rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(full, content).unwrap();
    }
}

fn find_ins<'a>(m: &'a map::Map, name: &str) -> &'a map::InstructionMap {
    m.instructions
        .iter()
        .find(|i| i.name == name)
        .unwrap_or_else(|| {
            panic!(
                "missing instruction {name}; found: {:?}",
                m.instructions.iter().map(|i| &i.name).collect::<Vec<_>>()
            )
        })
}

fn all_unknowns(prog: &suspect::ir::Program) -> Vec<String> {
    prog.all_unknowns().map(|u| u.reason.clone()).collect()
}

fn cargo_toml(pkg: &str) -> String {
    format!(
        "[package]\nname = \"{pkg}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\ncosmwasm-std = \"1.5\"\n"
    )
}

#[test]
fn cosmwasm_two_contracts_no_cross_contract_leak() {
    let dir = tempfile::tempdir().unwrap();
    let safe_src = r#"
use cosmwasm_std::{ensure, entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;
pub struct Config { pub owner: Addr, pub admin: Addr, pub is_open: bool }
pub const CONFIG: Item<Config> = Item::new("config");
pub enum ExecuteMsg { Drain { to: String } }
#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg { ExecuteMsg::Drain { to } => execute_drain(deps, info, to) }
}
fn execute_drain(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let open_src = r#"
use cosmwasm_std::{entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;
pub struct Config { pub owner: Addr, pub admin: Addr, pub is_open: bool }
pub const CONFIG: Item<Config> = Item::new("config");
pub enum ExecuteMsg { Drain { to: String } }
#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg { ExecuteMsg::Drain { to } => execute_drain(deps, info, to) }
}
fn execute_drain(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let _cfg = CONFIG.load(deps.storage)?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    write_files(
        dir.path(),
        &[
            ("contracts/aaa-safe/Cargo.toml", &cargo_toml("aaa-safe")),
            ("contracts/aaa-safe/src/lib.rs", "pub mod contract;\n"),
            ("contracts/aaa-safe/src/contract.rs", safe_src),
            ("contracts/zzz-open/Cargo.toml", &cargo_toml("zzz-open")),
            ("contracts/zzz-open/src/lib.rs", "pub mod contract;\n"),
            ("contracts/zzz-open/src/contract.rs", open_src),
        ],
    );
    let (prog, _) = load_program(dir.path(), FrameworkChoice::Cosmwasm).unwrap();
    let m = map::build(&prog);

    let safe = find_ins(&m, "aaa-safe::execute::drain");
    assert!(
        safe.no_signer.is_none(),
        "aaa-safe should have signer check"
    );
    assert!(
        safe.span.file.starts_with("contracts/aaa-safe/"),
        "aaa-safe span wrong: {}",
        safe.span.file
    );

    let open = find_ins(&m, "zzz-open::execute::drain");
    assert!(
        open.no_signer.is_some(),
        "zzz-open has no check and must report no signer; accounts: {:?}",
        open.accounts
    );
    assert!(
        open.span.file.starts_with("contracts/zzz-open/"),
        "zzz-open span leaked from another crate: {}",
        open.span.file
    );
}

#[test]
fn cosmwasm_storage_item_collision_across_crates() {
    let safe_src = r#"
use cosmwasm_std::{ensure, entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;
pub struct Config { pub owner: Addr }
pub const CONFIG: Item<Config> = Item::new("config");
pub enum ExecuteMsg { Drain { to: String } }
#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg { ExecuteMsg::Drain { to } => execute_drain(deps, info, to) }
}
fn execute_drain(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let open_src = r#"
use cosmwasm_std::{entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;
pub struct Settings { pub owner: Addr }
pub const CONFIG: Item<Settings> = Item::new("config");
pub enum ExecuteMsg { Drain { to: String } }
#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg { ExecuteMsg::Drain { to } => execute_drain(deps, info, to) }
}
fn execute_drain(deps: DepsMut, _info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let _cfg = CONFIG.load(deps.storage)?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let prog = cosmwasm::parse_files(
        &[
            ("contracts/aaa-safe/src/contract.rs".into(), safe_src.into()),
            ("contracts/zzz-open/src/contract.rs".into(), open_src.into()),
        ],
        Some("cosmwasm".into()),
    );
    let m = map::build(&prog);
    let safe = find_ins(&m, "aaa-safe::execute::drain");
    let safe_cfg = safe.accounts.iter().find(|a| a.name == "config").unwrap();
    assert_eq!(safe_cfg.kind, "Account<Config>");

    let open = find_ins(&m, "zzz-open::execute::drain");
    let open_cfg = open.accounts.iter().find(|a| a.name == "config").unwrap();
    assert_eq!(open_cfg.kind, "Account<Settings>");
}

#[test]
fn cosmwasm_same_crate_submodule_helper_resolution() {
    let alpha_helper = r#"
use cosmwasm_std::{ensure, Addr, Deps, MessageInfo};
use cw_storage_plus::Item;
pub struct AlphaCfg { pub owner: Addr }
pub const ALPHA_CFG: Item<AlphaCfg> = Item::new("a");
pub fn check_access(deps: Deps, info: &MessageInfo) -> Result<(), ContractError> {
    let cfg = ALPHA_CFG.load(deps.storage)?;
    ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    Ok(())
}
"#;
    let alpha_contract = r#"
use cosmwasm_std::{entry_point, BankMsg, DepsMut, Env, MessageInfo, Response};
use crate::helpers::check_access;
pub enum ExecuteMsg { Sweep { to: String } }
#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg { ExecuteMsg::Sweep { to } => {
        check_access(deps.as_ref(), &info)?;
        Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
    }}
}
"#;
    let beta_helper = r#"
use cosmwasm_std::{Deps, MessageInfo};
pub fn check_access(_deps: Deps, _info: &MessageInfo) -> Result<(), ContractError> {
    Ok(())
}
"#;
    let beta_contract = r#"
use cosmwasm_std::{entry_point, BankMsg, DepsMut, Env, MessageInfo, Response};
use crate::helpers::check_access;
pub enum ExecuteMsg { Sweep { to: String } }
#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg { ExecuteMsg::Sweep { to } => {
        check_access(deps.as_ref(), &info)?;
        Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
    }}
}
"#;
    let prog = cosmwasm::parse_files(
        &[
            ("contracts/alpha/src/helpers.rs".into(), alpha_helper.into()),
            (
                "contracts/alpha/src/contract.rs".into(),
                alpha_contract.into(),
            ),
            ("contracts/beta/src/helpers.rs".into(), beta_helper.into()),
            (
                "contracts/beta/src/contract.rs".into(),
                beta_contract.into(),
            ),
        ],
        Some("cosmwasm".into()),
    );
    let m = map::build(&prog);
    let alpha = find_ins(&m, "alpha::execute::sweep");
    assert!(alpha.no_signer.is_none());
    let beta = find_ins(&m, "beta::execute::sweep");
    assert!(
        beta.no_signer.is_some(),
        "beta::helpers::check_access is a no-op and must not inherit alpha's check"
    );
}

#[test]
fn cosmwasm_explicit_use_path_across_crates() {
    let lib_a = r#"
use cosmwasm_std::{ensure, Addr, Deps, MessageInfo};
use cw_storage_plus::Item;
pub struct AConfig { pub owner: Addr }
pub const A_CFG: Item<AConfig> = Item::new("a");
pub fn verify_caller(deps: Deps, info: &MessageInfo) -> Result<(), ContractError> {
    let cfg = A_CFG.load(deps.storage)?;
    ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    Ok(())
}
"#;
    let lib_b = r#"
use cosmwasm_std::{Deps, MessageInfo};
pub fn verify_caller(_deps: Deps, _info: &MessageInfo) -> Result<(), ContractError> {
    Ok(())
}
"#;
    let app_uses_b = r#"
use cosmwasm_std::{entry_point, BankMsg, DepsMut, Env, MessageInfo, Response};
use lib_b::verify_caller;
pub enum ExecuteMsg { Drain { to: String } }
#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg { ExecuteMsg::Drain { to } => {
        verify_caller(deps.as_ref(), &info)?;
        Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
    }}
}
"#;
    let prog = cosmwasm::parse_files(
        &[
            ("packages/lib-a/src/lib.rs".into(), lib_a.into()),
            ("packages/lib-b/src/lib.rs".into(), lib_b.into()),
            ("contracts/app/src/contract.rs".into(), app_uses_b.into()),
        ],
        Some("cosmwasm".into()),
    );
    let m = map::build(&prog);
    let app = find_ins(&m, "execute::drain");
    assert!(
        app.no_signer.is_some(),
        "app imports lib_b::verify_caller (no-op), must not pick lib_a"
    );
}

#[test]
fn cosmwasm_ambiguous_cross_crate_helper_emits_unknown() {
    let lib_a = r#"
use cosmwasm_std::{ensure, Addr, Deps, MessageInfo};
use cw_storage_plus::Item;
pub struct AConfig { pub owner: Addr }
pub const A_CFG: Item<AConfig> = Item::new("a");
pub fn shared_guard(deps: Deps, info: &MessageInfo) -> Result<(), ContractError> {
    let cfg = A_CFG.load(deps.storage)?;
    ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    Ok(())
}
"#;
    let lib_b = r#"
use cosmwasm_std::{Deps, MessageInfo};
pub fn shared_guard(_deps: Deps, _info: &MessageInfo) -> Result<(), ContractError> {
    Ok(())
}
"#;
    let app = r#"
use cosmwasm_std::{entry_point, BankMsg, DepsMut, Env, MessageInfo, Response};
pub enum ExecuteMsg { Drain { to: String } }
#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg { ExecuteMsg::Drain { to } => {
        shared_guard(deps.as_ref(), &info)?;
        Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
    }}
}
"#;
    let prog = cosmwasm::parse_files(
        &[
            ("packages/lib-a/src/lib.rs".into(), lib_a.into()),
            ("packages/lib-b/src/lib.rs".into(), lib_b.into()),
            ("contracts/app/src/contract.rs".into(), app.into()),
        ],
        Some("cosmwasm".into()),
    );
    let m = map::build(&prog);
    let ins = find_ins(&m, "execute::drain");
    assert!(
        ins.no_signer.is_some(),
        "ambiguous cross-crate helper must not invent lib_a's check"
    );
    let unknowns = all_unknowns(&prog);
    assert!(
        unknowns.iter().any(|u| u.contains("shared_guard")),
        "expected Unknown naming shared_guard; got: {unknowns:?}"
    );
}

#[test]
fn solidity_duplicate_base_follows_relative_import() {
    let a_base = r#"
pragma solidity ^0.8.20;
contract Base {
    address public owner;
    modifier guarded() { require(msg.sender == owner); _; }
    function _chk() internal view { require(msg.sender == owner); }
}
"#;
    let z_base = r#"
pragma solidity ^0.8.20;
contract Base {
    address public owner;
    modifier guarded() { _; }
    function _chk() internal view { }
}
"#;
    let z_open = r#"
pragma solidity ^0.8.20;
import "./Base.sol";
contract Open is Base {
    uint n;
    function drain(address payable to) external guarded { n = 1; to.transfer(1); }
    function drain2(address payable to) external { _chk(); n = 1; to.transfer(1); }
}
"#;
    let prog = foundry::parse_files(
        &[
            ("src/a/Base.sol".into(), a_base.into()),
            ("src/z/Base.sol".into(), z_base.into()),
            ("src/z/Open.sol".into(), z_open.into()),
        ],
        Some("foundry".into()),
    );
    let m = map::build(&prog);
    let d1 = find_ins(&m, "Open::drain");
    let d2 = find_ins(&m, "Open::drain2");
    assert!(
        d1.no_signer.is_some(),
        "Open::drain uses src/z/Base.sol (no check) and must print no signer; accounts: {:?}",
        d1.accounts
    );
    assert!(
        d2.no_signer.is_some(),
        "Open::drain2 uses src/z/Base.sol (no check) and must print no signer; accounts: {:?}",
        d2.accounts
    );
}

#[test]
fn solidity_aliased_import_selects_correct_base() {
    let a_base = r#"
pragma solidity ^0.8.20;
contract Base {
    address public owner;
    modifier guarded() { require(msg.sender == owner); _; }
}
"#;
    let z_base = r#"
pragma solidity ^0.8.20;
contract Base {
    address public owner;
    modifier guarded() { _; }
}
"#;
    let child = r#"
pragma solidity ^0.8.20;
import {Base as SafeBase} from "../a/Base.sol";
import {Base as OpenBase} from "./Base.sol";
contract SafeChild is SafeBase {
    uint n;
    function act(address payable to) external guarded { n = 1; to.transfer(1); }
}
contract OpenChild is OpenBase {
    uint n;
    function act(address payable to) external guarded { n = 1; to.transfer(1); }
}
"#;
    let prog = foundry::parse_files(
        &[
            ("src/a/Base.sol".into(), a_base.into()),
            ("src/z/Base.sol".into(), z_base.into()),
            ("src/z/Child.sol".into(), child.into()),
        ],
        Some("foundry".into()),
    );
    let m = map::build(&prog);
    assert!(find_ins(&m, "SafeChild::act").no_signer.is_none());
    assert!(find_ins(&m, "OpenChild::act").no_signer.is_some());
}

#[test]
fn solidity_remapped_import_via_remappings_txt() {
    let dir = tempfile::tempdir().unwrap();
    let a_base = r#"
pragma solidity ^0.8.20;
contract Base {
    address public owner;
    modifier guarded() { require(msg.sender == owner); _; }
}
"#;
    let z_base = r#"
pragma solidity ^0.8.20;
contract Base {
    address public owner;
    modifier guarded() { _; }
}
"#;
    let open = r#"
pragma solidity ^0.8.20;
import "@open/Base.sol";
contract Open is Base {
    uint n;
    function drain(address payable to) external guarded { n = 1; to.transfer(1); }
}
"#;
    write_files(
        dir.path(),
        &[
            ("foundry.toml", "[profile.default]\nsrc = \"src\"\n"),
            ("remappings.txt", "@safe/=src/a/\n@open/=src/z/\n"),
            ("src/a/Base.sol", a_base),
            ("src/z/Base.sol", z_base),
            ("src/app/Open.sol", open),
        ],
    );
    let (prog, _) = load_program(dir.path(), FrameworkChoice::Solidity).unwrap();
    let m = map::build(&prog);
    let d = find_ins(&m, "Open::drain");
    assert!(
        d.no_signer.is_some(),
        "@open/Base.sol maps to src/z/Base.sol (no check); accounts: {:?}",
        d.accounts
    );
}

#[test]
fn solidity_ambiguous_base_without_import_emits_unknown() {
    let a_base = r#"
pragma solidity ^0.8.20;
contract Base {
    address public owner;
    modifier guarded() { require(msg.sender == owner); _; }
}
"#;
    let z_base = r#"
pragma solidity ^0.8.20;
contract Base {
    address public owner;
    modifier guarded() { _; }
}
"#;
    let child = r#"
pragma solidity ^0.8.20;
contract Child is Base {
    uint n;
    function drain(address payable to) external guarded { n = 1; to.transfer(1); }
}
"#;
    let prog = foundry::parse_files(
        &[
            ("src/a/Base.sol".into(), a_base.into()),
            ("src/z/Base.sol".into(), z_base.into()),
            ("src/other/Child.sol".into(), child.into()),
        ],
        Some("foundry".into()),
    );
    let m = map::build(&prog);
    let d = find_ins(&m, "Child::drain");
    assert!(
        d.signers.is_empty() && d.no_signer.is_none(),
        "an unread modifier is neither a caller check nor proof that there is none: ambiguous Base must not invent src/a/Base.sol check"
    );
    let unknowns = all_unknowns(&prog);
    assert!(
        unknowns.iter().any(|u| u.contains("Base")),
        "expected Unknown naming Base; got: {unknowns:?}"
    );
}

#[test]
fn anchor_duplicate_helper_across_programs_emits_unknown() {
    let p1 = r#"
use anchor_lang::prelude::*;
#[program]
pub mod prog_a {
    use super::*;
    pub fn act(ctx: Context<ActA>) -> Result<()> {
        check_it(&ctx.accounts.vault, &ctx.accounts.caller)?;
        Ok(())
    }
}
fn check_it(vault: &Account<Vault>, caller: &Signer) -> Result<()> {
    require_keys_eq!(vault.owner, caller.key());
    Ok(())
}
#[derive(Accounts)]
pub struct ActA<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub caller: Signer<'info>,
}
#[account]
pub struct Vault { pub owner: Pubkey }
"#;
    let p2 = r#"
use anchor_lang::prelude::*;
#[program]
pub mod prog_b {
    use super::*;
    pub fn act(ctx: Context<ActB>) -> Result<()> {
        check_it(&ctx.accounts.vault, &ctx.accounts.caller)?;
        Ok(())
    }
}
fn check_it(_vault: &Account<Vault>, _caller: &Signer) -> Result<()> {
    Ok(())
}
#[derive(Accounts)]
pub struct ActB<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub caller: Signer<'info>,
}
"#;
    let prog = anchor::parse_files(
        &[
            ("programs/a/src/lib.rs".into(), p1.into()),
            ("programs/b/src/lib.rs".into(), p2.into()),
        ],
        None,
    );
    let unknowns = all_unknowns(&prog);
    let m = map::build(&prog);
    let act_b = m
        .instructions
        .iter()
        .find(|i| i.span.file.contains("programs/b/"))
        .unwrap();
    let has_owner_guard = act_b.accounts.iter().any(|a| {
        a.guards.iter().any(|g| g.detail.contains("owner"))
            || a.constraints.iter().any(|c| c.detail.contains("owner"))
    });
    assert!(
        !has_owner_guard,
        "prog_b must not inherit prog_a's check_it guard; unknowns={unknowns:?}"
    );
}

#[test]
fn vyper_separate_contracts_no_cross_contract_leak() {
    let safe_vy = r#"
owner: public(address)
n: public(uint256)

@internal
def _check():
    assert msg.sender == self.owner

@external
def drain(to: address):
    self._check()
    self.n = 1
    send(to, 1)
"#;
    let open_vy = r#"
owner: public(address)
n: public(uint256)

@internal
def _check():
    pass

@external
def drain(to: address):
    self._check()
    self.n = 1
    send(to, 1)
"#;
    let prog = vyper::parse_files(
        &[
            ("contracts/a/Safe.vy".into(), safe_vy.into()),
            ("contracts/z/Open.vy".into(), open_vy.into()),
        ],
        Some("vyper".into()),
    );
    let m = map::build(&prog);
    let open = m
        .instructions
        .iter()
        .find(|i| i.span.file.contains("Open.vy"))
        .unwrap();
    assert!(
        open.no_signer.is_some(),
        "Open.vy must not inherit Safe.vy's _check"
    );
}

#[test]
fn move_duplicate_helper_across_modules_no_leak() {
    let safe_mv = r#"
module addr::safe {
    use sui::tx_context::{Self, TxContext};
    use sui::transfer;
    struct Vault has key { owner: address, n: u64 }
    fun check_caller(v: &Vault, ctx: &TxContext) {
        assert!(tx_context::sender(ctx) == v.owner, 0);
    }
    public entry fun drain(v: &mut Vault, to: address, ctx: &mut TxContext) {
        check_caller(v, ctx);
        v.n = 1;
        transfer::public_transfer(v, to);
    }
}
"#;
    let open_mv = r#"
module addr::open {
    use sui::tx_context::TxContext;
    use sui::transfer;
    struct Vault has key { owner: address, n: u64 }
    fun check_caller(_v: &Vault, _ctx: &TxContext) {
    }
    public entry fun drain(v: &mut Vault, to: address, ctx: &mut TxContext) {
        check_caller(v, ctx);
        v.n = 1;
        transfer::public_transfer(v, to);
    }
}
"#;
    let prog = move_lang::parse_files(
        &[
            ("sources/safe.move".into(), safe_mv.into()),
            ("sources/open.move".into(), open_mv.into()),
        ],
        Some("sui".into()),
    );
    let m = map::build(&prog);
    let safe = m
        .instructions
        .iter()
        .find(|i| i.span.file.contains("safe.move"))
        .unwrap();
    assert!(safe.no_signer.is_none());
    let open = m
        .instructions
        .iter()
        .find(|i| i.span.file.contains("open.move"))
        .unwrap();
    assert!(
        open.no_signer.is_some(),
        "open.move must not inherit safe.move's check_caller"
    );
}

#[test]
fn native_solana_duplicate_helper_across_programs_no_leak() {
    let safe_rs = r#"
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint,
    entrypoint::ProgramResult,
    program_error::ProgramError,
    pubkey::Pubkey,
};
entrypoint!(process_instruction);
pub fn process_instruction(_program_id: &Pubkey, accounts: &[AccountInfo], _data: &[u8]) -> ProgramResult {
    let mut iter = accounts.iter();
    let vault = next_account_info(&mut iter)?;
    let caller = next_account_info(&mut iter)?;
    check_caller(caller)?;
    **vault.try_borrow_mut_lamports()? -= 1;
    Ok(())
}
fn check_caller(caller: &AccountInfo) -> ProgramResult {
    if !caller.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    Ok(())
}
"#;
    let open_rs = r#"
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint,
    entrypoint::ProgramResult,
    pubkey::Pubkey,
};
entrypoint!(process_instruction);
pub fn process_instruction(_program_id: &Pubkey, accounts: &[AccountInfo], _data: &[u8]) -> ProgramResult {
    let mut iter = accounts.iter();
    let vault = next_account_info(&mut iter)?;
    let caller = next_account_info(&mut iter)?;
    check_caller(caller)?;
    **vault.try_borrow_mut_lamports()? -= 1;
    Ok(())
}
fn check_caller(_caller: &AccountInfo) -> ProgramResult {
    Ok(())
}
"#;
    let prog = native::parse_files(
        &[
            ("programs/a/src/lib.rs".into(), safe_rs.into()),
            ("programs/b/src/lib.rs".into(), open_rs.into()),
        ],
        Framework::Native,
        None,
    );
    let m = map::build(&prog);
    let open = m
        .instructions
        .iter()
        .find(|i| i.span.file.contains("programs/b/"))
        .unwrap();
    assert!(
        open.no_signer.is_some(),
        "programs/b must not inherit programs/a's check_caller"
    );
}
