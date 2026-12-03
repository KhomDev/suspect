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

/// The active support/confidence (`data/generator_params.json` names them
/// `SX06.min_support` and `SX06.min_confidence`; R3 B2.2). The defaults are
/// Engler et al.'s support >= 3 and a 0.75 majority.
fn min_support() -> usize {
    crate::params::count("SX06.min_support").max(1)
}

fn min_confidence() -> f64 {
    crate::params::get("SX06.min_confidence")
}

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

    // One hypothesis per (state type, deviant entry point): a deviant write
    // that omits several co-updated fields is one shadow-accounting site, not
    // one hypothesis per pair. Keep the strongest rule by (confidence, support,
    // field names) so the surviving hypothesis is deterministic (review D6).
    let mut best: BTreeMap<(String, String), (f64, usize, Hypothesis)> = BTreeMap::new();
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
        // Padding and reserved fields are not accounting quantities; a rule
        // pairing them is an artefact of small write sets. Require both sides
        // to be numeric state fields of this type (review D6: volume).
        let field_list: Vec<String> = fields
            .into_iter()
            .filter(|f| is_accounting_field(program, t, f))
            .collect();

        for ai in 0..field_list.len() {
            for bi in (ai + 1)..field_list.len() {
                let a = &field_list[ai];
                let b = &field_list[bi];
                // rule a -> b, then rule b -> a
                consider_rule(program, facts, t, &per_ep, a, b, &mut best);
                consider_rule(program, facts, t, &per_ep, b, a, &mut best);
            }
        }
    }

    let mut out: Vec<Hypothesis> = best.into_values().map(|(_, _, h)| h).collect();
    out.sort_by(|x, y| x.id.cmp(&y.id));
    out
}

fn is_accounting_field(program: &Program, ty: &str, field: &str) -> bool {
    let lower = field.to_ascii_lowercase();
    if lower.starts_with("padding")
        || lower.contains("padding")
        || lower.starts_with("reserved")
        || lower.contains("reserved")
    {
        return false;
    }
    let Some(state) = program.state_types.iter().find(|s| s.name == ty) else {
        return false;
    };
    let Some(f) = state.fields.iter().find(|f| f.name == field) else {
        return false;
    };
    let t = f.ty.trim();
    t == "u64"
        || t == "u128"
        || t == "u32"
        || t == "u16"
        || t == "u8"
        || t == "i64"
        || t == "i128"
        || t == "i32"
        || t == "i16"
        || t == "i8"
        || t.ends_with("Uint128")
        || t.ends_with("Int128")
}

#[allow(clippy::too_many_arguments)]
fn consider_rule(
    program: &Program,
    facts: &Facts,
    ty: &str,
    per_ep: &[(usize, BTreeSet<String>)],
    a: &str,
    b: &str,
    out: &mut BTreeMap<(String, String), (f64, usize, Hypothesis)>,
) {
    let a_count = per_ep.iter().filter(|(_, s)| s.contains(a)).count();
    if a_count < min_support() {
        return;
    }
    let both = per_ep
        .iter()
        .filter(|(_, s)| s.contains(a) && s.contains(b))
        .count();
    if both < min_support() {
        return;
    }
    let confidence = both as f64 / a_count as f64;
    if confidence < min_confidence() {
        return;
    }
    for (i, set) in per_ep {
        if !set.contains(a) || set.contains(b) {
            continue;
        }
        let ep = &program.entry_points[*i];
        let sink = facts.sink_ref_field(
            ep,
            Some(ty),
            Some(a),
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
        let h = Hypothesis {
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
                where_: super::sx01::hypothesis_spans(ep),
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
                rank_position: 0,
                within_budget: true,
                        experimental: false,
                        gate: None,
            }
            .with_stable_id();
        let key = (ty.to_string(), ep.name.clone());
        let better = match out.get(&key) {
            None => true,
            Some((c, s, _)) => (confidence, both) > (*c, *s),
        };
        if better {
            out.insert(key, (confidence, both, h));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hypothesis::SinkRef;
    use crate::ir::{
        AccountKind, AccountParam, EntryPoint, Framework, Program, StateField, StateRef, StateType,
    };
    use crate::span::Span;

    fn program_with(fields: &[(&str, &str)]) -> Program {
        let mut p = Program::empty(Framework::Anchor);
        p.state_types.push(StateType {
            name: "S".into(),
            span: Span::new("src/lib.rs", 1, 1),
            fields: fields
                .iter()
                .map(|(n, t)| StateField {
                    name: (*n).into(),
                    ty: (*t).into(),
                })
                .collect(),
        });
        p
    }

    /// One entry point that writes `fields` of the state account `state`.
    fn writer(p: &mut Program, name: &str, fields: &[&str]) {
        p.entry_points.push(EntryPoint {
            name: name.into(),
            handler: name.into(),
            body_resolved: true,
            span: Span::new("src/lib.rs", 1, 1),
            accounts_type: None,
            params: Vec::new(),
            accounts: vec![AccountParam {
                name: "state".into(),
                kind: AccountKind::Typed { ty: "S".into() },
                writable: true,
                optional: false,
                constraints: Vec::new(),
                span: Span::new("src/lib.rs", 1, 1),
            }],
            writes: fields
                .iter()
                .map(|f| StateRef {
                    account: "state".into(),
                    field: (*f).into(),
                    span: Span::new("src/lib.rs", 1, 1),
                })
                .collect(),
            reads: Vec::new(),
            sinks: Vec::new(),
            arith: Vec::new(),
            guards: Vec::new(),
            uses_remaining_accounts: false,
            handler_spans: Vec::new(),
            unknowns: Vec::new(),
        });
    }

    fn accounting_program(writers_spec: &[(&str, &[&str])]) -> Program {
        let mut p = program_with(&[("total", "u64"), ("shares", "u64")]);
        for (name, fields) in writers_spec {
            writer(&mut p, name, fields);
        }
        p
    }

    fn marker(assumption: &str) -> Hypothesis {
        Hypothesis {
            id: "X-1".into(),
            generator: "SX06".into(),
            mechanism: "accounting-desync".into(),
            assumption: assumption.into(),
            inversion: String::new(),
            where_: Vec::new(),
            entry_points: Vec::new(),
            attacker_capability: String::new(),
            sink: SinkRef::Parked {
                reason: "test".into(),
            },
            evidence: Vec::new(),
            falsifier: String::new(),
            kill_conditions: Vec::new(),
            priors: Vec::new(),
            rank_score: 0.0,
            rank_features: BTreeMap::new(),
            rank_position: 0,
            within_budget: true,
            experimental: false,
            gate: None,
            filters: Vec::new(),
            status: Status::Open,
        }
    }

    fn sets(rows: &[(usize, &[&str])]) -> Vec<(usize, BTreeSet<String>)> {
        rows.iter()
            .map(|(i, fields)| {
                (
                    *i,
                    fields
                        .iter()
                        .map(|f| (*f).to_string())
                        .collect::<BTreeSet<_>>(),
                )
            })
            .collect()
    }

    #[test]
    fn accounting_fields_are_numeric_and_not_padding() {
        let p = program_with(&[
            ("total", "u64"),
            ("shares", "u128"),
            ("w32", "u32"),
            ("w16", "u16"),
            ("w8", "u8"),
            ("wide", "Uint128"),
            ("i128b", "i128"),
            ("i64b", "i64"),
            ("i32b", "i32"),
            ("i16b", "i16"),
            ("i8b", "i8"),
            ("iwide", "Int128"),
            ("owner", "Pubkey"),
            ("padding_0", "u64"),
            ("uses_padding_later", "u64"),
            ("reserved_1", "u64"),
            ("has_reserved", "u64"),
            ("flag", "bool"),
        ]);
        assert!(is_accounting_field(&p, "S", "total"));
        assert!(is_accounting_field(&p, "S", "shares"));
        assert!(is_accounting_field(&p, "S", "wide"));
        for f in [
            "w32", "w16", "w8", "i128b", "i64b", "i32b", "i16b", "i8b", "iwide",
        ] {
            assert!(is_accounting_field(&p, "S", f), "{f}");
        }
        assert!(!is_accounting_field(&p, "S", "owner"));
        assert!(!is_accounting_field(&p, "S", "padding_0"));
        assert!(!is_accounting_field(&p, "S", "uses_padding_later"));
        assert!(!is_accounting_field(&p, "S", "reserved_1"));
        assert!(!is_accounting_field(&p, "S", "has_reserved"));
        assert!(!is_accounting_field(&p, "S", "flag"));
        assert!(!is_accounting_field(&p, "S", "missing"));
        assert!(!is_accounting_field(&p, "Other", "total"));
    }

    #[test]
    fn a_confident_deviant_writer_is_reported() {
        // 5 writers of `total`, 4 of them also write `shares`: both support and
        // confidence are above the floor, so the deviant fifth is reported.
        let p = accounting_program(&[
            ("e0", &["total", "shares"]),
            ("e1", &["total", "shares"]),
            ("e2", &["total", "shares"]),
            ("e3", &["total", "shares"]),
            ("e4", &["total"]),
        ]);
        let out = generate(&p, &Facts::build(&p));
        assert_eq!(out.len(), 1, "{out:?}");
        let h = &out[0];
        assert_eq!(h.mechanism, "accounting-desync");
        assert_eq!(h.entry_points, vec!["e4".to_string()]);
        assert!(
            h.evidence[0].claim.contains("in 4 of 5"),
            "{:?}",
            h.evidence
        );
        assert!(
            h.priors
                .iter()
                .any(|p| p.name == "co_update_confidence" && p.value == "0.800")
        );
    }

    #[test]
    fn a_minority_deviant_writer_is_not_reported() {
        // 5 writers of `total`, only 3 of them also write `shares`: the
        // confidence floor (0.6 < 0.75) rejects the rule.
        let p = accounting_program(&[
            ("e0", &["total", "shares"]),
            ("e1", &["total", "shares"]),
            ("e2", &["total", "shares"]),
            ("e3", &["total"]),
            ("e4", &["total"]),
        ]);
        let out = generate(&p, &Facts::build(&p));
        assert!(out.is_empty(), "{out:?}");
    }

    #[test]
    fn a_pair_below_the_support_floor_produces_no_rule() {
        // Two writers, one of them deviant: the later confidence check rejects
        // the pair whatever the support floor says, so no rule is mined.
        let p = accounting_program(&[("e0", &["total", "shares"]), ("e1", &["total"])]);
        let out = generate(&p, &Facts::build(&p));
        assert!(out.is_empty(), "{out:?}");
    }

    #[test]
    fn evidence_lists_only_the_entry_points_that_write_both_fields() {
        let p = accounting_program(&[
            ("e0", &["total"]),
            ("e1", &["total", "shares"]),
            ("e2", &["total", "shares"]),
            ("e3", &["total", "shares"]),
        ]);
        let facts = Facts::build(&p);
        let per_ep = sets(&[
            (0, &["total"]),
            (1, &["total", "shares"]),
            (2, &["total", "shares"]),
            (3, &["total", "shares"]),
        ]);
        let mut out = BTreeMap::new();
        consider_rule(&p, &facts, "S", &per_ep, "total", "shares", &mut out);
        let h = &out[&("S".to_string(), "e0".to_string())].2;
        let claims: Vec<&str> = h.evidence.iter().map(|e| e.claim.as_str()).collect();
        assert!(
            claims.iter().any(|c| c.contains("`e3` writes both")),
            "{claims:?}"
        );
        assert!(
            !claims.iter().any(|c| c.contains("`e0` writes both")),
            "an entry point that only writes `total` is not co-update evidence: {claims:?}"
        );
    }

    #[test]
    fn a_stronger_rule_replaces_a_weaker_one_on_the_same_entry_point() {
        let p = accounting_program(&[
            ("e0", &["total", "shares"]),
            ("e1", &["total", "shares"]),
            ("e2", &["total", "shares"]),
            ("e3", &["total"]),
        ]);
        let facts = Facts::build(&p);
        let per_ep = sets(&[
            (0, &["total", "shares"]),
            (1, &["total", "shares"]),
            (2, &["total", "shares"]),
            (3, &["total"]),
        ]);
        let key = ("S".to_string(), "e3".to_string());
        let mut out = BTreeMap::new();
        out.insert(key.clone(), (0.5, 2, marker("weaker")));
        consider_rule(&p, &facts, "S", &per_ep, "total", "shares", &mut out);
        assert_ne!(out[&key].2.assumption, "weaker", "a stronger rule wins");
        assert_eq!(out[&key].0, 0.75);
    }

    #[test]
    fn an_equally_strong_rule_does_not_displace_the_first() {
        let p = accounting_program(&[
            ("e0", &["total", "shares"]),
            ("e1", &["total", "shares"]),
            ("e2", &["total", "shares"]),
            ("e3", &["total"]),
        ]);
        let facts = Facts::build(&p);
        let per_ep = sets(&[
            (0, &["total", "shares"]),
            (1, &["total", "shares"]),
            (2, &["total", "shares"]),
            (3, &["total"]),
        ]);
        let key = ("S".to_string(), "e3".to_string());
        let mut out = BTreeMap::new();
        out.insert(key.clone(), (0.75, 3, marker("equal")));
        consider_rule(&p, &facts, "S", &per_ep, "total", "shares", &mut out);
        assert_eq!(
            out[&key].2.assumption, "equal",
            "an equal rule keeps the first hypothesis (deterministic output)"
        );
    }
}
