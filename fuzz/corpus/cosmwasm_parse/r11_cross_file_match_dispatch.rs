#[cfg_attr(not(feature = "library"), entry_point)]
pub fn execute(deps: DepsMut, env: Env, info: MessageInfo, msg: ExecuteMsg) -> StdResult<Response> {
    match msg {
        ExecuteMsg::Withdraw { amount } => execute_withdraw(deps, env, info, amount),
        ExecuteMsg::Nested(inner) => match inner {
            Inner::A => execute_a(deps, info),
            _ => Err(StdError::generic_err("x")),
        },
        _ => {
            ensure_eq!(info.sender, "admin", StdError::generic_err("unauth"));
            Ok(Response::new())
        }
    }
}
