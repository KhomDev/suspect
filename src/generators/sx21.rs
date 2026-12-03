//! SX21: privileged-state and authority lifecycle (`access-control`).
//!
//! Two rules, both about an authority a program stores and later trusts:
//!
//! 1. **Authority write with no bound signer.** An instruction writes an
//!    identity-typed field whose name says it is an authority (`authority`,
//!    `admin`, `mint_authority`, `freeze_authority`, ...) on a writable state
//!    account, and no signer passed by that instruction is bound to the field
//!    (no `has_one = field` with a `Signer`, no `field == signer.key()`
//!    constraint or body guard, no helper authorisation on the signer). Anyone
//!    who can reach the instruction can then overwrite the privileged slot.
//!
//! 2. **Mint/freeze authority left set where sibling paths revoke it.** Some
//!    instruction of the program revokes a mint or freeze authority
//!    (`set_authority(.., None)`); a creation path that establishes the same
//!    authority and does not revoke it is the deviant. This is the
//!    cross-instruction shape SX01 cannot express (the relation is a CPI
//!    argument, not a constraint).
//!
//! Rule 2 reads the resolved handler text rather than the IR because the IR
//! normalises CPI *targets*, not their arguments (see `docs/generators.md`,
//! "SX21 known limits"). It is deterministic: the text is part of the IR.

use std::collections::BTreeMap;

use crate::facts::Facts;
use crate::generators::is_authority_field;
use crate::hypothesis::{Evidence, Hypothesis, Prior, Status};
use crate::ir::{AccountParam, Constraint, EntryPoint, Program, StateType};
use crate::relations::{self, InstructionRelations, Relation};

pub fn generate(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    let mut out = Vec::new();
    out.extend(authority_writes(program, facts));
    out.extend(mint_lifecycle(program, facts));
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// Rule 1: a write to a privileged field with no signer bound to it.
fn authority_writes(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    if !crate::params::flag("SX21.authority_write") {
        return Vec::new();
    }
    let rels = relations::build(program);
    let mut out = Vec::new();
    for (i, ep) in program.entry_points.iter().enumerate() {
        if ep.accounts.is_empty() {
            continue;
        }
        for a in &ep.accounts {
            let Some(ty) = a.state_type() else { continue };
            // `init` establishes the authority; the instruction that sets it
            // legitimately may have no previous holder to check. SX08 owns the
            // initialisation risks.
            if !a.writable || a.has(|c| matches!(c, Constraint::Init { .. })) {
                continue;
            }
            let Some(state) = program.state_types.iter().find(|s| s.name == ty) else {
                continue;
            };
            let written = written_fields(ep, &a.name);
            for field in written {
                if !is_privileged_field(state, &field) {
                    continue;
                }
                if authority_bound(&rels[i], &a.name, &field) {
                    continue;
                }
                let sink = facts.sink_ref_field(
                    ep,
                    Some(ty),
                    Some(&field),
                    "instruction rewrites a privileged field but reaches no value sink and feeds none",
                );
                let mut rank_features = BTreeMap::new();
                rank_features.insert(
                    "sink_reach".to_string(),
                    if sink.is_reached() { 1.0 } else { 0.0 },
                );
                let signers: Vec<String> = ep
                    .accounts
                    .iter()
                    .filter(|x| x.is_signer())
                    .map(|x| x.name.clone())
                    .collect();
                out.push(
                    Hypothesis {
                        id: String::new(),
                        generator: "SX21".into(),
                        mechanism: "signer-missing".into(),
                        assumption: format!(
                            "`{}` assumes only the current holder can change `{}.{}`.",
                            ep.name, ty, field
                        ),
                        inversion: format!(
                            "A caller who supplies the writable `{}` account calls `{}` and replaces `{}` without presenting the stored authority; the new holder is whoever the call names.",
                            a.name, ep.name, field
                        ),
                        where_: super::spans_with(ep, std::slice::from_ref(&a.span)),
                        entry_points: vec![ep.name.clone()],
                        attacker_capability: format!(
                            "a writable `{}` account they can pass to `{}`{}",
                            ty,
                            ep.name,
                            if signers.is_empty() {
                                String::new()
                            } else {
                                format!(", and a signer (`{}`) that is never bound to `{}`", signers.join("`, `"), field)
                            }
                        ),
                        sink,
                        evidence: vec![
                            Evidence {
                                claim: format!(
                                    "`{}` writes the privileged field `{}.{}`",
                                    ep.name, ty, field
                                ),
                                span: ep.span.clone(),
                            },
                            Evidence {
                                claim: format!(
                                    "no signer in `{}` is bound to `{}.{}`: no `has_one`, no key equality and no helper authorisation binds it",
                                    ep.name, ty, field
                                ),
                                span: a.span.clone(),
                            },
                        ],
                        falsifier: format!(
                            "Call `{}` with a `{}` whose `{}` is a key the caller does not control. If the call fails, or a helper it calls rejects a signer that is not the stored `{}`, the hypothesis is dead.",
                            ep.name, ty, field, field
                        ),
                        kill_conditions: vec![
                            format!("a helper called by `{}` authorises the stored `{}`", ep.name, field),
                            format!("`{}` is unreachable for a caller who does not already hold `{}`", ep.name, field),
                            "a committed test pins the unguarded write as intended (an admin migration path with an upstream check)".to_string(),
                        ],
                        priors: vec![Prior {
                            name: "privileged_field".into(),
                            value: field.clone(),
                            note: format!("identity-typed field of `{ty}`"),
                        }],
                        rank_score: 0.0,
                        rank_features,
                        filters: Vec::new(),
                        status: Status::Open,
                        rank_position: 0,
                        within_budget: true,
                        experimental: false,
                        gate: None,
                    }
                    .with_stable_id(),
                );
            }
        }
    }
    out
}

/// Fields of `account` the entry point writes, deduplicated in source order.
fn written_fields(ep: &EntryPoint, account: &str) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for w in &ep.writes {
        if w.account == account && seen.insert(w.field.clone()) {
            out.push(w.field.clone());
        }
    }
    out
}

/// A privileged field: named like an authority and typed as a key.
fn is_privileged_field(state: &StateType, field: &str) -> bool {
    let Some(f) = state.fields.iter().find(|f| f.name == field) else {
        return false;
    };
    let ty = f.ty.trim();
    let identity = ty == "Pubkey" || ty.starts_with("Pubkey") || ty.contains("Pubkey");
    if crate::params::flag("SX21.identity_only") && !identity {
        return false;
    }
    let lower = field.to_ascii_lowercase();
    is_authority_field(field)
        || lower.contains("authority")
        || lower.contains("admin")
        || lower.contains("updater")
        || lower.contains("manager")
}

/// Whether some signer the instruction passes is bound to `account.field`.
fn authority_bound(ir: &InstructionRelations, account: &str, field: &str) -> bool {
    let Some(ar) = ir.account(account) else {
        return false;
    };
    let signer = |name: &str| ir.account(name).map(|a| a.signer).unwrap_or(false);
    // `has_one = field` checks `account.field == <account named field>.key()`;
    // it binds only when that account is a signer.
    if ar.has_one.contains(field) && signer(field) {
        return true;
    }
    for r in &ar.relations {
        let binds = match r {
            Relation::FieldEq { field: f, target } => f == field && signer(target),
            Relation::KeyEq { a, b } => {
                (a == field || b == field) && (signer(a) || signer(b))
                    || (signer(a) && b == account)
                    || (signer(b) && a == account)
            }
            Relation::AuthorizedBy { target } => signer(target),
            _ => false,
        };
        if binds {
            return true;
        }
    }
    // A body guard on the signer alone (`require!(signer.key() == ..)`) is not
    // a binding to this field; only a relation that names the field or the
    // account counts, which the lattice above already encodes.
    false
}

/// Rule 2: a creation path that leaves a mint/freeze authority set where a
/// sibling path revokes it.
fn mint_lifecycle(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    if !crate::params::flag("SX21.mint_lifecycle") {
        return Vec::new();
    }
    let revokers: Vec<&EntryPoint> = program
        .entry_points
        .iter()
        .filter(|ep| ep.body_resolved && revokes_an_authority(program, ep))
        .collect();
    if revokers.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for ep in program.entry_points.iter() {
        if !ep.body_resolved {
            continue;
        }
        for a in &ep.accounts {
            if !a.has(|c| matches!(c, Constraint::Init { .. })) {
                continue;
            }
            let Some(key) = established_authority(a) else {
                continue;
            };
            if revokes_an_authority(program, ep) {
                continue;
            }
            let ty = a.state_type().unwrap_or("(mint)").to_string();
            let sink = facts.sink_ref(
                ep,
                Some(&ty),
                "creation path reaches no value sink and feeds none",
            );
            let mut rank_features = BTreeMap::new();
            rank_features.insert(
                "sink_reach".to_string(),
                if sink.is_reached() { 1.0 } else { 0.0 },
            );
            rank_features.insert("revoking_siblings".to_string(), revokers.len() as f64);
            let mut evidence = vec![
                Evidence {
                    claim: format!(
                        "`{}` initialises `{}` with a mint `{}` that is not revoked on this path",
                        ep.name, a.name, key
                    ),
                    span: a.span.clone(),
                },
                Evidence {
                    claim: format!(
                        "`{}` does not issue a `set_authority(.., None)` for it",
                        ep.name
                    ),
                    span: ep.span.clone(),
                },
            ];
            for r in revokers.iter().take(4) {
                evidence.push(Evidence {
                    claim: format!("sibling `{}` revokes a mint or freeze authority", r.name),
                    span: r.span.clone(),
                });
            }
            out.push(
                Hypothesis {
                    id: String::new(),
                    generator: "SX21".into(),
                    mechanism: "signer-missing".into(),
                    assumption: format!(
                        "`{}` assumes the mint `{}` it creates is never abused by its holder.",
                        ep.name, key
                    ),
                    inversion: format!(
                        "The authority `{}` keeps over the mint created by `{}` can freeze or mint against holders after the pool exists; the program's own migration paths revoke the same authority.",
                        key, ep.name
                    ),
                    where_: super::sx01::hypothesis_spans(ep),
                    entry_points: vec![ep.name.clone()],
                    attacker_capability: format!(
                        "control of the `{}` authority of the mint created by `{}` (a compromised or malicious admin key, or the PDA if the program signs for it)",
                        key, ep.name
                    ),
                    sink,
                    evidence,
                    falsifier: format!(
                        "Create the pool through `{}`, then call the mint's freeze/mint authority after creation. If the call fails because the authority was revoked (or was never set), the hypothesis is dead.",
                        ep.name
                    ),
                    kill_conditions: vec![
                        format!("the authority is revoked by `{}` in a way the scan cannot see (a CPI argument)", ep.name),
                        "the authority is intentionally retained and documented as a migration window".to_string(),
                    ],
                    priors: vec![Prior {
                        name: "revoking_siblings".into(),
                        value: revokers.len().to_string(),
                        note: "instructions that do revoke".into(),
                    }],
                    rank_score: 0.0,
                    rank_features,
                    filters: Vec::new(),
                    status: Status::Open,
                    rank_position: 0,
                    within_budget: true,
                    experimental: false,
                    gate: None,
                }
                .with_stable_id(),
            );
        }
    }
    out
}

/// The mint/freeze authority an `init` account establishes, when it names one.
fn established_authority(a: &AccountParam) -> Option<String> {
    for c in &a.constraints {
        if let Constraint::Token {
            namespace,
            key,
            value,
        } = c
            && namespace == "mint"
            && (key == "authority" || key == "freeze_authority")
            && !value.is_empty()
            && value != "signer"
        {
            return Some(format!("{key} = {value}"));
        }
    }
    None
}

/// Whether the resolved handler text of `ep` issues a `set_authority(None)`.
fn revokes_an_authority(program: &Program, ep: &EntryPoint) -> bool {
    let mut spans: Vec<&crate::span::Span> = ep.handler_spans.iter().collect();
    spans.push(&ep.span);
    for span in spans {
        let Some((_, text)) = program.sources.iter().find(|(p, _)| p == &span.file) else {
            continue;
        };
        for (n, line) in text.lines().enumerate() {
            let line_no = n as u32 + 1;
            if line_no < span.start || line_no > span.end {
                continue;
            }
            if line.contains("set_authority") && line.contains("None") {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::anchor::parse_files;

    fn prog(src: &str) -> Program {
        parse_files(&[("src/lib.rs".into(), src.into())], None)
    }

    fn run(src: &str) -> Vec<Hypothesis> {
        let p = prog(src);
        let f = Facts::build(&p);
        generate(&p, &f)
    }

    const HEADER: &str =
        "use anchor_lang::prelude::*;\n#[program]\npub mod demo {\n use super::*;\n";

    #[test]
    fn a_privileged_field_is_an_authority_named_key() {
        let p = prog(
            "#[account]\npub struct S { pub authority: Pubkey, pub fee_bps: u64, pub mint_authority: Pubkey, pub paused: bool }\n",
        );
        let s = &p.state_types[0];
        assert!(is_privileged_field(s, "authority"));
        assert!(is_privileged_field(s, "mint_authority"));
        assert!(!is_privileged_field(s, "fee_bps"));
        assert!(!is_privileged_field(s, "paused"));
        assert!(!is_privileged_field(s, "missing"));
    }

    #[test]
    fn an_unbound_authority_write_fires_and_a_has_one_binds_it() {
        let unbound = format!(
            "{HEADER} pub fn set(ctx: Context<Set>, new_authority: Pubkey) -> Result<()> {{ ctx.accounts.pool.authority = new_authority; Ok(()) }} }}\n\
             #[derive(Accounts)]\npub struct Set<'info> {{ #[account(mut)] pub pool: Account<'info, Pool>, pub approver: Signer<'info> }}\n\
             #[account]\npub struct Pool {{ pub authority: Pubkey }}\n"
        );
        assert_eq!(run(&unbound).len(), 1, "unbound write must fire");

        let bound = format!(
            "{HEADER} pub fn set(ctx: Context<Set>, new_authority: Pubkey) -> Result<()> {{ ctx.accounts.pool.authority = new_authority; Ok(()) }} }}\n\
             #[derive(Accounts)]\npub struct Set<'info> {{ #[account(mut, has_one = authority)] pub pool: Account<'info, Pool>, pub authority: Signer<'info> }}\n\
             #[account]\npub struct Pool {{ pub authority: Pubkey }}\n"
        );
        assert!(run(&bound).is_empty(), "has_one + Signer binds the field");
    }

    #[test]
    fn an_init_account_is_left_to_sx08() {
        let src = format!(
            "{HEADER} pub fn make(ctx: Context<Make>) -> Result<()> {{ ctx.accounts.pool.authority = ctx.accounts.payer.key(); Ok(()) }} }}\n\
             #[derive(Accounts)]\npub struct Make<'info> {{ #[account(init, payer = payer, space = 40)] pub pool: Account<'info, Pool>, #[account(mut)] pub payer: Signer<'info>, pub system_program: Program<'info, System> }}\n\
             #[account]\npub struct Pool {{ pub authority: Pubkey }}\n"
        );
        assert!(
            run(&src).is_empty(),
            "init establishes; it is not an unbound rewrite"
        );
    }

    #[test]
    fn the_mint_rule_needs_a_revoking_sibling() {
        let with_revoke = format!(
            "{HEADER} pub fn create(ctx: Context<Create>) -> Result<()> {{ Ok(()) }}\n\
             pub fn migrate(ctx: Context<Migrate>) -> Result<()> {{ token::set_authority(cpi, AuthorityType::FreezeAccount, None)?; Ok(()) }} }}\n\
             #[derive(Accounts)]\npub struct Create<'info> {{ #[account(init, payer = payer, mint::decimals = 6, mint::freeze_authority = payer)] pub mint: Account<'info, Mint>, #[account(mut)] pub payer: Signer<'info>, pub system_program: Program<'info, System> }}\n\
             #[derive(Accounts)]\npub struct Migrate<'info> {{ #[account(mut)] pub mint: Account<'info, Mint> }}\n"
        );
        let out = run(&with_revoke);
        assert_eq!(out.len(), 1, "one creation path leaves the authority set");
        assert_eq!(out[0].entry_points, vec!["create".to_string()]);

        // A program that never revokes has no deviant sibling. Both bodies are
        // resolved here, so `body_resolved` cannot be what gates the rule: the
        // creator would become its own "revoking sibling" and be reported
        // against itself.
        let without = with_revoke.replace(
            "token::set_authority(cpi, AuthorityType::FreezeAccount, None)?; Ok(())",
            "Ok(())",
        );
        assert_ne!(without, with_revoke, "the fixture line moved");
        let p = prog(&without);
        assert_eq!(
            p.entry_points.len(),
            2,
            "the non-revoking fixture must still parse: {:?}",
            p.unknowns
        );
        assert!(
            p.entry_points.iter().all(|e| e.body_resolved),
            "both bodies resolve: {:?}",
            p.unknowns
        );
        assert!(
            generate(&p, &Facts::build(&p)).is_empty(),
            "a program that never revokes has no deviant sibling"
        );
    }

    #[test]
    fn a_revoke_is_a_set_authority_call_with_none() {
        let p = prog(&format!(
            "{HEADER} pub fn migrate(ctx: Context<Migrate>) -> Result<()> {{ token::set_authority(cpi, AuthorityType::MintTokens, None)?; Ok(()) }}\n\
             pub fn only_some(ctx: Context<Migrate>) -> Result<()> {{ token::set_authority(cpi, AuthorityType::MintTokens, Some(key))?; Ok(()) }} }}\n"
        ));
        let migrate = p.entry_points.iter().find(|e| e.name == "migrate").unwrap();
        let only_some = p
            .entry_points
            .iter()
            .find(|e| e.name == "only_some")
            .unwrap();
        assert!(revokes_an_authority(&p, migrate));
        assert!(!revokes_an_authority(&p, only_some));
    }

    #[test]
    fn established_authority_reads_the_mint_constraints() {
        let p = prog(&format!(
            "{HEADER} pub fn go(ctx: Context<Go>) -> Result<()> {{ Ok(()) }} }}\n\
             #[derive(Accounts)]\npub struct Go<'info> {{ #[account(init, payer = payer, mint::decimals = 6, mint::freeze_authority = payer)] pub mint: Account<'info, Mint>, #[account(mut)] pub payer: Signer<'info> }}\n"
        ));
        let ep = &p.entry_points[0];
        let mint = ep.accounts.iter().find(|a| a.name == "mint").unwrap();
        assert_eq!(
            established_authority(mint).as_deref(),
            Some("freeze_authority = payer")
        );
        let payer = ep.accounts.iter().find(|a| a.name == "payer").unwrap();
        assert!(established_authority(payer).is_none());
    }

    // ------------------------------------------------------------------
    // R3 B6: the survivors of run `46886848519` (shard 2, this file)
    // ------------------------------------------------------------------

    fn state_of(fields: &[(&str, &str)]) -> StateType {
        StateType {
            name: "Vault".into(),
            span: crate::span::Span::new("src/lib.rs", 1, 1),
            fields: fields
                .iter()
                .map(|(n, t)| crate::ir::StateField {
                    name: n.to_string(),
                    ty: t.to_string(),
                })
                .collect(),
        }
    }

    #[test]
    fn is_privileged_field_needs_a_key_type_and_an_authority_name() {
        let state = state_of(&[
            ("authority", "Pubkey"),
            ("updater_key", "Pubkey"),
            ("manager_key", "Pubkey"),
            ("nested_authority", "Option<Pubkey>"),
            ("authority_num", "u64"),
            ("fee", "u64"),
        ]);
        assert!(is_privileged_field(&state, "authority"));
        assert!(
            is_privileged_field(&state, "updater_key"),
            "an updater-named key is privileged"
        );
        assert!(
            is_privileged_field(&state, "manager_key"),
            "a manager-named key is privileged"
        );
        assert!(
            is_privileged_field(&state, "nested_authority"),
            "a type that contains Pubkey is still a key"
        );
        assert!(
            !is_privileged_field(&state, "authority_num"),
            "a numeric authority field is not identity-typed"
        );
        assert!(!is_privileged_field(&state, "fee"));
        assert!(!is_privileged_field(&state, "absent"));
    }

    #[test]
    fn written_fields_covers_only_the_named_account() {
        let p = prog(&format!(
            "{HEADER} pub fn go(ctx: Context<Go>) -> Result<()> {{ let a = &mut ctx.accounts.vault; a.authority = admin.key(); let b = &mut ctx.accounts.other; b.fee = 1; Ok(()) }} }}\n\
             #[derive(Accounts)]\npub struct Go<'info> {{ #[account(mut)] pub vault: Account<'info, S>, #[account(mut)] pub other: Account<'info, T>, pub admin: Signer<'info> }}\n\
             #[account]\npub struct S {{ pub authority: Pubkey }}\n#[account]\npub struct T {{ pub fee: u64 }}\n"
        ));
        let ep = &p.entry_points[0];
        assert_eq!(written_fields(ep, "vault"), vec!["authority".to_string()]);
        assert_eq!(written_fields(ep, "other"), vec!["fee".to_string()]);
    }

    fn rel(name: &str) -> crate::relations::AccountRelations {
        crate::relations::AccountRelations {
            name: name.into(),
            ..crate::relations::AccountRelations::default()
        }
    }

    fn signer(name: &str) -> crate::relations::AccountRelations {
        let mut a = rel(name);
        a.signer = true;
        a
    }

    fn vault_with(
        relations: Vec<Relation>,
        has_one: &[&str],
    ) -> crate::relations::AccountRelations {
        let mut a = rel("vault");
        a.state_type = Some("Vault".into());
        a.relations.extend(relations);
        a.has_one.extend(has_one.iter().map(|s| s.to_string()));
        a
    }

    fn bound(accounts: Vec<crate::relations::AccountRelations>, field: &str) -> bool {
        let ir = InstructionRelations {
            accounts,
            role: crate::relations::Role::User,
        };
        authority_bound(&ir, "vault", field)
    }

    // R5 §3.2: a key equality that names the field but involves no signer is
    // not an authority binding (`(a == field || b == field) && (signer ..)`).
    #[test]
    fn a_key_equality_without_a_signer_is_not_an_authority_binding() {
        let keyeq = Relation::KeyEq {
            a: "authority".into(),
            b: "other".into(),
        };
        assert!(
            !bound(
                vec![
                    vault_with(vec![keyeq.clone()], &[]),
                    rel("authority"),
                    rel("other"),
                ],
                "authority"
            ),
            "neither side is a signer"
        );
        assert!(bound(
            vec![
                vault_with(vec![keyeq], &[]),
                rel("authority"),
                signer("other"),
            ],
            "authority"
        ));
    }

    #[test]
    fn authority_bound_reads_every_binding_form() {
        // `has_one = authority` binds only when that account is a signer.
        assert!(bound(
            vec![vault_with(Vec::new(), &["authority"]), signer("authority")],
            "authority"
        ));
        assert!(
            !bound(
                vec![vault_with(Vec::new(), &[]), signer("authority")],
                "authority"
            ),
            "a signer of that name without has_one is not a binding"
        );
        // A field equality to a signer.
        assert!(bound(
            vec![
                vault_with(
                    vec![Relation::FieldEq {
                        field: "authority".into(),
                        target: "authority".into(),
                    }],
                    &[]
                ),
                signer("authority"),
            ],
            "authority"
        ));
        assert!(
            !bound(
                vec![
                    vault_with(
                        vec![Relation::FieldEq {
                            field: "other".into(),
                            target: "authority".into(),
                        }],
                        &[]
                    ),
                    signer("authority"),
                ],
                "authority"
            ),
            "an equality on another field is not this field's binding"
        );
        // Key equalities, from either side and from the account side.
        let keyeq = |a: &str, b: &str| Relation::KeyEq {
            a: a.into(),
            b: b.into(),
        };
        assert!(bound(
            vec![
                vault_with(vec![keyeq("authority", "other")], &[]),
                signer("authority"),
            ],
            "authority"
        ));
        assert!(bound(
            vec![
                vault_with(vec![keyeq("authority", "other")], &[]),
                signer("authority"),
            ],
            "authority"
        ));
        assert!(bound(
            vec![
                vault_with(vec![keyeq("signer_x", "authority")], &[]),
                signer("signer_x"),
            ],
            "authority"
        ));
        assert!(bound(
            vec![
                vault_with(vec![keyeq("signer_x", "vault")], &[]),
                signer("signer_x"),
            ],
            "authority"
        ));
        assert!(bound(
            vec![
                vault_with(vec![keyeq("vault", "signer_x")], &[]),
                signer("signer_x"),
            ],
            "authority"
        ));
        assert!(bound(
            vec![
                vault_with(vec![keyeq("x", "authority")], &[]),
                signer("authority"),
            ],
            "authority"
        ));
        assert!(
            !bound(
                vec![
                    vault_with(vec![keyeq("vault", "not_signer")], &[]),
                    rel("not_signer"),
                ],
                "authority"
            ),
            "a key equality to a non-signer does not bind"
        );
        assert!(
            !bound(
                vec![
                    vault_with(vec![keyeq("not_signer", "vault")], &[]),
                    rel("not_signer"),
                ],
                "authority"
            ),
            "a key equality from a non-signer does not bind"
        );
        // An authorised-by helper names the signer directly.
        assert!(bound(
            vec![
                vault_with(
                    vec![Relation::AuthorizedBy {
                        target: "authority".into(),
                    }],
                    &[]
                ),
                signer("authority"),
            ],
            "authority"
        ));
        assert!(!bound(vec![vault_with(Vec::new(), &[])], "authority"));
    }
}
