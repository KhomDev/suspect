//! The hypothesis object (`suspect.hypothesis/v1`).
//!
//! No severity, no "vulnerable" verdict, no exploitability score — by design
//! (prompt §0.1, §6.2). A hypothesis is a conjecture, its deterministic
//! evidence, its falsifier and a rank.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::span::Span;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hypothesis {
    /// Stable: generator id + content hash of the evidence, so the id survives
    /// reordering of the rest of the program.
    pub id: String,
    pub generator: String,
    pub mechanism: String,
    pub assumption: String,
    pub inversion: String,
    #[serde(rename = "where")]
    pub where_: Vec<Span>,
    pub entry_points: Vec<String>,
    pub attacker_capability: String,
    pub sink: SinkRef,
    pub evidence: Vec<Evidence>,
    pub falsifier: String,
    pub kill_conditions: Vec<String>,
    pub priors: Vec<Prior>,
    pub rank_score: f64,
    pub rank_features: BTreeMap<String, f64>,
    /// 1-based position in the ranked output (reached hypotheses only).
    #[serde(default)]
    pub rank_position: u32,
    /// False when a per-generator or per-entry-point cap moved it beyond K.
    #[serde(default)]
    pub within_budget: bool,
    /// True when the generator that emitted this hypothesis is gated off by
    /// default and the run used `--experimental` (item E1).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub experimental: bool,
    /// The gate numbers for an experimental hypothesis (item E1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gate: Option<crate::gate::GateNumbers>,
    pub filters: Vec<Filter>,
    pub status: Status,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum SinkRef {
    /// Reaches a value sink: the entry point has one, or the state it touches
    /// is read by an entry point that does.
    Reached {
        entry_point: String,
        kind: String,
        target: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        span: Option<Span>,
    },
    /// Examined but reaches no value sink and no state a sink reads.
    Parked { reason: String },
}

impl SinkRef {
    pub fn is_reached(&self) -> bool {
        matches!(self, SinkRef::Reached { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    pub claim: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prior {
    pub name: String,
    pub value: String,
    // `default` so a prior with no note reads back from our own JSON: the field
    // is skipped when empty, and a skipped field must still deserialise.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filter {
    pub kind: String,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cite: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Open,
    KilledByDesign,
    KilledUnreachable,
    KilledOutOfScope,
    KilledDuplicate,
    Promoted,
}

impl Hypothesis {
    /// Finalise the stable id from the evidence content. Call once, after the
    /// evidence is complete.
    pub fn with_stable_id(mut self) -> Self {
        self.id = stable_id(
            &self.generator,
            &self.mechanism,
            &self.entry_points,
            &self.where_,
            &self.evidence,
        );
        self
    }
}

/// Deterministic content id: `SXnn-<fnv1a64 hex>`. FNV-1a is not a security
/// hash; it is a stable, dependency-free identity for a set of evidence facts.
pub fn stable_id(
    generator: &str,
    mechanism: &str,
    entry_points: &[String],
    where_: &[Span],
    evidence: &[Evidence],
) -> String {
    let mut parts: Vec<String> = Vec::new();
    parts.push(format!("gen={generator}"));
    parts.push(format!("mech={mechanism}"));
    let mut eps: Vec<String> = entry_points.to_vec();
    eps.sort();
    parts.push(format!("eps={}", eps.join(",")));
    let mut spans: Vec<String> = where_.iter().map(|s| s.display()).collect();
    spans.sort();
    parts.push(format!("where={}", spans.join(",")));
    let mut evs: Vec<String> = evidence
        .iter()
        .map(|e| format!("{}@{}", e.claim, e.span.display()))
        .collect();
    evs.sort();
    parts.push(format!("ev={}", evs.join(";")));
    let canonical = parts.join("|");
    format!("{generator}-{:016x}", fnv1a64(canonical.as_bytes()))
}

/// FNV-1a 64-bit over bytes.
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(claim: &str, line: u32) -> Evidence {
        Evidence {
            claim: claim.into(),
            span: Span::new("src/lib.rs", line, line),
        }
    }

    #[test]
    fn id_is_stable_across_reordering() {
        let a = stable_id(
            "SX01",
            "account-relation-unchecked",
            &["b".into(), "a".into()],
            &[Span::new("f", 2, 2), Span::new("f", 1, 1)],
            &[ev("x", 2), ev("y", 1)],
        );
        let b = stable_id(
            "SX01",
            "account-relation-unchecked",
            &["a".into(), "b".into()],
            &[Span::new("f", 1, 1), Span::new("f", 2, 2)],
            &[ev("y", 1), ev("x", 2)],
        );
        assert_eq!(a, b);
        assert!(a.starts_with("SX01-"));
    }

    #[test]
    fn different_evidence_gives_different_id() {
        let a = stable_id("SX01", "m", &["a".into()], &[], &[ev("x", 1)]);
        let b = stable_id("SX01", "m", &["a".into()], &[], &[ev("x", 2)]);
        assert_ne!(a, b);
    }
}
