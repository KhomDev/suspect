//! Generator must-fire / must-not-fire, fix sensitivity in miniature, and
//! byte-determinism, on the committed synthetic fixtures.

use std::path::PathBuf;

use suspect::render;
use suspect::run::Run;
use suspect::scan::{FrameworkChoice, scan};

fn example_dir(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join(name)
}

fn scan_example(name: &str) -> Run {
    let (run, _program, _warnings) =
        scan(&example_dir(name), FrameworkChoice::Auto, 25).expect("scan");
    run
}

fn generators(run: &Run) -> Vec<&str> {
    run.hypotheses
        .iter()
        .map(|h| h.generator.as_str())
        .collect()
}

#[test]
fn vulnerable_fixture_fires_sx01_sx02_and_sx06() {
    let run = scan_example("vault-anchor");
    let gens = generators(&run);
    assert!(gens.contains(&"SX01"), "expected SX01; got {gens:?}");
    assert!(gens.contains(&"SX02"), "expected SX02; got {gens:?}");
    assert!(gens.contains(&"SX06"), "expected SX06; got {gens:?}");

    // The SX01 deviant names the instruction that skips `has_one = authority`.
    let sx01: Vec<String> = run
        .hypotheses
        .iter()
        .filter(|h| h.generator == "SX01")
        .flat_map(|h| h.entry_points.clone())
        .collect();
    assert!(sx01.contains(&"skim".to_string()), "SX01 entries: {sx01:?}");
}

#[test]
fn fixed_twin_fires_none_of_the_three() {
    let run = scan_example("vault-anchor-fixed");
    let bad: Vec<&str> = run
        .hypotheses
        .iter()
        .filter(|h| matches!(h.generator.as_str(), "SX01" | "SX02" | "SX06"))
        .map(|h| h.generator.as_str())
        .collect();
    assert!(bad.is_empty(), "fixed twin still fired: {bad:?}");
}

#[test]
fn no_severity_field_anywhere() {
    let run = scan_example("vault-anchor");
    let json = render::json(&run).unwrap();
    assert!(!json.contains("\"severity\""));
    assert!(!json.contains("\"vulnerable\""));
    assert!(!json.contains("\"exploitability\""));
}

#[test]
fn json_is_byte_identical_across_two_runs() {
    let a = render::json(&scan_example("vault-anchor")).unwrap();
    let b = render::json(&scan_example("vault-anchor")).unwrap();
    assert_eq!(a, b);
}

#[test]
fn text_and_sarif_are_deterministic() {
    let a = scan_example("vault-anchor");
    let b = scan_example("vault-anchor");
    assert_eq!(render::text(&a), render::text(&b));
    assert_eq!(render::sarif(&a).unwrap(), render::sarif(&b).unwrap());
}
