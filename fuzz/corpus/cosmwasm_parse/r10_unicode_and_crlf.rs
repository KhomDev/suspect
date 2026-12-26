use cosmwasm_std::{DepsMut, Env, MessageInfo, Response, StdError, entry_point};

const TAG: &str = "café казна 🔐";

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, _info: MessageInfo, _msg: ExecuteMsg) -> Result<Response, StdError> {
	CONFIG.save(deps.storage, &TAG)?;
	Ok(Response::new())
}
