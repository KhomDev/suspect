//! CPI callee contracts (R5 E2): what the callee validates about the accounts it
//! is passed. The table is `data/cpi_contracts.json`, built and checked by
//! `eval/tools/cpi_contracts_build.py` from the callee sources at pinned
//! commits; each validation cites a file and line.
//!
//! The table states facts about the callee. A relation it says the callee
//! enforces is a *binding* in the map (`enforced in: cpi-callee`) and for the
//! generators, exactly as an attribute constraint would be.

use std::sync::OnceLock;

use serde::Deserialize;

use crate::ir::SinkKind;

const TABLE: &str = include_str!("../data/cpi_contracts.json");

#[derive(Debug, Deserialize)]
pub struct Table {
    pub contracts: Vec<Contract>,
}

#[derive(Debug, Deserialize)]
pub struct Contract {
    pub callee: String,
    #[serde(default)]
    pub also: Vec<String>,
    pub accounts: Vec<String>,
    pub validates: Vec<Validation>,
    #[serde(default)]
    pub does_not_validate: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct Validation {
    pub kind: String,
    pub between: Vec<String>,
    pub text: String,
    pub cite: Cite,
}

#[derive(Debug, Deserialize)]
pub struct Cite {
    pub source: String,
    pub file: String,
    pub line: u32,
}

pub fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| serde_json::from_str(TABLE).expect("data/cpi_contracts.json is valid"))
}

/// The contract for a recognised CPI sink, if the table has one. A token sink is
/// matched to `spl_token`; Token-2022 validates the same relations (its own
/// citations are in the table), so the binding is the same.
pub fn contract_for(kind: &SinkKind, target: &str) -> Option<&'static Contract> {
    let callee = match kind {
        SinkKind::TokenTransfer | SinkKind::TokenTransferChecked if target == "token-program" => {
            "spl_token::transfer"
        }
        SinkKind::SystemTransfer => "system::transfer",
        _ => return None,
    };
    table().contracts.iter().find(|c| c.callee == callee)
}

/// The contract's role name for an Anchor CPI struct field (`from` -> `source`).
pub fn role_of(contract: &Contract, field: &str) -> String {
    if contract.callee.starts_with("spl_token::") {
        match field {
            "from" => return "source".into(),
            "to" => return "destination".into(),
            _ => {}
        }
    }
    field.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_committed_table_parses_and_every_validation_is_cited() {
        let t = table();
        assert!(t.contracts.len() >= 20);
        for c in &t.contracts {
            assert!(!c.accounts.is_empty(), "{}", c.callee);
            for v in &c.validates {
                assert!(v.cite.line > 0 && !v.cite.file.is_empty(), "{}", c.callee);
                for r in &v.between {
                    assert!(
                        c.accounts.contains(r),
                        "{}: role {r} is not an account",
                        c.callee
                    );
                }
            }
        }
    }

    #[test]
    fn a_token_transfer_binds_authority_and_source() {
        let c = contract_for(&SinkKind::TokenTransfer, "token-program").unwrap();
        assert_eq!(c.callee, "spl_token::transfer");
        assert!(
            c.validates
                .iter()
                .any(|v| v.kind == "relation" && v.between == ["authority", "source"])
        );
        assert_eq!(role_of(c, "from"), "source");
        assert_eq!(role_of(c, "to"), "destination");
        assert_eq!(role_of(c, "authority"), "authority");
        assert!(contract_for(&SinkKind::TokenTransfer, "other-program").is_none());
        assert!(contract_for(&SinkKind::Invoke, "token-program").is_none());
    }

    #[test]
    fn a_system_transfer_has_no_relation_to_the_caller() {
        let c = contract_for(&SinkKind::SystemTransfer, "system-program").unwrap();
        assert!(c.validates.iter().all(|v| v.kind != "relation"));
        assert!(!c.does_not_validate.is_empty());
    }
}
