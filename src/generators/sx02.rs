//! SX02: missing-constraint baseline.
//!
//! Per account, compare the constraints its role needs with what is enforced:
//! - a writable untyped account needs an owner or address check;
//! - a PDA needs a canonical bump;
//! - a writable state account whose struct has an authority field needs the
//!   signer of that name bound by `has_one` (or an equivalent check).

use std::collections::BTreeMap;

use crate::facts::Facts;
use crate::generators::{has_one_fields, is_authority_field};
use crate::hypothesis::{Evidence, Hypothesis, Prior, Status};
use crate::ir::{AccountKind, Bump, Constraint, Program};
use crate::span::Span;

pub fn generate(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    let mut out = Vec::new();
    for ep in &program.entry_points {
        // (a) writable untyped account without an owner/address check
        for a in &ep.accounts {
            let untyped = matches!(
                a.kind,
                AccountKind::UncheckedAccount
                    | AccountKind::AccountInfo
                    | AccountKind::Other { .. }
            );
            let has_owner =
                a.has(|c| matches!(c, Constraint::Owner { .. } | Constraint::Address { .. }));
            if untyped && a.writable && !has_owner {
                let sink = facts.sink_ref(
                    ep,
                    None,
                    "writable untyped account on an entry point with no value sink",
                );
                out.push(base(
                    "SX02",
                    "account-owner-unchecked",
                    format!(
                        "`{}` assumes the writable account `{}` belongs to this program, but it does not check its owner or address.",
                        ep.name, a.name
                    ),
                    format!(
                        "An attacker passes an account they own or a look-alike program account as `{}`; `{}` writes it without an owner or address check.",
                        a.name, ep.name
                    ),
                    ep,
                    vec![Evidence {
                        claim: format!(
                            "writable `{}` account `{}` has no `owner =` or `address =` constraint",
                            kind_name(&a.kind),
                            a.name
                        ),
                        span: a.span.clone(),
                    }],
                    sink,
                    format!(
                        "Pass an attacker-owned account as `{}`, call `{}`, and check whether it is written. If an owner or address check rejects it, the hypothesis is dead.",
                        a.name, ep.name
                    ),
                    vec![("rule".into(), "untyped_writable_without_owner".into())],
                ));
            }

            // (b) PDA with a stored (possibly non-canonical) bump
            if let Some(sp) = seed_span(a)
                && a.has(|c| {
                    matches!(
                        c,
                        Constraint::Seeds {
                            bump: Bump::Expr,
                            ..
                        }
                    )
                })
            {
                let sink = facts.sink_ref(ep, a.state_type(), "no value sink reachable");
                out.push(base(
                        "SX02",
                        "pda-noncanonical-bump",
                        format!(
                            "`{}` assumes the bump supplied for `{}` is the canonical one, but it accepts a stored or client-supplied bump.",
                            ep.name, a.name
                        ),
                        format!(
                            "An attacker supplies a non-canonical bump for the seeds of `{}` and reaches a different, still-valid PDA.",
                            a.name
                        ),
                        ep,
                        vec![Evidence {
                            claim: format!("`{}` derives with `bump = <expr>` instead of the canonical bump", a.name),
                            span: sp,
                        }],
                        sink,
                        format!(
                            "Derive `{}` with a non-canonical bump and call `{}`; if it is accepted, the hypothesis stands.",
                            a.name, ep.name
                        ),
                        vec![("rule".into(), "noncanonical_bump".into())],
                    ));
            }
        }

        // (c) a signer of the authority name exists but is not bound to state
        for a in &ep.accounts {
            let Some(t) = a.state_type() else { continue };
            if !a.writable || a.has(|c| matches!(c, Constraint::Init { .. })) {
                continue;
            }
            let Some(state) = program.state_types.iter().find(|s| s.name == t) else {
                continue;
            };
            let bound = has_one_fields(a);
            for field in &state.fields {
                if !is_authority_field(&field.name) || bound.contains(&field.name) {
                    continue;
                }
                let signer = ep
                    .accounts
                    .iter()
                    .find(|s| s.name == field.name && s.is_signer());
                let Some(signer) = signer else { continue };
                let sink = facts.sink_ref(
                    ep,
                    Some(t),
                    "writable state on an entry point with no value sink",
                );
                out.push(base(
                    "SX02",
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
                                "writable `{}` `{}` has no `has_one = {}`, though a signer `{}` is present",
                                t, a.name, field.name, signer.name
                            ),
                            span: a.span.clone(),
                        },
                    ],
                    sink,
                    format!(
                        "Pass a `{}` whose `{}` is not the signer `{}`, call `{}`, and check whether the write lands. If the relation is enforced, the hypothesis is dead.",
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

fn seed_span(a: &crate::ir::AccountParam) -> Option<Span> {
    a.constraints
        .iter()
        .find(|c| matches!(c, Constraint::Seeds { .. }))
        .map(|_| a.span.clone())
}

#[allow(clippy::too_many_arguments)]
fn base(
    generator: &str,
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
        generator: generator.into(),
        mechanism: mechanism.into(),
        assumption,
        inversion,
        where_: vec![ep.span.clone()],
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
