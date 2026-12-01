//! SX01: constraint lattice, cross-instruction consistency diff (core novelty).
//!
//! For each logical account (resolved by state type), compute the enforced
//! `has_one` relation set in each instruction that writes it, then diff:
//! instruction X enforces `vault.authority == authority`, instruction Y writes
//! `vault` and does not. Rank by how many siblings enforce what this one omits,
//! and by whether the write reaches (or feeds) a value sink.

use std::collections::{BTreeMap, BTreeSet};

use crate::facts::Facts;
use crate::generators::has_one_fields;
use crate::hypothesis::{Evidence, Hypothesis, Prior, Status};
use crate::ir::{Constraint, Program};

pub fn generate(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    // union of has_one fields per state type, and per (entry point, type).
    let mut union: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut enforced: BTreeMap<(usize, String), BTreeSet<String>> = BTreeMap::new();

    for (i, ep) in program.entry_points.iter().enumerate() {
        for a in &ep.accounts {
            let Some(t) = a.state_type() else { continue };
            let set = union.entry(t.to_string()).or_default();
            let e = enforced.entry((i, t.to_string())).or_default();
            for f in has_one_fields(a) {
                set.insert(f.clone());
                e.insert(f);
            }
        }
    }

    let mut out = Vec::new();
    for (i, ep) in program.entry_points.iter().enumerate() {
        // state types this entry point writes through a writable, typed account
        let mut written_types: BTreeSet<String> = BTreeSet::new();
        for a in &ep.accounts {
            // `init` creates the account and establishes the relation; it is not
            // a write that should have to re-check a `has_one`.
            if a.writable
                && !a.has(|c| matches!(c, Constraint::Init { .. }))
                && let Some(t) = a.state_type()
            {
                written_types.insert(t.to_string());
            }
        }
        for t in &written_types {
            let Some(need) = union.get(t) else { continue };
            let empty = BTreeSet::new();
            let have = enforced.get(&(i, t.clone())).unwrap_or(&empty);
            for f in need {
                if have.contains(f) {
                    continue;
                }
                // siblings that DO enforce this relation on the same type
                let mut siblings: Vec<(String, crate::span::Span)> = Vec::new();
                for (j, other) in program.entry_points.iter().enumerate() {
                    if j == i {
                        continue;
                    }
                    if enforced
                        .get(&(j, t.clone()))
                        .map(|s| s.contains(f))
                        .unwrap_or(false)
                    {
                        for oa in &other.accounts {
                            if oa.state_type() == Some(t.as_str())
                                && has_one_fields(oa).iter().any(|x| x == f)
                            {
                                siblings.push((other.name.clone(), oa.span.clone()));
                                break;
                            }
                        }
                    }
                }
                if siblings.is_empty() {
                    continue;
                }

                let sink = facts.sink_ref(
                    ep,
                    Some(t),
                    "instruction writes the account but reaches no value sink and feeds none",
                );
                let mut evidence = vec![
                    Evidence {
                        claim: format!("instruction `{}` writes account type `{}`", ep.name, t),
                        span: ep.span.clone(),
                    },
                    Evidence {
                        claim: format!(
                            "`{}` does not enforce the has_one relation on `{}` that {} sibling instruction(s) enforce",
                            ep.name,
                            f,
                            siblings.len()
                        ),
                        span: ep
                            .accounts
                            .iter()
                            .find(|a| a.state_type() == Some(t.as_str()))
                            .map(|a| a.span.clone())
                            .unwrap_or_else(|| ep.span.clone()),
                    },
                ];
                for (sib, sp) in siblings.iter().take(5) {
                    evidence.push(Evidence {
                        claim: format!("sibling `{}` enforces `{} == {}", sib, f, f),
                        span: sp.clone(),
                    });
                }

                let mut rank_features = BTreeMap::new();
                rank_features.insert(
                    "sink_reach".to_string(),
                    if sink.is_reached() { 1.0 } else { 0.0 },
                );
                rank_features.insert("sibling_strength".to_string(), siblings.len() as f64);

                out.push(
                    Hypothesis {
                        id: String::new(),
                        generator: "SX01".into(),
                        mechanism: "account-relation-unchecked".into(),
                        assumption: format!(
                            "`{}` assumes the `{}` on `{}` is bound to the account it authorises, but it does not enforce that relation.",
                            ep.name, f, t
                        ),
                        inversion: format!(
                            "An attacker supplies a `{}` whose `{}` is an account they control; `{}` writes it without the `has_one = {}` check its siblings enforce.",
                            t, f, ep.name, f
                        ),
                        where_: vec![ep.span.clone()],
                        entry_points: vec![ep.name.clone()],
                        attacker_capability: format!(
                            "a writable `{}` account and an account to bind as `{}`",
                            t, f
                        ),
                        sink,
                        evidence,
                        falsifier: format!(
                            "Build a `{}` whose `{}` is the attacker's key, call `{}`, and assert the write lands while the relation is not checked. If the call is rejected, or a helper enforces the relation, the hypothesis is dead.",
                            t, f, ep.name
                        ),
                        kill_conditions: vec![
                            format!("the relation is enforced in a helper that `{}` calls", ep.name),
                            format!("`{}` cannot be written by an attacker through this path", t),
                            "a committed test pins the omission as intended".to_string(),
                        ],
                        priors: vec![Prior {
                            name: "sibling_consistency".into(),
                            value: siblings.len().to_string(),
                            note: "instructions enforcing the same relation".into(),
                        }],
                        rank_score: 0.0,
                        rank_features,
                        filters: Vec::new(),
                        status: Status::Open,
                    }
                    .with_stable_id(),
                );
            }
        }
    }

    // restore a deterministic order: by ranked id (the ranker re-sorts anyway)
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}
