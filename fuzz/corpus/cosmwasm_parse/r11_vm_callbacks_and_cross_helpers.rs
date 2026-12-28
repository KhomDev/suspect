use cosmwasm_std::{entry_point, BankMsg, Coin, DepsMut, Env, Reply, Response, StdResult};
#[cfg_attr(not(feature = "library"), entry_point)]
pub fn reply(deps: DepsMut, env: Env, msg: Reply) -> StdResult<Response> {
    helper_a(deps, env, msg)
}
#[cfg_attr(not(feature = "library"), cosmwasm_std::entry_point)]
pub fn sudo(deps: DepsMut, env: Env, msg: SudoMsg) -> StdResult<Response> {
    match msg {
        SudoMsg::Sweep {} => Ok(Response::new().add_message(BankMsg::Send { to_address: "x".into(), amount: vec![Coin::new(1u128, "uatom")] })),
    }
}
#[cfg_attr(not(feature = "library"), entry_point)]
pub fn ibc_packet_receive(deps: DepsMut, env: Env, _msg: IbcPacketReceiveMsg) -> StdResult<Response> {
    helper_b(deps, env)
}
fn helper_a(deps: DepsMut, env: Env, _msg: Reply) -> StdResult<Response> { helper_b(deps, env) }
fn helper_b(deps: DepsMut, env: Env) -> StdResult<Response> { helper_a(deps, env, todo!()) }
