//! SX-C: the coverage map.
//!
//! A matrix of entry point x mechanism class with three states: examined
//! (hypotheses, or a clean pass), parked (examined, no sink), or not examined
//! (with the reason). The summary is "N of M cells not examined" — never
//! "no issues found".

use serde::{Deserialize, Serialize};

use crate::facts::Facts;
use crate::generators::implemented_ids;
use crate::ir::Program;
use crate::span::Span;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coverage {
    pub cells_total: usize,
    pub cells_not_examined: usize,
    pub rows: Vec<CoverageRow>,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverageRow {
    pub entry_point: String,
    pub span: Span,
    pub parked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_examined_reason: Option<String>,
    pub mechanisms: Vec<MechanismCell>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MechanismCell {
    pub mechanism: String,
    pub examined: bool,
}

pub fn build(program: &Program, facts: &Facts) -> Coverage {
    let mechanisms = implemented_ids();
    let mut rows = Vec::new();
    let mut cells_total = 0usize;
    let mut cells_not_examined = 0usize;

    for ep in &program.entry_points {
        let reason = if !ep.unknowns.is_empty() {
            Some(format!(
                "IR Unknown: {}",
                ep.unknowns
                    .iter()
                    .map(|u| u.reason.as_str())
                    .collect::<Vec<_>>()
                    .join("; ")
            ))
        } else if ep.accounts.is_empty() {
            Some("no accounts resolved for this entry point".to_string())
        } else {
            None
        };
        let examined = reason.is_none();
        let parked = !ep.has_sink()
            && !ep
                .accounts
                .iter()
                .filter_map(|a| a.state_type())
                .any(|t| facts.is_sink_type(t));

        let mut cells = Vec::new();
        for m in mechanisms {
            cells_total += 1;
            if !examined {
                cells_not_examined += 1;
            }
            cells.push(MechanismCell {
                mechanism: (*m).to_string(),
                examined,
            });
        }
        rows.push(CoverageRow {
            entry_point: ep.name.clone(),
            span: ep.span.clone(),
            parked,
            not_examined_reason: reason,
            mechanisms: cells,
        });
    }

    let summary = format!("{cells_not_examined} of {cells_total} cells not examined");
    Coverage {
        cells_total,
        cells_not_examined,
        rows,
        summary,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::anchor::parse_files;
    use crate::ir::Framework;

    #[test]
    fn unresolved_entry_point_is_not_examined() {
        let src = r#"
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Unknown>) -> Result<()> { Ok(()) }
}
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let facts = Facts::build(&p);
        let cov = build(&p, &facts);
        assert_eq!(cov.cells_not_examined, cov.cells_total);
        assert!(cov.summary.contains("not examined"));
    }

    #[test]
    fn empty_program_has_no_cells() {
        let p = Program::empty(Framework::Anchor);
        let cov = build(&p, &Facts::build(&p));
        assert_eq!(cov.cells_total, 0);
        assert_eq!(cov.summary, "0 of 0 cells not examined");
    }
}
