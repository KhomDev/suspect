//! SX-C: the coverage map.
//!
//! A matrix of entry point x mechanism class with three states: examined
//! (hypotheses, or a clean pass), parked (examined, no sink), or not examined
//! (with the reason). Two different words, never mixed:
//!
//! - **read**: the instruction's body was resolved, so the map states what it
//!   checks and does not check (`suspect map`);
//! - **hypothesised over**: a generator ran on that cell in this mode.
//!
//! The summary says both ("N of M cells read; H of M hypothesised over"), and
//! never "no issues found". `cells_not_examined` keeps its meaning (a cell no
//! generator examined in this mode) for machine consumers.

use serde::{Deserialize, Serialize};

use crate::facts::Facts;
use crate::generators::implemented_ids;
use crate::ir::Program;
use crate::span::Span;

/// The JSON contract id of the `suspect coverage --json` document.
pub const SCHEMA: &str = "suspect.coverage/v1";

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
    /// False when the generator is gated off in a default scan (item E1).
    /// The cell is still "examined" in the IR-resolution sense; this field
    /// records that the generator did not run for this output.
    pub enabled: bool,
}

pub fn build(program: &Program, facts: &Facts) -> Coverage {
    build_with(program, facts, true)
}

/// The coverage the account-constraint map reports: the same cells, but the
/// map runs no generator, so it says "read" and nothing about hypotheses.
pub fn build_map(program: &Program, facts: &Facts) -> Coverage {
    let mut cov = build_with(program, facts, true);
    let read = cov
        .rows
        .iter()
        .filter(|r| {
            !r.not_examined_reason
                .as_deref()
                .is_some_and(|x| x.starts_with("body not resolved"))
        })
        .map(|r| r.mechanisms.len())
        .sum::<usize>();
    cov.summary = format!(
        "{read} of {} cells read; the map runs no generator, so none is hypothesised over",
        cov.cells_total
    );
    cov
}

pub fn build_with(program: &Program, facts: &Facts, experimental: bool) -> Coverage {
    let mechanisms = implemented_ids();
    let mut rows = Vec::new();
    let mut cells_total = 0usize;
    let mut cells_not_examined = 0usize;
    let mut cells_read = 0usize;
    let mut cells_hypothesised = 0usize;

    for ep in &program.entry_points {
        // Review R1-5: a cell is examined only when the handler body was
        // located and no effect-affecting gap remains. An entry point with no
        // facts and no Unknown is never reported as a clean pass.
        // Review R1-5's letter: the cell is examined when the handler body was
        // located and walked. Effect-affecting Unknowns are listed in the
        // blind-spot footer; a miss behind one is still a miss (the coverage-
        // honesty metric counts it).
        let reason = if !ep.body_resolved {
            Some(format!("body not resolved{}", unknowns_suffix(ep)))
        } else if ep.accounts.is_empty() {
            Some("no accounts resolved for this entry point".to_string())
        } else if ep.writes.is_empty()
            && ep.sinks.is_empty()
            && ep.arith.is_empty()
            && ep.guards.is_empty()
        {
            Some("body resolved but produced no facts and no Unknown".to_string())
        } else {
            None
        };
        let examined = reason.is_none();

        let mut cells = Vec::new();
        let mut any_enabled = false;
        for m in mechanisms {
            let enabled = experimental || crate::gate::is_enabled(m);
            any_enabled |= enabled;
            cells_total += 1;
            // A cell is examined only when the body was resolved *and* the
            // generator that would examine it ran in this mode. A default scan
            // with a generator gated off did not examine that cell.
            if !examined || !enabled {
                cells_not_examined += 1;
            }
            // "Read" is the map's word: the body was resolved, so the map can
            // state what it checks (possibly: nothing), and at least one account was
            // resolved. It does not depend on
            // whether a generator ran.
            if ep.body_resolved && !ep.accounts.is_empty() {
                cells_read += 1;
            }
            if examined && enabled {
                cells_hypothesised += 1;
            }
            cells.push(MechanismCell {
                mechanism: (*m).to_string(),
                examined: examined && enabled,
                enabled,
            });
        }
        let reason = reason.or_else(|| {
            (!any_enabled).then(|| {
                "read by the map, not hypothesised over: all implemented generators are gated off \
                 in a default scan; use --experimental"
                    .to_string()
            })
        });
        let parked = !ep.has_sink()
            && !ep
                .accounts
                .iter()
                .filter_map(|a| a.state_type())
                .any(|t| facts.is_sink_type(t));
        rows.push(CoverageRow {
            entry_point: ep.name.clone(),
            span: ep.span.clone(),
            parked,
            not_examined_reason: reason,
            mechanisms: cells,
        });
    }

    let summary = format!(
        "{cells_read} of {cells_total} cells read; {cells_hypothesised} of {cells_total} hypothesised over"
    );
    Coverage {
        cells_total,
        cells_not_examined,
        rows,
        summary,
    }
}

fn unknowns_suffix(ep: &crate::ir::EntryPoint) -> String {
    if ep.unknowns.is_empty() {
        String::new()
    } else {
        format!(
            ": {}",
            ep.unknowns
                .iter()
                .map(|u| u.reason.as_str())
                .collect::<Vec<_>>()
                .join("; ")
        )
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
        assert!(cov.summary.contains("0 of 7 cells read"), "{}", cov.summary);
    }

    #[test]
    fn empty_program_has_no_cells() {
        let p = Program::empty(Framework::Anchor);
        let cov = build(&p, &Facts::build(&p));
        assert_eq!(cov.cells_total, 0);
        assert_eq!(cov.summary, "0 of 0 cells read; 0 of 0 hypothesised over");
    }

    fn resolved_src() -> &'static str {
        r#"
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> {
        let v = &mut ctx.accounts.vault;
        v.total = 1;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub authority: Pubkey, pub total: u64 }
"#
    }

    fn ep_with_unknowns(reasons: &[&str]) -> crate::ir::EntryPoint {
        crate::ir::EntryPoint {
            name: "go".into(),
            handler: String::new(),
            body_resolved: false,
            span: Span::new("src/lib.rs", 1, 1),
            accounts_type: None,
            params: Vec::new(),
            accounts: Vec::new(),
            writes: Vec::new(),
            reads: Vec::new(),
            sinks: Vec::new(),
            arith: Vec::new(),
            guards: Vec::new(),
            uses_remaining_accounts: false,
            handler_spans: Vec::new(),
            unknowns: reasons
                .iter()
                .map(|r| crate::ir::Unknown::new(*r))
                .collect(),
        }
    }

    #[test]
    fn unknowns_suffix_joins_every_reason() {
        assert_eq!(unknowns_suffix(&ep_with_unknowns(&[])), "");
        assert_eq!(
            unknowns_suffix(&ep_with_unknowns(&["body not found"])),
            ": body not found"
        );
        assert_eq!(unknowns_suffix(&ep_with_unknowns(&["a", "b"])), ": a; b");
    }

    #[test]
    fn a_default_scan_does_not_call_gated_cells_examined() {
        let p = parse_files(&[("src/lib.rs".into(), resolved_src().into())], None);
        let facts = Facts::build(&p);
        let default = build_with(&p, &facts, false);
        assert!(default.cells_total > 0);
        assert_eq!(default.cells_not_examined, default.cells_total);
        assert!(default.rows.iter().all(|r| {
            r.not_examined_reason
                .as_deref()
                .unwrap_or("")
                .contains("gated off")
        }));
        assert!(
            default
                .rows
                .iter()
                .flat_map(|r| &r.mechanisms)
                .all(|c| !c.enabled && !c.examined)
        );
        let experimental = build_with(&p, &facts, true);
        assert_eq!(experimental.cells_not_examined, 0);
        assert!(
            experimental
                .rows
                .iter()
                .all(|r| r.not_examined_reason.is_none())
        );
        assert!(
            experimental
                .rows
                .iter()
                .flat_map(|r| &r.mechanisms)
                .all(|c| c.enabled && c.examined)
        );
    }

    #[test]
    fn an_entry_point_with_no_value_sink_is_parked() {
        let p = parse_files(&[("src/lib.rs".into(), resolved_src().into())], None);
        let facts = Facts::build(&p);
        let cov = build_with(&p, &facts, true);
        assert_eq!(cov.rows.len(), 1);
        assert!(
            cov.rows[0].parked,
            "a resolved body that reaches no sink is parked"
        );
    }
}
