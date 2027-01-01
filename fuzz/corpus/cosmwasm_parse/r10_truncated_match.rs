use cosmwasm_std::{DepsMut, Env, MessageInfo, Response, StdError, entry_point};

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, StdError> {
    match msg {
        ExecuteMsg::Withdraw { amount,
            let cfg = CONFIG.load(deps.storage)?;
            CONFIG.save(deps.storage, &cfg
