//! Generators: IR facts -> falsifiable hypotheses.
//!
//! Each generator has a stable id and its own module. Ids have gaps on purpose
//! (SX12 is built as SX-A4); ids are never reused.

pub mod sx01;
pub mod sx02;
pub mod sx06;

use crate::facts::Facts;
use crate::hypothesis::Hypothesis;
use crate::ir::{AccountParam, Constraint, Program};

/// Run every generator the current build implements.
pub fn run_all(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    let mut out = Vec::new();
    out.extend(sx01::generate(program, facts));
    out.extend(sx02::generate(program, facts));
    out.extend(sx06::generate(program, facts));
    out
}

/// The fields a parameter enforces with `has_one = <field>`.
pub(crate) fn has_one_fields(a: &AccountParam) -> Vec<String> {
    a.constraints
        .iter()
        .filter_map(|c| match c {
            Constraint::HasOne { field } => Some(field.clone()),
            _ => None,
        })
        .collect()
}

/// Field names that conventionally hold an authority the state trusts.
pub(crate) fn is_authority_field(name: &str) -> bool {
    matches!(
        name,
        "authority"
            | "owner"
            | "admin"
            | "admin_authority"
            | "governance"
            | "treasury"
            | "paused_by"
            | "manager"
            | "operator"
    )
}

/// The generator ids this build implements, for `explain` and coverage.
pub fn implemented_ids() -> &'static [&'static str] {
    &["SX01", "SX02", "SX06"]
}
