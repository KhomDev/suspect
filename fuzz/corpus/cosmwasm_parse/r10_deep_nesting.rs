use cosmwasm_std::{DepsMut, Env, MessageInfo, Response, StdError, ensure, entry_point};

type Deep = Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<Option<u128>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>;

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, StdError> {
    let cfg = CONFIG.load(deps.storage)?;
    ensure!(((((((((((((((((((((((((((((((((((((((((info.sender == cfg.admin)))))))))))))))))))))))))))))))))))))))), StdError::generic_err("unauth"));
    let mut count = 0u64;
    { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { { count += 1; } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } } }
    let _ = (deps, msg, count);
    Ok(Response::new())
}
