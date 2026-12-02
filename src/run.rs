//! The run object (`suspect.run/v1`): tool version, input hashes, hypotheses,
//! parked list, coverage map and the blind-spot footer.
//!
//! Reached hypotheses are ranked in `hypotheses`; hypotheses that reach no
//! value sink are in `parked`, never mixed into the ranked list (review R1-8).
//! Hypotheses beyond the budget stay in `hypotheses` with `within_budget=false`,
//! so a capped hypothesis is visible and marked, not silently dropped.

use serde::{Deserialize, Serialize};

use crate::coverage::Coverage;
use crate::hypothesis::Hypothesis;
use crate::sha256;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub schema: String,
    pub tool: Tool,
    pub inputs: Vec<Input>,
    pub budget: usize,
    /// Reached hypotheses in rank order, including those beyond the budget.
    pub hypotheses: Vec<Hypothesis>,
    /// Examined but no value sink reached.
    pub parked: Vec<Hypothesis>,
    /// In-scope source lines read (all `.rs`/`.sol` inputs).
    pub loc: usize,
    pub hypotheses_total: usize,
    pub hypotheses_beyond_budget: usize,
    pub hypotheses_per_kloc: f64,
    pub coverage: Coverage,
    pub blind_spots: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tool {
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Input {
    /// Repo-relative path. Never an absolute host path.
    pub path: String,
    /// SHA-256 of the bytes read (review R1-10).
    pub sha256: String,
    /// Line count, used for hypotheses-per-kLOC.
    pub lines: usize,
}

impl Input {
    pub fn of(path: impl Into<String>, bytes: &[u8]) -> Self {
        Input {
            path: path.into(),
            sha256: sha256::hex(bytes),
            lines: bytes.iter().filter(|&&b| b == b'\n').count()
                + usize::from(!bytes.is_empty() && !bytes.ends_with(b"\n")),
        }
    }
}

impl Run {
    pub fn schema_id() -> &'static str {
        "suspect.run/v1"
    }

    /// Reached hypotheses within the budget, in rank order.
    pub fn ranked(&self) -> Vec<&Hypothesis> {
        self.hypotheses
            .iter()
            .filter(|h| h.within_budget)
            .take(self.budget)
            .collect()
    }

    /// Reached hypotheses that the cap or the budget moved beyond K.
    pub fn beyond_budget(&self) -> Vec<&Hypothesis> {
        self.hypotheses
            .iter()
            .filter(|h| !h.within_budget)
            .collect()
    }

    /// Parked hypotheses, deterministic order.
    pub fn parked(&self) -> Vec<&Hypothesis> {
        self.parked.iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_hash_is_sha256() {
        let a = Input::of("src/lib.rs", b"hello");
        let b = Input::of("src/lib.rs", b"hello");
        assert_eq!(a, b);
        assert_eq!(a.sha256.len(), 64);
        assert_eq!(
            a.sha256,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        assert_eq!(a.lines, 1);
    }

    fn demo_run(budget: usize) -> Run {
        let dir =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/vault-anchor");
        let (run, _p, _w) =
            crate::scan::scan_with(&dir, crate::scan::FrameworkChoice::Auto, budget, true).unwrap();
        run
    }

    #[test]
    fn beyond_budget_returns_the_capped_hypotheses() {
        // Kills the "beyond_budget -> vec![]" mutant: with budget 0 every
        // reached hypothesis is beyond K and none is ranked.
        let run = demo_run(0);
        assert!(!run.hypotheses.is_empty(), "fixture must emit hypotheses");
        assert!(run.ranked().is_empty());
        assert_eq!(run.beyond_budget().len(), run.hypotheses.len());
    }

    #[test]
    fn ranked_respects_the_budget_even_if_a_row_claims_within_budget() {
        let base = demo_run(0);
        let mut a = base.hypotheses[0].clone();
        let mut b = a.clone();
        a.within_budget = true;
        b.within_budget = true;
        b.id = format!("{}-b", a.id);
        let run = Run {
            hypotheses: vec![a, b],
            budget: 1,
            ..base
        };
        assert_eq!(run.ranked().len(), 1);
        assert_eq!(run.beyond_budget().len(), 0); // within_budget flags are respected
    }

    #[test]
    fn input_line_count_handles_empty_and_trailing_newline() {
        assert_eq!(Input::of("f", b"").lines, 0);
        assert_eq!(
            Input::of(
                "f", b"a
"
            )
            .lines,
            1
        );
        assert_eq!(Input::of("f", b"a").lines, 1);
        assert_eq!(
            Input::of(
                "f", b"a
b"
            )
            .lines,
            2
        );
    }

    #[test]
    fn positive_loc_gives_a_positive_per_kloc_rate() {
        let run = demo_run(25);
        assert!(run.loc > 0);
        assert!(run.hypotheses_per_kloc > 0.0);
    }
}
