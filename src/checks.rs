use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::span::Span;

pub const SELECTS_A_BRANCH: &str = "it only picks a branch; it rejects nothing by itself";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EnforcedAt {
    Attribute,
    Handler,
    Helper,
    CpiCallee,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Enforcement {
    Always,
    Sometimes { condition: String, span: Span },
    Unknown { reason: String },
}

impl Enforcement {
    pub fn is_always(&self) -> bool {
        matches!(self, Enforcement::Always)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CheckKind {
    Signer,
    Type,
    Owner,
    Address,
    HasOne,
    Seeds,
    Token,
    Init,
    KeyEq,
    KeyNeq,
    OneOf,
    Require,
    CpiCallee,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "side", rename_all = "kebab-case")]
pub enum Side {
    Key {
        account: String,
    },
    Field {
        account: String,
        path: String,
    },
    OwnerProgram {
        account: String,
    },
    Derived {
        text: String,
        accounts: BTreeSet<String>,
    },
    Value {
        text: String,
    },
}

impl Side {
    pub fn accounts(&self) -> BTreeSet<String> {
        match self {
            Side::Key { account }
            | Side::Field { account, .. }
            | Side::OwnerProgram { account } => BTreeSet::from([account.clone()]),
            Side::Derived { accounts, .. } => accounts.clone(),
            Side::Value { .. } => BTreeSet::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Statement {
    pub left: Side,
    pub equal: bool,
    pub right: Side,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Bond {
    pub accounts: (String, String),
    pub via: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Check {
    pub kind: CheckKind,
    pub text: String,
    pub span: Span,
    pub also_at: BTreeSet<Span>,
    pub at: EnforcedAt,
    pub enforcement: Enforcement,
    pub declared_on: Option<String>,
    pub only_with: Option<String>,
    pub accounts: BTreeSet<String>,
    pub identifies: BTreeSet<String>,
    pub identifies_in_some: BTreeSet<String>,
    pub compares_the_key_of: BTreeSet<String>,
    pub signer: Option<String>,
    pub bonds: Vec<Bond>,
    pub statement: Option<Statement>,
    pub one_of: Vec<Statement>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Unresolved {
    pub reason: String,
    pub span: Span,
    pub accounts: BTreeSet<String>,
    pub may_check_signer: bool,
}

pub(crate) const FORM_NOT_FOLLOWED: &str = "checked in a form this tool does not follow";

pub(crate) fn not_followed(check: &str) -> String {
    format!("{FORM_NOT_FOLLOWED}: `{check}`")
}

impl Unresolved {
    pub(crate) fn is_code_not_entered(&self) -> bool {
        !self.reason.starts_with(FORM_NOT_FOLLOWED)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PassedTo {
    pub account: String,
    pub callee: String,
    pub span: Span,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckReport {
    pub checks: Vec<Check>,
    pub unresolved: Vec<Unresolved>,
    pub passed_to: Vec<PassedTo>,
    pub examined: Vec<Span>,
    pub calls_with_only_read_only_accounts: usize,
}
