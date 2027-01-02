#![cfg(feature = "experimental")]

use std::fs;
use std::path::Path;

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

fn cw_contract_with_imports_and_call(imports: &str, call: &str) -> String {
    format!(
        r#"
use cosmwasm_std::{{entry_point, BankMsg, DepsMut, Env, MessageInfo, Response}};
{imports}
pub enum ExecuteMsg {{ Drain {{ to: String }} }}
#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {{
    match msg {{ ExecuteMsg::Drain {{ to }} => execute_drain(deps, info, to) }}
}}
fn execute_drain(_deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {{
    {call}
    Ok(Response::new().add_message(BankMsg::Send {{ to_address: to, amount: vec![] }}))
}}
"#
    )
}

#[test]
fn cw_3a_self_import_does_not_loop() {
    let dir = tempfile::tempdir().unwrap();
    let src = cw_contract_with_imports_and_call("use config::config;", "config::check(&info)?;");
    write_files(
        dir.path(),
        &[
            ("Cargo.toml", &cargo_toml("self-imp")),
            ("src/lib.rs", "pub mod contract;"),
            ("src/contract.rs", &src),
        ],
    );
    let (prog, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    let m = map::build(&prog);
    let ins = find_ins(&m, "execute::drain");
    assert!(
        ins.no_signer.is_some(),
        "unresolved self-import must not invent a signer check"
    );
    let unknowns = all_unknowns(&prog);
    assert!(
        unknowns
            .iter()
            .any(|u| u.contains("config::check") || u.contains("config::config")),
        "expected Unknown naming config::check, got: {unknowns:?}"
    );
}

#[test]
fn cw_3a_circular_pair_import_does_not_loop() {
    let dir = tempfile::tempdir().unwrap();
    let src = cw_contract_with_imports_and_call(
        "use a::b;
use b::a;",
        "a::go(&info)?;",
    );
    write_files(
        dir.path(),
        &[
            ("Cargo.toml", &cargo_toml("pair-imp")),
            ("src/lib.rs", "pub mod contract;"),
            ("src/contract.rs", &src),
        ],
    );
    let (prog, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    let m = map::build(&prog);
    let ins = find_ins(&m, "execute::drain");
    assert!(
        ins.no_signer.is_some(),
        "unresolved cyclic import must not invent a signer check"
    );
    let unknowns = all_unknowns(&prog);
    assert!(
        unknowns
            .iter()
            .any(|u| u.contains("a::go") || u.contains("b::a")),
        "expected Unknown naming a::go, got: {unknowns:?}"
    );
}

#[test]
fn cw_3a_circular_triple_import_does_not_loop() {
    let dir = tempfile::tempdir().unwrap();
    let src = cw_contract_with_imports_and_call(
        "use a::b;
use b::c;
use c::a;",
        "a::go(&info)?;",
    );
    write_files(
        dir.path(),
        &[
            ("Cargo.toml", &cargo_toml("triple-imp")),
            ("src/lib.rs", "pub mod contract;"),
            ("src/contract.rs", &src),
        ],
    );
    let (prog, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    let m = map::build(&prog);
    let ins = find_ins(&m, "execute::drain");
    assert!(ins.no_signer.is_some());
    let unknowns = all_unknowns(&prog);
    assert!(
        unknowns
            .iter()
            .any(|u| u.contains("a::go") || u.contains("c::a")),
        "expected Unknown naming a::go, got: {unknowns:?}"
    );
}

#[test]
fn cw_3a_glob_import_with_cycle_does_not_loop() {
    let dir = tempfile::tempdir().unwrap();
    let src = cw_contract_with_imports_and_call(
        "use a::*;
use a::a;",
        "go(&info)?;",
    );
    write_files(
        dir.path(),
        &[
            ("Cargo.toml", &cargo_toml("glob-imp")),
            ("src/lib.rs", "pub mod contract;"),
            ("src/contract.rs", &src),
        ],
    );
    let (prog, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    let m = map::build(&prog);
    let ins = find_ins(&m, "execute::drain");
    assert!(ins.no_signer.is_some());
    let unknowns = all_unknowns(&prog);
    assert!(
        unknowns.iter().any(|u| u.contains("go")),
        "expected Unknown naming go, got: {unknowns:?}"
    );
}

#[test]
fn cw_3a_aliased_cycle_import_does_not_loop() {
    let dir = tempfile::tempdir().unwrap();
    let src = cw_contract_with_imports_and_call(
        "use c::x as b;
use b::y as c;",
        "b::check(&info)?;",
    );
    write_files(
        dir.path(),
        &[
            ("Cargo.toml", &cargo_toml("alias-cycle")),
            ("src/lib.rs", "pub mod contract;"),
            ("src/contract.rs", &src),
        ],
    );
    let (prog, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    let m = map::build(&prog);
    let ins = find_ins(&m, "execute::drain");
    assert!(ins.no_signer.is_some());
    let unknowns = all_unknowns(&prog);
    assert!(
        unknowns
            .iter()
            .any(|u| u.contains("b::check") || u.contains("c::a")),
        "expected Unknown naming b::check, got: {unknowns:?}"
    );
}

#[test]
fn cw_3a_deep_import_chain_hits_depth_limit() {
    let dir = tempfile::tempdir().unwrap();
    let mut imps = String::new();
    for i in 0..20 {
        imps.push_str(&format!("use m{}::m{};\n", i + 1, i));
    }
    let src = cw_contract_with_imports_and_call(&imps, "m0::check(&info)?;");
    write_files(
        dir.path(),
        &[
            ("Cargo.toml", &cargo_toml("deep-imp")),
            ("src/lib.rs", "pub mod contract;"),
            ("src/contract.rs", &src),
        ],
    );
    let (prog, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    let m = map::build(&prog);
    let ins = find_ins(&m, "execute::drain");
    assert!(ins.no_signer.is_some());
    let unknowns = all_unknowns(&prog);
    assert!(
        unknowns
            .iter()
            .any(|u| u.contains("depth") && (u.contains("m0::check") || u.contains("check"))),
        "expected depth-limit Unknown naming m0::check, got: {unknowns:?}"
    );
}

#[test]
fn cw_3a_valid_two_hop_reexport_resolves_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let contract_src = r#"
use cosmwasm_std::{entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;
use crate::inner as a;
use a as b;
pub struct Config { pub owner: Addr }
pub const CONFIG: Item<Config> = Item::new("config");
pub enum ExecuteMsg { Drain { to: String } }
#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg { ExecuteMsg::Drain { to } => execute_drain(deps, info, to) }
}
fn execute_drain(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    b::check_owner(&deps, &info)?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let inner_src = r#"
use cosmwasm_std::{ensure, DepsMut, MessageInfo};
use crate::contract::CONFIG;
pub fn check_owner(deps: &DepsMut, info: &MessageInfo) -> Result<(), ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    Ok(())
}
"#;
    write_files(
        dir.path(),
        &[
            ("Cargo.toml", &cargo_toml("two-hop")),
            (
                "src/lib.rs",
                "pub mod contract;
pub mod inner;",
            ),
            ("src/contract.rs", contract_src),
            ("src/inner.rs", inner_src),
        ],
    );
    let (prog, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    let m = map::build(&prog);
    let ins = find_ins(&m, "execute::drain");
    assert!(
        ins.no_signer.is_none(),
        "valid 2-hop re-export should resolve check_owner"
    );
}

#[test]
fn sol_3b_missing_external_import_does_not_pick_local_ownable() {
    let dir = tempfile::tempdir().unwrap();
    let vault_src = r#"
pragma solidity ^0.8.20;
import "@openzeppelin/contracts/access/Ownable.sol";
contract Vault is Ownable {
    function drain(address payable to) external onlyOwner {
        to.transfer(address(this).balance);
    }
}
"#;
    let local_ownable = r#"
pragma solidity ^0.8.20;
contract Ownable {
    address public owner;
    modifier onlyOwner() {
        require(msg.sender == owner, "not owner");
        _;
    }
}
"#;
    write_files(
        dir.path(),
        &[
            ("foundry.toml", "[profile.default]\nsrc = 'src'\n"),
            ("src/Vault.sol", vault_src),
            ("src/helpers/Ownable.sol", local_ownable),
        ],
    );
    let (prog, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    let m = map::build(&prog);
    let ins = find_ins(&m, "Vault::drain");
    assert!(
        ins.signers.is_empty() && ins.no_signer.is_none(),
        "an unread modifier is neither a caller check nor proof that there is none: Vault must NOT inherit owner check from unrelated src/helpers/Ownable.sol"
    );
    let unknowns = all_unknowns(&prog);
    assert!(
        unknowns
            .iter()
            .any(|u| u.contains("@openzeppelin/contracts/access/Ownable.sol")),
        "expected Unknown with import path @openzeppelin/contracts/access/Ownable.sol, got: {unknowns:?}"
    );
}

#[test]
fn cw_3b_missing_external_import_does_not_pick_same_crate_file() {
    let dir = tempfile::tempdir().unwrap();
    let contract_src = r#"
use cosmwasm_std::{entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;
use outside_pkg::check_owner;
pub struct Config { pub owner: Addr }
pub const CONFIG: Item<Config> = Item::new("config");
pub enum ExecuteMsg { Drain { to: String } }
#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg { ExecuteMsg::Drain { to } => execute_drain(deps, info, to) }
}
fn execute_drain(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    check_owner(&deps, &info)?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let other_src = r#"
use cosmwasm_std::{ensure, DepsMut, MessageInfo};
use crate::contract::CONFIG;
pub fn check_owner(deps: &DepsMut, info: &MessageInfo) -> Result<(), ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    Ok(())
}
"#;
    write_files(
        dir.path(),
        &[
            ("Cargo.toml", &cargo_toml("cw-ext-imp")),
            (
                "src/lib.rs",
                "pub mod contract;
pub mod other;",
            ),
            ("src/contract.rs", contract_src),
            ("src/other.rs", other_src),
        ],
    );
    let (prog, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    let m = map::build(&prog);
    let ins = find_ins(&m, "execute::drain");
    assert!(
        ins.no_signer.is_some(),
        "must NOT pick src/other.rs when check_owner is imported from outside_pkg; ins={:?}",
        ins
    );
    let unknowns = all_unknowns(&prog);
    assert!(
        unknowns
            .iter()
            .any(|u| u.contains("outside_pkg::check_owner")),
        "expected Unknown with import path outside_pkg::check_owner, got: {unknowns:?}"
    );
}

#[test]
fn sol_3b_missing_aliased_import_does_not_pick_local_contract() {
    let dir = tempfile::tempdir().unwrap();
    let vault_src = r#"
pragma solidity ^0.8.20;
import {Ownable as BaseOwn} from "@ext/Ownable.sol";
contract Vault is BaseOwn {
    function drain(address payable to) external onlyOwner {
        to.transfer(address(this).balance);
    }
}
"#;
    let local_base = r#"
pragma solidity ^0.8.20;
contract BaseOwn {
    address public owner;
    modifier onlyOwner() {
        require(msg.sender == owner, "not owner");
        _;
    }
}
"#;
    write_files(
        dir.path(),
        &[
            ("foundry.toml", "[profile.default]\nsrc = 'src'\n"),
            ("src/Vault.sol", vault_src),
            ("src/helpers/BaseOwn.sol", local_base),
        ],
    );
    let (prog, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    let m = map::build(&prog);
    let ins = find_ins(&m, "Vault::drain");
    assert!(
        ins.signers.is_empty() && ins.no_signer.is_none(),
        "an unread modifier is neither a caller check nor proof that there is none: must NOT fall back to local BaseOwn"
    );
    let unknowns = all_unknowns(&prog);
    assert!(
        unknowns.iter().any(|u| u.contains("@ext/Ownable.sol")),
        "expected Unknown naming @ext/Ownable.sol, got: {unknowns:?}"
    );
}

#[test]
fn sol_3b_missing_namespace_import_emits_unknown_with_path() {
    let dir = tempfile::tempdir().unwrap();
    let vault_src = r#"
pragma solidity ^0.8.20;
import * as OZ from "@ext/Ownable.sol";
contract Vault is OZ.Ownable {
    function drain(address payable to) external onlyOwner {
        to.transfer(address(this).balance);
    }
}
"#;
    let local_own = r#"
pragma solidity ^0.8.20;
contract Ownable {
    address public owner;
    modifier onlyOwner() {
        require(msg.sender == owner, "not owner");
        _;
    }
}
"#;
    write_files(
        dir.path(),
        &[
            ("foundry.toml", "[profile.default]\nsrc = 'src'\n"),
            ("src/Vault.sol", vault_src),
            ("src/helpers/Ownable.sol", local_own),
        ],
    );
    let (prog, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    let m = map::build(&prog);
    let ins = find_ins(&m, "Vault::drain");
    assert!(
        ins.signers.is_empty() && ins.no_signer.is_none(),
        "an unread modifier is neither a caller check nor proof that there is none: must NOT fall back to local Ownable"
    );
    let unknowns = all_unknowns(&prog);
    assert!(
        unknowns.iter().any(|u| u.contains("@ext/Ownable.sol")),
        "expected Unknown naming @ext/Ownable.sol, got: {unknowns:?}"
    );
}

#[test]
fn cw_3b_missing_grouped_aliased_import_does_not_pick_same_crate_file() {
    let dir = tempfile::tempdir().unwrap();
    let contract_src = r#"
use cosmwasm_std::{entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;
use outside_pkg::{foo, check_owner as chk};
pub struct Config { pub owner: Addr }
pub const CONFIG: Item<Config> = Item::new("config");
pub enum ExecuteMsg { Drain { to: String } }
#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg { ExecuteMsg::Drain { to } => execute_drain(deps, info, to) }
}
fn execute_drain(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    chk(&deps, &info)?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let other_src = r#"
use cosmwasm_std::{ensure, DepsMut, MessageInfo};
use crate::contract::CONFIG;
pub fn chk(deps: &DepsMut, info: &MessageInfo) -> Result<(), ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    Ok(())
}
"#;
    write_files(
        dir.path(),
        &[
            ("Cargo.toml", &cargo_toml("cw-grp-ext")),
            (
                "src/lib.rs",
                "pub mod contract;
pub mod other;",
            ),
            ("src/contract.rs", contract_src),
            ("src/other.rs", other_src),
        ],
    );
    let (prog, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    let m = map::build(&prog);
    let ins = find_ins(&m, "execute::drain");
    assert!(ins.no_signer.is_some(), "must NOT fall back to local chk");
    let unknowns = all_unknowns(&prog);
    assert!(
        unknowns
            .iter()
            .any(|u| u.contains("outside_pkg::check_owner")),
        "expected Unknown naming outside_pkg::check_owner, got: {unknowns:?}"
    );
}

#[test]
fn sol_and_cw_3b_local_without_shadowing_import_still_resolves() {
    let sol_dir = tempfile::tempdir().unwrap();
    let vault_src = r#"
pragma solidity ^0.8.20;
import "./LocalBase.sol";
contract Vault is LocalBase {
    function drain(address payable to) external onlyOwner {
        to.transfer(address(this).balance);
    }
}
"#;
    let local_base = r#"
pragma solidity ^0.8.20;
contract LocalBase {
    address public owner;
    modifier onlyOwner() {
        require(msg.sender == owner, "not owner");
        _;
    }
}
"#;
    write_files(
        sol_dir.path(),
        &[
            ("foundry.toml", "[profile.default]\nsrc = 'src'\n"),
            ("src/Vault.sol", vault_src),
            ("src/LocalBase.sol", local_base),
        ],
    );
    let (sol_prog, _) = load_program(sol_dir.path(), FrameworkChoice::Auto).unwrap();
    let sol_m = map::build(&sol_prog);
    let sol_ins = find_ins(&sol_m, "Vault::drain");
    assert!(
        sol_ins.no_signer.is_none(),
        "local Solidity base without missing import should resolve"
    );

    let cw_dir = tempfile::tempdir().unwrap();
    let cw_contract = r#"
use cosmwasm_std::{entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;
use crate::other::check_owner;
pub struct Config { pub owner: Addr }
pub const CONFIG: Item<Config> = Item::new("config");
pub enum ExecuteMsg { Drain { to: String } }
#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg { ExecuteMsg::Drain { to } => execute_drain(deps, info, to) }
}
fn execute_drain(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    check_owner(&deps, &info)?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let cw_other = r#"
use cosmwasm_std::{ensure, DepsMut, MessageInfo};
use crate::contract::CONFIG;
pub fn check_owner(deps: &DepsMut, info: &MessageInfo) -> Result<(), ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    Ok(())
}
"#;
    write_files(
        cw_dir.path(),
        &[
            ("Cargo.toml", &cargo_toml("cw-local-ok")),
            (
                "src/lib.rs",
                "pub mod contract;
pub mod other;",
            ),
            ("src/contract.rs", cw_contract),
            ("src/other.rs", cw_other),
        ],
    );
    let (cw_prog, _) = load_program(cw_dir.path(), FrameworkChoice::Auto).unwrap();
    let cw_m = map::build(&cw_prog);
    let cw_ins = find_ins(&cw_m, "execute::drain");
    assert!(
        cw_ins.no_signer.is_none(),
        "local CosmWasm import should resolve"
    );
}
