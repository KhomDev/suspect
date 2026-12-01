//! E1: the generator enable gate.
//!
//! `scan` emits only generators listed as enabled in the committed data file
//! `data/generator_gate.json`. `--experimental` adds the rest, and every
//! hypothesis from a gated-off generator carries `experimental: true` plus its
//! gate numbers. An unknown generator id is treated as gated off: the safe
//! default is silence, never an unmeasured emission.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::hypothesis::Hypothesis;

/// Gate numbers copied onto an experimental hypothesis (prompt item E1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GateNumbers {
    pub gate_set: String,
    pub seed: u64,
    pub n: usize,
    pub real: usize,
    pub rate: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wilson_low: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wilson_high: Option<f64>,
    pub kappa: f64,
    pub decision: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneratorGate {
    pub id: String,
    pub enabled: bool,
    pub gate_set: String,
    pub seed: u64,
    pub n: usize,
    pub real: usize,
    pub rate: f64,
    pub wilson_low: Option<f64>,
    pub wilson_high: Option<f64>,
    pub kappa: f64,
    pub decision: String,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Threshold {
    pub statistic: String,
    pub comparison: String,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GateSet {
    pub id: String,
    pub commit: String,
    pub seed: u64,
    pub readers: String,
    pub kappa: f64,
    pub sample: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GateFile {
    pub schema: String,
    pub updated: String,
    pub threshold: Threshold,
    pub gate_sets: Vec<GateSet>,
    pub generators: Vec<GeneratorGate>,
}

const GATE_JSON: &str = include_str!("../data/generator_gate.json");

static GATE: OnceLock<GateFile> = OnceLock::new();

/// The committed gate file. A malformed committed file is a build defect and
/// is caught by `tests/gate.rs`; at runtime it degrades to an empty set, which
/// gates every generator off (the safe direction).
pub fn file() -> &'static GateFile {
    GATE.get_or_init(|| {
        serde_json::from_str(GATE_JSON).unwrap_or(GateFile {
            schema: "suspect.generator_gate/v1".into(),
            updated: String::new(),
            threshold: Threshold {
                statistic: "wilson_lower_bound".into(),
                comparison: ">=".into(),
                value: 0.5,
            },
            gate_sets: Vec::new(),
            generators: Vec::new(),
        })
    })
}

pub fn entry(id: &str) -> Option<&'static GeneratorGate> {
    file().generators.iter().find(|g| g.id == id)
}

/// A generator is enabled only when the committed file says so.
pub fn is_enabled(id: &str) -> bool {
    entry(id).map(|g| g.enabled).unwrap_or(false)
}

/// Ids a default (non-experimental) scan may emit.
pub fn enabled_ids() -> Vec<String> {
    file()
        .generators
        .iter()
        .filter(|g| g.enabled)
        .map(|g| g.id.clone())
        .collect()
}

/// Mark a hypothesis with its gate status. Only gated-off generators carry
/// `experimental` and the gate numbers; an enabled generator's hypothesis is
/// ordinary output.
pub fn annotate(h: &mut Hypothesis) {
    match entry(&h.generator) {
        Some(g) if !g.enabled => {
            h.experimental = true;
            h.gate = Some(GateNumbers {
                gate_set: g.gate_set.clone(),
                seed: g.seed,
                n: g.n,
                real: g.real,
                rate: g.rate,
                wilson_low: g.wilson_low,
                wilson_high: g.wilson_high,
                kappa: g.kappa,
                decision: g.decision.clone(),
            });
        }
        _ => {}
    }
}

pub fn numbers(id: &str) -> Option<GateNumbers> {
    entry(id).map(|g| GateNumbers {
        gate_set: g.gate_set.clone(),
        seed: g.seed,
        n: g.n,
        real: g.real,
        rate: g.rate,
        wilson_low: g.wilson_low,
        wilson_high: g.wilson_high,
        kappa: g.kappa,
        decision: g.decision.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn committed_file_parses() {
        let f = file();
        assert_eq!(f.schema, "suspect.generator_gate/v1");
        assert_eq!(f.threshold.value, 0.5);
        assert!(!f.generators.is_empty());
    }

    #[test]
    fn every_implemented_generator_has_an_entry() {
        for id in crate::generators::implemented_ids() {
            assert!(
                entry(id).is_some(),
                "{id} has no gate entry; it is gated off"
            );
        }
    }

    #[test]
    fn unknown_generator_is_disabled() {
        assert!(!is_enabled("SX99"));
        assert!(entry("SX99").is_none());
    }
}
