//! SX02: missing-constraint baseline.
//!
//! Per account, compare the constraints its role needs with what is enforced:
//! - a writable untyped account needs an owner, address, seed or token binding;
//! - a PDA needs a canonical bump (review R1-7: a stored canonical bump is not
//!   a finding; only a caller-supplied bump is);
//! - a writable state account whose struct has an authority field needs that
//!   field bound to the present signer by any relation mechanism.
//!
//! Every rule consumes the normalised relation lattice (R1-3), not just
//! `has_one`, so an equivalent `constraint =`, `address =`, seed or body guard
//! suppresses the hypothesis.

use std::collections::BTreeMap;

use crate::facts::Facts;
use crate::hypothesis::{Evidence, Hypothesis, Prior, Status};
use crate::ir::{AccountKind, Bump, Constraint, Program};
use crate::relations::{self, AccountRelations, InstructionRelations, Relation};

pub fn generate(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    let rels = relations::build(program);
    let mut out = Vec::new();
    for (idx, ep) in program.entry_points.iter().enumerate() {
        let ir = &rels[idx];

        for a in &ep.accounts {
            let ar = ir.account(&a.name);

            // (a) writable untyped account without an owner/address/seed/token
            // binding.
            let untyped = matches!(
                a.kind,
                AccountKind::UncheckedAccount
                    | AccountKind::AccountInfo
                    | AccountKind::Other { .. }
            );
            if untyped
                && a.writable
                && !a.is_signer()
                && !bound_beyond_owner(ar)
                && ep.writes.iter().any(|w| w.account == a.name)
            {
                let sink = facts.sink_ref(
                    ep,
                    None,
                    "writable untyped account on an entry point with no value sink",
                );
                out.push(base(
                    "account-owner-unchecked",
                    format!(
                        "`{}` assumes the writable account `{}` belongs to this program, but it does not check its owner, address, seeds or token binding.",
                        ep.name, a.name
                    ),
                    format!(
                        "An attacker passes an account they own as `{}`; `{}` writes it without an owner or address check.",
                        a.name, ep.name
                    ),
                    ep,
                    vec![Evidence {
                        claim: format!(
                            "writable `{}` account `{}` has no owner/address/seed/token constraint",
                            kind_name(&a.kind),
                            a.name
                        ),
                        span: a.span.clone(),
                    }],
                    sink,
                    format!(
                        "Pass an attacker-owned account as `{}`, call `{}`, and check whether it is written. If an owner, address, seed or token check rejects it, the hypothesis is dead.",
                        a.name, ep.name
                    ),
                    vec![("rule".into(), "untyped_writable_without_owner".into())],
                ));
            }

            // (a2) writable untyped account with no binding at all, on an
            // entry point that reaches a value sink. R2-D7's shape: the
            // `destination_vault: UncheckedAccount` that a withdraw path pays
            // out to is never written in the body (`w.account` is empty), so
            // rule (a) alone cannot see it.
            let bare = a.constraints.iter().all(|c| {
                matches!(
                    c,
                    Constraint::Mut | Constraint::Signer | Constraint::Other { .. }
                )
            });
            if crate::params::flag("SX02.untyped_value_path")
                && untyped
                && a.writable
                && !a.is_signer()
                && !bound_beyond_owner(ar)
                && bare
                && !ep.sinks.is_empty()
            {
                let sink = facts.sink_ref(
                    ep,
                    None,
                    "writable untyped account on an entry point with no value sink",
                );
                out.push(base(
                    "account-owner-unchecked",
                    format!(
                        "`{}` assumes the writable account `{}` belongs to this program, but it checks no owner, address, seed or token binding before value moves through it.",
                        ep.name, a.name
                    ),
                    format!(
                        "An attacker passes an account they own as `{}`; `{}` moves value to it or through it without an owner or address check.",
                        a.name, ep.name
                    ),
                    ep,
                    vec![Evidence {
                        claim: format!(
                            "writable `{}` account `{}` has no constraint beyond `mut` on a path with {} value sink(s)",
                            kind_name(&a.kind),
                            a.name,
                            ep.sinks.len()
                        ),
                        span: a.span.clone(),
                    }],
                    sink,
                    format!(
                        "Pass an attacker-owned account as `{}`, call `{}`, and check whether value reaches it. If an owner, address, seed or token check rejects it, the hypothesis is dead.",
                        a.name, ep.name
                    ),
                    vec![("rule".into(), "untyped_writable_on_value_path".into())],
                ));
            }

            // (b) a caller-supplied bump. `bump = state.bump` is Anchor's
            // stored canonical bump and must not fire (review R1-7).
            if crate::params::flag("SX02.caller_bump")
                && let Some(Constraint::Seeds {
                    bump, bump_expr, ..
                }) = a
                    .constraints
                    .iter()
                    .find(|c| matches!(c, Constraint::Seeds { .. }))
                && matches!(*bump, Bump::Expr)
                && let Some(expr) = bump_expr
                && is_caller_supplied_bump(expr, ep)
            {
                let sink = facts.sink_ref(ep, a.state_type(), "no value sink reachable");
                out.push(base(
                    "pda-noncanonical-bump",
                    format!(
                        "`{}` assumes the bump supplied for `{}` is the canonical one, but it accepts the caller-supplied `{expr}`.",
                        ep.name, a.name
                    ),
                    format!(
                        "An attacker supplies a non-canonical bump for the seeds of `{}` and reaches a different, still-valid PDA.",
                        a.name
                    ),
                    ep,
                    vec![Evidence {
                        claim: format!(
                            "`{}` derives with `bump = {expr}`, which comes from an instruction parameter",
                            a.name
                        ),
                        span: a.span.clone(),
                    }],
                    sink,
                    format!(
                        "Derive `{}` with a non-canonical bump equal to the supplied parameter and call `{}`; if it is accepted, the hypothesis stands.",
                        a.name, ep.name
                    ),
                    vec![("rule".into(), "noncanonical_bump".into())],
                ));
            }
        }

        // (c) a signer of the authority name exists but is not bound to state
        // by any relation mechanism.
        for a in &ep.accounts {
            if !crate::params::flag("SX02.authority_field_binding") {
                break;
            }
            let Some(t) = a.state_type() else { continue };
            if !a.writable || a.has(|c| matches!(c, Constraint::Init { .. })) {
                continue;
            }
            let Some(state) = program.state_types.iter().find(|s| s.name == t) else {
                continue;
            };
            for field in &state.fields {
                if !crate::generators::is_authority_field(&field.name) {
                    continue;
                }
                let Some(signer) = ep
                    .accounts
                    .iter()
                    .find(|s| s.name == field.name && s.is_signer())
                else {
                    continue;
                };
                if relation_binds(ir, t, &field.name, &signer.name) {
                    continue;
                }
                // If the instruction never reads or writes the authority field,
                // the "assumption" is not operative on this path (reader
                // finding: PoolState.owner is not touched by collect_fund_fee).
                let touched = ep
                    .reads
                    .iter()
                    .chain(ep.writes.iter())
                    .any(|r| r.account == a.name && r.field == field.name);
                if !touched {
                    continue;
                }
                let sink = facts.sink_ref_field(
                    ep,
                    Some(t),
                    Some(&field.name),
                    "writable state on an entry point with no value sink",
                );
                out.push(base(
                    "account-relation-unchecked",
                    format!(
                        "`{}` assumes `{}.{}` equals the signer `{}`, but it does not bind them.",
                        ep.name, t, field.name, signer.name
                    ),
                    format!(
                        "An attacker supplies a `{}` they do not own as `{}` and signs as `{}`; `{}` writes `{}.{}` without checking they match.",
                        t, a.name, signer.name, ep.name, t, field.name
                    ),
                    ep,
                    vec![
                        Evidence {
                            claim: format!("`{}` has an authority field `{}`", t, field.name),
                            span: state.span.clone(),
                        },
                        Evidence {
                            claim: format!(
                                "writable `{}` `{}` has no relation binding `{}` to signer `{}`",
                                t, a.name, field.name, signer.name
                            ),
                            span: a.span.clone(),
                        },
                    ],
                    sink,
                    format!(
                        "Pass a `{}` whose `{}` is not the signer `{}`, call `{}`, and check whether the write lands. If a relation is enforced, the hypothesis is dead.",
                        t, field.name, signer.name, ep.name
                    ),
                    vec![("rule".into(), "signer_not_bound_to_state".into())],
                ));
            }
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

fn bound_beyond_owner(ar: Option<&AccountRelations>) -> bool {
    let Some(ar) = ar else { return false };
    let seed_binds = crate::params::flag("SX02.exclude_seed_bound");
    let address_binds = crate::params::flag("SX02.exclude_address_bound");
    ar.owner_checked
        || (address_binds && ar.address_checked)
        || (seed_binds && ar.seeded)
        || ar.relations.iter().chain(ar.established.iter()).any(|r| {
            matches!(
                r,
                Relation::KeyEq { .. }
                    | Relation::SeedsInclude { .. }
                    | Relation::TokenAuthority { .. }
                    | Relation::TokenMint { .. }
            )
        })
}

/// A bump is caller-controlled only when it is an instruction parameter, not a
/// field read (a stored bump) and not a derived canonical bump.
fn is_caller_supplied_bump(expr: &str, ep: &crate::ir::EntryPoint) -> bool {
    let e = expr.replace(' ', "");
    if e.contains("find_program_address") {
        return false;
    }
    if e.contains('.') {
        // `state.bump`, `vault.bump`: a stored bump, the recommended pattern.
        return false;
    }
    let bare = e.trim_matches(|c| c == '&' || c == '*' || c == '(' || c == ')');
    ep.params.iter().any(|p| p.name == bare)
}

fn relation_binds(ir: &InstructionRelations, ty: &str, field: &str, signer: &str) -> bool {
    // `has_one`-style field relation on the state account.
    if has_one_fields_for(ir, ty, field) {
        return true;
    }
    // Any relation that ties the target account or key to the signer.
    ir.accounts.iter().any(|a| {
        a.relations
            .iter()
            .chain(a.established.iter())
            .any(|r| match r {
                Relation::FieldEq { field: f, target } => {
                    f == field && target == signer && a.state_type.as_deref() == Some(ty)
                }
                Relation::KeyEq { a: x, b: y } => x == signer || y == signer,
                Relation::SeedsInclude { target } => target == signer,
                Relation::TokenAuthority { target } => target == signer,
                Relation::AuthorizedBy { target } => target == signer,
                Relation::CalleeBinds { other, .. } => other == signer,
                Relation::TokenMint { .. } => false,
            })
    })
}

fn has_one_fields_for(ir: &InstructionRelations, ty: &str, field: &str) -> bool {
    ir.accounts.iter().any(|a| {
        a.state_type.as_deref() == Some(ty)
            && a.relations.contains(&Relation::FieldEq {
                field: field.to_string(),
                target: field.to_string(),
            })
    })
}

#[allow(clippy::too_many_arguments)]
fn base(
    mechanism: &str,
    assumption: String,
    inversion: String,
    ep: &crate::ir::EntryPoint,
    evidence: Vec<Evidence>,
    sink: crate::hypothesis::SinkRef,
    falsifier: String,
    extra: Vec<(String, String)>,
) -> Hypothesis {
    let mut rank_features = BTreeMap::new();
    rank_features.insert(
        "sink_reach".to_string(),
        if sink.is_reached() { 1.0 } else { 0.0 },
    );
    let priors = extra
        .into_iter()
        .map(|(name, value)| Prior {
            name,
            value,
            note: String::new(),
        })
        .collect();
    Hypothesis {
        id: String::new(),
        generator: "SX02".into(),
        mechanism: mechanism.into(),
        assumption,
        inversion,
        where_: super::sx01::hypothesis_spans(ep),
        entry_points: vec![ep.name.clone()],
        attacker_capability: "an account the attacker controls, passed at the named position"
            .into(),
        sink,
        evidence,
        falsifier,
        kill_conditions: vec![
            "the check is enforced in a helper the frontend did not follow".to_string(),
            "the account cannot be chosen by an attacker in this path".to_string(),
        ],
        priors,
        rank_score: 0.0,
        rank_features,
        filters: Vec::new(),
        status: Status::Open,
        rank_position: 0,
        within_budget: true,
        experimental: false,
        gate: None,
    }
    .with_stable_id()
}

fn kind_name(k: &AccountKind) -> &'static str {
    match k {
        AccountKind::UncheckedAccount => "UncheckedAccount",
        AccountKind::AccountInfo => "AccountInfo",
        AccountKind::Other { .. } => "Other",
        _ => "account",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{AccountKind, Framework, Program};
    use crate::relations::{AccountRelations, InstructionRelations, Relation, Role};

    fn state_acct(name: &str, ty: &str, relations: &[Relation]) -> AccountRelations {
        let mut a = AccountRelations {
            name: name.into(),
            state_type: Some(ty.into()),
            ..Default::default()
        };
        for r in relations {
            a.relations.insert(r.clone());
        }
        a
    }

    fn ir(accounts: Vec<AccountRelations>) -> InstructionRelations {
        InstructionRelations {
            accounts,
            role: Role::User,
        }
    }

    #[test]
    fn bound_beyond_owner_covers_every_binding_kind() {
        assert!(!bound_beyond_owner(None));
        let plain = AccountRelations {
            name: "v".into(),
            ..Default::default()
        };
        assert!(!bound_beyond_owner(Some(&plain)));
        for flag in ["owner_checked", "address_checked", "seeded"] {
            let mut a = plain.clone();
            match flag {
                "owner_checked" => a.owner_checked = true,
                "address_checked" => a.address_checked = true,
                _ => a.seeded = true,
            }
            assert!(bound_beyond_owner(Some(&a)), "{flag}");
        }
        let mut key = plain.clone();
        key.relations.insert(Relation::KeyEq {
            a: "v".into(),
            b: "m".into(),
        });
        assert!(bound_beyond_owner(Some(&key)));
        let mut field = plain.clone();
        field.relations.insert(Relation::FieldEq {
            field: "owner".into(),
            target: "auth".into(),
        });
        assert!(!bound_beyond_owner(Some(&field)));
    }

    #[test]
    fn caller_supplied_bump_only_for_a_bare_parameter() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>, bump: u8) -> Result<()> { Ok(()) }
}
#[derive(Accounts)]
pub struct Go<'info> {
    pub vault: Signer<'info>,
}
"#;
        let p = crate::frontend::anchor::parse_files(&[("src/lib.rs".into(), src.into())], None);
        let ep = &p.entry_points[0];
        assert!(is_caller_supplied_bump("bump", ep));
        assert!(is_caller_supplied_bump("&*bump", ep));
        assert!(is_caller_supplied_bump("(bump)", ep));
        assert!(!is_caller_supplied_bump("state.bump", ep));
        assert!(!is_caller_supplied_bump(
            "find_program_address(&[], id).1",
            ep
        ));
        assert!(!is_caller_supplied_bump("amount", ep));
    }

    #[test]
    fn relation_binds_recognises_each_relation_kind() {
        let field = ir(vec![state_acct(
            "vault",
            "Vault",
            &[Relation::FieldEq {
                field: "owner".into(),
                target: "auth".into(),
            }],
        )]);
        assert!(relation_binds(&field, "Vault", "owner", "auth"));
        assert!(!relation_binds(&field, "Vault", "owner", "other"));
        assert!(!relation_binds(&field, "Vault", "admin", "auth"));
        // The FieldEq arm requires the carrier to be the state type.
        let wrong_type = ir(vec![state_acct(
            "vault",
            "Other",
            &[Relation::FieldEq {
                field: "owner".into(),
                target: "auth".into(),
            }],
        )]);
        assert!(!relation_binds(&wrong_type, "Vault", "owner", "auth"));

        let has_one = ir(vec![state_acct(
            "vault",
            "Vault",
            &[Relation::FieldEq {
                field: "owner".into(),
                target: "owner".into(),
            }],
        )]);
        assert!(has_one_fields_for(&has_one, "Vault", "owner"));
        assert!(!has_one_fields_for(&has_one, "Vault", "admin"));

        for r in [
            Relation::KeyEq {
                a: "auth".into(),
                b: "x".into(),
            },
            Relation::SeedsInclude {
                target: "auth".into(),
            },
            Relation::TokenAuthority {
                target: "auth".into(),
            },
            Relation::AuthorizedBy {
                target: "auth".into(),
            },
        ] {
            let other = ir(vec![state_acct("vault", "Vault", &[r])]);
            assert!(relation_binds(&other, "Vault", "admin", "auth"));
        }
        let callee = ir(vec![state_acct(
            "vault",
            "Vault",
            &[Relation::CalleeBinds {
                other: "auth".into(),
                callee: "spl_token::transfer".into(),
                text: "t".into(),
                at: crate::span::Span::new("a.rs", 1, 1),
            }],
        )]);
        assert!(relation_binds(&callee, "Vault", "admin", "auth"));
        assert!(!relation_binds(&callee, "Vault", "admin", "someone_else"));
        let mint = ir(vec![state_acct(
            "vault",
            "Vault",
            &[Relation::TokenMint {
                target: "auth".into(),
            }],
        )]);
        assert!(!relation_binds(&mint, "Vault", "admin", "auth"));

        let empty = ir(Vec::new());
        assert!(!relation_binds(&empty, "Vault", "owner", "auth"));
        let _ = Program::empty(Framework::Anchor);
    }

    #[test]
    fn kind_names_are_stable() {
        assert_eq!(
            kind_name(&AccountKind::UncheckedAccount),
            "UncheckedAccount"
        );
        assert_eq!(kind_name(&AccountKind::AccountInfo), "AccountInfo");
        assert_eq!(kind_name(&AccountKind::Other { ty: "X".into() }), "Other");
        assert_eq!(kind_name(&AccountKind::Typed { ty: "S".into() }), "account");
    }

    // R3 B1/B2: the destination of a payout is a bare `UncheckedAccount` that
    // the body never writes. Rule (a2) must fire on it and must not fire once
    // the account is bound.
    const PAYOUT: &str = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn withdraw(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
        token_interface::transfer_checked(ctx.accounts.withdraw_ctx(), amount, 6)?;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Withdraw<'info> {
    #[account(mut)]
    pub state: Account<'info, State>,
    #[account(mut)]
    pub destination: UncheckedAccount<'info>,
    pub token_program: Interface<'info, TokenInterface>,
}
#[account]
pub struct State { pub authority: Pubkey, pub dest: Pubkey, pub total: u64 }
"#;

    #[test]
    fn bare_unchecked_destination_on_a_value_path_fires() {
        let p = crate::frontend::anchor::parse_files(&[("src/lib.rs".into(), PAYOUT.into())], None);
        let f = Facts::build(&p);
        let hits = generate(&p, &f);
        assert!(
            hits.iter().any(|h| h.mechanism == "account-owner-unchecked"
                && h.priors
                    .iter()
                    .any(|r| r.value == "untyped_writable_on_value_path")),
            "hits={:?}",
            hits.iter()
                .map(|h| (&h.mechanism, &h.assumption))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn bound_unchecked_destination_does_not_fire() {
        let bound = PAYOUT.replace(
            "    #[account(mut)]\n    pub destination: UncheckedAccount<'info>,",
            "    #[account(mut, address = state.dest)]\n    pub destination: UncheckedAccount<'info>,",
        );
        assert_ne!(bound, PAYOUT, "fixture replaced");
        let p = crate::frontend::anchor::parse_files(&[("src/lib.rs".into(), bound)], None);
        let f = Facts::build(&p);
        let hits = generate(&p, &f);
        assert!(
            !hits.iter().any(|h| h
                .priors
                .iter()
                .any(|r| r.value == "untyped_writable_on_value_path")),
            "an address constraint must suppress the rule"
        );
    }

    // R3 B6: an `init` account's authority is set by the instruction itself, so
    // rule (c) must not ask for a relation binding on it. The write's right-hand
    // side is the payer, not the `owner` signer: assigning the signer's key
    // would *establish* the `owner == owner` relation and suppress the rule for
    // the wrong reason.
    const INIT_AUTHORITY: &str = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> {
        ctx.accounts.state.owner = ctx.accounts.payer.key();
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(init, payer = payer, space = 16)]
    pub state: Account<'info, State>,
    pub owner: Signer<'info>,
    #[account(mut)]
    pub payer: Signer<'info>,
}
#[account]
pub struct State { pub owner: Pubkey, pub total: u64 }
"#;

    #[test]
    fn an_init_account_needs_no_authority_binding() {
        let p = crate::frontend::anchor::parse_files(
            &[("src/lib.rs".into(), INIT_AUTHORITY.into())],
            None,
        );
        let f = Facts::build(&p);
        let hits = generate(&p, &f);
        assert!(
            hits.iter().all(|h| !h
                .priors
                .iter()
                .any(|r| r.value == "signer_not_bound_to_state")),
            "an initialised account cannot carry a stale authority: {hits:?}"
        );
    }

    // R3 B6: an account named like the authority field but not a signer is not
    // the signer the rule is looking for.
    const AUTHORITY_NAMED_NON_SIGNER: &str = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> {
        ctx.accounts.state.owner = ctx.accounts.payer.key();
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(mut)]
    pub state: Account<'info, State>,
    pub owner: UncheckedAccount<'info>,
    #[account(mut)]
    pub payer: Signer<'info>,
}
#[account]
pub struct State { pub owner: Pubkey, pub total: u64 }
"#;

    #[test]
    fn an_authority_named_account_that_is_not_a_signer_is_not_the_binding_target() {
        let p = crate::frontend::anchor::parse_files(
            &[("src/lib.rs".into(), AUTHORITY_NAMED_NON_SIGNER.into())],
            None,
        );
        let f = Facts::build(&p);
        let hits = generate(&p, &f);
        assert!(
            hits.iter().all(|h| !h
                .priors
                .iter()
                .any(|r| r.value == "signer_not_bound_to_state")),
            "only a signer can be the authority the rule binds: {hits:?}"
        );
    }

    #[test]
    fn a_key_relation_binds_the_signer_on_either_side() {
        let target_side = ir(vec![state_acct(
            "vault",
            "Vault",
            &[Relation::KeyEq {
                a: "other".into(),
                b: "auth".into(),
            }],
        )]);
        assert!(relation_binds(&target_side, "Vault", "admin", "auth"));
        let source_side = ir(vec![state_acct(
            "vault",
            "Vault",
            &[Relation::KeyEq {
                a: "auth".into(),
                b: "other".into(),
            }],
        )]);
        assert!(relation_binds(&source_side, "Vault", "admin", "auth"));
        let unrelated = ir(vec![state_acct(
            "vault",
            "Vault",
            &[Relation::KeyEq {
                a: "x".into(),
                b: "y".into(),
            }],
        )]);
        assert!(!relation_binds(&unrelated, "Vault", "admin", "auth"));
    }
}
