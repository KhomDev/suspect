use cosmwasm_schema::cw_serde;
use cosmwasm_std::{DepsMut, Env, MessageInfo, Response, StdError, SubMsg, WasmMsg, Binary, entry_point};

macro_rules! check_admin {
    ($info:expr, $cfg:expr) => {
        if $info.sender != $cfg.admin {
            return Err(StdError::generic_err("unauthorized"));
        }
    };
}

#[cw_serde]
pub enum ExecuteMsg {
    Forward { contract: String, payload: Binary },
}

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, StdError> {
    match msg {
        ExecuteMsg::Forward { contract, payload } => {
            let cfg = CONFIG.load(deps.storage)?;
            check_admin!(info, cfg);
            let sub = SubMsg::reply_on_error(
                WasmMsg::Execute {
                    contract_addr: contract,
                    msg: payload,
                    funds: vec![],
                },
                1,
            );
            Ok(Response::new().add_submessage(sub))
        }
    }
}
