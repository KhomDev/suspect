//! SX06: deviant co-update mining (core novelty).
//!
//! Engler et al., "Bugs as Deviant Behavior" (SOSP 2001), applied to DeFi state:
//! mine co-update rules from the program's own write sets ("in 9 of 10 entry
//! points that write `total_shares`, `total_assets` is also written"); the
//! deviant 10th is a shadow-accounting desync hypothesis. A rule with
//! support < 3 is not used.

use std::collections::{BTreeMap, BTreeSet};

use crate::facts::Facts;
use crate::hypothesis::{Evidence, Hypothesis, Prior, Status};
use crate::ir::Program;

const MIN_SUPPORT: usize = 3;
const MIN_CONFIDENCE: f64 = 0.75;

pub fn generate(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    // (entry point index, state type) -> fields written
    let mut written: BTreeMap<(usize, String), BTreeSet<String>> = BTreeMap::new();
    for (i, ep) in program.entry_points.iter().enumerate() {
        for w in &ep.writes {
            let Some(a) = ep.accounts.iter().find(|a| a.name == w.account) else {
                continue;
            };
            let Some(t) = a.state_type() else { continue };
            written
                .entry((i, t.to_string()))
                .or_default()
                .insert(w.field.clone());
        }
    }

    // state types in deterministic order
    let mut types: BTreeSet<String> = BTreeSet::new();
    for (_, t) in written.keys() {
        types.insert(t.clone());
    }

    let mut out = Vec::new();
    for t in &types {
        // per entry point write-set for this type
        let mut per_ep: Vec<(usize, BTreeSet<String>)> = Vec::new();
        for (i, _ep) in program.entry_points.iter().enumerate() {
            if let Some(set) = written.get(&(i, t.clone()))
                && !set.is_empty()
            {
                per_ep.push((i, set.clone()));
            }
        }
        let mut fields: BTreeSet<String> = BTreeSet::new();
        for (_, set) in &per_ep {
            fields.extend(set.iter().cloned());
        }
        let field_list: Vec<String> = fields.into_iter().collect();

        for ai in 0..field_list.len() {
            for bi in (ai + 1)..field_list.len() {
                let a = &field_list[ai];
                let b = &field_list[bi];
                // rule a -> b, then rule b -> a
                consider_rule(program, facts, t, &per_ep, a, b, &mut out);
                consider_rule(program, facts, t, &per_ep, b, a, &mut out);
            }
        }
    }

    out.sort_by(|x, y| x.id.cmp(&y.id));
    out
}

#[allow(clippy::too_many_arguments)]
fn consider_rule(
    program: &Program,
    facts: &Facts,
    ty: &str,
    per_ep: &[(usize, BTreeSet<String>)],
    a: &str,
    b: &str,
    out: &mut Vec<Hypothesis>,
) {
    let a_count = per_ep.iter().filter(|(_, s)| s.contains(a)).count();
    if a_count < MIN_SUPPORT {
        return;
    }
    let both = per_ep
        .iter()
        .filter(|(_, s)| s.contains(a) && s.contains(b))
        .count();
    if both < MIN_SUPPORT {
        return;
    }
    let confidence = both as f64 / a_count as f64;
    if confidence < MIN_CONFIDENCE {
        return;
    }
    for (i, set) in per_ep {
        if !set.contains(a) || set.contains(b) {
            continue;
        }
        let ep = &program.entry_points[*i];
        let sink = facts.sink_ref(
            ep,
            Some(ty),
            "deviant write reaches no value sink and feeds none",
        );
        let mut rank_features = BTreeMap::new();
        rank_features.insert(
            "sink_reach".to_string(),
            if sink.is_reached() { 1.0 } else { 0.0 },
        );
        rank_features.insert("co_update_confidence".to_string(), confidence);
        let mut evidence = vec![Evidence {
            claim: format!(
                "in {} of {} entry points that write `{}` on `{}`, `{}` is also written (confidence {:.2})",
                both, a_count, a, ty, b, confidence
            ),
            span: ep.span.clone(),
        }];
        for (j, s) in per_ep {
            if s.contains(a) && s.contains(b) {
                evidence.push(Evidence {
                    claim: format!(
                        "`{}` writes both `{}` and `{}`",
                        program.entry_points[*j].name, a, b
                    ),
                    span: program.entry_points[*j].span.clone(),
                });
                if evidence.len() >= 4 {
                    break;
                }
            }
        }
        out.push(
            Hypothesis {
                id: String::new(),
                generator: "SX06".into(),
                mechanism: "accounting-desync".into(),
                assumption: format!(
                    "`{}` and `{}` on `{}` are expected to move together: {} of {} writers update both.",
                    a, b, ty, both, a_count
                ),
                inversion: format!(
                    "`{}` writes `{}` without `{}`, leaving the two accounting quantities inconsistent for a caller who takes this path.",
                    ep.name, a, b
                ),
                where_: vec![ep.span.clone()],
                entry_points: vec![ep.name.clone()],
                attacker_capability: format!(
                    "a caller able to use the `{}` path (an account they control in the right state)",
                    ep.name
                ),
                sink,
                evidence,
                falsifier: format!(
                    "Drive `{}` via `{}`, then check the invariant tying `{}` to `{}`. If the invariant holds for every input, the hypothesis is dead.",
                    a, ep.name, a, b
                ),
                kill_conditions: vec![
                    format!("`{}` and `{}` are independent by design on this path", a, b),
                    format!("`{}` cannot be reached with the attacker's state", ep.name),
                    "a committed test asserts the desync is intended".to_string(),
                ],
                priors: vec![
                    Prior {
                        name: "co_update_support".into(),
                        value: both.to_string(),
                        note: format!("of {a_count} writers of {a}"),
                    },
                    Prior {
                        name: "co_update_confidence".into(),
                        value: format!("{confidence:.3}"),
                        note: String::new(),
                    },
                ],
                rank_score: 0.0,
                rank_features,
                filters: Vec::new(),
                status: Status::Open,
            }
            .with_stable_id(),
        );
    }
}
