//! SX-A0: the language-neutral program IR.
//!
//! One model for Anchor, native/Pinocchio Rust and Solidity. It is serialisable
//! (`suspect scan --dump-ir`), round-trips through JSON byte-identically, and is
//! deterministic: every collection is a `Vec` in source order, never a hash map.
//!
//! `Unknown(reason)` marks every place resolution failed. It is never a guess:
//! coverage (§6.6) counts `Unknown` cells as "not examined".

use crate::span::Span;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Framework {
    Anchor,
    Native,
    Pinocchio,
    Solidity,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Program {
    pub framework: Framework,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crate_name: Option<String>,
    /// The `anchor-lang` version read from Cargo.toml/Cargo.lock, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor_version: Option<String>,
    /// The framework variant the code is written in: `anchor` (v1 syntax) or
    /// `anchor-v2` ("anchor-next": a reference context, lifetime-less account
    /// types, `.address()`), derived from the `anchor-lang` requirement in
    /// Cargo.toml (R3 B1). `None` when no Cargo.toml names the dependency.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub framework_variant: Option<String>,
    /// Repo-relative files examined, in sorted order.
    pub files: Vec<String>,
    /// In-scope source lines read, for hypotheses-per-kLOC.
    #[serde(default)]
    pub loc: usize,
    /// (path, contents) as read. Not serialised: `--dump-ir` is the IR, not a
    /// copy of the target's source.
    #[serde(skip)]
    pub sources: Vec<(String, String)>,
    pub entry_points: Vec<EntryPoint>,
    pub accounts_structs: Vec<AccountsStruct>,
    pub state_types: Vec<StateType>,
    pub unknowns: Vec<Unknown>,
}

impl Program {
    pub fn empty(framework: Framework) -> Self {
        Program {
            framework,
            crate_name: None,
            anchor_version: None,
            framework_variant: None,
            files: Vec::new(),
            loc: 0,
            sources: Vec::new(),
            entry_points: Vec::new(),
            accounts_structs: Vec::new(),
            state_types: Vec::new(),
            unknowns: Vec::new(),
        }
    }

    /// Every place resolution failed, across the program and its entry points.
    pub fn all_unknowns(&self) -> impl Iterator<Item = &Unknown> {
        self.unknowns
            .iter()
            .chain(self.entry_points.iter().flat_map(|e| e.unknowns.iter()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryPoint {
    /// The instruction or function name a reader sees.
    pub name: String,
    /// The Rust/Solidity function that implements it. Qualified with the
    /// module path when the handler was resolved through the call graph
    /// (`instructions::deposit::handler`).
    pub handler: String,
    /// Whether the handler body was located and walked. A cell is "examined"
    /// only when this is true (prompt review R1-5); an entry point whose body
    /// could not be resolved is "not examined", never silently clean.
    pub body_resolved: bool,
    pub span: Span,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accounts_type: Option<String>,
    pub params: Vec<Param>,
    pub accounts: Vec<AccountParam>,
    /// State written by this entry point, through helper calls.
    pub writes: Vec<StateRef>,
    /// State read by this entry point, through helper calls.
    pub reads: Vec<StateRef>,
    pub sinks: Vec<Sink>,
    pub arith: Vec<ArithSite>,
    pub guards: Vec<Guard>,
    pub uses_remaining_accounts: bool,
    /// Spans of every resolved function body reached from this instruction.
    /// Generators put these in `where` so a ground-truth span inside a handler
    /// can match the hypothesis (review D7 / Amendment 1).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub handler_spans: Vec<Span>,
    pub unknowns: Vec<Unknown>,
}

impl EntryPoint {
    pub fn has_sink(&self) -> bool {
        !self.sinks.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ParamKind {
    Numeric,
    Identity,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Param {
    pub name: String,
    pub ty: String,
    pub kind: ParamKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum AccountKind {
    Typed {
        ty: String,
    },
    Loader {
        ty: String,
    },
    InterfaceAccount {
        ty: String,
    },
    Interface {
        ty: String,
    },
    /// A token or mint account. `ty` is `TokenAccount`, `Mint` or
    /// `TokenInterface`; `owners` records the program(s) Anchor checks.
    TokenAccount {
        ty: String,
        owners: Vec<String>,
        interface: bool,
    },
    Program {
        program: Option<String>,
    },
    Signer,
    SystemAccount,
    UncheckedAccount,
    AccountInfo,
    Sysvar {
        ty: String,
    },
    Other {
        ty: String,
    },
}

impl AccountKind {
    /// Whether Anchor's deserialiser enforces owner + discriminator.
    pub fn auto_owner_and_discriminator(&self) -> bool {
        matches!(
            self,
            AccountKind::Typed { .. }
                | AccountKind::Loader { .. }
                | AccountKind::InterfaceAccount { .. }
                | AccountKind::TokenAccount { .. }
        )
    }

    /// Whether this account can hold the program's own state (so the
    /// generators may mine writes to it).
    pub fn can_hold_state(&self) -> bool {
        matches!(
            self,
            AccountKind::Typed { .. }
                | AccountKind::Loader { .. }
                | AccountKind::InterfaceAccount { .. }
        )
    }

    /// Whether the kind is a token program account rather than program state.
    pub fn is_token(&self) -> bool {
        matches!(self, AccountKind::TokenAccount { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountParam {
    pub name: String,
    pub kind: AccountKind,
    pub writable: bool,
    pub optional: bool,
    pub constraints: Vec<Constraint>,
    pub span: Span,
}

impl AccountParam {
    pub fn has(&self, pred: impl Fn(&Constraint) -> bool) -> bool {
        self.constraints.iter().any(pred)
    }

    pub fn is_signer(&self) -> bool {
        matches!(self.kind, AccountKind::Signer) || self.has(|c| matches!(c, Constraint::Signer))
    }

    /// The account data type name for a typed account, if any.
    pub fn state_type(&self) -> Option<&str> {
        match &self.kind {
            // A token/mint layout is not the program's state: mining writes to
            // it would manufacture co-update rules about an external layout.
            AccountKind::Typed { ty }
            | AccountKind::Loader { ty }
            | AccountKind::InterfaceAccount { ty }
            | AccountKind::Interface { ty } => Some(ty),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Constraint {
    Signer,
    Mut,
    HasOne {
        field: String,
    },
    Owner {
        expr: String,
    },
    Address {
        expr: String,
    },
    Seeds {
        seeds: Vec<String>,
        bump: Bump,
        /// The `bump = <expr>` text, when one was written. SX02 uses it to
        /// distinguish a caller-supplied bump from a stored canonical bump.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bump_expr: Option<String>,
    },
    Constraint {
        expr: String,
    },
    Init {
        mode: InitMode,
    },
    Close,
    Realloc {
        expr: String,
    },
    Token {
        namespace: String,
        key: String,
        value: String,
    },
    Other {
        name: String,
        value: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Bump {
    /// No bump constraint.
    None,
    /// `bump` with no value: Anchor uses the canonical bump.
    Canonical,
    /// `bump = expr`: a stored/derived bump that may not be canonical.
    Expr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InitMode {
    Init,
    InitIfNeeded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateRef {
    /// The account identifier as written (`vault`, `ctx.accounts.vault`).
    pub account: String,
    pub field: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SinkKind {
    TokenTransfer,
    TokenTransferChecked,
    SystemTransfer,
    Invoke,
    InvokeSigned,
    CallValue,
    Erc20Transfer,
    Other { name: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sink {
    pub kind: SinkKind,
    /// Program id expression or CPI target, as written.
    pub target: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authority_signer: Option<String>,
    pub uses_signer_seeds: bool,
    pub span: Span,
    /// Positional CPI accounts by callee role (`from`, `to`, `authority`), each
    /// resolved to a caller account name. Empty when the call form is not one
    /// the frontend models. Consumed with `data/cpi_contracts.json`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<SinkArg>,
}

/// One account passed to a CPI, by the callee's role name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SinkArg {
    pub role: String,
    pub account: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ArithKind {
    Div,
    /// A multiplication inside a division (`(a * b) / c`).
    MulDiv,
    /// A division whose truncated quotient is multiplied afterwards
    /// (`(a / b) * c`). The mirror of [`ArithKind::MulDiv`] and the shape SX07
    /// reports: the truncation happens before the scale, so the result is
    /// `floor(a / b) * c` rather than `floor(a * c / b)`.
    DivMul,
    Cast,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArithSite {
    pub kind: ArithKind,
    pub expr: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lhs: Option<String>,
    pub operands: Vec<String>,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GuardKind {
    Signer,
    OwnerEq,
    KeyEq,
    HasOne,
    Seeds,
    Require,
    Discriminator,
    /// `state.field = target.key()`: the body establishes the relation. It
    /// binds for this instruction, but it is not a check a sibling must copy.
    AssignBinding,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guard {
    pub kind: GuardKind,
    pub detail: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountsStruct {
    pub name: String,
    pub span: Span,
    pub fields: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateType {
    pub name: String,
    pub span: Span,
    pub fields: Vec<StateField>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateField {
    pub name: String,
    pub ty: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unknown {
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span: Option<Span>,
}

impl Unknown {
    pub fn new(reason: impl Into<String>) -> Self {
        Unknown {
            reason: reason.into(),
            span: None,
        }
    }

    pub fn at(reason: impl Into<String>, span: Span) -> Self {
        Unknown {
            reason: reason.into(),
            span: Some(span),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_program_round_trips() {
        let p = Program::empty(Framework::Anchor);
        let a = serde_json::to_string(&p).unwrap();
        let b = serde_json::to_string(&p).unwrap();
        assert_eq!(a, b);
        let back: Program = serde_json::from_str(&a).unwrap();
        assert_eq!(p, back);
    }

    #[test]
    fn typed_accounts_auto_enforce_owner() {
        assert!(AccountKind::Typed { ty: "Vault".into() }.auto_owner_and_discriminator());
        assert!(!AccountKind::UncheckedAccount.auto_owner_and_discriminator());
        assert!(!AccountKind::AccountInfo.auto_owner_and_discriminator());
    }

    fn ep_with_unknowns(reasons: &[&str]) -> EntryPoint {
        EntryPoint {
            name: "go".into(),
            handler: String::new(),
            body_resolved: true,
            span: Span::new("src/lib.rs", 1, 1),
            accounts_type: None,
            params: Vec::new(),
            accounts: Vec::new(),
            writes: Vec::new(),
            reads: Vec::new(),
            sinks: Vec::new(),
            arith: Vec::new(),
            guards: Vec::new(),
            uses_remaining_accounts: false,
            handler_spans: Vec::new(),
            unknowns: reasons.iter().map(|r| Unknown::new(*r)).collect(),
        }
    }

    #[test]
    fn all_unknowns_chains_program_and_entry_point_gaps() {
        let mut p = Program::empty(Framework::Anchor);
        assert_eq!(p.all_unknowns().count(), 0);
        p.unknowns.push(Unknown::new("program gap"));
        p.entry_points.push(ep_with_unknowns(&["entry gap"]));
        let reasons: Vec<&str> = p.all_unknowns().map(|u| u.reason.as_str()).collect();
        assert_eq!(reasons, vec!["program gap", "entry gap"]);
    }

    #[test]
    fn only_state_carrying_kinds_hold_program_state() {
        assert!(AccountKind::Typed { ty: "V".into() }.can_hold_state());
        assert!(AccountKind::Loader { ty: "V".into() }.can_hold_state());
        assert!(AccountKind::InterfaceAccount { ty: "V".into() }.can_hold_state());
        for kind in [
            AccountKind::Interface { ty: "V".into() },
            AccountKind::TokenAccount {
                ty: "TokenAccount".into(),
                owners: Vec::new(),
                interface: false,
            },
            AccountKind::Program { program: None },
            AccountKind::Signer,
            AccountKind::SystemAccount,
            AccountKind::UncheckedAccount,
            AccountKind::AccountInfo,
            AccountKind::Sysvar { ty: "Clock".into() },
            AccountKind::Other { ty: "X".into() },
        ] {
            assert!(!kind.can_hold_state(), "{kind:?}");
        }
    }
}
