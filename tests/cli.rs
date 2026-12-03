//! CLI integration tests: exit codes, renderers, falsify and the gate flag.
//! These exercise `src/cli.rs`, which unit tests cannot reach.

use std::path::PathBuf;
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_suspect")
}

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/vault-anchor")
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(bin())
        .args(args)
        .output()
        .expect("spawn suspect")
}

#[test]
fn default_scan_json_is_empty_but_experimental_is_not() {
    let out = run(&["scan", fixture().to_str().unwrap(), "--json"]);
    assert!(out.status.success());
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["schema"], "suspect.run/v1");
    assert_eq!(v["hypotheses"].as_array().unwrap().len(), 0);

    let out = run(&[
        "scan",
        fixture().to_str().unwrap(),
        "--json",
        "--experimental",
    ]);
    assert!(out.status.success());
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let hyps = v["hypotheses"].as_array().unwrap();
    assert!(!hyps.is_empty());
    assert!(hyps.iter().all(|h| h["experimental"] == true));
    assert!(hyps.iter().all(|h| h["gate"]["decision"].is_string()));
}

#[test]
fn dump_ir_emits_the_program_json() {
    let out = run(&["scan", fixture().to_str().unwrap(), "--dump-ir"]);
    assert!(out.status.success());
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(v["entry_points"].as_array().unwrap().len() >= 4);
}

#[test]
fn coverage_prints_the_summary_and_each_entry_point() {
    let out = run(&["coverage", fixture().to_str().unwrap()]);
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("cells read"));
    assert!(text.contains("hypothesised over"));
    assert!(text.contains("skim"));
}

#[test]
fn sarif_is_well_formed_and_note_only() {
    let out = run(&[
        "scan",
        fixture().to_str().unwrap(),
        "--sarif",
        "--experimental",
    ]);
    assert!(out.status.success());
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["version"], "2.1.0");
    for r in v["runs"][0]["results"].as_array().unwrap() {
        assert_eq!(r["level"], "note");
    }
}

#[test]
fn card_and_falsify_accept_an_experimental_id() {
    let out = run(&[
        "scan",
        fixture().to_str().unwrap(),
        "--json",
        "--experimental",
    ]);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let id = v["hypotheses"][0]["id"].as_str().unwrap().to_string();

    let card = run(&["card", &id, "--target", fixture().to_str().unwrap()]);
    assert!(
        card.status.success(),
        "{}",
        String::from_utf8_lossy(&card.stderr)
    );
    let cv: serde_json::Value = serde_json::from_slice(&card.stdout).unwrap();
    assert_eq!(cv["schema"], "suspect.card/v1");

    let dir = tempfile::tempdir().unwrap();
    let emit = run(&[
        "falsify",
        &id,
        "--emit",
        dir.path().to_str().unwrap(),
        "--target",
        fixture().to_str().unwrap(),
    ]);
    assert!(
        emit.status.success(),
        "{}",
        String::from_utf8_lossy(&emit.stderr)
    );
    for name in [
        "FALSIFY.md",
        "claims.yaml",
        "finding-stub.md",
        "falsify_test.rs",
    ] {
        assert!(dir.path().join(name).is_file(), "missing {name}");
    }
    let claims = std::fs::read_to_string(dir.path().join("claims.yaml")).unwrap();
    assert!(claims.contains("schema: realism-gate.claims/v1"));
}

#[test]
fn accepted_but_unapplied_flags_print_a_note() {
    for flag in ["--dossier", "--upstream", "--ledger"] {
        let out = run(&["scan", fixture().to_str().unwrap(), flag, "x"]);
        assert!(
            out.status.success(),
            "{flag}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("accepted but not applied"),
            "{flag}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn errors_exit_2_with_a_message() {
    let bad_fw = run(&["scan", fixture().to_str().unwrap(), "--framework", "cobol"]);
    assert_eq!(bad_fw.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&bad_fw.stderr).contains("unknown framework"));

    let ledger = run(&["ledger", "show"]);
    assert_eq!(ledger.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&ledger.stderr).contains("not implemented"));

    let card = run(&["card", "SX01-nope", "--target", fixture().to_str().unwrap()]);
    assert_eq!(card.status.code(), Some(2));
}

/// R4-D5: with every generator gated off, the default `scan` prints the map
/// summary and a pointer, and agrees with `map` on the words ("read" against
/// "hypothesised over"), never "28 of 28 cells not examined".
#[test]
fn default_scan_points_to_the_map_and_uses_the_same_words() {
    let target = fixture();
    let out = run(&["scan", target.to_str().unwrap()]);
    assert!(out.status.success());
    let scan = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(scan.contains("MAP SUMMARY"));
    assert!(scan.contains("suspect map <target>"));
    assert!(scan.contains("--experimental"));
    assert!(!scan.contains("cells not examined"), "{scan}");
    assert!(scan.contains("35 of 35 cells read; 0 of 35 hypothesised over"));

    let out = run(&["map", target.to_str().unwrap()]);
    let map = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(!map.contains("cells not examined"), "{map}");
    assert!(map.contains("35 of 35 cells read"));
    // The same number of cells read in both views.
    assert!(map.contains("cells read; the map runs no generator"));
}

/// R4-D5: guards render with ordinary Rust spacing, in text and in JSON.
#[test]
fn map_guards_render_with_rust_spacing() {
    let out = run(&["map", fixture().to_str().unwrap()]);
    let map = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        map.contains("guard:      vault.authority, authority.key()"),
        "{map}"
    );
    assert!(!map.contains(" . "), "{map}");
    assert!(!map.contains(" ()"), "{map}");
}

#[test]
fn default_text_scan_points_at_the_map_and_experimental_text_lists_hypotheses() {
    let out = run(&["scan", fixture().to_str().unwrap()]);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("MAP SUMMARY"), "{text}");
    let out = run(&["scan", fixture().to_str().unwrap(), "--experimental"]);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(!text.contains("MAP SUMMARY"), "{text}");
    assert!(text.contains("BLIND SPOTS"));
}
