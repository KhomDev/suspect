//! Generators: IR facts -> falsifiable hypotheses.
//!
//! Each generator has a stable id and its own module. Ids have gaps on purpose
//! (SX12 is built as SX-A4); ids are never reused.

pub mod sx01;
pub mod sx02;
pub mod sx06;
pub mod sx08;
pub mod sx21;

use crate::facts::Facts;
use crate::hypothesis::Hypothesis;
use crate::ir::Program;

/// Run every generator the current build implements.
pub fn run_all(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    let mut out = Vec::new();
    out.extend(sx01::generate(program, facts));
    out.extend(sx02::generate(program, facts));
    out.extend(sx06::generate(program, facts));
    out.extend(sx08::generate(program, facts));
    out.extend(sx21::generate(program, facts));
    out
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
    &["SX01", "SX02", "SX06", "SX08", "SX21"]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authority_fields_are_a_closed_list() {
        assert!(is_authority_field("authority"));
        assert!(is_authority_field("owner"));
        assert!(is_authority_field("admin"));
        assert!(!is_authority_field("amount"));
        assert!(!is_authority_field("risk_admin"));
    }
}
