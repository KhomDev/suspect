use cosmwasm_std::{DepsMut, Env, MessageInfo, Response, StdError, entry_point};

/* outer /* nested comment #[entry_point] pub fn fake() { ensure!(info.sender == cfg.admin, err); } */ end */
const FAKE: &str = r#"
#[entry_point]
pub fn spoof(deps: DepsMut, info: MessageInfo) {
    ensure!(info.sender == cfg.admin, Err);
}
"#;
const BYTES: &[u8] = b"CONFIG.save(deps.storage, &cfg)";

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, _info: MessageInfo, _msg: ExecuteMsg) -> Result<Response, StdError> {
    let mut cfg = CONFIG.load(deps.storage)?;
    cfg.nonce += 1;
    CONFIG.save(deps.storage, &cfg)?;
    Ok(Response::new().add_attribute("fake", FAKE))
}
