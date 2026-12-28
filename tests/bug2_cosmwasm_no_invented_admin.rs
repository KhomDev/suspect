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
fn unresolved_sender_comparison_emits_unknown_and_no_invented_state() {
    let src = r#"
use cosmwasm_std::{ensure, entry_point, BankMsg, DepsMut, Env, MessageInfo, Response};

pub enum ExecuteMsg {
    Drain { to: String },
}

#[entry_point]
pub fn execute(
    deps: DepsMut,
    env: Env,
    info: MessageInfo,
    msg: ExecuteMsg,
) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Drain { to } => execute_drain(deps, env, info, to),
    }
}

fn execute_drain(
    _deps: DepsMut,
    env: Env,
    info: MessageInfo,
    to: String,
) -> Result<Response, ContractError> {
    ensure!(info.sender == compute_boss(&env), ContractError::Unauthorized {});
    Ok(Response::new().add_message(BankMsg::Send {
        to_address: to,
        amount: vec![],
    }))
}
"#;

    let (prog, m, text) = map_contract("boss-check", src);
    assert!(
        !text.contains("state.admin"),
        "must not invent state.admin:\n{text}"
    );
    assert!(
        !text.contains("ContractState"),
        "must not invent Account<ContractState>:\n{text}"
    );
    let ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("drain"))
        .expect("drain instruction");
    assert!(
        !ix.accounts.iter().any(|a| a.name == "state"),
        "must not invent state account: {:?}",
        ix.accounts
    );
    let sender = ix
        .accounts
        .iter()
        .find(|a| a.name == "info_sender")
        .expect("info_sender signer");
    assert!(
        sender.bound_to.is_empty(),
        "unresolved comparison must bind nothing: {:?}",
        sender.bound_to
    );
    assert!(
        sender
            .guards
            .iter()
            .any(|g| g.detail.contains("compute_boss(&env)")),
        "must print comparison as written: {:?}",
        sender.guards
    );
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("drain"))
        .unwrap();
    assert!(
        !ep.unknowns.is_empty(),
        "must emit an Unknown for unresolved sender comparison"
    );
}

#[test]
fn destructured_config_admin_binds_real_config() {
    let src = r#"
use cosmwasm_std::{ensure, entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub struct Config {
    pub admin: Addr,
}

pub const CONFIG: Item<Config> = Item::new("config");

pub enum ExecuteMsg {
    Drain { to: String },
}

#[entry_point]
pub fn execute(
    deps: DepsMut,
    _env: Env,
    info: MessageInfo,
    msg: ExecuteMsg,
) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Drain { to } => execute_drain(deps, info, to),
    }
}

fn execute_drain(
    deps: DepsMut,
    info: MessageInfo,
    to: String,
) -> Result<Response, ContractError> {
    let Config { admin, .. } = CONFIG.load(deps.storage)?;
    ensure!(info.sender == admin, ContractError::Unauthorized {});
    Ok(Response::new().add_message(BankMsg::Send {
        to_address: to,
        amount: vec![],
    }))
}
"#;

    let (prog, m, text) = map_contract("destructured-cfg", src);
    assert!(
        !text.contains("state.admin"),
        "must not invent state.admin:\n{text}"
    );
    assert!(
        !text.contains("ContractState"),
        "must not invent ContractState:\n{text}"
    );
    assert!(
        text.contains("config.admin == info_sender.key()"),
        "must bind real config.admin:\n{text}"
    );
    let ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("drain"))
        .unwrap();
    let cfg = ix.accounts.iter().find(|a| a.name == "config").unwrap();
    assert!(
        cfg.bound_to.iter().any(|b| b.account == "info_sender"),
        "config must be bound to info_sender: {:?}",
        cfg.bound_to
    );
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("drain"))
        .unwrap();
    assert!(
        ep.unknowns.is_empty(),
        "resolved destructured config should have no Unknown: {:?}",
        ep.unknowns
    );
}

#[test]
fn nested_destructured_config_from_clone_binds_real_path() {
    let src = r#"
use cosmwasm_std::{ensure, entry_point, Addr, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub struct ConfigExtension {
    pub admin: Addr,
}

pub struct MinterConfig {
    pub extension: ConfigExtension,
}

pub const CONFIG: Item<MinterConfig> = Item::new("config");

pub enum ExecuteMsg {
    SetWhitelist { wl: String },
}

#[entry_point]
pub fn execute(
    deps: DepsMut,
    _env: Env,
    info: MessageInfo,
    msg: ExecuteMsg,
) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::SetWhitelist { wl } => execute_set_whitelist(deps, info, wl),
    }
}

fn execute_set_whitelist(
    deps: DepsMut,
    info: MessageInfo,
    _wl: String,
) -> Result<Response, ContractError> {
    let mut config = CONFIG.load(deps.storage)?;
    let MinterConfig {
        extension: ConfigExtension { admin, .. },
        ..
    } = config.clone();
    ensure!(admin == info.sender, ContractError::Unauthorized {});
    CONFIG.save(deps.storage, &config)?;
    Ok(Response::new())
}
"#;

    let (prog, m, text) = map_contract("nested-cfg", src);
    assert!(
        !text.contains("state.admin"),
        "must not invent state.admin:\n{text}"
    );
    assert!(
        !text.contains("ContractState"),
        "must not invent ContractState:\n{text}"
    );
    assert!(
        text.contains("config.extension.admin == info_sender.key()"),
        "must bind real config.extension.admin:\n{text}"
    );
    let ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("set_whitelist"))
        .unwrap();
    let cfg = ix.accounts.iter().find(|a| a.name == "config").unwrap();
    assert!(
        cfg.bound_to.iter().any(|b| b.account == "info_sender"),
        "config must be bound to info_sender: {:?}",
        cfg.bound_to
    );
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("set_whitelist"))
        .unwrap();
    assert!(
        ep.unknowns.is_empty(),
        "resolved nested destructured config should have no Unknown: {:?}",
        ep.unknowns
    );
}

#[test]
fn destructured_settings_treasury_binds_real_field() {
    let src = r#"
use cosmwasm_std::{ensure, entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub struct Settings {
    pub treasury: Addr,
}

pub const SETTINGS: Item<Settings> = Item::new("settings");

pub enum ExecuteMsg {
    Sweep { to: String },
}

#[entry_point]
pub fn execute(
    deps: DepsMut,
    _env: Env,
    info: MessageInfo,
    msg: ExecuteMsg,
) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Sweep { to } => execute_sweep(deps, info, to),
    }
}

fn execute_sweep(
    deps: DepsMut,
    info: MessageInfo,
    to: String,
) -> Result<Response, ContractError> {
    let Settings { treasury, .. } = SETTINGS.load(deps.storage)?;
    ensure!(info.sender == treasury, ContractError::Unauthorized {});
    Ok(Response::new().add_message(BankMsg::Send {
        to_address: to,
        amount: vec![],
    }))
}
"#;

    let (prog, m, text) = map_contract("settings-treasury", src);
    assert!(
        !text.contains("settings.admin") && !text.contains("state.admin"),
        "must not invent admin field:\n{text}"
    );
    assert!(
        !text.contains("ContractState"),
        "must not invent ContractState:\n{text}"
    );
    assert!(
        text.contains("settings.treasury == info_sender.key()"),
        "must bind settings.treasury:\n{text}"
    );
    let ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("sweep"))
        .unwrap();
    let settings = ix.accounts.iter().find(|a| a.name == "settings").unwrap();
    assert!(settings.bound_to.iter().any(|b| b.account == "info_sender"));
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("sweep"))
        .unwrap();
    assert!(ep.unknowns.is_empty());
}

#[test]
fn unresolved_helper_on_lhs_emits_unknown_and_no_state_admin() {
    let src = r#"
use cosmwasm_std::{ensure, entry_point, BankMsg, DepsMut, Env, MessageInfo, Response};

pub enum ExecuteMsg {
    Drain { to: String },
}

#[entry_point]
pub fn execute(
    deps: DepsMut,
    env: Env,
    info: MessageInfo,
    msg: ExecuteMsg,
) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Drain { to } => execute_drain(deps, env, info, to),
    }
}

fn execute_drain(
    _deps: DepsMut,
    env: Env,
    info: MessageInfo,
    to: String,
) -> Result<Response, ContractError> {
    ensure!(compute_boss(&env) == info.sender, ContractError::Unauthorized {});
    Ok(Response::new().add_message(BankMsg::Send {
        to_address: to,
        amount: vec![],
    }))
}
"#;

    let (prog, m, text) = map_contract("lhs-boss", src);
    assert!(
        !text.contains("state.admin"),
        "must not invent state.admin:\n{text}"
    );
    assert!(
        !text.contains("ContractState"),
        "must not invent ContractState:\n{text}"
    );
    let ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("drain"))
        .unwrap();
    let sender = ix
        .accounts
        .iter()
        .find(|a| a.name == "info_sender")
        .unwrap();
    assert!(sender.bound_to.is_empty());
    assert!(
        sender
            .guards
            .iter()
            .any(|g| g.detail.contains("compute_boss(&env) == info_sender")),
        "must preserve comparison as written: {:?}",
        sender.guards
    );
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("drain"))
        .unwrap();
    assert!(!ep.unknowns.is_empty());
}

#[test]
fn unresolved_local_var_if_neq_emits_unknown_and_no_state_admin() {
    let src = r#"
use cosmwasm_std::{entry_point, BankMsg, DepsMut, Env, MessageInfo, Response};

pub enum ExecuteMsg {
    Drain { to: String },
}

#[entry_point]
pub fn execute(
    deps: DepsMut,
    _env: Env,
    info: MessageInfo,
    msg: ExecuteMsg,
) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Drain { to } => execute_drain(deps, info, to),
    }
}

fn execute_drain(
    deps: DepsMut,
    info: MessageInfo,
    to: String,
) -> Result<Response, ContractError> {
    let boss = get_boss(deps.as_ref());
    if info.sender != boss {
        return Err(ContractError::Unauthorized {});
    }
    Ok(Response::new().add_message(BankMsg::Send {
        to_address: to,
        amount: vec![],
    }))
}
"#;

    let (prog, m, text) = map_contract("local-boss", src);
    assert!(
        !text.contains("state.admin"),
        "must not invent state.admin:\n{text}"
    );
    assert!(
        !text.contains("ContractState"),
        "must not invent ContractState:\n{text}"
    );
    let ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("drain"))
        .unwrap();
    assert!(!ix.accounts.iter().any(|a| a.name == "state"));
    let sender = ix
        .accounts
        .iter()
        .find(|a| a.name == "info_sender")
        .unwrap();
    assert!(sender.bound_to.is_empty());
    assert!(
        sender.guards.iter().any(|g| g.detail.contains("boss")),
        "must print comparison with boss: {:?}",
        sender.guards
    );
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("drain"))
        .unwrap();
    assert!(!ep.unknowns.is_empty());
}

#[test]
fn direct_item_addr_load_does_not_invent_admin_field() {
    let src = r#"
use cosmwasm_std::{ensure, entry_point, Addr, BankMsg, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub const OWNER: Item<Addr> = Item::new("owner");

pub enum ExecuteMsg {
    Drain { to: String },
}

#[entry_point]
pub fn execute(
    deps: DepsMut,
    _env: Env,
    info: MessageInfo,
    msg: ExecuteMsg,
) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Drain { to } => execute_drain(deps, info, to),
    }
}

fn execute_drain(
    deps: DepsMut,
    info: MessageInfo,
    to: String,
) -> Result<Response, ContractError> {
    let owner = OWNER.load(deps.storage)?;
    ensure!(info.sender == owner, ContractError::Unauthorized {});
    Ok(Response::new().add_message(BankMsg::Send {
        to_address: to,
        amount: vec![],
    }))
}
"#;

    let (prog, m, text) = map_contract("direct-owner-item", src);
    assert!(
        !text.contains(".admin"),
        "must not invent .admin field on Item<Addr>:\n{text}"
    );
    assert!(
        !text.contains("ContractState"),
        "must not invent ContractState:\n{text}"
    );
    assert!(
        text.contains("owner == info_sender.key()"),
        "must print owner == info_sender.key():\n{text}"
    );
    let ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("drain"))
        .unwrap();
    let owner = ix.accounts.iter().find(|a| a.name == "owner").unwrap();
    assert!(
        owner.bound_to.iter().any(|b| b.account == "info_sender"),
        "owner item must be bound to info_sender: {:?}",
        owner.bound_to
    );
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("drain"))
        .unwrap();
    assert!(ep.unknowns.is_empty());
}

#[test]
fn unresolved_local_field_access_does_not_invent_account() {
    let src = r#"
use cosmwasm_std::{ensure, entry_point, BankMsg, DepsMut, Env, MessageInfo, Response};

pub enum ExecuteMsg {
    Drain { to: String },
}

#[entry_point]
pub fn execute(
    deps: DepsMut,
    _env: Env,
    info: MessageInfo,
    msg: ExecuteMsg,
) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Drain { to } => execute_drain(deps, info, to),
    }
}

fn execute_drain(
    deps: DepsMut,
    info: MessageInfo,
    to: String,
) -> Result<Response, ContractError> {
    let boss = get_boss(deps.as_ref());
    ensure!(info.sender == boss.addr, ContractError::Unauthorized {});
    Ok(Response::new().add_message(BankMsg::Send {
        to_address: to,
        amount: vec![],
    }))
}
"#;

    let (prog, m, text) = map_contract("unresolved-field", src);
    assert!(
        !text.contains("state.admin"),
        "must not invent state.admin:\n{text}"
    );
    assert!(
        !text.contains("ContractState"),
        "must not invent ContractState:\n{text}"
    );
    let ix = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("drain"))
        .unwrap();
    assert!(
        !ix.accounts
            .iter()
            .any(|a| a.name == "boss" || a.name == "state"),
        "must not invent account for unresolved local struct: {:?}",
        ix.accounts
    );
    let sender = ix
        .accounts
        .iter()
        .find(|a| a.name == "info_sender")
        .unwrap();
    assert!(sender.bound_to.is_empty());
    assert!(
        sender.guards.iter().any(|g| g.detail.contains("boss.addr")),
        "must print comparison with boss.addr: {:?}",
        sender.guards
    );
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("drain"))
        .unwrap();
    assert!(!ep.unknowns.is_empty());
}
