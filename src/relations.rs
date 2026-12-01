//! Normalised relation lattice (review item R1-3).
//!
//! One relation set per (instruction, account), built from every way the code
//! can bind an account: `has_one`, `constraint = a.x == b.key()`, `address`,
//! seeds that include another key, `token::authority`/`token::mint`, and body
//! guards (`require_keys_eq!`, `require!(a.x == b.key())`, an `if` on a key).
//!
//! SX01 and SX02 both consume this instead of re-reading attributes, so a
//! relation enforced by a different mechanism is not reported as missing. A
//! relation that the parser cannot normalise is simply absent; the body
//! `Unknown` accounts for that, and an absent relation is never invented.

use std::collections::{BTreeMap, BTreeSet};

use crate::ir::{AccountParam, Bump, Constraint, EntryPoint, GuardKind, Program};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Relation {
    /// `state.field == target.key()` (or `target` for a bare account key).
    FieldEq { field: String, target: String },
    /// Two account keys are equal.
    KeyEq { a: String, b: String },
    /// A PDA seed includes `target.key()`.
    SeedsInclude { target: String },
    /// `token::authority = target`.
    TokenAuthority { target: String },
    /// `token::mint = target`.
    TokenMint { target: String },
    /// A `constraint = { .. }` block that authorises `target.key()` through a
    /// helper (`is_signer_authorized(&a, .., authority.key())`). The exact
    /// state field is inside the helper; treating it as a binding is the
    /// conservative direction (it suppresses a hypothesis, never invents one).
    AuthorizedBy { target: String },
}

#[derive(Debug, Clone, Default)]
pub struct AccountRelations {
    pub name: String,
    pub state_type: Option<String>,
    pub writable: bool,
    pub signer: bool,
    pub owner_checked: bool,
    pub address_checked: bool,
    pub seeded: bool,
    pub canonical_bump: bool,
    pub bump_expr: Option<String>,
    pub discriminator: bool,
    /// Checks: attribute constraints, `require*`, `if` guards.
    pub relations: BTreeSet<Relation>,
    /// Establishments: `state.field = target.key()` in the body. These bind
    /// for this instruction but are not omissions a sibling must re-check.
    pub established: BTreeSet<Relation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Admin,
    User,
}

#[derive(Debug, Clone)]
pub struct InstructionRelations {
    pub accounts: Vec<AccountRelations>,
    pub role: Role,
}

impl InstructionRelations {
    pub fn account(&self, name: &str) -> Option<&AccountRelations> {
        self.accounts.iter().find(|a| a.name == name)
    }

    pub fn enforces(&self, r: &Relation) -> bool {
        self.accounts.iter().any(|a| a.relations.contains(r))
    }

    /// Enforced or established by this instruction.
    pub fn binds(&self, r: &Relation) -> bool {
        self.accounts
            .iter()
            .any(|a| a.relations.contains(r) || a.established.contains(r))
    }

    /// Relations on a state type, with the account that carries them.
    pub fn state_relations(&self, ty: &str) -> Vec<(String, Relation)> {
        let mut out = Vec::new();
        for a in &self.accounts {
            if a.state_type.as_deref() != Some(ty) {
                continue;
            }
            for r in &a.relations {
                out.push((a.name.clone(), r.clone()));
            }
        }
        out
    }
}

pub fn build(program: &Program) -> Vec<InstructionRelations> {
    program
        .entry_points
        .iter()
        .map(|ep| build_one(program, ep))
        .collect()
}

fn build_one(program: &Program, ep: &EntryPoint) -> InstructionRelations {
    let names: BTreeSet<String> = ep.accounts.iter().map(|a| a.name.clone()).collect();
    let mut accounts = Vec::new();
    for a in &ep.accounts {
        accounts.push(build_account(a, &names));
    }
    // A constraint written on the target account (`executor.key() ==
    // record.load()?.executor`) binds the state account's field too. Attach
    // field relations to any state account in this instruction that owns the
    // field.
    let snapshot = accounts.clone();
    for ar in &mut accounts {
        let Some(ty) = &ar.state_type else { continue };
        let Some(state) = program.state_types.iter().find(|s| &s.name == ty) else {
            continue;
        };
        for src in &snapshot {
            if src.name == ar.name {
                continue;
            }
            for r in src.relations.iter().chain(src.established.iter()) {
                if let Relation::FieldEq { field, .. } = r
                    && state.fields.iter().any(|f| &f.name == field)
                {
                    ar.relations.insert(r.clone());
                }
            }
        }
    }
    // Body guards can bind relations the attributes do not.
    for g in &ep.guards {
        if !matches!(g.kind, GuardKind::KeyEq | GuardKind::AssignBinding) {
            continue;
        }
        let established = g.kind == GuardKind::AssignBinding;
        for r in parse_guards(&g.detail, &names) {
            for ar in &mut accounts {
                if guard_attaches(program, ar, &r) {
                    if established {
                        ar.established.insert(r.clone());
                    } else {
                        ar.relations.insert(r.clone());
                    }
                }
            }
        }
    }
    let role = role_of(program, ep, &accounts);
    InstructionRelations { accounts, role }
}

#[allow(clippy::collapsible_if, clippy::collapsible_match)]
fn build_account(a: &AccountParam, names: &BTreeSet<String>) -> AccountRelations {
    let mut out = AccountRelations {
        name: a.name.clone(),
        state_type: a.state_type().map(str::to_string),
        writable: a.writable,
        signer: a.is_signer(),
        // A typed account's deserialiser enforces the owning program.
        owner_checked: a.kind.auto_owner_and_discriminator(),
        discriminator: a.kind.auto_owner_and_discriminator(),
        ..Default::default()
    };
    if a.kind.is_token() {
        out.owner_checked = true;
    }
    for c in &a.constraints {
        match c {
            Constraint::Signer => out.signer = true,
            Constraint::Owner { .. } => out.owner_checked = true,
            Constraint::Address { expr } => {
                out.address_checked = true;
                let compact: String = expr.chars().filter(|c| !c.is_whitespace()).collect();
                if let Some(target) = key_target(&compact)
                    && names.contains(&target)
                {
                    out.relations.insert(Relation::KeyEq {
                        a: a.name.clone(),
                        b: target,
                    });
                }
            }
            Constraint::HasOne { field } => {
                if names.contains(field) {
                    out.relations.insert(Relation::FieldEq {
                        field: field.clone(),
                        target: field.clone(),
                    });
                }
            }
            Constraint::Constraint { expr } => {
                // `a.x == b.key() && a.y == c.key()` is two relations, not one.
                let mut found = false;
                for conjunct in expr.split("&&") {
                    if let Some(r) = parse_eq(conjunct, names) {
                        out.relations.insert(r);
                        found = true;
                    }
                }
                if !found && a.writable && a.state_type().is_some() {
                    // A helper-based authorization: any account whose `.key()`
                    // appears in the constraint is treated as authorised. This
                    // covers `is_signer_authorized(&a, .., authority.key())`
                    // without pretending to know the helper's body.
                    let compact: String = expr.chars().filter(|c| !c.is_whitespace()).collect();
                    for target in names {
                        if compact.contains(&format!("{target}.key()")) {
                            out.relations.insert(Relation::AuthorizedBy {
                                target: target.clone(),
                            });
                        }
                    }
                }
            }
            Constraint::Seeds {
                seeds,
                bump,
                bump_expr,
            } => {
                out.seeded = true;
                out.canonical_bump = matches!(bump, Bump::Canonical);
                out.bump_expr = bump_expr.clone();
                for s in seeds {
                    if let Some(target) = seed_target(s)
                        && names.contains(&target)
                    {
                        out.relations.insert(Relation::SeedsInclude { target });
                    }
                }
            }
            Constraint::Token {
                namespace,
                key,
                value,
            } => {
                if (namespace == "token" || namespace == "associated_token" || namespace == "mint")
                    && (key == "authority" || key == "mint")
                {
                    if let Some(target) = ident_target(value)
                        && names.contains(&target)
                    {
                        out.relations.insert(if key == "authority" {
                            Relation::TokenAuthority { target }
                        } else {
                            Relation::TokenMint { target }
                        });
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// A body guard usually writes `state.field, signer.key()`. Attach the
/// relation to the state account that owns the field, not to the signer that
/// happens to be named in it; otherwise the lattice records the binding on the
/// wrong account and the generators still fire.
fn guard_attaches(program: &Program, ar: &AccountRelations, r: &Relation) -> bool {
    match r {
        Relation::FieldEq { field, target } => {
            if ar.name == *target && ar.state_type.is_none() {
                // Keep the target side too: a signer-to-signer binding is
                // symmetric enough for the baseline checks.
                return false;
            }
            if let Some(ty) = &ar.state_type
                && let Some(state) = program.state_types.iter().find(|s| &s.name == ty)
                && state.fields.iter().any(|f| &f.name == field)
            {
                return true;
            }
            ar.name == *target
        }
        other => relation_mentions(other, &ar.name),
    }
}

fn relation_mentions(r: &Relation, account: &str) -> bool {
    match r {
        Relation::FieldEq { field, target } => target == account || field == account,
        Relation::KeyEq { a, b } => a == account || b == account,
        Relation::SeedsInclude { target }
        | Relation::TokenAuthority { target }
        | Relation::TokenMint { target }
        | Relation::AuthorizedBy { target } => target == account,
    }
}

fn role_of(program: &Program, ep: &EntryPoint, accounts: &[AccountRelations]) -> Role {
    let admin_names = [
        "authority",
        "owner",
        "admin",
        "admin_authority",
        "governance",
        "manager",
        "operator",
        "treasury",
        "payer",
    ];
    let signer_is_admin = accounts.iter().any(|a| {
        a.signer
            && (admin_names.contains(&a.name.as_str())
                || !a.relations.is_empty()
                || ep
                    .accounts
                    .iter()
                    .find(|p| p.name == a.name)
                    .map(|p| p.kind.is_token())
                    .unwrap_or(false))
    });
    if signer_is_admin {
        return Role::Admin;
    }
    // A relation target that is an authority field on the state type also
    // marks the instruction admin-gated.
    for a in accounts {
        let Some(t) = &a.state_type else { continue };
        let Some(state) = program.state_types.iter().find(|s| &s.name == t) else {
            continue;
        };
        for r in &a.relations {
            if let Relation::FieldEq { field, .. } = r
                && state
                    .fields
                    .iter()
                    .any(|f| &f.name == field && is_authority_name(&f.name))
            {
                return Role::Admin;
            }
        }
    }
    Role::User
}

pub fn is_authority_name(name: &str) -> bool {
    matches!(
        name,
        "authority"
            | "owner"
            | "admin"
            | "admin_authority"
            | "governance"
            | "treasury"
            | "paused_by"
            | "manager"
            | "operator"
    )
}

/// Parse `a.field == b.key()` / `a.key() == b.key()` / `a.field == b`.
pub fn parse_eq(text: &str, names: &BTreeSet<String>) -> Option<Relation> {
    let text = strip_annotation(text);
    let (left, right) = text.split_once("==")?;
    let (lb, lf, lk) = side(left)?;
    let (rb, rf, rk) = side(right)?;

    relation_from_sides((lb, lf, lk), (rb, rf, rk), names)
}

fn relation_from_sides(
    (lb, lf, lk): (String, Option<String>, bool),
    (rb, rf, rk): (String, Option<String>, bool),
    names: &BTreeSet<String>,
) -> Option<Relation> {
    if let Some(ref field) = lf
        && (rk || rf.is_none())
        && names.contains(&rb)
    {
        return Some(Relation::FieldEq {
            field: field.clone(),
            target: rb,
        });
    }
    if let Some(ref field) = rf
        && (lk || lf.is_none())
        && names.contains(&lb)
    {
        return Some(Relation::FieldEq {
            field: field.clone(),
            target: lb,
        });
    }
    if lf.is_none() && rf.is_none() && names.contains(&lb) && names.contains(&rb) && lb != rb {
        let (a, b) = if lb <= rb { (lb, rb) } else { (rb, lb) };
        return Some(Relation::KeyEq { a, b });
    }
    None
}

/// `(base, Some(field), key)`: `a.field` -> `(a, Some(field), false)`;
/// `a.key()` -> `(a, None, true)`; `a` -> `(a, None, false)`.
fn side(s: &str) -> Option<(String, Option<String>, bool)> {
    let s = s.trim().trim_matches(|c| c == '{' || c == '}').trim();
    // Strip one wrapping paren pair, but never the `()` of `.key()`.
    let s = match s.strip_prefix('(').and_then(|x| x.strip_suffix(')')) {
        Some(inner) => inner.trim(),
        None => s,
    };
    let s = s.trim_start_matches(['&', '*']).trim();
    let (s, key) = if let Some(stripped) = s.strip_suffix(".key()") {
        (stripped, true)
    } else {
        (s, false)
    };
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Some((base, field)) = s.rsplit_once('.') {
        let base = base_account(base);
        let field = last_ident(field);
        if base.is_empty() || field.is_empty() {
            return None;
        }
        // `ctx.input_vault.key()`, `ctx.accounts.input_vault.key()`: the base
        // is the account field, not the Context/Accounts struct.
        if base == "ctx" || base == "accounts" {
            return Some((field, None, key));
        }
        return Some((base, Some(field), key));
    }
    let base = last_ident(s);
    if base.is_empty() {
        None
    } else {
        Some((base, None, key))
    }
}

/// `rebalance_record.load()?.executor` -> base `rebalance_record`: strip the
/// accessor chain that sits between an account and its field.
fn base_account(base: &str) -> String {
    let mut b = base.trim().to_string();
    loop {
        let mut changed = false;
        for suffix in [
            ".load()?",
            ".load()",
            ".get()?",
            ".get()",
            ".as_ref()?",
            ".as_ref()",
            ".unwrap()",
            ".unwrap()?",
            ".try_into()?",
        ] {
            if let Some(stripped) = b.strip_suffix(suffix) {
                b = stripped.to_string();
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    last_ident(&b)
}

fn parse_guards(detail: &str, names: &BTreeSet<String>) -> Vec<Relation> {
    let detail = strip_annotation(detail);
    // Macro token text keeps spaces (`a . key ()`); normalize before splitting.
    let detail: String = detail.chars().filter(|c| !c.is_whitespace()).collect();
    let mut out = Vec::new();
    if detail.contains("==") {
        // `require!(if c { a == b && c == d } else { .. }, Err)` carries
        // several equalities; extract every conjunct, not just the first.
        let cond = before_top_level_comma(&detail);
        // Braces and the `if`/`else` keywords separate equalities; treat them
        // as conjunct separators so both branches are read.
        let cond = cond
            .replace("else", "&&")
            .replace("if", "&&")
            .replace(['{', '}'], "&&");
        for piece in cond.split("&&").flat_map(|p| p.split("||")) {
            if let Some(r) = parse_eq(piece, names) {
                out.push(r);
            }
        }
        return out;
    }
    // require_keys_eq!(a.x, b.key(), Err): same relation shapes as
    // `constraint =`, so a field binding counts however it is written.
    let parts: Vec<&str> = detail.split(',').collect();
    if parts.len() >= 2
        && let (Some(l), Some(r)) = (side(parts[0]), side(parts[1]))
        && let Some(rel) = relation_from_sides(l, r, names)
    {
        out.push(rel);
    }
    out
}

/// The condition of `require!(cond, Err)`: text before the first comma that is
/// not inside braces, brackets or parentheses.
fn before_top_level_comma(s: &str) -> &str {
    let mut depth = 0i32;
    for (i, c) in s.char_indices() {
        match c {
            '{' | '(' | '[' => depth += 1,
            '}' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => return &s[..i],
            _ => {}
        }
    }
    s
}

fn strip_annotation(text: &str) -> String {
    text.split('@').next().unwrap_or(text).replace(' ', "")
}

fn last_ident(s: &str) -> String {
    s.rsplit(|c: char| !(c.is_alphanumeric() || c == '_'))
        .find(|p| !p.is_empty())
        .unwrap_or("")
        .to_string()
}

fn key_target(expr: &str) -> Option<String> {
    let s = expr.trim();
    let s = s.strip_suffix(".key()").unwrap_or(s);
    let s = s.strip_suffix(".key()?").unwrap_or(s);
    let s = s.trim_start_matches(['&', '*']).trim();
    let s = match s.strip_prefix('(').and_then(|x| x.strip_suffix(')')) {
        Some(inner) => inner.trim(),
        None => s,
    };
    let t = last_ident(s);
    if t.is_empty() { None } else { Some(t) }
}

fn ident_target(expr: &str) -> Option<String> {
    let t = last_ident(expr.trim());
    if t.is_empty() { None } else { Some(t) }
}

/// Seed expressions that bind another account: `x.key()`, `x.key().as_ref()`,
/// or a bare account identifier. Literal byte strings yield None.
fn seed_target(expr: &str) -> Option<String> {
    let s = expr.replace(' ', "");
    if s.contains("b\"") || s.starts_with('"') {
        return None;
    }
    if let Some(target) = s.split(".key()").next()
        && s.contains(".key()")
    {
        return ident_target(target);
    }
    if s.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return ident_target(&s);
    }
    None
}

/// Convenience: relations grouped by state type, for generators.
pub fn by_state_type(rels: &InstructionRelations) -> BTreeMap<String, Vec<(String, Relation)>> {
    let mut out: BTreeMap<String, Vec<(String, Relation)>> = BTreeMap::new();
    for a in &rels.accounts {
        if let Some(t) = &a.state_type {
            for r in &a.relations {
                out.entry(t.clone())
                    .or_default()
                    .push((a.name.clone(), r.clone()));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::anchor::parse_files;

    const SRC: &str = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn a(ctx: Context<A>) -> Result<()> { Ok(()) }
    pub fn b(ctx: Context<B>) -> Result<()> {
        require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key());
        Ok(())
    }
}
#[derive(Accounts)]
pub struct A<'info> {
    #[account(mut, has_one = authority @ ErrorCode::Bad)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[derive(Accounts)]
pub struct B<'info> {
    #[account(mut, constraint = vault.authority == authority.key())]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub authority: Pubkey, pub total: u64 }
"#;

    #[test]
    fn has_one_and_constraint_produce_the_same_relation() {
        let p = parse_files(&[("src/lib.rs".into(), SRC.into())], None);
        let rels = build(&p);
        let want = Relation::FieldEq {
            field: "authority".into(),
            target: "authority".into(),
        };
        assert!(rels[0].enforces(&want), "{:?}", rels[0]);
        assert!(rels[1].enforces(&want), "{:?}", rels[1]);
    }

    #[test]
    fn conjuncts_and_helper_authorization_produce_relations() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn a(ctx: Context<A>) -> Result<()> { Ok(()) }
    pub fn b(ctx: Context<B>) -> Result<()> { Ok(()) }
}
#[derive(Accounts)]
pub struct A<'info> {
    #[account(
        mut,
        constraint = order.pool_id == pool.key() && order.owner == owner.key()
    )]
    pub order: Account<'info, Order>,
    pub pool: Account<'info, Pool>,
    pub owner: Signer<'info>,
}
#[derive(Accounts)]
pub struct B<'info> {
    #[account(
        mut,
        constraint = { let a = vault.load()?; is_signer_authorized(&a, authority.key()) }
    )]
    pub vault: AccountLoader<'info, Vault>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Order { pub pool_id: Pubkey, pub owner: Pubkey }
#[account]
pub struct Pool { pub id: Pubkey }
#[account]
pub struct Vault { pub authority: Pubkey }
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let rels = build(&p);
        assert!(rels[0].enforces(&Relation::FieldEq {
            field: "pool_id".into(),
            target: "pool".into()
        }));
        assert!(rels[0].enforces(&Relation::FieldEq {
            field: "owner".into(),
            target: "owner".into()
        }));
        assert!(rels[1].enforces(&Relation::AuthorizedBy {
            target: "authority".into()
        }));
    }

    #[test]
    fn every_equality_in_a_require_is_extracted() {
        let names: BTreeSet<String> = ["pool", "owner", "order"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let rels = parse_guards(
            "if c { order.pool_id == pool.key() && order.owner == owner.key() } else { order.pool_id == pool.key() } , E",
            &names,
        );
        assert!(rels.contains(&Relation::FieldEq {
            field: "pool_id".into(),
            target: "pool".into()
        }));
        assert!(rels.contains(&Relation::FieldEq {
            field: "owner".into(),
            target: "owner".into()
        }));
    }

    #[test]
    fn address_and_mint_constraints_bind_accounts() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> { Ok(()) }
}
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(address = mint.key())]
    pub token: Account<'info, TokenAccount>,
    #[account(mint::mint = mint)]
    pub mint: Account<'info, Mint>,
    pub authority: Signer<'info>,
}
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let rels = build(&p);
        assert!(rels[0].account("token").unwrap().address_checked);
        assert!(rels[0].enforces(&Relation::KeyEq {
            a: "token".into(),
            b: "mint".into()
        }));
        assert!(rels[0].enforces(&Relation::TokenMint {
            target: "mint".into()
        }));
    }

    #[test]
    fn seeds_and_token_authority_bind_accounts() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn a(ctx: Context<A>) -> Result<()> { Ok(()) }
}
#[derive(Accounts)]
pub struct A<'info> {
    #[account(seeds = [b"v", authority.key().as_ref()], bump)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
    #[account(token::authority = authority)]
    pub token: Account<'info, TokenAccount>,
}
#[account]
pub struct Vault { pub authority: Pubkey }
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let rels = build(&p);
        assert!(rels[0].enforces(&Relation::SeedsInclude {
            target: "authority".into()
        }));
        assert!(rels[0].enforces(&Relation::TokenAuthority {
            target: "authority".into()
        }));
    }
}
