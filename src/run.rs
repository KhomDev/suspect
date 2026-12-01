//! The run object (`suspect.run/v1`): tool version, input hashes, hypotheses,
//! parked list, coverage map and the blind-spot footer.

use serde::{Deserialize, Serialize};

use crate::coverage::Coverage;
use crate::hypothesis::{Hypothesis, fnv1a64};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub schema: String,
    pub tool: Tool,
    pub inputs: Vec<Input>,
    pub budget: usize,
    pub hypotheses: Vec<Hypothesis>,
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
    /// FNV-1a 64 of the bytes read. A provenance id, not a security hash.
    pub fnv1a64: String,
}

impl Input {
    pub fn of(path: impl Into<String>, bytes: &[u8]) -> Self {
        Input {
            path: path.into(),
            fnv1a64: format!("{:016x}", fnv1a64(bytes)),
        }
    }
}

impl Run {
    pub fn schema_id() -> &'static str {
        "suspect.run/v1"
    }

    /// Reached hypotheses in rank order, truncated at the budget.
    pub fn ranked(&self) -> Vec<&Hypothesis> {
        let mut v: Vec<&Hypothesis> = self
            .hypotheses
            .iter()
            .filter(|h| h.sink.is_reached())
            .collect();
        v.truncate(self.budget);
        v
    }

    /// Parked hypotheses, deterministic order.
    pub fn parked(&self) -> Vec<&Hypothesis> {
        let mut v: Vec<&Hypothesis> = self
            .hypotheses
            .iter()
            .filter(|h| !h.sink.is_reached())
            .collect();
        v.sort_by(|a, b| a.id.cmp(&b.id));
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_hash_is_deterministic() {
        let a = Input::of("src/lib.rs", b"hello");
        let b = Input::of("src/lib.rs", b"hello");
        assert_eq!(a, b);
        assert_eq!(a.fnv1a64.len(), 16);
    }
}
