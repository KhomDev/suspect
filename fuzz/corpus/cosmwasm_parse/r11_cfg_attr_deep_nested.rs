#[cfg_attr(a, cfg_attr(b, cfg_attr(c, cosmwasm_std::entry_point)))]
pub fn instantiate(deps: DepsMut, env: Env, info: MessageInfo, msg: InstantiateMsg) -> StdResult<Response> {
    _instantiate(deps, env, info, msg)
}
#[cfg_attr(not(feature = "library"), ::entry_point)]
pub fn weird_path() {}
#[cfg_attr(not(feature = "library"), a::b::c::entry_point)]
pub fn deep_path() {}
