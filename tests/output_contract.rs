//! Output-contract tests: every document the tool emits must be readable by the
//! type that describes it, and must satisfy the committed JSON Schema.
//!
//! This is a stronger promise than "the JSON parses": a field that is skipped
//! when empty but has no `#[serde(default)]` round-trips as invalid, and a
//! consumer (a dashboard, a diff tool) would choke on our own output. Each test
//! here deserialises the emitted bytes into the public struct.

use std::path::PathBuf;

use suspect::map::{self, Map};
use suspect::render;
use suspect::run::Run;
use suspect::scan::{FrameworkChoice, load_program, scan_with};

fn examples() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples");
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    entries.sort();
    out.extend(entries);
    out
}

#[test]
fn every_example_run_round_trips_through_its_type() {
    for dir in examples() {
        let (run, _p, _w) = match scan_with(&dir, FrameworkChoice::Auto, 25, true) {
            Ok(v) => v,
            Err(e) => panic!("{}: {e}", dir.display()),
        };
        let json = render::json(&run).unwrap();
        let back: Run = serde_json::from_str(&json).unwrap_or_else(|e| {
            panic!(
                "{}: the emitted run did not deserialise: {e}",
                dir.display()
            )
        });
        assert_eq!(back.hypotheses, run.hypotheses, "{}", dir.display());
        assert_eq!(back.parked, run.parked, "{}", dir.display());
        assert_eq!(back.coverage, run.coverage, "{}", dir.display());
    }
}

#[test]
fn every_example_map_round_trips_through_its_type() {
    for dir in examples() {
        let (program, _w) = match load_program(&dir, FrameworkChoice::Auto) {
            Ok(v) => v,
            Err(e) => panic!("{}: {e}", dir.display()),
        };
        let m = map::build(&program);
        let json = map::json(&m).unwrap();
        let back: Map = serde_json::from_str(&json).unwrap_or_else(|e| {
            panic!(
                "{}: the emitted map did not deserialise: {e}",
                dir.display()
            )
        });
        assert_eq!(back, m, "{}", dir.display());
    }
}

#[test]
fn a_prior_with_and_without_a_note_round_trips() {
    use suspect::hypothesis::Prior;

    // The regression: `note` is skipped when empty, so it must default on read.
    let with = Prior {
        name: "co_update_support".into(),
        value: "3".into(),
        note: "of 4 writers".into(),
    };
    let without = Prior {
        name: "co_update_confidence".into(),
        value: "0.750".into(),
        note: String::new(),
    };
    for p in [&with, &without] {
        let json = serde_json::to_string(p).unwrap();
        let back: Prior = serde_json::from_str(&json)
            .unwrap_or_else(|e| panic!("prior {json} did not round-trip: {e}"));
        assert_eq!(&back, p);
    }
    // A note-less prior must not serialise an empty `note` key.
    assert!(
        !serde_json::to_string(&without)
            .unwrap()
            .contains("\"note\"")
    );

    // And through a full run, which is where the defect surfaced.
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/vault-anchor");
    let (run, _p, _w) = scan_with(&dir, FrameworkChoice::Auto, 25, true).unwrap();
    let json = render::json(&run).unwrap();
    let _: Run = serde_json::from_str(&json).expect("a run with a note-less prior must round-trip");
}

#[test]
fn the_run_matches_the_committed_schema() {
    let schema_text = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("schemas/suspect.run.v1.schema.json"),
    )
    .expect("schemas/suspect.run.v1.schema.json");
    let schema: serde_json::Value = serde_json::from_str(&schema_text).unwrap();

    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/vault-anchor");
    let (run, _p, _w) = scan_with(&dir, FrameworkChoice::Auto, 25, true).unwrap();
    let doc: serde_json::Value = serde_json::from_str(&render::json(&run).unwrap()).unwrap();

    // A minimal structural check without a JSON-Schema engine: every key the
    // schema marks required is present, and the schema id is the one we emit.
    assert_eq!(doc["schema"], schema["properties"]["schema"]["const"]);
    for key in schema["required"].as_array().unwrap() {
        let key = key.as_str().unwrap();
        assert!(doc.get(key).is_some(), "missing required key {key}");
    }
}

/// Every `suspect.*/v1` document the tool emits has a committed schema, and the
/// schema's `required` list is covered by the emitted document. A new document
/// without a schema is a contract gap, so this test guards the set.
#[test]
fn every_emitted_document_has_a_committed_schema() {
    let schemas = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("schemas");
    let ids = [
        ("suspect.run/v1", "suspect.run.v1.schema.json"),
        ("suspect.map/v1", "suspect.map.v1.schema.json"),
        ("suspect.coverage/v1", "suspect.coverage.v1.schema.json"),
        ("suspect.hypothesis/v1", "suspect.hypothesis.v1.schema.json"),
    ];
    for (id, file) in ids {
        let text =
            std::fs::read_to_string(schemas.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        let schema: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(schema["title"], id, "{file}: title must be the contract id");
    }

    // The coverage document is the one new in this release; check it against
    // its schema's required keys.
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/vault-anchor");
    let (run, _p, _w) = scan_with(&dir, FrameworkChoice::Auto, 25, false).unwrap();
    let doc = serde_json::json!({
        "schema": suspect::coverage::SCHEMA,
        "tool": { "name": "suspect", "version": suspect::VERSION },
        "coverage": run.coverage,
    });
    let schema_text =
        std::fs::read_to_string(schemas.join("suspect.coverage.v1.schema.json")).unwrap();
    let schema: serde_json::Value = serde_json::from_str(&schema_text).unwrap();
    assert_eq!(doc["schema"], schema["properties"]["schema"]["const"]);
    for key in schema["required"].as_array().unwrap() {
        let key = key.as_str().unwrap();
        assert!(doc.get(key).is_some(), "missing required key {key}");
    }
    let cov_schema = &schema["properties"]["coverage"];
    for key in cov_schema["required"].as_array().unwrap() {
        let key = key.as_str().unwrap();
        assert!(
            doc["coverage"].get(key).is_some(),
            "coverage missing required key {key}"
        );
    }
}

#[test]
fn the_map_matches_the_committed_schema() {
    let schema_text = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("schemas/suspect.map.v1.schema.json"),
    )
    .expect("schemas/suspect.map.v1.schema.json");
    let schema: serde_json::Value = serde_json::from_str(&schema_text).unwrap();

    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/vault-anchor");
    let (program, _w) = load_program(&dir, FrameworkChoice::Auto).unwrap();
    let doc: serde_json::Value =
        serde_json::from_str(&map::json(&map::build(&program)).unwrap()).unwrap();

    for key in schema["required"].as_array().unwrap() {
        let key = key.as_str().unwrap();
        assert!(doc.get(key).is_some(), "missing required key {key}");
    }
}
