//! `suspect`: ranked, falsifiable hypotheses for Solana and Solidity programs.
//!
//! The crate is deliberately one published package with internal modules (the
//! realism-gate lesson: a many-crate workspace makes `cargo package` of the root
//! fail until every crate is published in order).
//!
//! Product stance (non-negotiable):
//! - hypotheses, never findings; no severity, no "vulnerable" verdict, no
//!   exploitability score;
//! - few and sharp beats many;
//! - offline and deterministic in the default path: no network, no LLM, no
//!   wall-clock field, byte-identical output across runs;
//! - honest coverage: every run prints what it did not examine;
//! - offline means blind to deployed state.

#![forbid(unsafe_code)]

pub mod cli;
pub mod confirm;
pub mod coverage;
pub mod cpi_contracts;
pub mod facts;
pub mod falsify;
pub mod frontend;
pub mod gate;
pub mod generators;
pub mod hypothesis;
pub mod ir;
pub mod map;
pub mod params;
pub mod pretty;
pub mod rank;
pub mod relations;
pub mod render;
pub mod run;
pub mod scan;
pub mod sha256;
pub mod span;
pub mod vocab;

/// The crate version, as reported to consumers and in run manifests.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The output-contract version shared by the `suspect.*/v1` schemas.
pub const CONTRACT_VERSION: &str = "1";

/// Placeholder pipeline entry used by the scaffold binaries. Replaced by the
/// real `scan`/`falsify`/`card`/`ledger`/`coverage` commands.
pub fn banner() -> String {
    format!("suspect {VERSION} (contract v{CONTRACT_VERSION}) - in development")
}

#[cfg(test)]
mod tests {
    #[test]
    fn banner_names_the_crate_and_version() {
        let b = super::banner();
        assert!(b.starts_with("suspect "));
        assert!(b.contains(super::VERSION));
        assert!(b.contains("contract v"));
        assert!(b.contains("in development"));
    }
}
