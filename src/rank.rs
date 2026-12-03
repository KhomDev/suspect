//! SX-R: deterministic ranking.
//!
//! Round 1 uses hand-set weights with a rationale (below). The score is a
//! deterministic function of the features a generator recorded. No ML at
//! runtime; a fitted ranker, if any, comes in Round 2 as a committed data file
//! with its training script and seed (priorart PA-B4 pattern).

use std::collections::BTreeMap;

use crate::hypothesis::Hypothesis;

/// Hand-set Round-1 weights. Rationale: a hypothesis that reaches a value sink
/// matters most; a constraint that many siblings enforce is a strong signal;
/// a co-update rule with high confidence is strong. Test-intent and dossier
/// demotion push down, never delete.
#[derive(Debug, Clone, Copy)]
pub struct Weights {
    pub sink_reach: f64,
    pub sibling_strength: f64,
    pub co_update_confidence: f64,
    pub git_prior: f64,
    pub fork_prior: f64,
    pub test_demote: f64,
    pub dossier_demote: f64,
    pub unknown_penalty: f64,
    /// R4 E4: a path with more bound checks is more likely deliberate. Negative,
    /// and small: it must not reorder across generators, only within one.
    pub guard_count: f64,
    /// R4 E4: a shape that fires once in a program is sharper than one that fires
    /// on every instruction.
    pub input_variance: f64,
}

pub const DEFAULT: Weights = Weights {
    sink_reach: 2.0,
    sibling_strength: 0.5,
    co_update_confidence: 1.5,
    git_prior: 0.3,
    fork_prior: 0.3,
    test_demote: -1.0,
    dossier_demote: -0.8,
    unknown_penalty: -0.7,
    guard_count: -0.25,
    input_variance: -0.05,
};

impl Weights {
    pub fn score(&self, features: &BTreeMap<String, f64>) -> f64 {
        let get = |k: &str| features.get(k).copied().unwrap_or(0.0);
        let raw = self.sink_reach * get("sink_reach")
            + self.sibling_strength * get("sibling_strength").min(10.0)
            + self.co_update_confidence * get("co_update_confidence")
            + self.git_prior * get("git_prior")
            + self.fork_prior * get("fork_prior")
            + self.test_demote * get("test_demote")
            + self.dossier_demote * get("dossier_demote")
            + self.unknown_penalty * get("unknown_penalty")
            + self.guard_count * get("guard_count")
            + self.input_variance * get("input_variance");
        // Round to 6 decimals so the score is byte-stable in JSON across hosts.
        (raw * 1_000_000.0).round() / 1_000_000.0
    }
}

/// Features with variance (R4 redesign memo §3.2), computed from the IR so that
/// hypotheses from the *same* generator can differ in score. Without this every
/// reached hypothesis scores `sink_reach * 2.0` and the order is the id
/// tie-break: R3 measured 48 of the top 50 tied (R3 review §1).
///
/// - `guard_count`: the mean number of checks bound to the accounts on the
///   hypothesis' path. A path with many checks is more likely deliberate, so it
///   *lowers* the score — this is a demotion, never a deletion.
/// - `input_variance`: how many hypotheses in this program share the same
///   generator and mechanism. A shape that fires once is a sharper signal than
///   one that fires on every instruction.
pub fn enrich(program: &crate::ir::Program, hyps: &mut [Hypothesis]) {
    use std::collections::BTreeMap;
    let rels = crate::relations::build(program);
    let mut per_shape: BTreeMap<(String, String), f64> = BTreeMap::new();
    for h in hyps.iter() {
        *per_shape
            .entry((h.generator.clone(), h.mechanism.clone()))
            .or_insert(0.0) += 1.0;
    }
    for h in hyps.iter_mut() {
        let mut guards = 0usize;
        let mut eps = 0usize;
        for name in &h.entry_points {
            let Some(i) = program.entry_points.iter().position(|e| &e.name == name) else {
                continue;
            };
            eps += 1;
            guards += program.entry_points[i].guards.len();
            if let Some(ir) = rels.get(i) {
                guards += ir
                    .accounts
                    .iter()
                    .filter(|a| !a.relations.is_empty() || !a.established.is_empty())
                    .count();
            }
        }
        let mean_guards = if eps == 0 {
            0.0
        } else {
            guards as f64 / eps as f64
        };
        h.rank_features
            .insert("guard_count".to_string(), mean_guards);
        let shape = per_shape
            .get(&(h.generator.clone(), h.mechanism.clone()))
            .copied()
            .unwrap_or(1.0);
        h.rank_features.insert("input_variance".to_string(), shape);
    }
}

/// Apply the weights to every hypothesis, setting `rank_score`.
pub fn apply(weights: &Weights, hyps: &mut [Hypothesis]) {
    for h in hyps.iter_mut() {
        h.rank_score = weights.score(&h.rank_features);
    }
}

/// Sort reached hypotheses by score descending, then id ascending (a total,
/// stable order that does not depend on generation order).
pub fn sort_ranked(hyps: &mut [Hypothesis]) {
    hyps.sort_by(|a, b| {
        b.rank_score
            .partial_cmp(&a.rank_score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// Sort and assign `rank_position` / `within_budget`, applying a per-generator
/// and a per-(generator, entry point) cap so one generator cannot flood the
/// ranked list (review R1-8). Capped hypotheses stay in the output, marked
/// beyond the budget; nothing is deleted.
pub fn rank_reached(hyps: &mut Vec<Hypothesis>, budget: usize) {
    sort_ranked(hyps);
    let max_per_generator = (budget / 3).max(2);
    let max_per_entry_point = 2;

    let mut gen_count: BTreeMap<String, usize> = BTreeMap::new();
    let mut ep_count: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut selected: Vec<usize> = Vec::new();
    let mut deferred: Vec<usize> = Vec::new();

    for (i, h) in hyps.iter().enumerate() {
        let ep = h.entry_points.first().cloned().unwrap_or_default();
        let gk = (h.generator.clone(), ep);
        let gc = gen_count.get(&h.generator).copied().unwrap_or(0);
        let ec = ep_count.get(&gk).copied().unwrap_or(0);
        if selected.len() < budget && gc < max_per_generator && ec < max_per_entry_point {
            selected.push(i);
            *gen_count.entry(h.generator.clone()).or_default() += 1;
            *ep_count.entry(gk).or_default() += 1;
        } else {
            deferred.push(i);
        }
    }

    // Stable output order: selected in rank order, then deferred in rank order.
    let selected_len = selected.len();
    let order: Vec<usize> = selected.into_iter().chain(deferred).collect();
    let old = std::mem::take(hyps);
    let mut reordered: Vec<Hypothesis> = Vec::with_capacity(old.len());
    let mut by_index: Vec<Option<Hypothesis>> = old.into_iter().map(Some).collect();
    for (pos, idx) in order.iter().enumerate() {
        if let Some(mut h) = by_index[*idx].take() {
            h.rank_position = (pos + 1) as u32;
            h.within_budget = pos < selected_len;
            reordered.push(h);
        }
    }
    *hyps = reordered;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feats(pairs: &[(&str, f64)]) -> BTreeMap<String, f64> {
        pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect()
    }

    #[test]
    fn sink_reach_dominates() {
        let w = DEFAULT;
        let with_sink = w.score(&feats(&[("sink_reach", 1.0)]));
        let without = w.score(&feats(&[("sibling_strength", 3.0)]));
        assert!(with_sink > without);
    }

    #[test]
    fn demotion_lowers_score() {
        let w = DEFAULT;
        let base = w.score(&feats(&[("sink_reach", 1.0)]));
        let demoted = w.score(&feats(&[("sink_reach", 1.0), ("test_demote", 1.0)]));
        assert!(demoted < base);
    }

    fn hyp(generator: &str, ep: &str, id: &str, score: f64) -> Hypothesis {
        Hypothesis {
            id: id.into(),
            generator: generator.into(),
            mechanism: "m".into(),
            assumption: "a".into(),
            inversion: "i".into(),
            where_: Vec::new(),
            entry_points: vec![ep.into()],
            attacker_capability: "c".into(),
            sink: crate::hypothesis::SinkRef::Parked {
                reason: "test".into(),
            },
            evidence: Vec::new(),
            falsifier: "f".into(),
            kill_conditions: Vec::new(),
            priors: Vec::new(),
            rank_score: score,
            rank_features: BTreeMap::new(),
            rank_position: 0,
            within_budget: true,
            experimental: false,
            gate: None,
            filters: Vec::new(),
            status: crate::hypothesis::Status::Open,
        }
    }

    #[test]
    fn per_generator_and_per_entry_point_caps_hold() {
        let mut hyps: Vec<Hypothesis> = (0..20)
            .map(|i| hyp("SX02", "go", &format!("SX02-{i:016x}"), 10.0 - i as f64))
            .collect();
        hyps.push(hyp("SX06", "other", "SX06-0000000000000001", 1.0));
        rank_reached(&mut hyps, 25);
        let gens = hyps.iter().filter(|h| h.within_budget).count();
        assert!(gens <= 25);
        let sx02 = hyps
            .iter()
            .filter(|h| h.generator == "SX02" && h.within_budget)
            .count();
        assert!(sx02 <= 2, "per-entry-point cap failed: {sx02}");
        assert!(hyps.iter().all(|h| h.rank_position > 0));
    }

    #[test]
    fn score_uses_every_weight_with_its_sign() {
        let all = feats(&[
            ("sink_reach", 1.0),
            ("sibling_strength", 3.0),
            ("co_update_confidence", 2.0),
            ("git_prior", 1.0),
            ("fork_prior", 1.0),
            ("test_demote", 1.0),
            ("dossier_demote", 1.0),
            ("unknown_penalty", 1.0),
            ("guard_count", 2.0),
            ("input_variance", 2.0),
        ]);
        // 2 + 0.5*3 + 1.5*2 + 0.3 + 0.3 - 1 - 0.8 - 0.7 - 0.25*2 - 0.05*2
        assert_eq!(DEFAULT.score(&all), 4.0);
    }

    #[test]
    fn the_r4_features_move_the_score_within_one_generator() {
        // Two hypotheses from the same generator, same sink reach: the one on a
        // path with more bound checks scores lower, and the one whose shape is
        // rare scores higher. That is the tie-break R3 review section 1 found
        // missing (48 of the top 50 tied).
        let sparse = DEFAULT.score(&feats(&[("sink_reach", 1.0), ("guard_count", 0.0)]));
        let guarded = DEFAULT.score(&feats(&[("sink_reach", 1.0), ("guard_count", 4.0)]));
        assert!(guarded < sparse, "{guarded} !< {sparse}");
        let common = DEFAULT.score(&feats(&[("sink_reach", 1.0), ("input_variance", 9.0)]));
        let rare = DEFAULT.score(&feats(&[("sink_reach", 1.0), ("input_variance", 1.0)]));
        assert!(rare > common, "{rare} !> {common}");
    }

    #[test]
    fn enrich_counts_shapes_and_means_the_guards_over_entry_points() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> { ctx.accounts.vault.total = 1; Ok(()) }
    pub fn other(ctx: Context<Go>) -> Result<()> { ctx.accounts.vault.total = 2; Ok(()) }
}
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(mut, has_one = authority)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub total: u64, pub authority: Pubkey }
"#;
        let program = crate::frontend::anchor::parse_files(
            &[("src/lib.rs".to_string(), src.to_string())],
            None,
        );
        let rels = crate::relations::build(&program);
        // The independent expectation: guards on the entry point plus accounts
        // that carry a relation or an established fact, summed and divided by
        // the number of entry points that resolved.
        let mut total = 0usize;
        for (i, ep) in program.entry_points.iter().enumerate() {
            total += ep.guards.len();
            total += rels[i]
                .accounts
                .iter()
                .filter(|a| !a.relations.is_empty() || !a.established.is_empty())
                .count();
        }
        assert!(total > 0, "the fixture must carry at least one bound check");
        assert_eq!(program.entry_points.len(), 2);

        let mut two = hyp("SX02", "go", "SX02-a", 0.0);
        two.entry_points = vec!["go".into(), "other".into()];
        let mut same_shape = hyp("SX02", "go", "SX02-b", 0.0);
        same_shape.entry_points = vec!["go".into()];
        let mut other_shape = hyp("SX06", "go", "SX06-a", 0.0);
        other_shape.entry_points = vec!["missing".into()];
        let mut hyps = vec![two, same_shape, other_shape];
        enrich(&program, &mut hyps);

        // Two hypotheses share (SX02, m); one is alone as (SX06, m).
        assert_eq!(hyps[0].rank_features["input_variance"], 2.0);
        assert_eq!(hyps[1].rank_features["input_variance"], 2.0);
        assert_eq!(hyps[2].rank_features["input_variance"], 1.0);
        // The mean over two entry points is the sum over two, not the product.
        assert_eq!(hyps[0].rank_features["guard_count"], total as f64 / 2.0);
        // An entry point that does not resolve contributes nothing, and a
        // hypothesis with none resolved has a mean of exactly zero.
        assert_eq!(hyps[2].rank_features["guard_count"], 0.0);
    }

    #[test]
    fn sort_ranked_orders_by_score_then_id() {
        let mut hyps = vec![
            hyp("SX01", "a", "SX01-a", 1.0),
            hyp("SX01", "b", "SX01-b", 3.0),
            hyp("SX01", "c", "SX01-c", 2.0),
            hyp("SX01", "d", "SX01-a2", 2.0),
        ];
        sort_ranked(&mut hyps);
        let ids: Vec<&str> = hyps.iter().map(|h| h.id.as_str()).collect();
        assert_eq!(ids, ["SX01-b", "SX01-a2", "SX01-c", "SX01-a"]);
    }

    #[test]
    fn the_generator_cap_is_budget_div_three() {
        // Five distinct entry points, one generator: the cap is 2 of 6 and 3
        // of 9. Kills `/` -> `*`, `%`, and `+=` -> `*=` in the counters.
        let mut hyps: Vec<Hypothesis> = (0..5)
            .map(|i| hyp("SX02", &format!("ep{i}"), &format!("SX02-{i:016x}"), 10.0))
            .collect();
        rank_reached(&mut hyps, 6);
        assert_eq!(hyps.iter().filter(|h| h.within_budget).count(), 2);
        let mut hyps: Vec<Hypothesis> = (0..5)
            .map(|i| hyp("SX02", &format!("ep{i}"), &format!("SX02-{i:016x}"), 10.0))
            .collect();
        rank_reached(&mut hyps, 9);
        assert_eq!(hyps.iter().filter(|h| h.within_budget).count(), 3);
        // A budget below the cap selects exactly the budget.
        let mut hyps: Vec<Hypothesis> = (0..5)
            .map(|i| hyp("SX02", &format!("ep{i}"), &format!("SX02-{i:016x}"), 10.0))
            .collect();
        rank_reached(&mut hyps, 2);
        assert_eq!(hyps.iter().filter(|h| h.within_budget).count(), 2);
    }

    #[test]
    fn score_is_rounded() {
        let w = DEFAULT;
        let s = w.score(&feats(&[("co_update_confidence", 0.3333333)]));
        assert_eq!(s, (s * 1_000_000.0).round() / 1_000_000.0);
    }
}
