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
    entry_in(file(), id)
}

/// The gate logic over an explicit file, so tests can exercise an enabled
/// generator (today every committed generator is disabled).
pub fn entry_in<'a>(f: &'a GateFile, id: &str) -> Option<&'a GeneratorGate> {
    f.generators.iter().find(|g| g.id == id)
}

/// A generator is enabled only when the file says so.
pub fn is_enabled(id: &str) -> bool {
    is_enabled_in(file(), id)
}

pub fn is_enabled_in(f: &GateFile, id: &str) -> bool {
    entry_in(f, id).map(|g| g.enabled).unwrap_or(false)
}

/// Ids a default (non-experimental) scan may emit.
pub fn enabled_ids() -> Vec<String> {
    enabled_ids_in(file())
}

pub fn enabled_ids_in(f: &GateFile) -> Vec<String> {
    f.generators
        .iter()
        .filter(|g| g.enabled)
        .map(|g| g.id.clone())
        .collect()
}

/// Mark a hypothesis with its gate status. Only gated-off generators carry
/// `experimental` and the gate numbers; an enabled generator's hypothesis is
/// ordinary output.
pub fn annotate(h: &mut Hypothesis) {
    annotate_with(file(), h)
}

pub fn annotate_with(f: &GateFile, h: &mut Hypothesis) {
    match entry_in(f, &h.generator) {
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

    fn fake_file(enabled_id: &str) -> GateFile {
        let mut f = file().clone();
        for g in &mut f.generators {
            g.enabled = g.id == enabled_id;
        }
        if !f.generators.iter().any(|g| g.id == enabled_id) {
            let mut g = f.generators[0].clone();
            g.id = enabled_id.to_string();
            g.enabled = true;
            f.generators.push(g);
        }
        f
    }

    #[test]
    fn the_enabled_case_is_exercised() {
        let f = fake_file("SX01");
        assert!(is_enabled_in(&f, "SX01"));
        assert!(!is_enabled_in(&f, "SX06"));
        assert!(!is_enabled_in(&f, "SX99"));
        assert_eq!(enabled_ids_in(&f), vec!["SX01".to_string()]);
        let mut h = Hypothesis {
            id: "SX06-x".into(),
            generator: "SX06".into(),
            mechanism: "accounting-desync".into(),
            assumption: String::new(),
            inversion: String::new(),
            where_: Vec::new(),
            entry_points: Vec::new(),
            attacker_capability: String::new(),
            sink: crate::hypothesis::SinkRef::Parked {
                reason: "test".into(),
            },
            evidence: Vec::new(),
            falsifier: String::new(),
            kill_conditions: Vec::new(),
            priors: Vec::new(),
            rank_score: 0.0,
            rank_features: Default::default(),
            rank_position: 0,
            within_budget: true,
            experimental: false,
            gate: None,
            filters: Vec::new(),
            status: crate::hypothesis::Status::Open,
        };
        annotate_with(&f, &mut h);
        assert!(h.experimental && h.gate.is_some());
        h.generator = "SX01".into();
        h.experimental = false;
        h.gate = None;
        annotate_with(&f, &mut h);
        assert!(!h.experimental && h.gate.is_none());
    }

    #[test]
    fn unknown_generator_is_disabled() {
        assert!(!is_enabled("SX99"));
        assert!(entry("SX99").is_none());
    }
}
