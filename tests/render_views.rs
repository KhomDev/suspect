//! Renderer tests for the view paths a fixture happens not to reach: the
//! BEYOND BUDGET section, a parked sink line, an evidence list, the gate tag,
//! and the map-first text view.

use std::path::PathBuf;

use suspect::render;
use suspect::run::Run;
use suspect::scan::{FrameworkChoice, scan_with};

fn fixture_run(budget: usize, experimental: bool) -> Run {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/vault-anchor");
    let (run, _p, _w) = scan_with(&dir, FrameworkChoice::Auto, budget, experimental).unwrap();
    run
}

#[test]
fn zero_budget_renders_a_beyond_budget_section() {
    let run = fixture_run(0, true);
    let text = render::text(&run);
    assert!(
        text.contains("BEYOND BUDGET K=0"),
        "a capped hypothesis must be shown, not dropped:\n{text}"
    );
    // Every beyond-budget hypothesis is listed with its rank.
    for h in run.beyond_budget() {
        assert!(text.contains(&h.id), "missing {}:\n{text}", h.id);
    }
    // The ranked section is empty at K=0.
    assert!(text.contains("RANKED HYPOTHESES (0)"), "{text}");
}

#[test]
fn a_generous_budget_renders_no_beyond_budget_section() {
    let run = fixture_run(1_000, true);
    let text = render::text(&run);
    assert!(!text.contains("BEYOND BUDGET"), "{text}");
}

#[test]
fn an_experimental_hypothesis_carries_its_gate_tag_in_text() {
    let run = fixture_run(25, true);
    let text = render::text(&run);
    let gated = run
        .hypotheses
        .iter()
        .chain(run.parked.iter())
        .any(|h| h.gate.is_some());
    if gated {
        assert!(
            text.contains("[experimental: gate "),
            "a gated hypothesis renders its gate numbers:\n{text}"
        );
    }
}

#[test]
fn evidence_lines_are_rendered_with_their_spans() {
    let run = fixture_run(25, true);
    let text = render::text(&run);
    let with_evidence = run.hypotheses.iter().any(|h| !h.evidence.is_empty());
    assert!(with_evidence, "the fixture must produce evidence");
    assert!(text.contains("    evidence:"), "{text}");
    assert!(text.contains("      - "), "{text}");
}

#[test]
fn every_parked_and_ranked_hypothesis_is_listed() {
    let run = fixture_run(25, true);
    let text = render::text(&run);
    assert!(
        text.contains(&format!("PARKED ({})", run.parked.len())),
        "{text}"
    );
    // The parked list is one compact line per hypothesis; reached ones are
    // rendered in full (the `sink:` line). Every id appears either way.
    for h in run.parked() {
        assert!(text.contains(&h.id), "parked {} missing:\n{text}", h.id);
    }
    for h in run.ranked() {
        assert!(text.contains(&h.id), "ranked {} missing:\n{text}", h.id);
        assert!(text.contains("    sink: "), "{text}");
    }
}

#[test]
fn the_map_first_view_lists_blind_spots_and_next_steps() {
    let run = fixture_run(25, false);
    let map = suspect::map::build(
        &scan_with(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/vault-anchor"),
            FrameworkChoice::Auto,
            25,
            false,
        )
        .unwrap()
        .1,
    );
    let text = render::text_map_first(&run, &map);
    assert!(text.contains("MAP SUMMARY"), "{text}");
    assert!(text.contains("NEXT"), "{text}");
    assert!(text.contains("BLIND SPOTS"), "{text}");
    assert!(text.contains("suspect map <target>"), "{text}");
    assert!(text.contains("--experimental"), "{text}");
    for b in &run.blind_spots {
        assert!(
            text.contains(b),
            "a blind spot is missing from the footer: {b}"
        );
    }
}

#[test]
fn json_round_trips_through_the_run_type() {
    let run = fixture_run(25, true);
    let json = render::json(&run).unwrap();
    let back: Run = serde_json::from_str(&json).unwrap();
    assert_eq!(back.schema, run.schema);
    assert_eq!(back.hypotheses, run.hypotheses);
    assert_eq!(back.parked, run.parked);
    assert_eq!(back.budget, run.budget);
    assert_eq!(back.coverage, run.coverage);
    assert_eq!(back.blind_spots, run.blind_spots);
    assert_eq!(back.inputs, run.inputs);
}

#[test]
fn sarif_lists_at_least_one_result_per_reached_hypothesis() {
    let run = fixture_run(25, true);
    let sarif: serde_json::Value = serde_json::from_str(&render::sarif(&run).unwrap()).unwrap();
    let results = sarif["runs"][0]["results"].as_array().unwrap();
    assert_eq!(results.len(), run.ranked().len());
    for r in results {
        assert_eq!(r["level"], "note");
        assert!(!r["locations"].as_array().unwrap().is_empty());
    }
}

#[test]
fn all_three_renderers_are_byte_stable_across_two_runs() {
    let a = fixture_run(25, true);
    let b = fixture_run(25, true);
    assert_eq!(render::text(&a), render::text(&b));
    assert_eq!(render::json(&a).unwrap(), render::json(&b).unwrap());
    assert_eq!(render::sarif(&a).unwrap(), render::sarif(&b).unwrap());
}
