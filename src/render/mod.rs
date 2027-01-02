pub mod sarif;

#[cfg(feature = "experimental")]
mod run_render {

    use serde_json::json;

    use crate::hypothesis::Hypothesis;
    use crate::run::Run;

    pub fn text(run: &Run) -> String {
        let mut s = String::new();
        s.push_str(&format!(
            "suspect {} - hypotheses, not findings\n\n",
            run.tool.version
        ));

        let ranked = run.ranked();
        s.push_str(&format!(
            "RANKED HYPOTHESES ({}) budget K={}\n",
            ranked.len(),
            run.budget
        ));
        if ranked.is_empty() {
            s.push_str("  (none reached a value sink)\n");
        }
        for (i, h) in ranked.iter().enumerate() {
            render_hypothesis(&mut s, i + 1, h);
        }

        let beyond = run.beyond_budget();
        if !beyond.is_empty() {
            s.push_str(&format!(
                "\nBEYOND BUDGET K={} ({})\n",
                run.budget,
                beyond.len()
            ));
            for h in &beyond {
                s.push_str(&format!(
                    "  - {} [{}]{} rank {}\n",
                    h.id,
                    h.mechanism,
                    gate_tag(h),
                    h.rank_position
                ));
            }
        }

        let parked = run.parked();
        s.push_str(&format!("\nPARKED ({})\n", parked.len()));
        if parked.is_empty() {
            s.push_str("  (none)\n");
        }
        for h in &parked {
            s.push_str(&format!("  - {} [{}]{}\n", h.id, h.mechanism, gate_tag(h)));
        }

        s.push_str(&format!(
            "\nBUDGET: {} reached hypothesis(es), {:.3} per kLOC over {} LOC; {} beyond K\n",
            run.hypotheses_total, run.hypotheses_per_kloc, run.loc, run.hypotheses_beyond_budget
        ));

        s.push_str("\nCOVERAGE\n");
        s.push_str(&format!("  {}\n", run.coverage.summary));
        for row in &run.coverage.rows {
            let state = if let Some(r) = &row.not_examined_reason {
                if row.mechanisms.iter().all(|m| !m.enabled) && r.starts_with("read by the map") {
                    r.clone()
                } else {
                    format!("not read: {r}")
                }
            } else if row.parked {
                "parked".to_string()
            } else {
                "examined".to_string()
            };
            s.push_str(&format!("  {:<24} {}\n", row.entry_point, state));
        }

        s.push_str("\nBLIND SPOTS\n");
        for b in &run.blind_spots {
            s.push_str(&format!("  - {b}\n"));
        }
        s
    }

    pub fn text_map_first(run: &Run, map: &crate::map::Map) -> String {
        let mut s = String::new();
        s.push_str(&format!(
            "suspect {} - hypotheses, not findings\n\n",
            run.tool.version
        ));
        s.push_str("MAP SUMMARY (every generator is gated off by default; the map is what this build measures)\n");
        s.push_str(&format!(
        "  framework: {}; {} instruction(s); {} account(s); {} with no binding; {} cross-instruction disagreement(s); {} LOC\n",
        map.framework,
        map.summary.instructions,
        map.summary.accounts,
        map.summary.unbound_accounts,
        map.summary.disagreements,
        map.loc
    ));
        s.push_str(&format!("  coverage: {}\n", run.coverage.summary));
        s.push_str("\nNEXT\n");
        s.push_str("  suspect map <target>                   what every instruction checks, and what it does not\n");
        s.push_str("  suspect scan <target> --experimental   ranked hypotheses from the gated-off generators, with their measured numbers\n");
        s.push_str("\nBLIND SPOTS\n");
        for b in &run.blind_spots {
            s.push_str(&format!("  - {b}\n"));
        }
        s
    }

    fn gate_tag(h: &Hypothesis) -> String {
        match &h.gate {
            Some(g) => format!(" [experimental: gate {} {}]", g.gate_set, g.decision),
            None => String::new(),
        }
    }

    fn render_hypothesis(s: &mut String, n: usize, h: &Hypothesis) {
        s.push_str(&format!(
            "{n:>2}. {} [{}]{} score={}\n",
            h.id,
            h.mechanism,
            gate_tag(h),
            h.rank_score
        ));
        let where_: Vec<String> = h.where_.iter().map(|w| w.display()).collect();
        s.push_str(&format!("    where: {}\n", where_.join(", ")));
        s.push_str(&format!("    assumption: {}\n", h.assumption));
        s.push_str(&format!("    inversion: {}\n", h.inversion));
        match &h.sink {
            crate::hypothesis::SinkRef::Reached {
                entry_point,
                kind,
                target,
                ..
            } => s.push_str(&format!("    sink: {entry_point} ({kind} -> {target})\n")),
            crate::hypothesis::SinkRef::Parked { reason } => {
                s.push_str(&format!("    sink: parked ({reason})\n"))
            }
        }
        s.push_str(&format!("    falsifier: {}\n", h.falsifier));
        if !h.evidence.is_empty() {
            s.push_str("    evidence:\n");
            for e in &h.evidence {
                s.push_str(&format!("      - {} ({})\n", e.claim, e.span.display()));
            }
        }
    }

    pub fn json(run: &Run) -> anyhow::Result<String> {
        let mut s = serde_json::to_string_pretty(run)?;
        s.push('\n');
        Ok(s)
    }

    pub fn sarif(run: &Run) -> anyhow::Result<String> {
        let mut rules = Vec::new();
        for id in crate::generators::implemented_ids() {
            rules.push(json!({
                "id": id,
                "name": id,
                "shortDescription": { "text": format!("suspect generator {id}") },
                "defaultConfiguration": { "level": "note" },
            }));
        }

        let mut results = Vec::new();
        for h in run.ranked() {
            let locations: Vec<_> = h
                .where_
                .iter()
                .map(|w| {
                    json!({
                        "physicalLocation": {
                            "artifactLocation": { "uri": w.file },
                            "region": { "startLine": w.start, "endLine": w.end }
                        }
                    })
                })
                .collect();
            results.push(json!({
            "ruleId": h.generator,
            "level": "note",
            "message": { "text": format!("[{}] {} — {}", h.mechanism, h.assumption, h.falsifier) },
            "locations": locations,
        }));
        }

        let doc = json!({
            "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
            "version": "2.1.0",
            "runs": [{
                "tool": { "driver": {
                    "name": run.tool.name,
                    "version": run.tool.version,
                    "rules": rules
                }},
                "results": results
            }]
        });
        let mut s = serde_json::to_string_pretty(&doc)?;
        s.push('\n');
        Ok(s)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::scan::{FrameworkChoice, build_run, scan};
        use std::fs;
        use tempfile::tempdir;

        fn sample_run() -> Run {
            let dir = tempdir().unwrap();
            let src = r#"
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
"#;
            fs::write(dir.path().join("lib.rs"), src).unwrap();
            let (_run, program, _w) = scan(dir.path(), FrameworkChoice::Auto, 25).unwrap();
            build_run(program, 25)
        }

        fn row_line(run: &Run) -> String {
            text(run)
                .lines()
                .find(|l| l.trim_start().starts_with("go "))
                .expect("a coverage row for go")
                .to_string()
        }

        #[test]
        fn a_map_read_row_prints_its_reason_only_when_nothing_is_enabled() {
            let mut r = sample_run();
            let reason = "read by the map, not hypothesised over: all gated off";
            r.coverage.rows[0].not_examined_reason = Some(reason.to_string());
            assert!(!r.coverage.rows[0].mechanisms.is_empty());
            for m in &mut r.coverage.rows[0].mechanisms {
                m.enabled = false;
            }
            assert!(row_line(&r).ends_with(reason), "{}", row_line(&r));
            assert!(!row_line(&r).contains("not read:"));
            // One enabled mechanism: the row is an unexamined cell, not a map read.
            r.coverage.rows[0].mechanisms[0].enabled = true;
            assert!(
                row_line(&r).ends_with(&format!("not read: {reason}")),
                "{}",
                row_line(&r)
            );
            // Any other reason is always "not read".
            for m in &mut r.coverage.rows[0].mechanisms {
                m.enabled = false;
            }
            r.coverage.rows[0].not_examined_reason = Some("body not resolved".to_string());
            assert!(row_line(&r).ends_with("not read: body not resolved"));
        }

        #[test]
        fn text_is_deterministic() {
            let r = sample_run();
            assert_eq!(text(&r), text(&r));
            assert!(text(&r).contains("BLIND SPOTS"));
            assert!(text(&r).contains("COVERAGE"));
        }

        #[test]
        fn json_round_trips() {
            let r = sample_run();
            let a = json(&r).unwrap();
            let v: serde_json::Value = serde_json::from_str(&a).unwrap();
            assert_eq!(v["schema"], "suspect.run/v1");
            assert_eq!(json(&r).unwrap(), a);
        }

        #[test]
        fn sarif_levels_are_note_only() {
            let r = sample_run();
            let s = sarif(&r).unwrap();
            let v: serde_json::Value = serde_json::from_str(&s).unwrap();
            let results = v["runs"][0]["results"].as_array().unwrap();
            for res in results {
                assert_eq!(res["level"], "note");
            }
        }
    }
}
#[cfg(feature = "experimental")]
pub use run_render::*;
