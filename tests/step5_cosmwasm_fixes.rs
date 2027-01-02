#![cfg(feature = "experimental")]

use suspect::{frontend, map};

fn map_contract(name: &str, contract_rs: &str) -> (suspect::ir::Program, map::Map, String) {
    let files = vec![(
        format!("contracts/{name}/src/contract.rs"),
        contract_rs.to_string(),
    )];
    let program = frontend::cosmwasm::parse_files(&files, None);
    let m = map::build(&program);
    let text = map::text(&m);
    (program, m, text)
}

#[test]
fn cw3_propose_is_member_ok_or_is_signer_check() {
    let src = r#"
use cosmwasm_std::{entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub struct Config {
    pub group_addr: Cw4Contract,
}
pub const CONFIG: Item<Config> = Item::new("config");
pub enum ExecuteMsg { Propose { to: String } }

#[entry_point]
pub fn execute(deps: DepsMut, env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Propose { to } => execute_propose(deps, env, info, to),
    }
}

pub fn execute_propose(deps: DepsMut, _env: Env, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    let _vote_power = cfg
        .group_addr
        .is_member(&deps.querier, &info.sender, None)?
        .ok_or(ContractError::Unauthorized {})?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let (_prog, m, text) = map_contract("cw3-propose", src);
    let ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("propose"))
        .unwrap();
    assert!(
        ix.no_signer.is_none(),
        "is_member().ok_or()? must not flag no_signer:
{text}"
    );
    assert!(
        ix.accounts
            .iter()
            .any(|a| a.name == "info_sender" && a.signer),
        "expected info_sender signer:
{text}"
    );
}

#[test]
fn cw3_vote_is_voting_member_ok_or_is_signer_check() {
    let src = r#"
use cosmwasm_std::{entry_point, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub struct Config {
    pub group_addr: Cw4Contract,
}
pub const CONFIG: Item<Config> = Item::new("config");
pub enum ExecuteMsg { Vote { proposal_id: u64, to: String } }

#[entry_point]
pub fn execute(deps: DepsMut, env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Vote { proposal_id, to } => execute_vote(deps, env, info, proposal_id, to),
    }
}

pub fn execute_vote(deps: DepsMut, _env: Env, info: MessageInfo, proposal_id: u64, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    let _vote_power = cfg
        .group_addr
        .is_voting_member(&deps.querier, &info.sender, proposal_id)?
        .ok_or(ContractError::Unauthorized {})?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let (_prog, m, text) = map_contract("cw3-vote", src);
    let ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("vote"))
        .unwrap();
    assert!(
        ix.no_signer.is_none(),
        "is_voting_member().ok_or()? must not flag no_signer:
{text}"
    );
    assert!(
        ix.accounts
            .iter()
            .any(|a| a.name == "info_sender" && a.signer),
        "expected info_sender signer:
{text}"
    );
}

#[test]
fn cw4_stake_receive_wrapped_sender_in_enum_emits_unknown_not_no_signer() {
    let src = r#"
use cosmwasm_std::{entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub struct Config { pub denom: Denom }
pub const CONFIG: Item<Config> = Item::new("config");
pub enum ExecuteMsg { Receive(Cw20ReceiveMsg) }

#[entry_point]
pub fn execute(deps: DepsMut, env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Receive(wrapper) => execute_receive(deps, env, info, wrapper),
    }
}

pub fn execute_bond(deps: DepsMut, _env: Env, amount: Balance, sender: Addr) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    let _amt = match (&cfg.denom, &amount) {
        (Denom::Cw20(want), Balance::Cw20(have)) => {
            if want == have.address {
                Ok(have.amount)
            } else {
                Err(ContractError::InvalidDenom {})
            }
        }
        _ => Err(ContractError::InvalidDenom {}),
    }?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: sender.into(), amount: vec![] }))
}

pub fn execute_receive(deps: DepsMut, env: Env, info: MessageInfo, wrapper: Cw20ReceiveMsg) -> Result<Response, ContractError> {
    let balance = Balance::Cw20(Cw20CoinVerified {
        address: info.sender,
        amount: wrapper.amount,
    });
    execute_bond(deps, env, balance, wrapper.sender)
}
"#;
    let (prog, m, text) = map_contract("cw4-stake", src);
    let ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("receive"))
        .unwrap();
    assert!(
        ix.no_signer.is_none(),
        "wrapped sender passed to helper must emit Unknown, not no_signer:
{text}"
    );
    assert!(
        !ix.accounts
            .iter()
            .any(|a| a.name == "info_sender" && a.signer),
        "must not invent info_sender signer when sender flow is opaque:
{text}"
    );
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("receive"))
        .unwrap();
    assert!(
        !ep.unknowns.is_empty(),
        "must emit an Unknown when wrapped sender flows into helper"
    );
}

#[test]
fn sender_lookup_ok_or_else_is_signer_check() {
    let src = r#"
use cosmwasm_std::{entry_point, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Map;

pub const MEMBERS: Map<&Addr, u64> = Map::new("members");
pub enum ExecuteMsg { Act { to: String } }

#[entry_point]
pub fn execute(deps: DepsMut, env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Act { to } => execute_act(deps, env, info, to),
    }
}

fn execute_act(deps: DepsMut, _env: Env, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let _weight = MEMBERS
        .may_load(deps.storage, &info.sender)?
        .ok_or_else(|| ContractError::Unauthorized {})?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let (_prog, m, text) = map_contract("ok-or-else", src);
    let ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("act"))
        .unwrap();
    assert!(
        ix.no_signer.is_none(),
        "ok_or_else on sender lookup must not flag no_signer:
{text}"
    );
    assert!(
        ix.accounts
            .iter()
            .any(|a| a.name == "info_sender" && a.signer)
    );
}

#[test]
fn sender_lookup_if_let_some_and_match_none_err_are_signer_checks() {
    let src = r#"
use cosmwasm_std::{entry_point, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Map;

pub const MEMBERS: Map<&Addr, u64> = Map::new("members");
pub enum ExecuteMsg {
    ViaMatch { to: String },
    ViaIfLet { to: String },
    ViaLetElse { to: String },
}

#[entry_point]
pub fn execute(deps: DepsMut, env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::ViaMatch { to } => execute_via_match(deps, env, info, to),
        ExecuteMsg::ViaIfLet { to } => execute_via_if_let(deps, env, info, to),
        ExecuteMsg::ViaLetElse { to } => execute_via_let_else(deps, env, info, to),
    }
}

fn execute_via_match(deps: DepsMut, _env: Env, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let m = MEMBERS.may_load(deps.storage, &info.sender)?;
    let _w = match m {
        Some(w) => w,
        None => return Err(ContractError::Unauthorized {}),
    };
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn execute_via_if_let(deps: DepsMut, _env: Env, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    if let Some(_w) = MEMBERS.may_load(deps.storage, &info.sender)? {
        Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
    } else {
        return Err(ContractError::Unauthorized {});
    }
}

fn execute_via_let_else(deps: DepsMut, _env: Env, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let Some(_w) = MEMBERS.may_load(deps.storage, &info.sender)? else {
        return Err(ContractError::Unauthorized {});
    };
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let (_prog, m, text) = map_contract("match-if-let", src);
    for suffix in ["via_match", "via_if_let", "via_let_else"] {
        let ix = m
            .instructions
            .iter()
            .find(|i| i.name.ends_with(suffix))
            .unwrap();
        assert!(
            ix.no_signer.is_none(),
            "{suffix} must not flag no_signer:
{text}"
        );
        assert!(
            ix.accounts
                .iter()
                .any(|a| a.name == "info_sender" && a.signer),
            "{suffix} expected signer:
{text}"
        );
    }
}

#[test]
fn sender_lookup_unwrap_or_else_returning_err_is_signer_check() {
    let src = r#"
use cosmwasm_std::{entry_point, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub struct Config { pub group_addr: Cw4Contract }
pub const CONFIG: Item<Config> = Item::new("config");
pub enum ExecuteMsg { Act { to: String } }

#[entry_point]
pub fn execute(deps: DepsMut, env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Act { to } => execute_act(deps, env, info, to),
    }
}

fn execute_act(deps: DepsMut, _env: Env, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    let _w = cfg
        .group_addr
        .is_member(&deps.querier, &info.sender, None)?
        .map(Ok)
        .unwrap_or_else(|| Err(ContractError::Unauthorized {}))?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let (_prog, m, text) = map_contract("unwrap-or-else", src);
    let ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("act"))
        .unwrap();
    assert!(
        ix.no_signer.is_none(),
        "unwrap_or_else returning Err must not flag no_signer:
{text}"
    );
    assert!(
        ix.accounts
            .iter()
            .any(|a| a.name == "info_sender" && a.signer)
    );
}

#[test]
fn inline_struct_wrapping_sender_passed_to_helper_emits_unknown_not_no_signer() {
    let src = r#"
use cosmwasm_std::{entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};

pub struct CallerCtx { pub who: Addr, pub tag: u64 }
pub enum ExecuteMsg { Act { to: String } }

#[entry_point]
pub fn execute(deps: DepsMut, env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Act { to } => execute_act(deps, env, info, to),
    }
}

fn verify_ctx(_deps: &DepsMut, _ctx: CallerCtx) -> Result<(), ContractError> {
    Ok(())
}

fn execute_act(deps: DepsMut, _env: Env, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    verify_ctx(&deps, CallerCtx { who: info.sender, tag: 1 })?;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let (prog, m, text) = map_contract("inline-struct-wrap", src);
    let ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("act"))
        .unwrap();
    assert!(
        ix.no_signer.is_none(),
        "inline struct wrapping sender passed to helper must not flag no_signer:
{text}"
    );
    assert!(
        !ix.accounts
            .iter()
            .any(|a| a.name == "info_sender" && a.signer)
    );
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("act"))
        .unwrap();
    assert!(
        !ep.unknowns.is_empty(),
        "must emit Unknown for inline wrapped sender"
    );
}

#[test]
fn sender_only_logged_as_event_attribute_still_flags_no_signer() {
    let src = r#"
use cosmwasm_std::{entry_point, BankMsg, DepsMut, Env, MessageInfo, Response};

pub enum ExecuteMsg { Drain { to: String } }

#[entry_point]
pub fn execute(deps: DepsMut, env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Drain { to } => execute_drain(deps, env, info, to),
    }
}

fn execute_drain(_deps: DepsMut, _env: Env, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    Ok(Response::new()
        .add_message(BankMsg::Send { to_address: to, amount: vec![] })
        .add_attribute("action", "drain")
        .add_attribute("sender", info.sender))
}
"#;
    let (prog, m, text) = map_contract("logged-only", src);
    let ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("drain"))
        .unwrap();
    assert!(
        ix.no_signer.is_some(),
        "sender only logged in event attribute must still flag no_signer:
{text}"
    );
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("drain"))
        .unwrap();
    assert!(
        ep.unknowns.is_empty(),
        "logging sender must not emit Unknown: {:?}",
        ep.unknowns
    );
}

#[test]
fn param_named_config_is_not_bound_to_stored_config() {
    let src = r#"
use cosmwasm_std::{ensure, entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub struct Config { pub owner: Addr }
pub const CONFIG: Item<Config> = Item::new("config");
pub enum ExecuteMsg { Drain { to: String, config: Config } }

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Drain { to, config } => execute_drain(deps, info, to, config),
    }
}

fn execute_drain(_deps: DepsMut, info: MessageInfo, to: String, config: Config) -> Result<Response, ContractError> {
    ensure!(info.sender == config.owner, ContractError::Unauthorized {});
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let (prog, m, text) = map_contract("param-config", src);
    assert!(
        !text.contains("config.owner == info_sender.key()"),
        "caller-supplied config param must NOT be bound to stored CONFIG:
{text}"
    );
    let ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("drain"))
        .unwrap();
    assert!(
        !ix.accounts.iter().any(|a| a.name == "config"),
        "must not invent stored config account from parameter name:
{text}"
    );
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("drain"))
        .unwrap();
    assert!(
        !ep.unknowns.is_empty(),
        "must emit Unknown for caller-supplied config.owner"
    );
}

#[test]
fn shadowed_loaded_cfg_is_not_bound_to_stored_config() {
    let src = r#"
use cosmwasm_std::{ensure, entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub struct Config { pub owner: Addr }
pub const CONFIG: Item<Config> = Item::new("config");
pub enum ExecuteMsg { Drain { to: String } }

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Drain { to } => execute_drain(deps, info, to),
    }
}

fn execute_drain(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    let _ = cfg;
    let cfg = supplied(&info);
    ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let (prog, m, text) = map_contract("shadowed-cfg", src);
    assert!(
        !text.contains("config.owner == info_sender.key()"),
        "shadowed cfg must NOT stay bound to CONFIG:
{text}"
    );
    let ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("drain"))
        .unwrap();
    if let Some(cfg_acc) = ix.accounts.iter().find(|a| a.name == "config") {
        assert!(
            cfg_acc.bound_to.is_empty(),
            "shadowed cfg must not bind config: {:?}",
            cfg_acc.bound_to
        );
    }
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("drain"))
        .unwrap();
    assert!(
        !ep.unknowns.is_empty(),
        "must emit Unknown after cfg is shadowed"
    );
}

#[test]
fn let_mut_reassigned_cfg_is_not_bound_to_stored_config() {
    let src = r#"
use cosmwasm_std::{ensure, entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub struct Config { pub owner: Addr }
pub const CONFIG: Item<Config> = Item::new("config");
pub enum ExecuteMsg { Drain { to: String, other_cfg: Config } }

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Drain { to, other_cfg } => execute_drain(deps, info, to, other_cfg),
    }
}

fn execute_drain(deps: DepsMut, info: MessageInfo, to: String, other_cfg: Config) -> Result<Response, ContractError> {
    let mut cfg = CONFIG.load(deps.storage)?;
    cfg = other_cfg;
    ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let (prog, m, text) = map_contract("mut-reassign", src);
    assert!(
        !text.contains("config.owner == info_sender.key()"),
        "reassigned let mut cfg must NOT stay bound to CONFIG:
{text}"
    );
    let ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("drain"))
        .unwrap();
    if let Some(cfg_acc) = ix.accounts.iter().find(|a| a.name == "config") {
        assert!(
            cfg_acc.bound_to.is_empty(),
            "reassigned cfg must not bind config: {:?}",
            cfg_acc.bound_to
        );
    }
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("drain"))
        .unwrap();
    assert!(
        !ep.unknowns.is_empty(),
        "must emit Unknown after cfg is reassigned"
    );
}

#[test]
fn match_arm_reusing_cfg_name_is_not_bound_to_stored_config() {
    let src = r#"
use cosmwasm_std::{ensure, entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub struct Config { pub owner: Addr }
pub const CONFIG: Item<Config> = Item::new("config");
pub enum ExecuteMsg { Drain { to: String, maybe_cfg: Option<Config> } }

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Drain { to, maybe_cfg } => execute_drain(deps, info, to, maybe_cfg),
    }
}

fn execute_drain(deps: DepsMut, info: MessageInfo, to: String, maybe_cfg: Option<Config>) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    let _ = cfg;
    match maybe_cfg {
        Some(cfg) => {
            ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
        }
        None => {}
    }
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let (prog, m, text) = map_contract("match-arm-reuse", src);
    assert!(
        !text.contains("config.owner == info_sender.key()"),
        "match arm binding cfg must NOT inherit stored CONFIG:
{text}"
    );
    let ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("drain"))
        .unwrap();
    if let Some(cfg_acc) = ix.accounts.iter().find(|a| a.name == "config") {
        assert!(
            cfg_acc.bound_to.is_empty(),
            "match arm cfg must not bind config: {:?}",
            cfg_acc.bound_to
        );
    }
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("drain"))
        .unwrap();
    assert!(
        !ep.unknowns.is_empty(),
        "must emit Unknown for match arm cfg"
    );
}

#[test]
fn real_config_load_still_binds_stored_config() {
    let src = r#"
use cosmwasm_std::{ensure, entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub struct Config { pub owner: Addr }
pub const CONFIG: Item<Config> = Item::new("config");
pub enum ExecuteMsg { Drain { to: String } }

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Drain { to } => execute_drain(deps, info, to),
    }
}

fn execute_drain(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let (prog, m, text) = map_contract("real-load", src);
    assert!(
        text.contains("config.owner == info_sender.key()"),
        "real CONFIG.load must bind config.owner:
{text}"
    );
    let ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("drain"))
        .unwrap();
    let cfg_acc = ix.accounts.iter().find(|a| a.name == "config").unwrap();
    assert!(cfg_acc.bound_to.iter().any(|b| b.account == "info_sender"));
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("drain"))
        .unwrap();
    assert!(
        ep.unknowns.is_empty(),
        "real load should have no unknowns: {:?}",
        ep.unknowns
    );
}

#[test]
fn if_let_some_shadowing_cfg_is_not_bound_to_stored_config() {
    let src = r#"
use cosmwasm_std::{ensure, entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub struct Config { pub owner: Addr }
pub const CONFIG: Item<Config> = Item::new("config");
pub enum ExecuteMsg { Drain { to: String, incoming: Option<Config> } }

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Drain { to, incoming } => execute_drain(deps, info, to, incoming),
    }
}

fn execute_drain(deps: DepsMut, info: MessageInfo, to: String, incoming: Option<Config>) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    let _ = cfg;
    if let Some(cfg) = incoming {
        ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    }
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let (prog, _m, text) = map_contract("if-let-shadow", src);
    assert!(
        !text.contains("config.owner == info_sender.key()"),
        "if let Some(cfg) must NOT stay bound to CONFIG:
{text}"
    );
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("drain"))
        .unwrap();
    assert!(
        !ep.unknowns.is_empty(),
        "must emit Unknown for if-let shadowed cfg"
    );
}

#[test]
fn tuple_destructuring_shadowing_cfg_is_not_bound_to_stored_config() {
    let src = r#"
use cosmwasm_std::{ensure, entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub struct Config { pub owner: Addr }
pub const CONFIG: Item<Config> = Item::new("config");
pub enum ExecuteMsg { Drain { to: String } }

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Drain { to } => execute_drain(deps, info, to),
    }
}

fn execute_drain(deps: DepsMut, info: MessageInfo, to: String) -> Result<Response, ContractError> {
    let cfg = CONFIG.load(deps.storage)?;
    let _ = cfg;
    let (cfg, _) = parse_payload(&info);
    ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let (prog, _m, text) = map_contract("tuple-shadow", src);
    assert!(
        !text.contains("config.owner == info_sender.key()"),
        "tuple-shadowed cfg must NOT stay bound to CONFIG:
{text}"
    );
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("drain"))
        .unwrap();
    assert!(
        !ep.unknowns.is_empty(),
        "must emit Unknown for tuple-shadowed cfg"
    );
}

#[test]
fn check_before_reassignment_binds_while_field_mutation_invalidates() {
    let src = r#"
use cosmwasm_std::{ensure, entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub struct Config { pub owner: Addr }
pub const CONFIG: Item<Config> = Item::new("config");
pub enum ExecuteMsg {
    BeforeReassign { to: String, next_cfg: Config },
    FieldMutated { to: String, incoming_owner: Addr },
}

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::BeforeReassign { to, next_cfg } => execute_before(deps, info, to, next_cfg),
        ExecuteMsg::FieldMutated { to, incoming_owner } => execute_field_mut(deps, info, to, incoming_owner),
    }
}

fn execute_before(deps: DepsMut, info: MessageInfo, to: String, next_cfg: Config) -> Result<Response, ContractError> {
    let mut cfg = CONFIG.load(deps.storage)?;
    ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    cfg = next_cfg;
    let _ = cfg;
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}

fn execute_field_mut(deps: DepsMut, info: MessageInfo, to: String, incoming_owner: Addr) -> Result<Response, ContractError> {
    let mut cfg = CONFIG.load(deps.storage)?;
    cfg.owner = incoming_owner;
    ensure!(info.sender == cfg.owner, ContractError::Unauthorized {});
    Ok(Response::new().add_message(BankMsg::Send { to_address: to, amount: vec![] }))
}
"#;
    let (prog, m, text) = map_contract("before-vs-field-mut", src);
    let before_ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("before_reassign"))
        .unwrap();
    let before_cfg = before_ix
        .accounts
        .iter()
        .find(|a| a.name == "config")
        .unwrap();
    assert!(
        before_cfg
            .bound_to
            .iter()
            .any(|b| b.account == "info_sender"),
        "check before reassignment must still bind config:
{text}"
    );

    let mut_ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("field_mutated"))
        .unwrap();
    if let Some(mut_cfg) = mut_ix.accounts.iter().find(|a| a.name == "config") {
        assert!(
            mut_cfg.bound_to.is_empty(),
            "field mutation cfg.owner = ... must invalidate stored config binding:
{text}"
        );
    }
    let mut_ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("field_mutated"))
        .unwrap();
    assert!(
        !mut_ep.unknowns.is_empty(),
        "field mutation must emit Unknown"
    );
}
