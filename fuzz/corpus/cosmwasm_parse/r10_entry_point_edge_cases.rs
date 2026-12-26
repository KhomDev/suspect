use cosmwasm_std::{Deps, DepsMut, Env, MessageInfo, Reply, Response, StdError, StdResult, Binary};

#[cosmwasm_std::entry_point]
pub fn sudo(deps: DepsMut, _env: Env, msg: SudoMsg) -> Result<Response, StdError> {
    let mut cfg = CONFIG.load(deps.storage)?;
    cfg.paused = msg.paused;
    CONFIG.save(deps.storage, &cfg)?;
    Ok(Response::new())
}

#[cfg_attr(not(feature = "library"), cosmwasm_std::entry_point)]
pub fn migrate(deps: DepsMut, _env: Env, _msg: MigrateMsg) -> Result<Response, StdError> {
    let cfg = CONFIG.load(deps.storage)?;
    Ok(Response::new().add_attribute("admin", cfg.admin))
}

#[cfg_attr(not(feature = "library"), entry_point)]
pub fn reply(_deps: DepsMut, _env: Env, _msg: Reply) -> Result<Response, StdError> {
    Ok(Response::new())
}

#[entry_point]
pub fn query(_deps: Deps, _env: Env, _msg: QueryMsg) -> StdResult<Binary> {
    Ok(Binary::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dummy_test() {
        let _ = 1 + 1;
    }
}
