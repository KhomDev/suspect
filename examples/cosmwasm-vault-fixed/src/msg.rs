use cosmwasm_schema::cw_serde;
use cosmwasm_std::Uint128;

#[cw_serde]
pub struct InstantiateMsg {
    pub fee_recipient: Option<String>,
    pub denom: String,
}

#[cw_serde]
pub enum ExecuteMsg {
    Deposit {},
    SetFeeRecipient { recipient: String },
    Withdraw { amount: Uint128, recipient: String },
    SetFeeBps { bps: u64 },
}

#[cw_serde]
pub struct MigrateMsg {}
