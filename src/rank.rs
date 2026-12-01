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
            + self.unknown_penalty * get("unknown_penalty");
        // Round to 6 decimals so the score is byte-stable in JSON across hosts.
        (raw * 1_000_000.0).round() / 1_000_000.0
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

    #[test]
    fn score_is_rounded() {
        let w = DEFAULT;
        let s = w.score(&feats(&[("co_update_confidence", 0.3333333)]));
        assert_eq!(s, (s * 1_000_000.0).round() / 1_000_000.0);
    }
}
