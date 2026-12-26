use std::collections::{BTreeMap, BTreeSet};

use crate::frontend::syntax::{comparisons_required_when, macro_condition};
use crate::ir::{AccountParam, Bump, Constraint, EntryPoint, GuardKind, Program};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Relation {
    FieldEq {
        field: String,
        target: String,
    },
    FieldNeq {
        field: String,
        target: String,
    },
    KeyEq {
        a: String,
        b: String,
    },
    KeyNeq {
        a: String,
        b: String,
    },
    SeedsInclude {
        target: String,
    },
    TokenAuthority {
        target: String,
    },
    TokenMint {
        target: String,
    },
    AuthorizedBy {
        target: String,
    },
    CalleeBinds {
        other: String,
        callee: String,
        text: String,
        at: crate::span::Span,
    },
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
    pub relations: BTreeSet<Relation>,
    pub has_one: BTreeSet<String>,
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

    pub fn binds(&self, r: &Relation) -> bool {
        self.accounts
            .iter()
            .any(|a| a.relations.contains(r) || a.established.contains(r))
    }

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

fn apply_callee_contracts(ep: &EntryPoint, accounts: &mut [AccountRelations]) {
    for sink in &ep.sinks {
        let Some(contract) = crate::cpi_contracts::contract_for(&sink.kind, &sink.target) else {
            continue;
        };
        let account_of = |role: &str| {
            sink.args
                .iter()
                .find(|a| crate::cpi_contracts::role_of(contract, &a.role) == role)
                .map(|a| a.account.clone())
        };
        for v in contract.validates.iter().filter(|v| v.kind == "relation") {
            let [r1, r2] = v.between.as_slice() else {
                continue;
            };
            let (Some(a), Some(b)) = (account_of(r1), account_of(r2)) else {
                continue;
            };
            if a == b {
                continue;
            }
            for (this, other) in [(&a, &b), (&b, &a)] {
                if let Some(ar) = accounts.iter_mut().find(|x| &x.name == this) {
                    ar.relations.insert(Relation::CalleeBinds {
                        other: other.clone(),
                        callee: contract.callee.clone(),
                        text: v.text.clone(),
                        at: sink.span.clone(),
                    });
                }
            }
        }
    }
}

fn build_one(program: &Program, ep: &EntryPoint) -> InstructionRelations {
    let names: BTreeSet<String> = ep.accounts.iter().map(|a| a.name.clone()).collect();
    let mut accounts = Vec::new();
    for a in &ep.accounts {
        accounts.push(build_account(a, &names));
    }
    apply_callee_contracts(ep, &mut accounts);
    // A constraint written on one account can name another account as the owner
    // of the checked field (e.g. `executor.key() == record.load()?.executor` or
    // `authority.key().eq(&thread.authority)`). Attach each field relation only
    // to the named owner account when that account holds state, never by field
    // name coincidence onto an unrelated state account.
    for a in &ep.accounts {
        for c in &a.constraints {
            if let Constraint::Constraint { expr } = c {
                for (owner, rel) in field_relation_owners(expr, &names, false) {
                    if owner != a.name
                        && let Some(ar) = accounts.iter_mut().find(|x| x.name == owner)
                        && ar.state_type.is_some()
                    {
                        ar.relations.insert(rel);
                    }
                }
            }
        }
    }
    // Helper authorisation (`is_allowed_to_update_*`, `is_authorized_*`): the
    // helper's body is outside the attribute, and it may be defined in another
    // module. A constraint that calls such a helper with `signer.key()` binds
    // that signer to the state it guards (review E4, Kamino
    // `update_lending_market`).
    for a in &ep.accounts {
        for c in &a.constraints {
            if let Constraint::Constraint { expr } = c
                && looks_like_auth_helper(expr)
            {
                let compact: String = expr.chars().filter(|ch| !ch.is_whitespace()).collect();
                for target in &names {
                    if compact.contains(&format!("{target}.key()")) {
                        for ar in accounts.iter_mut().filter(|x| x.state_type.is_some()) {
                            ar.relations.insert(Relation::AuthorizedBy {
                                target: target.clone(),
                            });
                        }
                    }
                }
            }
        }
    }
    // Body guards can bind relations the attributes do not.
    for g in &ep.guards {
        if !matches!(
            g.kind,
            GuardKind::KeyEq | GuardKind::KeyNeq | GuardKind::AssignBinding
        ) {
            continue;
        }
        let established = g.kind == GuardKind::AssignBinding;
        let neq = g.kind == GuardKind::KeyNeq;
        for (owner, r) in parse_guards_owned(&g.detail, &names, neq) {
            for ar in &mut accounts {
                let attaches = match &owner {
                    Some(acct) if names.contains(acct) => ar.name == *acct,
                    _ => guard_attaches(program, ar, &r),
                };
                if attaches {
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
            // `Constraint::Signer` is already covered by `a.is_signer()` in the
            // initialiser; the arm was redundant and untestable.
            Constraint::Owner { .. } => out.owner_checked = true,
            Constraint::Address { expr } => {
                out.address_checked = true;
                let compact: String = expr.chars().filter(|c| !c.is_whitespace()).collect();
                // R5 E3: `address = config.treasury` pins this account to a
                // field of `config`, so it binds both accounts. Only a path
                // that is not a `.key()` call reads a field: its first segment
                // (after `ctx.accounts.`) is the account that holds it.
                let target = field_holder(&compact, names).or_else(|| key_target(&compact));
                if let Some(target) = target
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
                    out.has_one.insert(field.clone());
                    out.relations.insert(Relation::FieldEq {
                        field: field.clone(),
                        target: field.clone(),
                    });
                }
            }
            Constraint::Constraint { expr } => {
                // `constraint = a.x == b.key()` binds one relation; `a.x ==
                // b.key() && a.y == c.key()` binds two. A direction-dependent
                // `constraint = if zero_for_one { a == v0 } else { a == v1 }`
                // binds the account in every branch, so both branches are read
                // and their relations unioned (review E4).
                let rels = parse_guards(expr, names);
                let found = !rels.is_empty();
                let compact: String = expr.chars().filter(|c| !c.is_whitespace()).collect();
                for r in rels {
                    // R4 E1 (redesign class 3): `owner.key() == amm_config.owner`
                    // parses as `field = owner, target = owner` — the account and
                    // the field merely share a name. Writing that as a *state*
                    // relation on the account that holds the constraint makes
                    // SX01 treat a name coincidence as a relation every writer of
                    // `AmmConfig` must re-check, which is the R3 false-positive
                    // class. A field relation is only recorded here when the
                    // expression reads that field **of this account**
                    // (`vault.authority == authority.key()`), which is the
                    // legitimate shape and the one the rest of the lattice
                    // depends on.
                    if let Relation::FieldEq { field, target } = &r
                        && target == field
                        && !reads_own_field(&compact, &a.name, field)
                    {
                        continue;
                    }
                    out.relations.insert(r);
                }
                if !found && !has_comparison(expr) && a.writable && a.state_type().is_some() {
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

fn reads_own_field(compact: &str, account: &str, field: &str) -> bool {
    [
        format!("{account}.{field}"),
        format!("{account}.load()?.{field}"),
        format!("{account}.load().{field}"),
        format!("{account}.get()?.{field}"),
        format!("{account}.as_ref().{field}"),
        format!("{account}.as_ref()?.{field}"),
    ]
    .iter()
    .any(|needle| compact.contains(needle))
}

fn guard_attaches(program: &Program, ar: &AccountRelations, r: &Relation) -> bool {
    match r {
        Relation::FieldEq { field, target } | Relation::FieldNeq { field, target } => {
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
        Relation::FieldEq { field, target } | Relation::FieldNeq { field, target } => {
            target == account || field == account
        }
        Relation::KeyEq { a, b } | Relation::KeyNeq { a, b } => a == account || b == account,
        Relation::SeedsInclude { target }
        | Relation::TokenAuthority { target }
        | Relation::TokenMint { target }
        | Relation::AuthorizedBy { target } => target == account,
        Relation::CalleeBinds { other, .. } => other == account,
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

fn field_relation_owners(
    expr: &str,
    names: &BTreeSet<String>,
    default_neq: bool,
) -> Vec<(String, Relation)> {
    parse_guards_owned(expr, names, default_neq)
        .into_iter()
        .filter_map(|(owner, rel)| match (&rel, owner) {
            (Relation::FieldEq { .. } | Relation::FieldNeq { .. }, Some(o)) => Some((o, rel)),
            _ => None,
        })
        .collect()
}

fn looks_like_auth_helper(expr: &str) -> bool {
    let compact: String = expr.chars().filter(|c| !c.is_whitespace()).collect();
    [
        "is_allowed_to_",
        "is_authorized",
        "is_authorised",
        "authorized_to_",
    ]
    .iter()
    .any(|p| compact.contains(p))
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

pub fn parse_eq(text: &str, names: &BTreeSet<String>) -> Option<Relation> {
    parse_comparison(text, names).map(|(_, r)| r)
}

fn split_comparison(text: &str) -> Option<(&str, &str, bool)> {
    if let Some((l, r)) = text.split_once("==") {
        return Some((l, r, false));
    }
    if let Some((l, r)) = text.split_once("!=") {
        return Some((l, r, true));
    }
    for (pat, neq) in [(".eq(", false), (".ne(", true)] {
        if let Some((l, rest)) = text.split_once(pat)
            && let Some(r) = rest.strip_suffix(')')
        {
            return Some((l, r, neq));
        }
    }
    None
}

fn parse_comparison(text: &str, names: &BTreeSet<String>) -> Option<(Option<String>, Relation)> {
    let text = strip_annotation(text);
    let (left, right, neq) = split_comparison(&text)?;
    let (lb, lf, lk) = side_with_names(left, names)?;
    let (rb, rf, rk) = side_with_names(right, names)?;
    relation_from_sides_owned((lb, lf, lk), (rb, rf, rk), names, neq)
}

fn relation_from_sides_owned(
    (lb, lf, lk): (String, Option<String>, bool),
    (rb, rf, rk): (String, Option<String>, bool),
    names: &BTreeSet<String>,
    neq: bool,
) -> Option<(Option<String>, Relation)> {
    if let Some(ref field) = lf
        && (rk || rf.is_none())
        && names.contains(&rb)
    {
        let rel = if neq {
            Relation::FieldNeq {
                field: field.clone(),
                target: rb,
            }
        } else {
            Relation::FieldEq {
                field: field.clone(),
                target: rb,
            }
        };
        return Some((Some(lb), rel));
    }
    if let Some(ref field) = rf
        && (lk || lf.is_none())
        && names.contains(&lb)
    {
        let rel = if neq {
            Relation::FieldNeq {
                field: field.clone(),
                target: lb,
            }
        } else {
            Relation::FieldEq {
                field: field.clone(),
                target: lb,
            }
        };
        return Some((Some(rb), rel));
    }
    if lf.is_none() && rf.is_none() && names.contains(&lb) && names.contains(&rb) && lb != rb {
        let (a, b) = if lb <= rb { (lb, rb) } else { (rb, lb) };
        let rel = if neq {
            Relation::KeyNeq { a, b }
        } else {
            Relation::KeyEq { a, b }
        };
        return Some((None, rel));
    }
    None
}

fn strip_accounts_prefix<'a>(s: &'a str, names: &BTreeSet<String>) -> &'a str {
    for p in ["ctx.accounts.", "accounts.", "ctx."] {
        if let Some(rest) = s.strip_prefix(p) {
            return rest;
        }
    }
    if let Some(rest) = s.strip_prefix("self.")
        && (names.contains(rest) || rest.contains('.'))
    {
        return rest;
    }
    s
}

#[cfg(test)]
fn side(s: &str) -> Option<(String, Option<String>, bool)> {
    side_with_names(s, &BTreeSet::new())
}

fn side_with_names(s: &str, names: &BTreeSet<String>) -> Option<(String, Option<String>, bool)> {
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
    if s.ends_with(')') {
        // A method call that is not `.key()` (stripped above): its result is
        // not a state field. `list_state.get_rent_payer()` is the canonical
        // case; treating it as a field invents a relation (review E4).
        return None;
    }
    let stripped = strip_accounts_prefix(s, names);
    if names.contains(stripped) {
        return Some((stripped.to_string(), None, key));
    }
    if let Some((base, field)) = stripped.rsplit_once('.') {
        // `state.load()?`, `list.get_x()`: an accessor result is not a state
        // field. Rejecting it stops a pseudo-field relation (review E4).
        if field.contains('(') || field.contains('?') {
            return None;
        }
        let field = last_ident(field);
        if !field.is_empty() && names.contains(base) {
            return Some((base.to_string(), Some(field), key));
        }
        let base = base_account(base);
        if base.is_empty() || field.is_empty() {
            return None;
        }
        return Some((base, Some(field), key));
    }
    let base = last_ident(stripped);
    if base.is_empty() {
        None
    } else {
        Some((base, None, key))
    }
}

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
    parse_guards_owned(detail, names, false)
        .into_iter()
        .map(|(_, r)| r)
        .collect()
}

fn parse_guards_owned(
    detail: &str,
    names: &BTreeSet<String>,
    default_neq: bool,
) -> Vec<(Option<String>, Relation)> {
    let mut out = Vec::new();
    if has_comparison(detail) {
        let Some(cond) = parse_condition(detail) else {
            let conjuncts = strip_annotation(detail);
            let conjuncts = before_top_level_comma(&conjuncts);
            if !conjuncts.contains("||") {
                out.extend(
                    conjuncts
                        .split("&&")
                        .filter_map(|p| parse_comparison(p, names)),
                );
            }
            return out;
        };
        let required = comparisons_required_when(&cond, true, &BTreeMap::new());
        for c in required {
            let text = |e: &syn::Expr| quote::ToTokens::to_token_stream(e).to_string();
            let op = if c.required_equal { "==" } else { "!=" };
            let piece = format!("{}{op}{}", text(c.left), text(c.right));
            out.extend(parse_comparison(&piece, names));
        }
        return out;
    }
    let detail = strip_annotation(detail);
    // Macro token text keeps spaces (`a . key ()`); normalize before splitting.
    let detail: String = detail.chars().filter(|c| !c.is_whitespace()).collect();
    // require_keys_eq!(a.x, b.key(), Err) / require_keys_neq!(a.x, b.key(), Err):
    // same relation shapes as `constraint =`, preserving polarity.
    let parts: Vec<&str> = detail.split(',').collect();
    if parts.len() >= 2
        && let (Some(l), Some(r)) = (
            side_with_names(parts[0], names),
            side_with_names(parts[1], names),
        )
        && let Some(rel) = relation_from_sides_owned(l, r, names, default_neq)
    {
        out.push(rel);
    }
    out
}

fn has_comparison(text: &str) -> bool {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    ["==", "!=", ".eq(", ".ne("]
        .iter()
        .any(|op| compact.contains(op))
}

fn parse_condition(detail: &str) -> Option<syn::Expr> {
    let condition = detail.split('@').next().unwrap_or(detail);
    if !parses_on_a_small_stack(condition) {
        return None;
    }
    macro_condition(syn::parse_str(condition).ok()?)
}

fn parses_on_a_small_stack(text: &str) -> bool {
    const MAX_NESTING: usize = 24;
    let (mut open, mut prefix_operators) = (0usize, 0usize);
    for c in text.chars().filter(|c| !c.is_whitespace()) {
        match c {
            '(' | '[' | '{' => open += 1,
            ')' | ']' | '}' => open = open.saturating_sub(1),
            _ => {}
        }
        prefix_operators = match c {
            '!' | '*' | '&' | '-' => prefix_operators + 1,
            _ => 0,
        };
        if open + prefix_operators > MAX_NESTING {
            return false;
        }
    }
    true
}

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

fn field_holder(expr: &str, names: &BTreeSet<String>) -> Option<String> {
    let s = expr.trim().trim_start_matches(['&', '*']);
    let s = s.strip_prefix("ctx.accounts.").unwrap_or(s);
    if s.contains('(') || !s.contains('.') {
        return None;
    }
    let first = s.split('.').next()?;
    names.contains(first).then(|| first.to_string())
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
    #[test]
    fn reads_own_field_needs_that_account_and_that_field() {
        for expr in [
            "vault.authority==signer.key()",
            "vault.load()?.authority==signer.key()",
            "vault.load().authority==signer.key()",
            "vault.get()?.authority==signer.key()",
            "vault.as_ref().authority==signer.key()",
            "vault.as_ref()?.authority==signer.key()",
            "ctx.accounts.vault.authority==signer.key()",
        ] {
            assert!(reads_own_field(expr, "vault", "authority"), "{expr}");
        }
        // The account and the field merely share a name, or another account
        // holds the field, or another field of the account is read.
        assert!(!reads_own_field(
            "owner.key()==amm_config.owner",
            "owner",
            "owner"
        ));
        assert!(!reads_own_field(
            "other.authority==signer.key()",
            "vault",
            "authority"
        ));
        assert!(!reads_own_field(
            "vault.owner==signer.key()",
            "vault",
            "authority"
        ));
        assert!(!reads_own_field("", "vault", "authority"));
    }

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

    #[test]
    fn by_state_type_groups_relations_under_the_state_type() {
        // Kills the "by_state_type -> empty map" mutant: nothing else calls it.
        let p = parse_files(&[("src/lib.rs".into(), SRC.into())], None);
        let rels = build(&p);
        let grouped = by_state_type(&rels[0]);
        let vault = grouped.get("Vault").expect("Vault is keyed");
        assert!(vault.iter().any(|(acct, r)| acct == "vault"
            && *r
                == Relation::FieldEq {
                    field: "authority".into(),
                    target: "authority".into()
                }));
        assert!(
            by_state_type(&InstructionRelations {
                accounts: Vec::new(),
                role: Role::User,
            })
            .is_empty()
        );
    }

    #[test]
    fn seed_target_reads_keys_and_rejects_literals() {
        // Boundary cases for the seed-binding rule: a literal seed binds no
        // account, a key expression and a bare identifier do.
        assert_eq!(
            seed_target("authority.key().as_ref()"),
            Some("authority".into())
        );
        assert_eq!(seed_target("vault.key()"), Some("vault".into()));
        assert_eq!(seed_target("authority"), Some("authority".into()));
        assert_eq!(seed_target(" b\"vault\" "), None);
        assert_eq!(seed_target("\"vault\""), None);
        assert_eq!(seed_target("b\"v\".key()"), None);
        assert_eq!(seed_target("\"v\".key()"), None);
        assert_eq!(seed_target(""), None);
    }

    #[test]
    fn base_account_strips_an_accessor_chain() {
        assert_eq!(base_account("rebalance_record.load()?"), "rebalance_record");
        assert_eq!(base_account("state.as_ref()"), "state");
        assert_eq!(base_account("plain"), "plain");
        // A suffix that is not an accessor must terminate the loop (the
        // 600 s timeout mutant lives here).
        assert_eq!(base_account("not_a_chain"), "not_a_chain");
    }

    #[test]
    fn role_of_separates_admin_and_user_paths() {
        let p = parse_files(&[("src/lib.rs".into(), SRC.into())], None);
        let rels = build(&p);
        assert_eq!(rels[0].role, Role::Admin); // has_one = authority
        assert_eq!(rels[1].role, Role::Admin); // constraint = vault.authority == authority.key()
        assert!(is_authority_name("authority"));
        assert!(!is_authority_name("amount"));
    }

    // ---- direct unit tests for the relation lattice internals. These exist
    // to kill the mutation survivors in `relation_from_sides`, `side`,
    // `parse_guards`, `before_top_level_comma`, `seed_target`,
    // `guard_attaches`, `relation_mentions` and `role_of`.

    fn names(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn acct(name: &str) -> AccountRelations {
        AccountRelations {
            name: name.into(),
            ..Default::default()
        }
    }

    fn state_acct(name: &str, ty: &str) -> AccountRelations {
        AccountRelations {
            name: name.into(),
            state_type: Some(ty.into()),
            ..Default::default()
        }
    }

    #[test]
    fn lookup_helpers_filter_by_kind_and_state_type() {
        let mut vault = state_acct("vault", "Vault");
        vault.relations.insert(Relation::FieldEq {
            field: "authority".into(),
            target: "authority".into(),
        });
        vault.established.insert(Relation::KeyEq {
            a: "vault".into(),
            b: "mint".into(),
        });
        let ir = InstructionRelations {
            accounts: vec![vault],
            role: Role::User,
        };
        let enforced = Relation::FieldEq {
            field: "authority".into(),
            target: "authority".into(),
        };
        let established = Relation::KeyEq {
            a: "vault".into(),
            b: "mint".into(),
        };
        let absent = Relation::SeedsInclude {
            target: "nope".into(),
        };
        assert!(ir.enforces(&enforced));
        assert!(!ir.enforces(&established));
        assert!(!ir.enforces(&absent));
        assert!(ir.binds(&enforced));
        assert!(ir.binds(&established));
        assert!(!ir.binds(&absent));
        let state = ir.state_relations("Vault");
        assert_eq!(state.len(), 1);
        assert_eq!(state[0].0, "vault");
        assert!(ir.state_relations("Other").is_empty());
    }

    #[test]
    fn field_relations_propagate_only_to_state_accounts_that_own_the_field() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> { Ok(()) }
}
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(mut, constraint = record.x == signer.key() && record.y == signer.key())]
    pub record: Account<'info, Record>,
    #[account(mut)]
    pub mirror: Account<'info, Mirror>,
    pub signer: Signer<'info>,
}
#[account]
pub struct Record { pub x: Pubkey, pub y: Pubkey }
#[account]
pub struct Mirror { pub x: Pubkey }
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let rels = build(&p);
        let record = rels[0].account("record").unwrap();
        assert!(record.relations.contains(&Relation::FieldEq {
            field: "x".into(),
            target: "signer".into()
        }));
        assert!(record.relations.contains(&Relation::FieldEq {
            field: "y".into(),
            target: "signer".into()
        }));
        let mirror = rels[0].account("mirror").unwrap();
        // Mirror is a separate account; `record.x == signer.key()` belongs to
        // `record`, not to `mirror` by field-name coincidence.
        assert!(!mirror.relations.contains(&Relation::FieldEq {
            field: "x".into(),
            target: "signer".into()
        }));
        assert!(!mirror.relations.contains(&Relation::FieldEq {
            field: "y".into(),
            target: "signer".into()
        }));
    }

    #[test]
    fn a_body_only_key_guard_attaches_a_relation() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn c(ctx: Context<C>) -> Result<()> {
        require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key());
        Ok(())
    }
}
#[derive(Accounts)]
pub struct C<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub authority: Pubkey }
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let rels = build(&p);
        assert!(rels[0].enforces(&Relation::FieldEq {
            field: "authority".into(),
            target: "authority".into()
        }));
    }

    #[test]
    fn account_flags_come_from_types_and_constraints() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> { Ok(()) }
}
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    #[account(signer)]
    pub raw: AccountInfo<'info>,
    #[account(owner = crate::ID)]
    pub owned: UncheckedAccount<'info>,
    #[account(token::authority = authority)]
    pub tok: Account<'info, TokenAccount>,
    #[account(token::decimals = authority)]
    pub tok2: Account<'info, TokenAccount>,
    #[account(mint::decimals = authority)]
    pub tok3: Account<'info, Mint>,
    #[account(mint::authority = authority)]
    pub tok4: Account<'info, Mint>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub authority: Pubkey }
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let rels = build(&p);
        let vault = rels[0].account("vault").unwrap();
        assert!(vault.writable);
        assert!(vault.owner_checked);
        assert!(vault.discriminator);
        assert!(rels[0].account("raw").unwrap().signer);
        assert!(rels[0].account("owned").unwrap().owner_checked);
        let tok = rels[0].account("tok").unwrap();
        assert!(tok.owner_checked);
        assert!(tok.relations.contains(&Relation::TokenAuthority {
            target: "authority".into()
        }));
        // token::decimals / mint::decimals are not authority/mint relations.
        assert!(
            rels[0]
                .account("tok4")
                .unwrap()
                .relations
                .contains(&Relation::TokenAuthority {
                    target: "authority".into()
                })
        );
        for name in ["tok2", "tok3"] {
            let a = rels[0].account(name).unwrap();
            assert!(!a.relations.iter().any(|r| matches!(
                r,
                Relation::TokenAuthority { .. } | Relation::TokenMint { .. }
            )));
        }
    }

    #[test]
    fn helper_authorization_requires_a_writable_state_account() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> { Ok(()) }
}
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(constraint = { some_generic_helper(&data, authority.key()) })]
    pub data: Account<'info, Data>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Data { pub authority: Pubkey }
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let rels = build(&p);
        // Not writable: the conservative helper-authorization rule must not
        // invent a relation for it.
        assert!(!rels[0].enforces(&Relation::AuthorizedBy {
            target: "authority".into()
        }));
    }

    #[test]
    fn guard_attaches_picks_the_owning_state_account() {
        let p = parse_files(&[("src/lib.rs".into(), SRC.into())], None);
        let owning = state_acct("vault", "Vault");
        let r = Relation::FieldEq {
            field: "authority".into(),
            target: "authority".into(),
        };
        assert!(guard_attaches(&p, &owning, &r));
        assert!(guard_attaches(
            &p,
            &owning,
            &Relation::FieldEq {
                field: "authority".into(),
                target: "vault".into()
            }
        ));
        assert!(!guard_attaches(
            &p,
            &owning,
            &Relation::FieldEq {
                field: "missing".into(),
                target: "signer".into()
            }
        ));
        // A non-state account named as the target is not the carrier.
        assert!(!guard_attaches(&p, &acct("authority"), &r));
        // A key-equality relation attaches to either named account only.
        assert!(guard_attaches(
            &p,
            &acct("vault"),
            &Relation::KeyEq {
                a: "vault".into(),
                b: "mint".into()
            }
        ));
        assert!(!guard_attaches(
            &p,
            &acct("other"),
            &Relation::KeyEq {
                a: "vault".into(),
                b: "mint".into()
            }
        ));
    }

    #[test]
    fn relation_mentions_every_variant() {
        let f = Relation::FieldEq {
            field: "owner".into(),
            target: "target".into(),
        };
        let cb = Relation::CalleeBinds {
            other: "peer".into(),
            callee: "spl_token::transfer".into(),
            text: "t".into(),
            at: crate::span::Span::new("a.rs", 1, 1),
        };
        assert!(relation_mentions(&cb, "peer"));
        assert!(!relation_mentions(&cb, "stranger"));
        assert!(relation_mentions(&f, "target"));
        assert!(relation_mentions(&f, "owner"));
        assert!(!relation_mentions(&f, "other"));
        let k = Relation::KeyEq {
            a: "a".into(),
            b: "b".into(),
        };
        assert!(relation_mentions(&k, "a"));
        assert!(relation_mentions(&k, "b"));
        assert!(!relation_mentions(&k, "c"));
        for r in [
            Relation::SeedsInclude { target: "t".into() },
            Relation::TokenAuthority { target: "t".into() },
            Relation::TokenMint { target: "t".into() },
            Relation::AuthorizedBy { target: "t".into() },
        ] {
            assert!(relation_mentions(&r, "t"));
            assert!(!relation_mentions(&r, "u"));
        }
    }

    #[test]
    fn role_of_admin_and_user_boundaries() {
        let p = parse_files(&[("src/lib.rs".into(), SRC.into())], None);
        let ep = &p.entry_points[0];
        // A plain signer is a user path (`payer` is admin-named by rule).
        let mut viewer = acct("viewer");
        viewer.signer = true;
        assert_eq!(role_of(&p, ep, &[viewer]), Role::User);
        // An admin-named signer is admin-gated.
        let mut authority = acct("authority");
        authority.signer = true;
        assert_eq!(role_of(&p, ep, &[authority]), Role::Admin);
        // A signer carrying a relation is admin-gated even under a plain name.
        let mut bound = acct("viewer");
        bound.signer = true;
        bound.relations.insert(Relation::KeyEq {
            a: "viewer".into(),
            b: "vault".into(),
        });
        assert_eq!(role_of(&p, ep, &[bound]), Role::Admin);
        // A FieldEq on an authority field of a state type is admin-gated.
        let mut vault = state_acct("vault", "Vault");
        vault.relations.insert(Relation::FieldEq {
            field: "authority".into(),
            target: "someone".into(),
        });
        let mut viewer = acct("viewer");
        viewer.signer = true;
        assert_eq!(role_of(&p, ep, &[viewer, vault]), Role::Admin);
        // A FieldEq on a non-authority field is not.
        let mut vault = state_acct("vault", "Vault");
        vault.relations.insert(Relation::FieldEq {
            field: "total".into(),
            target: "someone".into(),
        });
        assert_eq!(role_of(&p, ep, &[vault]), Role::User);
        // The signer-name lookup must match the same account, not any account
        // that happens to be a token account.
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> { Ok(()) }
}
#[derive(Accounts)]
pub struct Go<'info> {
    pub tok: Account<'info, TokenAccount>,
    pub other: Signer<'info>,
}
"#;
        let tok_prog = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let tok_ep = &tok_prog.entry_points[0];
        let mut viewer = acct("viewer");
        viewer.signer = true;
        assert_eq!(role_of(&tok_prog, tok_ep, &[viewer]), Role::User);
    }

    #[test]
    fn relation_from_sides_covers_both_directions() {
        let n = names(&["a", "b", "signer"]);
        let rfs = |l: &str, r: &str| {
            relation_from_sides_owned(side(l).unwrap(), side(r).unwrap(), &n, false).map(|(_, r)| r)
        };
        assert_eq!(
            rfs("a.field", "b.key()"),
            Some(Relation::FieldEq {
                field: "field".into(),
                target: "b".into()
            })
        );
        // `b.key() == a.field`: the field is bound to b's key.
        assert_eq!(
            rfs("b.key()", "a.field"),
            Some(Relation::FieldEq {
                field: "field".into(),
                target: "b".into()
            })
        );
        // A bare account on the other side is still a binding.
        assert_eq!(
            rfs("a.field", "b"),
            Some(Relation::FieldEq {
                field: "field".into(),
                target: "b".into()
            })
        );
        // `b == a.field`: b is the account bound to a's field.
        assert_eq!(
            rfs("b", "a.field"),
            Some(Relation::FieldEq {
                field: "field".into(),
                target: "b".into()
            })
        );
        assert_eq!(
            rfs("a.key()", "b.key()"),
            Some(Relation::KeyEq {
                a: "a".into(),
                b: "b".into()
            })
        );
        // Same pair, reversed: the KeyEq is canonical (a <= b).
        assert_eq!(
            rfs("b.key()", "a.key()"),
            Some(Relation::KeyEq {
                a: "a".into(),
                b: "b".into()
            })
        );
        assert_eq!(rfs("a.key()", "a.key()"), None);
        assert_eq!(rfs("a.x", "b.y"), None); // two fields, neither a key
        assert_eq!(rfs("a.key()", "z.key()"), None); // z is not an account
        assert_eq!(rfs("z.field", "w.field"), None); // two fields, no key side
        // `a.key() == b` is a key equality between two known accounts.
        assert_eq!(
            rfs("a.key()", "b"),
            Some(Relation::KeyEq {
                a: "a".into(),
                b: "b".into()
            })
        );
    }

    #[test]
    fn side_trims_and_resolves_context_bases() {
        assert_eq!(
            side("{a.field}"),
            Some(("a".to_string(), Some("field".to_string()), false))
        );
        assert_eq!(side("(a.key())"), Some(("a".to_string(), None, true)));
        assert_eq!(side("&*a.key()"), Some(("a".to_string(), None, true)));
        assert_eq!(side("ctx.vault"), Some(("vault".to_string(), None, false)));
        assert_eq!(
            side("ctx.accounts.vault.key()"),
            Some(("vault".to_string(), None, true))
        );
        assert_eq!(side("a."), None);
        assert_eq!(side(".field"), None);
        assert_eq!(side(""), None);
        // An accessor result is not a state field.
        assert_eq!(side("state.load()?"), None);
        assert_eq!(side("state.load()"), None);
        assert_eq!(side("list.get_rent_payer()"), None);
    }

    #[test]
    fn parse_guards_reads_key_equality_forms() {
        let n = names(&["vault", "authority"]);
        assert_eq!(
            parse_guards("vault.authority,authority.key(),E", &n),
            vec![Relation::FieldEq {
                field: "authority".into(),
                target: "authority".into()
            }]
        );
        assert!(parse_guards("only_one", &n).is_empty());
        assert!(
            parse_guards("vault,authority,E", &n).contains(&Relation::KeyEq {
                a: "authority".into(),
                b: "vault".into()
            })
        );
    }

    #[test]
    fn before_top_level_comma_respects_nesting() {
        assert_eq!(before_top_level_comma("a,b"), "a");
        assert_eq!(before_top_level_comma("abc"), "abc");
        assert_eq!(before_top_level_comma("a(b,c),d"), "a(b,c)");
        assert_eq!(before_top_level_comma("{a,b},c"), "{a,b}");
        assert_eq!(before_top_level_comma("[a,b],c"), "[a,b]");
        assert_eq!(before_top_level_comma("a{b}c,d"), "a{b}c");
        assert_eq!(before_top_level_comma("f(a,(b,c),d),e"), "f(a,(b,c),d)");
    }

    #[test]
    fn seed_target_accepts_underscored_identifiers() {
        assert_eq!(seed_target("my_vault"), Some("my_vault".into()));
        assert_eq!(
            seed_target("my_vault.key().as_ref()"),
            Some("my_vault".into())
        );
        assert_eq!(seed_target("a[0]"), None);
    }

    #[test]
    fn an_associated_token_constraint_binds_the_authority() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn a(ctx: Context<A>) -> Result<()> { Ok(()) }
}
#[derive(Accounts)]
pub struct A<'info> {
    pub authority: Signer<'info>,
    #[account(
        init,
        payer = authority,
        associated_token::mint = mint,
        associated_token::authority = authority,
    )]
    pub token: Account<'info, TokenAccount>,
    pub mint: Account<'info, Mint>,
}
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let rels = build(&p);
        assert!(
            rels[0].enforces(&Relation::TokenAuthority {
                target: "authority".into()
            }),
            "`associated_token::authority` binds like `token::authority`"
        );
    }

    #[test]
    fn side_unwraps_a_braced_expression_before_rejecting_a_method_call() {
        // The braces are stripped before the method-call rejection, so a braced
        // call result is rejected for the same reason an unbraced one is.
        assert_eq!(side("{f()}"), None);
        assert_eq!(
            side("{a.field}"),
            Some(("a".into(), Some("field".into()), false))
        );
    }

    #[test]
    fn side_rejects_a_field_name_carrying_a_question_mark() {
        // A `?` in a field position is an accessor result, not a state field.
        assert_eq!(side("state.bump?"), None);
        assert_eq!(
            side("state.total"),
            Some(("state".into(), Some("total".into()), false))
        );
    }

    #[test]
    fn a_direction_dependent_attribute_constraint_binds_in_every_branch() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn swap(ctx: Context<Swap>) -> Result<()> { Ok(()) }
}
#[derive(Accounts)]
pub struct Swap<'info> {
    #[account(
        constraint = if zero_for_one {
            input_vault.key() == pool.token_vault_0
        } else {
            input_vault.key() == pool.token_vault_1
        }
    )]
    pub input_vault: Account<'info, TokenAccount>,
    pub pool: Account<'info, Pool>,
    pub zero_for_one: Signer<'info>,
}
#[account]
pub struct Pool { pub token_vault_0: Pubkey, pub token_vault_1: Pubkey }
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let rels = build(&p);
        let pool = rels[0].account("pool").unwrap();
        for field in ["token_vault_0", "token_vault_1"] {
            assert!(
                pool.relations.contains(&Relation::FieldEq {
                    field: field.into(),
                    target: "input_vault".into()
                }),
                "{field} not bound: {:?}",
                pool.relations
            );
        }
    }

    #[test]
    fn a_direction_dependent_body_require_binds_in_every_branch() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn swap(ctx: Context<Swap>) -> Result<()> {
        require!(
            if zero_for_one {
                ctx.input_vault.key() == pool.token_vault_0
                    && ctx.output_vault.key() == pool.token_vault_1
            } else {
                ctx.input_vault.key() == pool.token_vault_1
                    && ctx.output_vault.key() == pool.token_vault_0
            },
            ErrorCode::Bad
        );
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Swap<'info> {
    pub input_vault: Account<'info, TokenAccount>,
    pub output_vault: Account<'info, TokenAccount>,
    pub pool: Account<'info, Pool>,
    pub zero_for_one: Signer<'info>,
}
#[account]
pub struct Pool { pub token_vault_0: Pubkey, pub token_vault_1: Pubkey }
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let rels = build(&p);
        let pool = rels[0].account("pool").unwrap();
        for (field, target) in [
            ("token_vault_0", "input_vault"),
            ("token_vault_1", "input_vault"),
            ("token_vault_0", "output_vault"),
            ("token_vault_1", "output_vault"),
        ] {
            assert!(
                pool.relations.contains(&Relation::FieldEq {
                    field: field.into(),
                    target: target.into()
                }),
                "{field} == {target} not bound: {:?}",
                pool.relations
            );
        }
    }

    #[test]
    fn a_constraint_binds_the_owner_even_when_the_state_type_is_external() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn settle(ctx: Context<Settle>) -> Result<()> { Ok(()) }
}
#[derive(Accounts)]
pub struct Settle<'info> {
    #[account(constraint = executor.key() == record.load()?.executor)]
    pub executor: UncheckedAccount<'info>,
    pub record: AccountLoader<'info, ExternalRecord>,
}
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let rels = build(&p);
        let record = rels[0].account("record").unwrap();
        assert!(
            record.relations.contains(&Relation::FieldEq {
                field: "executor".into(),
                target: "executor".into()
            }),
            "{:?}",
            record.relations
        );
    }

    #[test]
    fn a_rejecting_if_in_an_impl_method_binds_the_authority() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> {
        ctx.accounts.group.require_admin(*ctx.accounts.signer.key)?;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(mut)]
    pub group: Account<'info, Group>,
    pub signer: Signer<'info>,
}
#[account]
pub struct Group { pub admin: Pubkey }
impl Group {
    pub fn require_admin(&self, signer: Pubkey) -> Result<()> {
        if self.admin != signer {
            return err!(ErrorCode::Unauthorized);
        }
        Ok(())
    }
}
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let rels = build(&p);
        let group = rels[0].account("group").unwrap();
        assert!(
            group.relations.contains(&Relation::FieldEq {
                field: "admin".into(),
                target: "signer".into()
            }),
            "{:?}",
            group.relations
        );
    }

    #[test]
    fn a_helper_authorisation_constraint_binds_the_signer_to_the_state() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn update(ctx: Context<Update>) -> Result<()> { Ok(()) }
}
#[derive(Accounts)]
pub struct Update<'info> {
    #[account(constraint = is_allowed_to_update_lending_market(signer.key(), &market)?)]
    pub signer: Signer<'info>,
    #[account(mut)]
    pub market: AccountLoader<'info, Market>,
}
#[account]
pub struct Market { pub owner: Pubkey }
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let rels = build(&p);
        let market = rels[0].account("market").unwrap();
        assert!(
            market.relations.contains(&Relation::AuthorizedBy {
                target: "signer".into()
            }),
            "{:?}",
            market.relations
        );
    }

    #[test]
    fn parse_eq_returns_the_relation_a_comparison_states() {
        let n = names(&["vault", "authority"]);
        assert_eq!(
            parse_eq("vault.authority == authority.key()", &n),
            Some(Relation::FieldEq {
                field: "authority".into(),
                target: "authority".into()
            })
        );
        assert_eq!(
            parse_eq("vault.key() == authority.key()", &n),
            Some(Relation::KeyEq {
                a: "authority".into(),
                b: "vault".into()
            })
        );
        assert_eq!(parse_eq("only_one", &n), None);
    }

    #[test]
    fn method_form_comparisons_in_guards_are_read() {
        let n = names(&["vault", "authority"]);
        assert_eq!(
            parse_guards("vault.authority.eq(&authority.key())", &n),
            vec![Relation::FieldEq {
                field: "authority".into(),
                target: "authority".into()
            }]
        );
        let ne = parse_guards("vault.authority.ne(&authority.key())", &n);
        assert_eq!(
            ne,
            vec![Relation::FieldNeq {
                field: "authority".into(),
                target: "authority".into()
            }],
            "{ne:?}"
        );
        assert_eq!(
            parse_guards("vault.key().eq(&authority.key())", &n),
            vec![Relation::KeyEq {
                a: "authority".into(),
                b: "vault".into()
            }]
        );
    }

    #[test]
    fn a_body_guard_owned_by_one_state_account_is_not_copied_onto_another() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn settle(ctx: Context<Settle>) -> Result<()> {
        require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key());
        ctx.accounts.pool.total += 1;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Settle<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    #[account(mut)]
    pub pool: Account<'info, Pool>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub authority: Pubkey }
#[account]
pub struct Pool { pub authority: Pubkey, pub total: u64 }
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let rels = build(&p);
        let want = Relation::FieldEq {
            field: "authority".into(),
            target: "authority".into(),
        };
        let vault = rels[0].account("vault").unwrap();
        let pool = rels[0].account("pool").unwrap();
        assert!(vault.relations.contains(&want), "{vault:?}");
        assert!(
            !pool.relations.contains(&want),
            "pool does not hold the checked field of vault: {pool:?}"
        );
    }

    #[test]
    fn a_field_relation_whose_target_differs_from_the_field_name_is_kept() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn update(ctx: Context<Update>) -> Result<()> { Ok(()) }
}
#[derive(Accounts)]
pub struct Update<'info> {
    #[account(mut, constraint = vault.authority == admin.key())]
    pub vault: Account<'info, Vault>,
    pub admin: Signer<'info>,
}
#[account]
pub struct Vault { pub authority: Pubkey }
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let rels = build(&p);
        let want = Relation::FieldEq {
            field: "authority".into(),
            target: "admin".into(),
        };
        let vault = rels[0].account("vault").unwrap();
        assert!(
            vault.relations.contains(&want),
            "vault.authority == admin.key() binds authority to admin: {vault:?}"
        );
    }

    #[test]
    fn a_field_name_coincidence_on_a_constraint_is_not_a_relation_but_an_own_field_read_is() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> { Ok(()) }
    pub fn own(ctx: Context<Own>) -> Result<()> { Ok(()) }
    pub fn other_target(ctx: Context<OtherTarget>) -> Result<()> { Ok(()) }
}
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(mut, constraint = owner.key() == amm_config.owner)]
    pub owner: Account<'info, Vault>,
    pub amm_config: Account<'info, Vault>,
}
#[derive(Accounts)]
pub struct Own<'info> {
    #[account(mut, constraint = vault.authority == authority.key())]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[derive(Accounts)]
pub struct OtherTarget<'info> {
    #[account(mut, constraint = vault.authority == signer.key())]
    pub vault: Account<'info, Vault>,
    pub signer: Signer<'info>,
}
#[account]
pub struct Vault { pub owner: Pubkey, pub authority: Pubkey }
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let rels = build(&p);
        let owner = rels[0].account("owner").unwrap();
        assert!(
            !owner.relations.contains(&Relation::FieldEq {
                field: "owner".into(),
                target: "owner".into()
            }),
            "{:?}",
            owner.relations
        );
        let vault = rels[1].account("vault").unwrap();
        assert!(
            vault.relations.contains(&Relation::FieldEq {
                field: "authority".into(),
                target: "authority".into()
            }),
            "{:?}",
            vault.relations
        );
        let vault2 = rels[2].account("vault").unwrap();
        assert!(
            vault2.relations.contains(&Relation::FieldEq {
                field: "authority".into(),
                target: "signer".into()
            }),
            "{:?}",
            vault2.relations
        );
    }

    #[test]
    fn self_prefixed_accounts_and_composite_paths_preserve_key_inequality() {
        let names: BTreeSet<String> = ["miner", "miner_token_account", "stake.mm", "stake.miner"]
            .into_iter()
            .map(String::from)
            .collect();
        let neq = parse_guards_owned(
            "self.miner.token_vault_key, self.miner_token_account",
            &names,
            true,
        );
        assert_eq!(
            neq,
            vec![(
                Some("miner".to_string()),
                Relation::FieldNeq {
                    field: "token_vault_key".to_string(),
                    target: "miner_token_account".to_string(),
                }
            )]
        );
        let comp = parse_guards_owned("self.stake.miner.authority, self.stake.mm", &names, false);
        assert_eq!(
            comp,
            vec![(
                Some("stake.miner".to_string()),
                Relation::FieldEq {
                    field: "authority".to_string(),
                    target: "stake.mm".to_string(),
                }
            )]
        );
    }

    #[test]
    fn the_small_stack_limit_counts_brackets_and_prefix_operators() {
        const DEEPEST: usize = 24;
        for (piece, closer) in [("(", ")"), ("[ ", "]"), ("{", "}"), ("! ", ""), ("&", "")] {
            let nested = |times: usize| format!("{}a{}", piece.repeat(times), closer.repeat(times));
            assert!(super::parses_on_a_small_stack(&nested(DEEPEST)), "{piece}");
            assert!(
                !super::parses_on_a_small_stack(&nested(DEEPEST + 1)),
                "{piece}"
            );
        }
        assert!(super::parses_on_a_small_stack(&"(!a)".repeat(DEEPEST + 1)));
        assert!(!super::parses_on_a_small_stack(
            "((((((((((((!!!!!!!!!!!!!a"
        ));
    }

    #[test]
    fn a_condition_that_cannot_be_parsed_binds_only_without_an_or() {
        let names = ["vault", "authority"].map(String::from).into();
        let bound = |detail: &str| super::parse_guards_owned(detail, &names, false).len();
        assert_eq!(bound("vault.authority == authority.key() && a b"), 1);
        assert_eq!(bound("vault.authority == authority.key() || a b"), 0);
    }
}
