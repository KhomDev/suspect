use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::coverage::{self, Coverage};
use crate::facts::Facts;
use crate::ir::{AccountKind, Constraint, EntryPoint, Framework, GuardKind, Program};
use crate::relations::{self, Relation};
use crate::run::{Input, Tool};
use crate::span::Span;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EnforcedAt {
    Attribute,
    Handler,
    Helper,
    CpiCallee,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConstraintFact {
    pub kind: String,
    pub detail: String,
    pub span: Span,
    pub enforced_at: EnforcedAt,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuardFact {
    pub kind: String,
    pub detail: String,
    pub span: Span,
    pub enforced_at: EnforcedAt,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountMap {
    pub name: String,
    pub kind: String,
    pub writable: bool,
    pub signer: bool,
    pub optional: bool,
    pub span: Span,
    pub constraints: Vec<ConstraintFact>,
    pub guards: Vec<GuardFact>,
    pub bound_to: Vec<Binding>,
    pub unbound: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Binding {
    pub account: String,
    pub via: String,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_signer: Option<NoSigner>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub called_by_chain: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoSigner {
    pub sink: String,
    pub span: Span,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Disagreement {
    pub state_type: String,
    pub relation: String,
    pub enforced_in: Vec<String>,
    pub missing_in: Vec<String>,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Map {
    pub schema: String,
    pub tool: Tool,
    pub framework: String,
    pub inputs: Vec<Input>,
    pub loc: usize,
    pub instructions: Vec<InstructionMap>,
    pub disagreements: Vec<Disagreement>,
    pub coverage: Coverage,
    pub summary: MapSummary,
    pub blind_spots: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapSummary {
    pub instructions: usize,
    pub accounts: usize,
    pub unbound_accounts: usize,
    pub disagreements: usize,
    pub coverage: String,
}

pub const SCHEMA: &str = "suspect.map/v1";

pub const DISAGREEMENT_NOTE: &str = "your code disagrees with itself here: at least one instruction enforces this relation and \
     at least one writer of the same state type does not. Both sides are listed; this is not a \
     finding.";

pub const NO_SIGNER_MOVES: &str = "this instruction moves tokens or lamports, and no account is \
     declared or checked as a signer";

pub const NO_SIGNER_CALLS: &str = "this instruction calls another program, which may move tokens \
     or lamports, and no account is declared or checked as a signer";

pub fn build(program: &Program) -> Map {
    let rels = relations::build(program);
    let facts = Facts::build(program);
    let cov = coverage::build_map(program, &facts);

    let mut instructions = Vec::new();
    let mut unbound = 0usize;
    let mut accounts = 0usize;
    for (i, ep) in program.entry_points.iter().enumerate() {
        let ir = &rels[i];
        let mut maps = Vec::new();
        for a in &ep.accounts {
            let rel = ir.account(&a.name);
            let native_fw = matches!(program.framework, Framework::Native | Framework::Pinocchio);
            let constraints: Vec<ConstraintFact> = a
                .constraints
                .iter()
                .map(|c| {
                    let (span, at) = if native_fw {
                        native_constraint_site(ep, &a.name, c, &a.span)
                    } else {
                        (a.span.clone(), EnforcedAt::Attribute)
                    };
                    ConstraintFact {
                        kind: constraint_kind(c).to_string(),
                        detail: constraint_detail(c),
                        span,
                        enforced_at: at,
                    }
                })
                .collect();
            let mut guards: Vec<GuardFact> = ep
                .guards
                .iter()
                .filter(|g| mentions_account(&crate::pretty::rust_spacing(&g.detail), &a.name))
                .map(|g| GuardFact {
                    kind: guard_kind(g.kind).to_string(),
                    detail: crate::pretty::rust_spacing(&g.detail),
                    span: g.span.clone(),
                    enforced_at: enforced_at(ep, &g.span),
                })
                .collect();
            // E2: a relation the CPI callee enforces is a guard fact, enforced in
            // the callee, with the call site as its span.
            if let Some(r) = rel {
                for relation in &r.relations {
                    if let Relation::CalleeBinds {
                        callee, text, at, ..
                    } = relation
                    {
                        guards.push(GuardFact {
                            kind: "cpi-callee".to_string(),
                            detail: format!("{callee}: {text}"),
                            span: at.clone(),
                            enforced_at: EnforcedAt::CpiCallee,
                        });
                    }
                }
            }
            let mut bound: BTreeSet<Binding> = BTreeSet::new();
            if let Some(r) = rel {
                for rel in &r.relations {
                    for (account, via) in bindings_of(rel) {
                        bound.insert(Binding { account, via });
                    }
                }
            }
            for g in &guards {
                for other in &ep.accounts {
                    if other.name == a.name {
                        continue;
                    }
                    if mentions_account(&g.detail, &other.name) {
                        bound.insert(Binding {
                            account: other.name.clone(),
                            via: format!("guard `{}`", g.kind),
                        });
                    }
                }
            }
            // R5 E3: a relation declared on another account that names this one
            // binds this one too (`vault: constraint = vault.owner ==
            // holder.key()` binds `holder`, `address = config.treasury` binds
            // `config`, a `seeds = [pool.key()]` binds `pool`). The binding says
            // which account declared it.
            for other in &ep.accounts {
                if other.name == a.name {
                    continue;
                }
                if let Some(r) = ir.account(&other.name) {
                    for rel in &r.relations {
                        for (account, via) in bindings_of(rel) {
                            if account == a.name && !bound.iter().any(|b| b.account == other.name) {
                                bound.insert(Binding {
                                    account: other.name.clone(),
                                    via: format!("{via}, declared on {}", other.name),
                                });
                            }
                        }
                    }
                }
            }
            bound.retain(|b| b.account != a.name);
            let passed_to_unresolved_helper = ep.unknowns.iter().any(|u| {
                u.reason.starts_with("unresolved helper call ")
                    && u.reason.contains(&format!("`{}`", a.name))
            });
            let is_unbound = bound.is_empty()
                && !a.is_signer()
                && !implicitly_checked(&a.kind)
                && !passed_to_unresolved_helper
                && constraints
                    .iter()
                    .all(|c| matches!(c.kind.as_str(), "mut" | "other"))
                && !guards.iter().any(|g| pins_the_account(g, &a.name));
            if is_unbound {
                unbound += 1;
            }
            accounts += 1;
            maps.push(AccountMap {
                name: a.name.clone(),
                kind: kind_name(&a.kind),
                writable: a.writable,
                signer: a.is_signer(),
                optional: a.optional,
                span: a.span.clone(),
                constraints,
                guards,
                bound_to: bound.into_iter().collect(),
                unbound: is_unbound,
            });
        }
        let unbound_accounts: Vec<String> = maps
            .iter()
            .filter(|m| m.unbound)
            .map(|m| m.name.clone())
            .collect();
        let sinks = ep
            .sinks
            .iter()
            .map(|s| sink_name(&s.kind).to_string())
            .collect();
        instructions.push(InstructionMap {
            name: ep.name.clone(),
            handler: ep.handler.clone(),
            span: ep.span.clone(),
            body_resolved: ep.body_resolved,
            accounts: maps,
            unbound_accounts,
            sinks,
            no_signer: no_signer(ep, program.chain_invoked.iter().any(|n| n == &ep.name)),
            called_by_chain: program.chain_invoked.iter().any(|n| n == &ep.name),
        });
    }

    let disagreements = disagreements(program, &rels);

    let inputs: Vec<Input> = program
        .sources
        .iter()
        .map(|(f, src)| Input::of(f.clone(), src.as_bytes()))
        .collect();

    let mut blind_spots = vec![
        "a map, not a verdict: it states what each instruction checks and what it does not, and \
         grades nothing"
            .to_string(),
        "offline: deployed state (admin-set config, live oracle accounts, upgrade authority, \
         deployed program hashes) is invisible"
            .to_string(),
        "deterministic and offline: no network, no LLM, no wall-clock field".to_string(),
    ];
    if cov.cells_not_examined > 0 {
        blind_spots.push(cov.summary.clone());
    }
    let n_unknown = program.all_unknowns().count();
    if n_unknown > 0 {
        blind_spots.push(format!(
            "{n_unknown} IR Unknown(s): an account or a check the frontend did not resolve is \
             missing above; `suspect scan <target> --dump-ir` lists each with its reason"
        ));
    }
    if !crate::facts::is_supported(program.framework) {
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
        inputs,
        loc: program.loc,
        summary: MapSummary {
            instructions: instructions.len(),
            accounts,
            unbound_accounts: unbound,
            disagreements: disagreements.len(),
            coverage: cov.summary.clone(),
        },
        instructions,
        disagreements,
        coverage: cov,
        blind_spots,
    }
}

fn no_signer(ep: &EntryPoint, called_by_chain: bool) -> Option<NoSigner> {
    if called_by_chain {
        return None;
    }
    let checked = ep.accounts.iter().any(|a| a.is_signer())
        || ep.guards.iter().any(|g| mention(&g.detail, "is_signer"));
    let sender_unknown = ep
        .unknowns
        .iter()
        .any(|u| u.reason.starts_with("unresolved sender flow"));
    if checked || !ep.body_resolved || sender_unknown {
        return None;
    }
    let (sink, note) = match ep.sinks.iter().find(|s| moves_value(s)) {
        Some(s) => (s, NO_SIGNER_MOVES),
        None => (ep.sinks.first()?, NO_SIGNER_CALLS),
    };
    Some(NoSigner {
        sink: sink_name(&sink.kind).to_string(),
        span: sink.span.clone(),
        note: note.to_string(),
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

fn enforced_at(ep: &EntryPoint, span: &Span) -> EnforcedAt {
    if span.file == ep.span.file && span.start >= ep.span.start && span.end <= ep.span.end {
        EnforcedAt::Handler
    } else if ep
        .handler_spans
        .iter()
        .any(|h| h.file == span.file && span.start >= h.start && span.end <= h.end)
    {
        EnforcedAt::Helper
    } else {
        EnforcedAt::Handler
    }
}

fn native_constraint_site(
    ep: &EntryPoint,
    account: &str,
    c: &Constraint,
    fallback: &Span,
) -> (Span, EnforcedAt) {
    let found = match c {
        Constraint::Signer => ep
            .guards
            .iter()
            .find(|g| g.kind == GuardKind::Signer && mention(&g.detail, account))
            .map(|g| g.span.clone()),
        Constraint::Owner { expr } => ep
            .guards
            .iter()
            .find(|g| g.kind == GuardKind::OwnerEq && g.detail == *expr)
            .map(|g| g.span.clone()),
        Constraint::Address { expr } => ep
            .guards
            .iter()
            .find(|g| g.kind == GuardKind::KeyEq && g.detail == *expr)
            .map(|g| g.span.clone()),
        Constraint::Mut => ep
            .writes
            .iter()
            .find(|w| w.account == account && w.span.start > 0)
            .map(|w| w.span.clone())
            .or_else(|| {
                ep.guards
                    .iter()
                    .find(|g| {
                        g.kind == GuardKind::Other
                            && g.detail == format!("{account}.writable")
                            && g.span.start > 0
                    })
                    .map(|g| g.span.clone())
            }),
        _ => None,
    };
    let span = found.unwrap_or_else(|| fallback.clone());
    let at = enforced_at(ep, &span);
    (span, at)
}

fn implicitly_checked(kind: &AccountKind) -> bool {
    matches!(
        kind,
        AccountKind::Typed { .. }
            | AccountKind::Loader { .. }
            | AccountKind::InterfaceAccount { .. }
            | AccountKind::TokenAccount { .. }
            | AccountKind::Signer
            | AccountKind::Sysvar { .. }
    )
}

fn pins_the_account(guard: &GuardFact, account: &str) -> bool {
    let identity = match guard.kind.as_str() {
        "key-eq" => ["key", "address"].as_slice(),
        "owner-eq" => ["owner"].as_slice(),
        _ => return false,
    };
    let compact: String = guard
        .detail
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    identity
        .iter()
        .any(|field| mentions_account(&compact, &format!("{account}.{field}")))
}

fn bindings_of(r: &Relation) -> Vec<(String, String)> {
    match r {
        Relation::FieldEq { target, .. } => vec![(target.clone(), "field equality".into())],
        Relation::FieldNeq { target, .. } => vec![(target.clone(), "field inequality".into())],
        Relation::KeyEq { a, b } => vec![
            (a.clone(), "key equality".into()),
            (b.clone(), "key equality".into()),
        ],
        Relation::KeyNeq { a, b } => vec![
            (a.clone(), "key inequality".into()),
            (b.clone(), "key inequality".into()),
        ],
        Relation::SeedsInclude { target } => vec![(target.clone(), "PDA seeds".into())],
        Relation::TokenAuthority { target } => vec![(target.clone(), "token authority".into())],
        Relation::TokenMint { target } => vec![(target.clone(), "token mint".into())],
        Relation::AuthorizedBy { target } => vec![(target.clone(), "helper authorisation".into())],
        Relation::CalleeBinds { other, callee, .. } => {
            vec![(other.clone(), format!("cpi-callee {callee}"))]
        }
    }
}

fn mentions_account(text: &str, account: &str) -> bool {
    word_matches(text, account).any(|at| {
        let before = &text[..at];
        !before.ends_with('.')
            || ["accounts.", "self."]
                .iter()
                .any(|root| before.ends_with(root))
    })
}

fn mention(text: &str, name: &str) -> bool {
    word_matches(text, name).next().is_some()
}

fn word_matches<'t>(text: &'t str, name: &'t str) -> impl Iterator<Item = usize> + 't {
    // A word-boundary match on the account name; `vault` must not match
    // `vault_authority`.
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let bytes = text.as_bytes();
    text.match_indices(name)
        .map(|(at, _)| at)
        .filter(move |at| {
            let after = at + name.len();
            !name.is_empty()
                && (*at == 0 || !is_word(bytes[at - 1]))
                && (after == bytes.len() || !is_word(bytes[after]))
        })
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
        Constraint::Other { name, value } => format!("{name} = {value}"),
    }
}

fn guard_kind(k: GuardKind) -> &'static str {
    match k {
        GuardKind::Signer => "signer",
        GuardKind::OwnerEq => "owner-eq",
        GuardKind::KeyEq => "key-eq",
        GuardKind::KeyNeq => "key-neq",
        GuardKind::HasOne => "has-one",
        GuardKind::Seeds => "seeds",
        GuardKind::Require => "require",
        GuardKind::Discriminator => "discriminator",
        GuardKind::AssignBinding => "assign-binding",
        GuardKind::Other => "other",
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

fn framework_name(f: Framework) -> String {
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

fn disagreements(program: &Program, rels: &[relations::InstructionRelations]) -> Vec<Disagreement> {
    type StateInCrate = (String, String);
    let state_of = |i: usize, ty: &str| -> StateInCrate {
        let file = &program.entry_points[i].span.file;
        let crate_root = file.find("src/").map_or("", |at| &file[..at]);
        (ty.to_string(), crate_root.to_string())
    };
    let mut enforced: BTreeMap<(StateInCrate, String), BTreeSet<usize>> = BTreeMap::new();
    let mut writers: BTreeMap<StateInCrate, BTreeSet<usize>> = BTreeMap::new();
    let mut establishes: BTreeMap<(usize, StateInCrate), BTreeSet<String>> = BTreeMap::new();

    for (i, ep) in program.entry_points.iter().enumerate() {
        for a in &ep.accounts {
            let Some(ty) = a.state_type() else { continue };
            if a.writable && !a.has(|c| matches!(c, Constraint::Init { .. })) {
                writers.entry(state_of(i, ty)).or_default().insert(i);
            }
        }
        for ar in &rels[i].accounts {
            let Some(ty) = &ar.state_type else { continue };
            for rel in &ar.relations {
                let text = normalize_disagreement_for_roles(
                    program.framework,
                    ep,
                    disagreement_relation_text(rel, &ar.relations),
                );
                enforced
                    .entry((state_of(i, ty), text))
                    .or_default()
                    .insert(i);
            }
            for rel in &ar.established {
                let text =
                    normalize_disagreement_for_roles(program.framework, ep, relation_text(rel));
                establishes
                    .entry((i, state_of(i, ty)))
                    .or_default()
                    .insert(text);
            }
        }
    }

    let mut out = Vec::new();
    for ((state, rel), enforced_in) in &enforced {
        let Some(eps) = writers.get(state) else {
            continue;
        };
        let mut missing = Vec::new();
        for &i in eps {
            if enforced_in.contains(&i) {
                continue;
            }
            if establishes
                .get(&(i, state.clone()))
                .map(|s| s.contains(rel))
                .unwrap_or(false)
            {
                continue;
            }
            missing.push(program.entry_points[i].name.clone());
        }
        if missing.is_empty() {
            continue;
        }
        let mut enforced_list: Vec<String> = enforced_in
            .iter()
            .map(|&i| program.entry_points[i].name.clone())
            .collect();
        enforced_list.sort();
        out.push(Disagreement {
            state_type: state.0.clone(),
            relation: rel.clone(),
            enforced_in: enforced_list,
            missing_in: missing,
            note: DISAGREEMENT_NOTE.to_string(),
        });
    }
    out.sort_by(|a, b| (&a.state_type, &a.relation).cmp(&(&b.state_type, &b.relation)));
    out
}

fn normalize_disagreement_for_roles(
    framework: Framework,
    ep: &EntryPoint,
    mut text: String,
) -> String {
    if framework != Framework::Move {
        return text;
    }
    let mut roles: Vec<(&str, String)> = Vec::new();
    for a in &ep.accounts {
        if a.kind == AccountKind::Signer && a.name != "tx_sender" {
            let role = a
                .constraints
                .iter()
                .find_map(|c| match c {
                    Constraint::Other { name, value } if name == "capability" => {
                        Some(camel_to_snake(value))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| "signer".to_string());
            if a.name != role {
                roles.push((a.name.as_str(), role));
            }
        }
    }
    roles.sort_by_key(|a| std::cmp::Reverse(a.0.len()));
    for (param_name, role) in roles {
        text = replace_ident_token(&text, param_name, &role);
    }
    text
}

fn camel_to_snake(s: &str) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

fn replace_ident_token(text: &str, from: &str, to: &str) -> String {
    if from.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut token_start: Option<usize> = None;
    for (idx, ch) in text.char_indices() {
        let is_id = ch.is_ascii_alphanumeric() || ch == '_';
        if is_id {
            if token_start.is_none() {
                token_start = Some(idx);
            }
        } else {
            if let Some(start) = token_start.take() {
                let tok = &text[start..idx];
                out.push_str(if tok == from { to } else { tok });
            }
            out.push(ch);
        }
    }
    if let Some(start) = token_start {
        let tok = &text[start..];
        out.push_str(if tok == from { to } else { tok });
    }
    out
}

fn disagreement_relation_text(r: &Relation, all: &BTreeSet<Relation>) -> String {
    if let Relation::CalleeBinds { other, callee, .. } = r {
        let mut neqs: Vec<String> = all
            .iter()
            .filter_map(|x| match x {
                Relation::FieldNeq { field, target } if target == other => {
                    Some(format!("{field} != {target}.key()"))
                }
                Relation::KeyNeq { a, b } if a == other || b == other => {
                    Some(format!("{a}.key() != {b}.key()"))
                }
                _ => None,
            })
            .collect();
        if !neqs.is_empty() {
            neqs.sort();
            return format!("{callee} binds it to {other} (with {})", neqs.join(", "));
        }
    }
    relation_text(r)
}

fn relation_text(r: &Relation) -> String {
    match r {
        Relation::FieldEq { field, target } => format!("{field} == {target}.key()"),
        Relation::FieldNeq { field, target } => format!("{field} != {target}.key()"),
        Relation::KeyEq { a, b } => format!("{a}.key() == {b}.key()"),
        Relation::KeyNeq { a, b } => format!("{a}.key() != {b}.key()"),
        Relation::SeedsInclude { target } => format!("seeds include {target}.key()"),
        Relation::TokenAuthority { target } => format!("token::authority = {target}"),
        Relation::TokenMint { target } => format!("token::mint = {target}"),
        Relation::AuthorizedBy { target } => format!("authorised by {target}"),
        Relation::CalleeBinds { other, callee, .. } => format!("{callee} binds it to {other}"),
    }
}

// ---------------------------------------------------------------------------
// Renderers
// ---------------------------------------------------------------------------

pub fn text(map: &Map) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "suspect map - account-constraint map (suspect {})\n",
        map.tool.version
    ));
    s.push_str(&format!(
        "framework: {}; {} instructions; {} accounts; {} unbound; {} LOC\n",
        map.framework,
        map.summary.instructions,
        map.summary.accounts,
        map.summary.unbound_accounts,
        map.loc
    ));
    for ins in &map.instructions {
        s.push_str(&format!("\ninstruction {}\n", ins.name));
        if !ins.body_resolved {
            s.push_str(
                "  body not resolved: this instruction's accounts are listed, its \
                        checks are not\n",
            );
        }
        for a in &ins.accounts {
            let mut flags = Vec::new();
            if a.writable {
                flags.push("writable");
            } else {
                flags.push("read-only");
            }
            if a.signer {
                flags.push("signer");
            }
            if a.optional {
                flags.push("optional");
            }
            s.push_str(&format!(
                "  {:<24} {:<28} {}  [{}]\n",
                a.name,
                a.kind,
                flags.join(", "),
                a.span.display()
            ));
            for c in &a.constraints {
                s.push_str(&format!(
                    "      constraint: {:<40} [{}] at {}\n",
                    c.detail,
                    c.span.display(),
                    site(c.enforced_at)
                ));
            }
            for g in &a.guards {
                s.push_str(&format!(
                    "      guard:      {:<40} [{}] at {}\n",
                    truncate(&g.detail, 40),
                    g.span.display(),
                    site(g.enforced_at)
                ));
            }
            if !a.bound_to.is_empty() {
                let list: Vec<String> = a
                    .bound_to
                    .iter()
                    .map(|b| format!("{} ({})", b.account, b.via))
                    .collect();
                s.push_str(&format!("      bound to:   {}\n", list.join("; ")));
            }
            if a.unbound {
                s.push_str("      bound to:   nothing\n");
            }
        }
        if !ins.unbound_accounts.is_empty() {
            s.push_str(&format!(
                "  accounts with no binding to anything: {}\n",
                ins.unbound_accounts.join(", ")
            ));
        }
        if ins.called_by_chain {
            s.push_str("  called by: the chain\n");
        }
        if let Some(n) = &ins.no_signer {
            s.push_str(&format!("  no signer: {} [{}]\n", n.note, n.span.display()));
        }
    }
    s.push_str("\ncross-instruction disagreements\n");
    if map.disagreements.is_empty() {
        s.push_str(
            "  none: every instruction that writes a shared state type enforces the same \
                    relations, or the frontend saw no relation to compare\n",
        );
    }
    for d in &map.disagreements {
        s.push_str(&format!(
            "  {}: {}\n    enforced in: {}\n    missing in:  {}\n    {}\n",
            d.state_type,
            d.relation,
            d.enforced_in.join(", "),
            d.missing_in.join(", "),
            d.note
        ));
    }
    s.push_str(&format!("\ncoverage: {}\n", map.summary.coverage));
    for spot in &map.blind_spots {
        s.push_str(&format!("blind spot: {spot}\n"));
    }
    s
}

fn site(at: EnforcedAt) -> &'static str {
    match at {
        EnforcedAt::Attribute => "attribute",
        EnforcedAt::Handler => "handler",
        EnforcedAt::Helper => "helper",
        EnforcedAt::CpiCallee => "cpi-callee",
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let head: String = s.chars().take(max.saturating_sub(3)).collect();
    format!("{head}...")
}

pub fn json(map: &Map) -> anyhow::Result<String> {
    let mut s = serde_json::to_string_pretty(map)?;
    s.push('\n');
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::SinkKind;

    fn entry_point() -> EntryPoint {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> { Ok(()) }
}
#[derive(Accounts)]
pub struct Go<'info> { pub payer: Signer<'info> }
"#;
        let p = crate::frontend::anchor::parse_files(
            &[("src/lib.rs".to_string(), src.to_string())],
            None,
        );
        p.entry_points.into_iter().next().expect("one entry point")
    }

    #[test]
    fn a_guard_is_attributed_by_file_and_range() {
        let mut ep = entry_point();
        ep.span = Span::new("src/a.rs", 100, 200);
        ep.handler_spans = vec![
            Span::new("src/b.rs", 10, 50),
            Span::new("src/a.rs", 300, 400),
        ];
        let at = |file: &str, s: u32, e: u32| enforced_at(&ep, &Span::new(file, s, e));
        // Inside the entry point's own body.
        assert_eq!(at("src/a.rs", 120, 130), EnforcedAt::Handler);
        assert_eq!(at("src/a.rs", 100, 200), EnforcedAt::Handler);
        // Inside a helper, in a file other than the entry point's, and in the same file.
        assert_eq!(at("src/b.rs", 20, 30), EnforcedAt::Helper);
        assert_eq!(at("src/a.rs", 320, 330), EnforcedAt::Helper);
        // Offsets inside the entry point's range, but in the helper's file: the file decides.
        assert_eq!(at("src/b.rs", 120, 130), EnforcedAt::Handler);
        // Offsets that fall in the handler's range but in a file that is neither: not the handler.
        assert_eq!(at("src/c.rs", 120, 130), EnforcedAt::Handler);
        // Straddling the helper's start or end is not inside it; a helper range in
        // another file does not claim the same offsets here.
        assert_eq!(at("src/b.rs", 5, 30), EnforcedAt::Handler);
        assert_eq!(at("src/b.rs", 20, 60), EnforcedAt::Handler);
        assert_eq!(at("src/a.rs", 20, 30), EnforcedAt::Handler);
        assert_eq!(at("src/a.rs", 90, 130), EnforcedAt::Handler);
        assert_eq!(at("src/a.rs", 120, 210), EnforcedAt::Handler);
    }

    #[test]
    fn a_helper_range_in_another_file_does_not_claim_this_file() {
        let mut ep = entry_point();
        ep.span = Span::new("src/a.rs", 100, 200);
        ep.handler_spans = vec![Span::new("src/b.rs", 10, 50)];
        // Same offsets as the helper, different file: the `file ==` conjunct is
        // the only thing separating this from a helper.
        assert_eq!(
            enforced_at(&ep, &Span::new("src/z.rs", 20, 30)),
            EnforcedAt::Handler
        );
        // Starts inside the helper range but ends after it, same file.
        assert_eq!(
            enforced_at(&ep, &Span::new("src/b.rs", 20, 99)),
            EnforcedAt::Handler
        );
        // Starts before the helper range but ends inside it, same file.
        assert_eq!(
            enforced_at(&ep, &Span::new("src/b.rs", 1, 20)),
            EnforcedAt::Handler
        );
    }

    #[test]
    fn mention_is_a_word_boundary_match() {
        assert!(mention("vault", "vault"));
        assert!(mention("ctx.accounts.vault.total", "vault"));
        assert!(mention("a vault", "vault"));
        assert!(mention("vault b", "vault"));
        assert!(mention("x(vault)", "vault"));
        // Longer identifiers that merely contain the name do not count.
        assert!(!mention("vault_authority", "vault"));
        assert!(!mention("my_vault", "vault"));
        assert!(!mention("vaults", "vault"));
        assert!(!mention("xvault", "vault"));
        // A later whole-word occurrence is found after an earlier partial one.
        assert!(mention("vault_x vault", "vault"));
        assert!(mention("vault_x    vault", "vault"));
        // Degenerate inputs.
        assert!(!mention("vaul", "vault"));
        assert!(!mention("", "vault"));
        assert!(!mention("", ""));
        assert!(!mention(" ", ""));
        assert!(!mention("  ", ""));
        assert!(!mention("vault", ""));
    }

    #[test]
    fn only_writable_non_init_accounts_count_as_writers_in_a_disagreement() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn guarded(ctx: Context<Guarded>) -> Result<()> { ctx.accounts.vault.total = 1; Ok(()) }
    pub fn unguarded(ctx: Context<Unguarded>) -> Result<()> { ctx.accounts.vault.total = 2; Ok(()) }
    pub fn reader(ctx: Context<Reader>) -> Result<()> { Ok(()) }
    pub fn creator(ctx: Context<Creator>) -> Result<()> { Ok(()) }
}
#[derive(Accounts)]
pub struct Guarded<'info> {
    #[account(mut, has_one = authority)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[derive(Accounts)]
pub struct Unguarded<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[derive(Accounts)]
pub struct Reader<'info> {
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[derive(Accounts)]
pub struct Creator<'info> {
    #[account(init, payer = authority, space = 64)]
    pub vault: Account<'info, Vault>,
    #[account(mut)]
    pub authority: Signer<'info>,
    pub system_program: Program<'info, System>,
}
#[account]
pub struct Vault { pub total: u64, pub authority: Pubkey }
"#;
        let p = crate::frontend::anchor::parse_files(
            &[("src/lib.rs".to_string(), src.to_string())],
            None,
        );
        let rels = relations::build(&p);
        let d = disagreements(&p, &rels);
        assert_eq!(d.len(), 1, "{d:?}");
        assert_eq!(d[0].state_type, "Vault");
        assert_eq!(d[0].enforced_in, vec!["guarded".to_string()]);
        // The read-only instruction and the init instruction are not writers.
        assert_eq!(d[0].missing_in, vec!["unguarded".to_string()]);
    }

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

    fn native_map(src: &str) -> Map {
        let p = crate::frontend::native::parse_files(
            &[("src/lib.rs".to_string(), src.to_string())],
            crate::ir::Framework::Native,
            None,
        );
        build(&p)
    }

    fn constraint_lines(m: &Map, instruction: &str, account: &str) -> Vec<(String, u32)> {
        let ins = m
            .instructions
            .iter()
            .find(|i| i.name == instruction)
            .expect("instruction");
        let a = ins
            .accounts
            .iter()
            .find(|a| a.name == account)
            .expect("account");
        a.constraints
            .iter()
            .map(|c| (c.kind.clone(), c.span.start))
            .collect()
    }

    const NATIVE_SITES: &str = r#"
use solana_program::{account_info::{next_account_info, AccountInfo}, entrypoint::ProgramResult, pubkey::Pubkey};
solana_program::entrypoint!(process_instruction);
pub fn process_instruction(program_id: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    let vault_authority = next_account_info(iter)?;
    let authority_info = next_account_info(iter)?;
    let buffer_info = next_account_info(iter)?;
    if !vault_authority.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !authority_info.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if buffer_info.owner != program_id {
        return Err(ProgramError::InvalidAccountOwner);
    }
    if vault_info.owner != program_id {
        return Err(ProgramError::InvalidAccountOwner);
    }
    if buffer_info.key != program_id {
        return Err(ProgramError::InvalidArgument);
    }
    if vault_info.key != program_id {
        return Err(ProgramError::InvalidArgument);
    }
    if !buffer_info.is_writable {
        return Err(ProgramError::InvalidAccountData);
    }
    **vault_info.lamports.borrow_mut() -= 1;
    Ok(())
}
"#;

    #[test]
    fn native_constraints_point_at_the_check_of_their_own_account() {
        let m = native_map(NATIVE_SITES);
        let k = |kind: &str, line: u32| (kind.to_string(), line);
        assert_eq!(
            constraint_lines(&m, "process_instruction", "vault_authority"),
            vec![k("signer", 10)]
        );
        assert_eq!(
            constraint_lines(&m, "process_instruction", "authority_info"),
            vec![k("signer", 13)]
        );
        assert_eq!(
            constraint_lines(&m, "process_instruction", "vault_info"),
            vec![k("owner", 19), k("address", 25), k("mut", 31)]
        );
        assert_eq!(
            constraint_lines(&m, "process_instruction", "buffer_info"),
            vec![k("owner", 16), k("address", 22), k("mut", 28)]
        );
    }

    #[test]
    fn native_mut_constraint_site_skips_placeholder_spans_and_foreign_guards() {
        let mut ep = entry_point();
        ep.handler_spans = Vec::new();
        let fallback = Span::new("src/lib.rs", 90, 90);
        let w = |account: &str, start: u32| crate::ir::StateRef {
            account: account.to_string(),
            field: "lamports".to_string(),
            span: Span::new("src/lib.rs", start, start),
        };
        let g = |kind: GuardKind, detail: &str, start: u32| crate::ir::Guard {
            kind,
            detail: detail.to_string(),
            span: Span::new("src/lib.rs", start, start),
        };
        ep.writes = vec![w("other", 5), w("vault", 0), w("vault", 40)];
        ep.guards = vec![
            g(GuardKind::Signer, "vault.writable", 21),
            g(GuardKind::Other, "other.writable", 22),
            g(GuardKind::Other, "vault.writable", 0),
            g(GuardKind::Other, "vault.writable", 33),
        ];
        let site = |ep: &EntryPoint| {
            native_constraint_site(ep, "vault", &Constraint::Mut, &fallback)
                .0
                .start
        };
        // A real write by this account wins over any guard.
        assert_eq!(site(&ep), 40);
        // A write recorded at line 0 is a placeholder and is skipped.
        ep.writes = vec![w("other", 5), w("vault", 0)];
        assert_eq!(site(&ep), 33);
        // Without any write, only an Other guard named for this account at a real line counts.
        ep.writes = Vec::new();
        assert_eq!(site(&ep), 33);
        ep.guards.retain(|g| {
            g.span.start == 0 || g.detail != "vault.writable" || g.kind != GuardKind::Other
        });
        assert_eq!(site(&ep), 90);
    }

    #[test]
    fn disagreement_retains_field_and_key_inequality_on_callee_binding() {
        let mut all = BTreeSet::new();
        let callee = Relation::CalleeBinds {
            other: "miner_token_account".into(),
            callee: "spl_token::transfer".into(),
            text: "authority.key == source.owner".into(),
            at: crate::span::Span::new("src/lib.rs", 10, 10),
        };
        all.insert(callee.clone());
        assert_eq!(
            disagreement_relation_text(&callee, &all),
            "spl_token::transfer binds it to miner_token_account"
        );
        all.insert(Relation::FieldNeq {
            field: "unrelated_field".into(),
            target: "someone_else".into(),
        });
        all.insert(Relation::KeyNeq {
            a: "alpha".into(),
            b: "beta".into(),
        });
        assert_eq!(
            disagreement_relation_text(&callee, &all),
            "spl_token::transfer binds it to miner_token_account"
        );
        all.insert(Relation::FieldNeq {
            field: "token_vault_key".into(),
            target: "miner_token_account".into(),
        });
        assert_eq!(
            disagreement_relation_text(&callee, &all),
            "spl_token::transfer binds it to miner_token_account (with token_vault_key != miner_token_account.key())"
        );
        all.insert(Relation::KeyNeq {
            a: "miner_token_account".into(),
            b: "zeta".into(),
        });
        assert_eq!(
            disagreement_relation_text(&callee, &all),
            "spl_token::transfer binds it to miner_token_account (with miner_token_account.key() != zeta.key(), token_vault_key != miner_token_account.key())"
        );
        all.insert(Relation::KeyNeq {
            a: "miner".into(),
            b: "miner_token_account".into(),
        });
        assert_eq!(
            disagreement_relation_text(&callee, &all),
            "spl_token::transfer binds it to miner_token_account (with miner.key() != miner_token_account.key(), miner_token_account.key() != zeta.key(), token_vault_key != miner_token_account.key())"
        );
    }

    #[test]
    fn role_normalization_helpers_kill_mutants() {
        assert_eq!(camel_to_snake("OwnerCap"), "owner_cap");
        assert_eq!(camel_to_snake("admin"), "admin");
        assert_eq!(
            replace_ident_token("payer.key()", "", "signer"),
            "payer.key()"
        );
        assert_eq!(
            replace_ident_token(
                "payer.key() == owner && payer_2 == payer",
                "payer",
                "signer"
            ),
            "signer.key() == owner && payer_2 == signer"
        );
        assert_eq!(
            replace_ident_token("my_payer", "payer", "signer"),
            "my_payer"
        );

        let mut ep = entry_point();
        ep.accounts = vec![
            crate::ir::AccountParam {
                name: "admin_cap".into(),
                kind: crate::ir::AccountKind::Signer,
                writable: false,
                optional: false,
                constraints: vec![crate::ir::Constraint::Other {
                    name: "capability".into(),
                    value: "AdminCap".into(),
                }],
                span: Span::new("m.move", 1, 1),
            },
            crate::ir::AccountParam {
                name: "creator".into(),
                kind: crate::ir::AccountKind::Signer,
                writable: false,
                optional: false,
                constraints: vec![crate::ir::Constraint::Other {
                    name: "other".into(),
                    value: "Ignored".into(),
                }],
                span: Span::new("m.move", 1, 1),
            },
            crate::ir::AccountParam {
                name: "tx_sender".into(),
                kind: crate::ir::AccountKind::Signer,
                writable: false,
                optional: false,
                constraints: vec![],
                span: Span::new("m.move", 1, 1),
            },
        ];
        assert_eq!(
            normalize_disagreement_for_roles(
                Framework::Anchor,
                &ep,
                "owner == creator.key()".into()
            ),
            "owner == creator.key()"
        );
        assert_eq!(
            normalize_disagreement_for_roles(
                Framework::Move,
                &ep,
                "owner == creator.key() && cap == admin_cap.key() && s == tx_sender.key()".into()
            ),
            "owner == signer.key() && cap == admin_cap.key() && s == tx_sender.key()"
        );
    }

    #[test]
    fn an_owner_or_key_guard_pins_the_account_it_names() {
        let guard = |kind: &str, detail: &str| GuardFact {
            kind: kind.into(),
            detail: detail.into(),
            span: Span::new("src/a.rs", 1, 1),
            enforced_at: EnforcedAt::Handler,
        };
        for (kind, detail, pinned) in [
            ("owner-eq", "vault . owner == program_id", true),
            ("owner-eq", "vault.key == program_id", false),
            ("key-eq", "vault.key == expected", true),
            ("key-eq", "vault.owner == expected", false),
            ("require", "vault.owner == program_id", false),
        ] {
            assert_eq!(
                pins_the_account(&guard(kind, detail), "vault"),
                pinned,
                "{kind} {detail}"
            );
        }
    }
}
