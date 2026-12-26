use cosmwasm_std::{
    BankMsg, Coin, CosmosMsg, DepsMut, Env, MessageInfo, Response, StdError, Uint128, ensure,
    entry_point,
};
use thiserror::Error;

use crate::msg::{ExecuteMsg, InstantiateMsg, MigrateMsg};
use crate::state::{BALANCES, CONFIG, Config};

#[derive(Error, Debug, PartialEq)]
pub enum ContractError {
    #[error("{0}")]
    Std(#[from] StdError),
    #[error("unauthorized")]
    Unauthorized {},
    #[error("fee too high")]
    FeeTooHigh {},
    #[error("insufficient balance")]
    InsufficientBalance {},
    #[error("empty deposit")]
    EmptyDeposit {},
}

#[entry_point]
pub fn instantiate(
    deps: DepsMut,
    _env: Env,
    info: MessageInfo,
    msg: InstantiateMsg,
) -> Result<Response, ContractError> {
    let fee_recipient = match msg.fee_recipient {
        Some(addr) => deps.api.addr_validate(&addr)?,
        None => info.sender.clone(),
    };
    let config = Config {
        admin: info.sender.clone(),
        fee_recipient,
        fee_bps: 0,
        denom: msg.denom,
    };
    CONFIG.save(deps.storage, &config)?;
    Ok(Response::new()
        .add_attribute("action", "instantiate")
        .add_attribute("admin", info.sender))
}

#[entry_point]
pub fn execute(
    deps: DepsMut,
    env: Env,
    info: MessageInfo,
    msg: ExecuteMsg,
) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Deposit {} => execute_deposit(deps, info),
        ExecuteMsg::SetFeeRecipient { recipient } => {
            execute_set_fee_recipient(deps, info, recipient)
        }
        ExecuteMsg::Withdraw { amount, recipient } => {
            execute_withdraw(deps, env, info, amount, recipient)
        }
        ExecuteMsg::SetFeeBps { bps } => execute_set_fee_bps(deps, info, bps),
    }
}

fn execute_deposit(deps: DepsMut, info: MessageInfo) -> Result<Response, ContractError> {
    let config = CONFIG.load(deps.storage)?;
    let received: u128 = info
        .funds
        .iter()
        .filter(|c| c.denom == config.denom)
        .map(|c| c.amount.u128())
        .sum();
    ensure!(received > 0, ContractError::EmptyDeposit {});

    let current = BALANCES
        .may_load(deps.storage, &info.sender)?
        .unwrap_or_default();
    let updated = current.checked_add(Uint128::new(received)).map_err(StdError::overflow)?;
    BALANCES.save(deps.storage, &info.sender, &updated)?;

    Ok(Response::new()
        .add_attribute("action", "deposit")
        .add_attribute("sender", info.sender)
        .add_attribute("amount", received.to_string()))
}

fn execute_set_fee_recipient(
    deps: DepsMut,
    info: MessageInfo,
    recipient: String,
) -> Result<Response, ContractError> {
    let mut config = CONFIG.load(deps.storage)?;
    ensure!(info.sender == config.admin, ContractError::Unauthorized {});
    let validated = deps.api.addr_validate(&recipient)?;
    config.fee_recipient = validated.clone();
    CONFIG.save(deps.storage, &config)?;

    Ok(Response::new()
        .add_attribute("action", "set_fee_recipient")
        .add_attribute("fee_recipient", validated))
}

fn execute_withdraw(
    deps: DepsMut,
    _env: Env,
    info: MessageInfo,
    amount: Uint128,
    recipient: String,
) -> Result<Response, ContractError> {
    let config = CONFIG.load(deps.storage)?;
    ensure!(info.sender == config.admin, ContractError::Unauthorized {});
    let to_address = deps.api.addr_validate(&recipient)?.into_string();
    let current = BALANCES
        .may_load(deps.storage, &info.sender)?
        .unwrap_or_default();
    ensure!(current >= amount, ContractError::InsufficientBalance {});
    let remaining = current.checked_sub(amount).map_err(StdError::overflow)?;
    BALANCES.save(deps.storage, &info.sender, &remaining)?;

    let send_msg = CosmosMsg::Bank(BankMsg::Send {
        to_address: to_address.clone(),
        amount: vec![Coin::new(amount.u128(), config.denom)],
    });

    Ok(Response::new()
        .add_message(send_msg)
        .add_attribute("action", "withdraw")
        .add_attribute("recipient", to_address)
        .add_attribute("amount", amount))
}

fn execute_set_fee_bps(
    deps: DepsMut,
    info: MessageInfo,
    bps: u64,
) -> Result<Response, ContractError> {
    let mut config = CONFIG.load(deps.storage)?;
    ensure!(info.sender == config.admin, ContractError::Unauthorized {});
    ensure!(bps <= 1_000, ContractError::FeeTooHigh {});
    config.fee_bps = bps;
    CONFIG.save(deps.storage, &config)?;

    Ok(Response::new()
        .add_attribute("action", "set_fee_bps")
        .add_attribute("bps", bps.to_string()))
}

#[entry_point]
pub fn migrate(
    deps: DepsMut,
    _env: Env,
    _msg: MigrateMsg,
) -> Result<Response, ContractError> {
    let config = CONFIG.load(deps.storage)?;
    Ok(Response::new()
        .add_attribute("action", "migrate")
        .add_attribute("admin", config.admin))
}
