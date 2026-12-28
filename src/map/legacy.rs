use std::collections::{BTreeMap, BTreeSet};

use super::{
    AccountMap, AccountStatus, Binding, ConstraintFact, DISAGREEMENT_NOTE, Disagreement, GuardFact,
    MAJORITY, MINORITY_NOTE, Site, constraint_detail, constraint_kind, kind_name,
};
use crate::checks::{EnforcedAt, Enforcement};
use crate::ir::{AccountKind, Constraint, EntryPoint, Framework, GuardKind, Program};
use crate::relations::{InstructionRelations, Relation};
use crate::span::Span;

pub(super) fn accounts(
    program: &Program,
    ep: &EntryPoint,
    ir: &InstructionRelations,
) -> Vec<AccountMap> {
    let native_fw = matches!(program.framework, Framework::Native | Framework::Pinocchio);
    let mut maps = Vec::new();
    for a in &ep.accounts {
        let rel = ir.account(&a.name);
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
                    enforcement: Enforcement::Always,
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
                enforcement: Enforcement::Always,
                also_at: Vec::new(),
            })
            .collect();
        for relation in rel.iter().flat_map(|r| &r.relations) {
            if let Relation::CalleeBinds {
                callee, text, at, ..
            } = relation
            {
                guards.push(GuardFact {
                    kind: "cpi-callee".to_string(),
                    detail: format!("{callee}: {text}"),
                    span: at.clone(),
                    enforced_at: EnforcedAt::CpiCallee,
                    enforcement: Enforcement::Always,
                    also_at: Vec::new(),
                });
            }
        }
        let mut bound: BTreeSet<(String, String)> = BTreeSet::new();
        for relation in rel.iter().flat_map(|r| &r.relations) {
            bound.extend(bindings_of(relation));
        }
        for g in &guards {
            for other in &ep.accounts {
                if other.name != a.name && mentions_account(&g.detail, &other.name) {
                    bound.insert((other.name.clone(), format!("guard `{}`", g.kind)));
                }
            }
        }
        for other in &ep.accounts {
            if other.name == a.name {
                continue;
            }
            for relation in ir.account(&other.name).iter().flat_map(|r| &r.relations) {
                for (account, via) in bindings_of(relation) {
                    if account == a.name && !bound.iter().any(|(b, _)| *b == other.name) {
                        bound.insert((
                            other.name.clone(),
                            format!("{via}, declared on {}", other.name),
                        ));
                    }
                }
            }
        }
        bound.retain(|(account, _)| *account != a.name);
        let passed_to_unread_helper = ep.unknowns.iter().any(|u| {
            u.reason.starts_with(UNRESOLVED_HELPER) && u.reason.contains(&format!("`{}`", a.name))
        });
        let unbound = bound.is_empty()
            && !passed_to_unread_helper
            && !a.is_signer()
            && !implicitly_checked(&a.kind)
            && constraints
                .iter()
                .all(|c| matches!(c.kind.as_str(), "mut" | "other"))
            && !guards.iter().any(|g| pins_the_account(g, &a.name));
        maps.push(AccountMap {
            name: a.name.clone(),
            kind: kind_name(&a.kind),
            writable: a.writable,
            signer: a.is_signer(),
            optional: a.optional,
            span: a.span.clone(),
            by_type: None,
            constraints,
            guards,
            compared: Vec::new(),
            status: if unbound {
                AccountStatus::Unbound
            } else if passed_to_unread_helper && bound.is_empty() {
                AccountStatus::Unknown
            } else if bound.is_empty() {
                AccountStatus::Checked
            } else {
                AccountStatus::Bound
            },
            bound_to: bound
                .into_iter()
                .map(|(account, via)| Binding {
                    account,
                    via,
                    span: a.span.clone(),
                    enforcement: Enforcement::Always,
                    also_at: Vec::new(),
                })
                .collect(),
            unbound,
            examined: if unbound {
                super::examined(ep)
            } else {
                Vec::new()
            },
            unresolved: Vec::new(),
            passed_to: Vec::new(),
        });
    }
    maps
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

const UNRESOLVED_HELPER: &str = "unresolved helper call ";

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

pub(super) fn disagreements(
    program: &Program,
    rels: &[InstructionRelations],
) -> (Vec<Disagreement>, Vec<Disagreement>) {
    type StateInCrate = (String, String);
    let state_of = |i: usize, ty: &str| -> StateInCrate {
        let file = &program.entry_points[i].span.file;
        let crate_root = file.find("src/").map_or("", |at| &file[..at]);
        (ty.to_string(), crate_root.to_string())
    };
    let mut enforced: BTreeMap<(StateInCrate, String), BTreeMap<usize, String>> = BTreeMap::new();
    let mut writers: BTreeMap<StateInCrate, BTreeMap<usize, String>> = BTreeMap::new();
    let mut establishes: BTreeSet<(usize, StateInCrate, String)> = BTreeSet::new();

    for (i, ep) in program.entry_points.iter().enumerate() {
        for a in &ep.accounts {
            let Some(ty) = a.state_type() else { continue };
            if a.writable && !a.has(|c| matches!(c, Constraint::Init { .. })) {
                writers
                    .entry(state_of(i, ty))
                    .or_default()
                    .insert(i, a.name.clone());
            }
        }
        for ar in &rels[i].accounts {
            let Some(ty) = &ar.state_type else { continue };
            for rel in &ar.relations {
                if matches!(rel, Relation::FieldNeq { .. } | Relation::KeyNeq { .. }) {
                    continue;
                }
                let text = normalize_disagreement_for_roles(
                    program.framework,
                    ep,
                    disagreement_relation_text(rel, &ar.relations),
                );
                enforced
                    .entry((state_of(i, ty), text))
                    .or_default()
                    .insert(i, ar.name.clone());
            }
            for rel in &ar.established {
                let text =
                    normalize_disagreement_for_roles(program.framework, ep, relation_text(rel));
                establishes.insert((i, state_of(i, ty), text));
            }
        }
    }

    let written_fields = |i: usize| -> BTreeSet<&str> {
        program.entry_points[i]
            .writes
            .iter()
            .map(|w| w.field.as_str())
            .collect()
    };
    let moves_value =
        |i: usize| -> bool { program.entry_points[i].sinks.iter().any(super::moves_value) };
    let (mut common, mut rare) = (Vec::new(), Vec::new());
    for ((state, rel), enforced_in) in &enforced {
        let Some(eps) = writers.get(state) else {
            continue;
        };
        let guarded_fields: BTreeSet<&str> = enforced_in
            .keys()
            .flat_map(|i| written_fields(*i))
            .collect();
        let does_alike = |i: usize| {
            guarded_fields.is_empty()
                || written_fields(i)
                    .iter()
                    .any(|field| guarded_fields.contains(field))
                || moves_value(i) && enforced_in.keys().any(|j| moves_value(*j))
        };
        let missing: Vec<Site> = eps
            .iter()
            .filter(|(i, _)| {
                !enforced_in.contains_key(i)
                    && !establishes.contains(&(**i, state.clone(), rel.clone()))
            })
            .map(|(&i, account)| Site {
                instruction: program.entry_points[i].name.clone(),
                account: account.clone(),
                partner: None,
                span: program.entry_points[i].span.clone(),
                condition: None,
                examined: super::examined(&program.entry_points[i]),
            })
            .collect();
        if missing.is_empty() {
            continue;
        }
        let mut enforced_list: Vec<Site> = enforced_in
            .iter()
            .map(|(&i, account)| Site {
                instruction: program.entry_points[i].name.clone(),
                account: account.clone(),
                partner: None,
                span: program.entry_points[i].span.clone(),
                condition: None,
                examined: Vec::new(),
            })
            .collect();
        enforced_list.sort();
        let is_common = enforced_list.len() * MAJORITY >= enforced_list.len() + missing.len()
            && eps
                .keys()
                .any(|i| !enforced_in.contains_key(i) && does_alike(*i));
        let entry = Disagreement {
            state_type: state.0.clone(),
            relation: rel.clone(),
            enforced_in: enforced_list,
            missing_in: missing,
            sometimes_in: Vec::new(),
            unknown_in: Vec::new(),
            note: if is_common {
                DISAGREEMENT_NOTE
            } else {
                MINORITY_NOTE
            }
            .to_string(),
        };
        if is_common { &mut common } else { &mut rare }.push(entry);
    }
    (common, rare)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::{Map, build};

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
            enforcement: Enforcement::Always,
            also_at: Vec::new(),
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
