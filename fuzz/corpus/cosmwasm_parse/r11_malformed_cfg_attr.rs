use cosmwasm_std::{entry_point, DepsMut, Env, MessageInfo, Response, StdResult};
#[cfg_attr(not(feature = "library", entry_point)]
pub fn broken_attr(deps: DepsMut) {}
#[cfg_attr(all(not(feature = "library"), feature = "x"), cosmwasm_std::entry_point)]
pub fn execute(deps: DepsMut, env: Env, info: MessageInfo, msg: ExecuteMsg) -> StdResult<Response> {
    Ok(Response::new())
}
#[cfg_attr(not(feature = "library"), )]
pub fn empty_rhs() {}
#[cfg_attr()]
pub fn empty_cfg() {}
