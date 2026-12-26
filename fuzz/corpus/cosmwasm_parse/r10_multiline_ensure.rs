use cosmwasm_std::{DepsMut, Env, MessageInfo, Response, StdError, ensure, entry_point};

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, StdError> {
    match msg {
        ExecuteMsg::Update { val } => {
            let mut cfg = CONFIG.load(deps.storage)?;
            ensure!(
                /* authority guard */
                info.sender // caller
                    == cfg.admin,
                /* rejection */
                StdError::generic_err("unauthorized")
            );
            cfg.val = val;
            CONFIG.save(deps.storage, &cfg)?;
            Ok(Response::new())
        }
        ExecuteMsg::Reset {} => {
            let mut cfg = CONFIG.load(deps.storage)?;
            if info.sender != cfg.admin {
                return Err(StdError::generic_err("unauthorized"));
            }
            cfg.val = 0;
            CONFIG.save(deps.storage, &cfg)?;
            Ok(Response::new())
        }
    }
}
