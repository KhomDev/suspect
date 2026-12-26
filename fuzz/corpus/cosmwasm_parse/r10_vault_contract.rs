use cosmwasm_std::{BankMsg, Coin, CosmosMsg, DepsMut, Env, MessageInfo, Response, StdError, ensure, entry_point};

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, StdError> {
    match msg {
        ExecuteMsg::SetAdmin { admin } => {
            let mut cfg = CONFIG.load(deps.storage)?;
            ensure!(info.sender == cfg.admin, StdError::generic_err("unauth"));
            cfg.admin = deps.api.addr_validate(&admin)?;
            CONFIG.save(deps.storage, &cfg)?;
            Ok(Response::new())
        }
        ExecuteMsg::Drain { to } => {
            let send = CosmosMsg::Bank(BankMsg::Send {
                to_address: to,
                amount: vec![Coin::new(100u128, "uatom")],
            });
            Ok(Response::new().add_message(send))
        }
    }
}
