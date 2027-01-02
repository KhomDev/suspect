mod anchor;
#[cfg(feature = "experimental")]
mod legacy;
mod render;

use serde::{Deserialize, Serialize};

pub use crate::checks::{EnforcedAt, Enforcement};
use crate::ir::{AccountKind, Constraint, EntryPoint, Framework, Program};
#[cfg(feature = "experimental")]
use crate::relations;
use crate::run::{Input, Tool};
use crate::span::Span;
pub use render::{json, one_instruction, summary, text, unresolved};

pub const SCHEMA: &str = "suspect.map/v2";
const MAJORITY: usize = 2;

pub const DISAGREEMENT_NOTE: &str = "at least half of the instructions that take this state type as writable enforce this relation, and \
     the ones under `missing in` do not. This is a question to answer, not a finding.";

pub const MINORITY_NOTE: &str = "fewer than half of the instructions that take this state type as writable enforce this relation, so \
     it is more likely a rule of those instructions than a rule of the state.";

pub const NO_SIGNER_MOVES: &str = "this instruction moves tokens or lamports, and no account is \
     declared or checked as a signer";

pub const NO_SIGNER_CALLS: &str = "this instruction calls another program, which may move tokens \
     or lamports, and no account is declared or checked as a signer";

pub const SOMETIMES_SIGNER_MOVES: &str = "this instruction moves tokens or lamports, and no \
     account was found that has to sign every time";

pub const SOMETIMES_SIGNER_CALLS: &str = "this instruction calls another program, which may move \
     tokens or lamports, and no account was found that has to sign every time";

const REMAINING_ACCOUNTS: &str = "it reads `remaining_accounts`; those accounts are not declared, \
     so they are not listed here and neither are their checks";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConstraintFact {
    pub kind: String,
    pub detail: String,
    pub span: Span,
    pub enforced_at: EnforcedAt,
    pub enforcement: Enforcement,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuardFact {
    pub kind: String,
    pub detail: String,
    pub span: Span,
    pub enforced_at: EnforcedAt,
    pub enforcement: Enforcement,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also_at: Vec<Span>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Binding {
    pub account: String,
    pub via: String,
    pub span: Span,
    pub enforcement: Enforcement,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also_at: Vec<Span>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AccountStatus {
    Bound,
    Checked,
    Sometimes,
    TypeOnly,
    Unbound,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Gap {
    pub reason: String,
    pub span: Span,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accounts: Vec<String>,
    pub leaves_a_question: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Callee {
    pub callee: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Comparison {
    pub detail: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountMap {
    pub name: String,
    pub kind: String,
    pub writable: bool,
    pub signer: bool,
    pub optional: bool,
    pub span: Span,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by_type: Option<String>,
    pub constraints: Vec<ConstraintFact>,
    pub guards: Vec<GuardFact>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub compared: Vec<Comparison>,
    pub bound_to: Vec<Binding>,
    pub status: AccountStatus,
    pub unbound: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub examined: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unresolved: Vec<Gap>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passed_to: Vec<Callee>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RequiredSigner {
    pub account: String,
    pub enforced_at: EnforcedAt,
    pub enforcement: Enforcement,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstructionMap {
    pub name: String,
    pub handler: String,
    pub span: Span,
    pub body_resolved: bool,
    pub accounts: Vec<AccountMap>,
    pub unbound_accounts: Vec<String>,
    pub sinks: Vec<String>,
    pub signers: Vec<RequiredSigner>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_signer: Option<NoSigner>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub called_by_chain: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub experimental: bool,
    pub unresolved: Vec<Gap>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoSigner {
    pub sink: String,
    pub span: Span,
    pub note: String,
    pub examined: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Site {
    pub instruction: String,
    pub account: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partner: Option<String>,
    pub span: Span,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub examined: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Disagreement {
    pub state_type: String,
    pub relation: String,
    pub enforced_in: Vec<Site>,
    pub missing_in: Vec<Site>,
    pub sometimes_in: Vec<Site>,
    pub unknown_in: Vec<Site>,
    pub note: String,
}

fn side_looks_fixed(side: &str) -> bool {
    let s = side.trim();
    if s.is_empty() {
        return false;
    }
    if s.starts_with("PDA of seeds")
        || s.contains("::ID")
        || s.contains("::id()")
        || s == "id()"
        || s == "crate::ID"
        || s.starts_with('"')
        || s.starts_with('[')
        || s.contains("Pubkey::")
    {
        return true;
    }
    let last = s.rsplit("::").next().unwrap_or(s);
    last.chars().any(|c| c.is_ascii_uppercase())
        && last
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

impl AccountMap {
    pub(crate) fn checked_only_against_caller(&self) -> Option<&GuardFact> {
        if self.status != AccountStatus::Checked {
            return None;
        }
        if self.signer
            || self.kind.starts_with("Program<")
            || self.kind.starts_with("Sysvar<")
            || self.constraints.iter().any(|c| {
                matches!(
                    c.kind.as_str(),
                    "seeds" | "address" | "init" | "owner" | "signer"
                )
            })
        {
            return None;
        }
        let mut caller_guard = None;
        for g in self.guards.iter().filter(|g| g.enforcement.is_always()) {
            if matches!(
                g.kind.as_str(),
                "signer" | "seeds" | "address" | "owner" | "init"
            ) {
                return None;
            }
            if let Some((lhs, rhs)) = g.detail.split_once(" == ") {
                if side_looks_fixed(lhs) || side_looks_fixed(rhs) {
                    return None;
                }
                if caller_guard.is_none() {
                    caller_guard = Some(g);
                }
            }
        }
        caller_guard
    }

    pub(crate) fn is_other_checked(&self) -> bool {
        self.status == AccountStatus::Checked && self.checked_only_against_caller().is_none()
    }

    pub(crate) fn only_picks_a_branch(&self) -> Option<&Comparison> {
        self.compared.first().filter(|_| {
            matches!(
                self.status,
                AccountStatus::Unbound | AccountStatus::TypeOnly
            ) && self.checks_that_name_no_identity().is_empty()
        })
    }

    pub(crate) fn checks_that_name_no_identity(&self) -> Vec<&str> {
        if !matches!(
            self.status,
            AccountStatus::Unbound | AccountStatus::TypeOnly
        ) {
            return Vec::new();
        }
        let conditions = self
            .constraints
            .iter()
            .filter(|c| matches!(c.kind.as_str(), "constraint" | "other"))
            .map(|c| c.detail.as_str());
        conditions
            .chain(self.guards.iter().map(|g| g.detail.as_str()))
            .collect()
    }
}

impl Disagreement {
    pub(crate) fn places_without_it(&self) -> Vec<(&'static str, Vec<&str>)> {
        [
            ("not in", &self.missing_in),
            ("only on some paths in", &self.sometimes_in),
            ("not decided in", &self.unknown_in),
        ]
        .into_iter()
        .filter(|(_, sites)| !sites.is_empty())
        .map(|(title, sites)| {
            let mut names: Vec<&str> = sites.iter().map(|s| s.instruction.as_str()).collect();
            names.dedup();
            (title, names)
        })
        .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Map {
    pub schema: String,
    pub tool: Tool,
    pub framework: String,
    pub support: String,
    pub inputs: Vec<Input>,
    pub loc: usize,
    pub summary: MapSummary,
    pub instructions: Vec<InstructionMap>,
    pub disagreements: Vec<Disagreement>,
    pub minority_relations: Vec<Disagreement>,
    pub not_read: Vec<String>,
    pub blind_spots: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapSummary {
    pub instructions: usize,
    pub bodies_read: usize,
    pub accounts: usize,
    pub unbound_accounts: usize,
    pub type_only_accounts: usize,
    pub sometimes_accounts: usize,
    pub unknown_accounts: usize,
    pub no_signer: usize,
    pub disagreements: usize,
    pub unresolved: usize,
}

pub fn build(program: &Program) -> Map {
    #[cfg(feature = "experimental")]
    let rels = relations::build(program);
    let mut instructions = Vec::new();
    #[allow(clippy::unused_enumerate_index)]
    for (_i, ep) in program.entry_points.iter().enumerate() {
        let called_by_chain = program.chain_invoked.iter().any(|n| n == &ep.name);
        let accounts = match &ep.checks {
            Some(report) => anchor::accounts(ep, report),
            #[cfg(feature = "experimental")]
            None => legacy::accounts(program, ep, &rels[_i]),
            #[cfg(not(feature = "experimental"))]
            None => Vec::new(),
        };
        let unresolved = gaps(ep, &accounts);
        let unbound_accounts = accounts
            .iter()
            .filter(|a| a.unbound)
            .map(|a| a.name.clone())
            .collect();
        instructions.push(InstructionMap {
            name: ep.name.clone(),
            handler: ep.handler.clone(),
            span: ep.span.clone(),
            body_resolved: ep.body_resolved,
            accounts,
            unbound_accounts,
            sinks: ep
                .sinks
                .iter()
                .map(|s| sink_name(&s.kind).to_string())
                .collect(),
            signers: signers(ep),
            no_signer: no_signer(ep, called_by_chain).filter(|_| !lacks_its_accounts(program, ep)),
            called_by_chain,
            experimental: program.framework == Framework::Anchor && ep.checks.is_none(),
            unresolved,
        });
    }
    let (disagreements, minority_relations) = if program.framework == Framework::Anchor {
        anchor::disagreements(program)
    } else {
        {
            #[cfg(feature = "experimental")]
            {
                legacy::disagreements(program, &rels)
            }
            #[cfg(not(feature = "experimental"))]
            {
                (Vec::new(), Vec::new())
            }
        }
    };

    let count = |status: AccountStatus| {
        instructions
            .iter()
            .flat_map(|i| &i.accounts)
            .filter(|a| a.status == status)
            .count()
    };
    let not_read: Vec<String> = program
        .unknowns
        .iter()
        .map(|u| match &u.span {
            Some(span) if !u.reason.contains(&span.file) => {
                format!("{} [{}]", u.reason, span.display())
            }
            _ => u.reason.clone(),
        })
        .collect();
    let summary = MapSummary {
        instructions: instructions.len(),
        bodies_read: instructions.iter().filter(|i| i.body_resolved).count(),
        accounts: instructions.iter().map(|i| i.accounts.len()).sum(),
        unbound_accounts: count(AccountStatus::Unbound),
        type_only_accounts: count(AccountStatus::TypeOnly),
        sometimes_accounts: count(AccountStatus::Sometimes),
        unknown_accounts: count(AccountStatus::Unknown),
        no_signer: instructions
            .iter()
            .filter(|i| i.no_signer.is_some())
            .count(),
        disagreements: disagreements.len(),
        unresolved: instructions
            .iter()
            .flat_map(|i| &i.unresolved)
            .filter(|gap| gap.leaves_a_question)
            .count()
            + not_read.len(),
    };

    let mut blind_spots = vec![
        "a map, not a verdict: it states what each instruction checks and what it does not, and \
         grades nothing"
            .to_string(),
        "it reads source only: deployed state (stored settings, live oracle accounts, upgrade \
         authority, deployed program hashes) is invisible"
            .to_string(),
        "arithmetic, ordering and economic rules are not examined".to_string(),
    ];
    #[cfg(feature = "experimental")]
    let fw_supported = crate::facts::is_supported(program.framework);
    #[cfg(not(feature = "experimental"))]
    let fw_supported = matches!(program.framework, Framework::Anchor);
    if !fw_supported {
        blind_spots.push(format!(
            "framework {} is not supported in this build",
            framework_name(program.framework)
        ));
    }

    Map {
        schema: SCHEMA.to_string(),
        tool: Tool {
            name: "suspect".into(),
            version: crate::VERSION.to_string(),
        },
        framework: framework_name(program.framework),
        support: if program.framework == Framework::Anchor {
            "stable"
        } else {
            "experimental"
        }
        .to_string(),
        inputs: program
            .sources
            .iter()
            .map(|(f, src)| Input::of(f.clone(), src.as_bytes()))
            .collect(),
        loc: program.loc,
        summary,
        instructions,
        disagreements,
        minority_relations,
        not_read,
        blind_spots,
    }
}

fn examined(ep: &EntryPoint) -> Vec<String> {
    let spans: Vec<Span> = match &ep.checks {
        Some(report) => report.examined.clone(),
        None if ep.handler_spans.is_empty() => vec![ep.span.clone()],
        None => ep.handler_spans.clone(),
    };
    let mut out: Vec<String> = spans.iter().map(Span::display).collect();
    out.dedup();
    out
}

fn gaps(ep: &EntryPoint, accounts: &[AccountMap]) -> Vec<Gap> {
    let of_unknown = |u: &crate::ir::Unknown| Gap {
        reason: u.reason.clone(),
        span: u.span.clone().unwrap_or_else(|| ep.span.clone()),
        accounts: Vec::new(),
        leaves_a_question: true,
    };
    let signer_known = signers(ep).iter().any(|s| s.enforcement.is_always());
    let undecided = |name: &String| {
        accounts.iter().any(|a| {
            a.name == *name && !matches!(a.status, AccountStatus::Bound | AccountStatus::Checked)
        })
    };
    let mut out: Vec<Gap> = Vec::new();
    if let Some(report) = &ep.checks {
        out.extend(report.unresolved.iter().map(|u| Gap {
            reason: u.reason.clone(),
            span: u.span.clone(),
            leaves_a_question: u.accounts.is_empty()
                || u.may_check_signer && !signer_known
                || u.accounts.iter().any(undecided),
            accounts: u.accounts.iter().cloned().collect(),
        }));
    }
    if ep.checks.is_none() || !ep.body_resolved {
        out.extend(ep.unknowns.iter().map(of_unknown));
    }
    if ep.uses_remaining_accounts {
        out.push(Gap {
            reason: REMAINING_ACCOUNTS.to_string(),
            span: ep.span.clone(),
            accounts: Vec::new(),
            leaves_a_question: true,
        });
    }
    out.sort_by(|a, b| (&a.span, &a.reason).cmp(&(&b.span, &b.reason)));
    out.dedup();
    out
}

fn signers(ep: &EntryPoint) -> Vec<RequiredSigner> {
    let mut out: Vec<RequiredSigner> = match &ep.checks {
        Some(report) => report
            .checks
            .iter()
            .filter_map(|c| {
                let account = c.signer.clone()?;
                let enforcement = match &c.only_with {
                    Some(optional) if c.enforcement.is_always() => {
                        anchor::only_with(optional, &c.span)
                    }
                    _ => c.enforcement.clone(),
                };
                Some(RequiredSigner {
                    account,
                    enforced_at: c.at,
                    enforcement,
                    span: c.span.clone(),
                })
            })
            .collect(),
        None => ep
            .accounts
            .iter()
            .filter(|a| a.is_signer())
            .map(|a| RequiredSigner {
                account: a.name.clone(),
                enforced_at: EnforcedAt::Attribute,
                enforcement: Enforcement::Always,
                span: a.span.clone(),
            })
            .collect(),
    };
    out.sort();
    out.dedup();
    out
}

const MAY_HIDE_A_CALLER_CHECK: &[&str] = &[
    "unresolved sender flow",
    "unresolved modifier",
    #[cfg(feature = "experimental")]
    crate::frontend::foundry::callers::CALLER_CHECK_NOT_RESOLVED,
];

fn lacks_its_accounts(program: &Program, ep: &EntryPoint) -> bool {
    let is_known = |name: &String| program.accounts_structs.iter().any(|a| a.name == *name);
    ep.checks.is_some()
        && ep
            .accounts_type
            .as_ref()
            .is_some_and(|name| !is_known(name))
}

fn no_signer(ep: &EntryPoint, called_by_chain: bool) -> Option<NoSigner> {
    if called_by_chain || !ep.body_resolved {
        return None;
    }
    let unresolved = match &ep.checks {
        Some(report) => report.unresolved.iter().any(|u| u.may_check_signer),
        None => ep.unknowns.iter().any(|u| {
            MAY_HIDE_A_CALLER_CHECK
                .iter()
                .any(|why| u.reason.starts_with(why))
        }),
    };
    let signers = signers(ep);
    let checked = signers.iter().any(|s| s.enforcement.is_always())
        || ep.checks.is_none() && ep.guards.iter().any(|g| g.detail.contains("is_signer"));
    if checked || unresolved {
        return None;
    }
    let (sink, moves) = match ep.sinks.iter().find(|s| moves_value(s)) {
        Some(s) => (s, true),
        None if every_call_gets_only_read_only_accounts(ep) => return None,
        None => (ep.sinks.first()?, false),
    };
    let reads_a_signature = ep
        .checks
        .as_ref()
        .is_some_and(|report| report.checks.iter().any(|c| c.text.contains("is_signer")));
    let note = match (moves, signers.is_empty() && !reads_a_signature) {
        (true, true) => NO_SIGNER_MOVES,
        (false, true) => NO_SIGNER_CALLS,
        (true, false) => SOMETIMES_SIGNER_MOVES,
        (false, false) => SOMETIMES_SIGNER_CALLS,
    };
    Some(NoSigner {
        sink: sink_name(&sink.kind).to_string(),
        span: sink.span.clone(),
        note: note.to_string(),
        examined: examined(ep),
    })
}

fn every_call_gets_only_read_only_accounts(ep: &EntryPoint) -> bool {
    ep.checks.as_ref().is_some_and(|report| {
        !report
            .unresolved
            .iter()
            .any(crate::checks::Unresolved::is_code_not_entered)
            && !ep.sinks.is_empty()
            && ep.sinks.len() <= report.calls_with_only_read_only_accounts
    })
}

fn moves_value(s: &crate::ir::Sink) -> bool {
    use crate::ir::SinkKind::*;
    match s.kind {
        TokenTransfer
        | TokenTransferChecked
        | SystemTransfer
        | CallValue
        | Erc20Transfer
        | Other { .. } => true,
        Invoke | InvokeSigned => false,
    }
}

fn constraint_kind(c: &Constraint) -> &'static str {
    match c {
        Constraint::Signer => "signer",
        Constraint::Mut => "mut",
        Constraint::HasOne { .. } => "has-one",
        Constraint::Owner { .. } => "owner",
        Constraint::Address { .. } => "address",
        Constraint::Seeds { .. } => "seeds",
        Constraint::Constraint { .. } => "constraint",
        Constraint::Init { .. } => "init",
        Constraint::Close => "close",
        Constraint::Realloc { .. } => "realloc",
        Constraint::Token { .. } => "token",
        Constraint::Other { .. } => "other",
    }
}

fn constraint_detail(c: &Constraint) -> String {
    match c {
        Constraint::Signer => "signer".into(),
        Constraint::Mut => "mut".into(),
        Constraint::HasOne { field } => format!("has_one = {field}"),
        Constraint::Owner { expr } => format!("owner = {expr}"),
        Constraint::Address { expr } => format!("address = {expr}"),
        Constraint::Seeds { seeds, bump, .. } => {
            let bump = match bump {
                crate::ir::Bump::None => "",
                crate::ir::Bump::Canonical => ", bump = canonical",
                crate::ir::Bump::Expr => ", bump = <expr>",
            };
            format!("seeds = [{}]{bump}", seeds.join(", "))
        }
        Constraint::Constraint { expr } => format!("constraint = {expr}"),
        Constraint::Init { mode } => match mode {
            crate::ir::InitMode::Init => "init".to_string(),
            crate::ir::InitMode::InitIfNeeded => "init_if_needed".to_string(),
        },
        Constraint::Close => "close".into(),
        Constraint::Realloc { expr } => format!("realloc = {expr}"),
        Constraint::Token {
            namespace,
            key,
            value,
        } => format!("{namespace}::{key} = {value}"),
        Constraint::Other { name, value } if value.trim().is_empty() => name.clone(),
        Constraint::Other { name, value } => format!("{name} = {value}"),
    }
}

fn kind_name(k: &AccountKind) -> String {
    match k {
        AccountKind::Typed { ty } => format!("Account<{ty}>"),
        AccountKind::Loader { ty } => format!("AccountLoader<{ty}>"),
        AccountKind::InterfaceAccount { ty } => format!("InterfaceAccount<{ty}>"),
        AccountKind::Interface { ty } => format!("Interface<{ty}>"),
        AccountKind::TokenAccount {
            ty,
            owners,
            interface,
        } => {
            let mut s = if owners.is_empty() {
                ty.to_string()
            } else {
                format!("{ty} (owner {})", owners.join("|"))
            };
            if *interface {
                s.push_str(" [interface]");
            }
            s
        }
        AccountKind::Program { program } => match program {
            Some(p) => format!("Program<{p}>"),
            None => "Program".into(),
        },
        AccountKind::Signer => "Signer".into(),
        AccountKind::SystemAccount => "SystemAccount".into(),
        AccountKind::UncheckedAccount => "UncheckedAccount".into(),
        AccountKind::AccountInfo => "AccountInfo".into(),
        AccountKind::Sysvar { ty } => format!("Sysvar<{ty}>"),
        AccountKind::Other { ty } => format!("Other<{ty}>"),
    }
}

fn sink_name(k: &crate::ir::SinkKind) -> &'static str {
    use crate::ir::SinkKind::*;
    match k {
        TokenTransfer => "token-transfer",
        TokenTransferChecked => "token-transfer-checked",
        SystemTransfer => "system-transfer",
        Invoke => "invoke",
        InvokeSigned => "invoke-signed",
        CallValue => "call-value",
        Erc20Transfer => "erc20-transfer",
        Other { .. } => "other",
    }
}

pub(crate) fn framework_name(f: Framework) -> String {
    match f {
        Framework::Anchor => "anchor",
        Framework::Native => "native",
        Framework::Pinocchio => "pinocchio",
        Framework::Solidity => "solidity",
        Framework::Vyper => "vyper",
        Framework::Move => "move",
        Framework::Cosmwasm => "cosmwasm",
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::SinkKind;

    #[test]
    fn every_sink_has_its_own_stable_name() {
        let names = [
            (SinkKind::TokenTransfer, "token-transfer"),
            (SinkKind::TokenTransferChecked, "token-transfer-checked"),
            (SinkKind::SystemTransfer, "system-transfer"),
            (SinkKind::Invoke, "invoke"),
            (SinkKind::InvokeSigned, "invoke-signed"),
            (SinkKind::CallValue, "call-value"),
            (SinkKind::Erc20Transfer, "erc20-transfer"),
            (SinkKind::Other { name: "x".into() }, "other"),
        ];
        for (k, want) in names {
            assert_eq!(sink_name(&k), want);
        }
    }
}

#[cfg(test)]
mod caller_check_tests {
    use super::*;

    #[test]
    fn side_looks_fixed_distinguishes_constants_and_caller_names() {
        for fixed in [
            r#"PDA of seeds [b"v"]"#,
            "system_program::ID",
            "spl_token::id()",
            "id()",
            "crate::ID",
            r#""literal""#,
            "[1u8; 32]",
            "Pubkey::default()",
            "ADMIN",
            "ADMIN_2",
            "mod_a::ADMIN_1",
        ] {
            assert!(side_looks_fixed(fixed), "expected fixed: {fixed}");
        }
        for caller in [
            "",
            "claimed",
            "admin_2",
            "Admin",
            "vault.authority",
            "A_b",
            "123",
        ] {
            assert!(!side_looks_fixed(caller), "expected non-fixed: {caller}");
        }
    }

    fn base_checked_account(kind: &str, signer: bool) -> AccountMap {
        AccountMap {
            name: "a".into(),
            kind: kind.into(),
            writable: false,
            signer,
            optional: false,
            span: Span::new("lib.rs", 1, 1),
            by_type: None,
            constraints: Vec::new(),
            guards: vec![GuardFact {
                kind: "key-eq".into(),
                detail: "a.authority == claimed".into(),
                span: Span::new("lib.rs", 2, 2),
                enforced_at: EnforcedAt::Handler,
                enforcement: Enforcement::Always,
                also_at: Vec::new(),
            }],
            compared: Vec::new(),
            bound_to: Vec::new(),
            status: AccountStatus::Checked,
            unbound: false,
            examined: Vec::new(),
            unresolved: Vec::new(),
            passed_to: Vec::new(),
        }
    }

    #[test]
    fn checked_only_against_caller_skips_signers_programs_sysvars_and_pinned_attrs() {
        assert!(
            base_checked_account("Account<Vault>", false)
                .checked_only_against_caller()
                .is_some()
        );
        assert!(
            base_checked_account("Signer", true)
                .checked_only_against_caller()
                .is_none()
        );
        assert!(
            base_checked_account("Program<System>", false)
                .checked_only_against_caller()
                .is_none()
        );
        assert!(
            base_checked_account("Sysvar<Rent>", false)
                .checked_only_against_caller()
                .is_none()
        );
        let mut pinned = base_checked_account("Account<Vault>", false);
        pinned.constraints.push(ConstraintFact {
            kind: "address".into(),
            detail: "address = ADMIN".into(),
            span: Span::new("lib.rs", 1, 1),
            enforced_at: EnforcedAt::Attribute,
            enforcement: Enforcement::Always,
        });
        assert!(pinned.checked_only_against_caller().is_none());
    }
}
