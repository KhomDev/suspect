//! Integration tests for the CLI surface that the existing `tests/cli.rs` does
//! not reach: every subcommand's error path, the parameter plumbing, the
//! `coverage --json` shape, and the map/scan vocabulary agreement.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_suspect")
}

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/vault-anchor")
}

fn f() -> String {
    fixture().to_str().unwrap().to_string()
}

fn run(args: &[&str]) -> Output {
    Command::new(bin())
        .args(args)
        .output()
        .expect("spawn suspect")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).to_string()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).to_string()
}

// ---------------------------------------------------------------------------
// coverage --json (regression: the flag used to be silently ignored)
// ---------------------------------------------------------------------------

#[test]
fn coverage_json_is_a_versioned_document_not_text() {
    let out = run(&["coverage", &f(), "--json"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let v: serde_json::Value =
        serde_json::from_slice(&out.stdout).expect("coverage --json must emit JSON");
    assert_eq!(v["schema"], "suspect.coverage/v1");
    assert_eq!(v["tool"]["name"], "suspect");
    let cov = &v["coverage"];
    assert_eq!(cov["cells_total"].as_u64().unwrap(), 35);
    assert!(cov["summary"].as_str().unwrap().contains("35 of 35"));
    assert!(cov["rows"].as_array().unwrap().len() >= 4);
    // It must be the document, not the human-readable listing.
    assert!(
        stdout(&out).trim_start().starts_with('{'),
        "coverage --json printed a non-JSON document"
    );
}

#[test]
fn coverage_text_and_json_agree_on_the_cell_total() {
    let text = stdout(&run(&["coverage", &f()]));
    let json: serde_json::Value =
        serde_json::from_slice(&run(&["coverage", &f(), "--json"]).stdout).unwrap();
    let total = json["coverage"]["cells_total"].as_u64().unwrap();
    assert!(
        text.contains(&format!("{total} of {total} cells read")),
        "text summary: {text}"
    );
}

// ---------------------------------------------------------------------------
// describe/explain/errors
// ---------------------------------------------------------------------------

#[test]
fn explain_prints_a_paragraph_and_exits_zero() {
    for id in ["SX01", "SX02", "SX06", "SX07", "SX08", "SX21", "SX22"] {
        let out = run(&["explain", id]);
        assert!(out.status.success(), "{id}: {}", stderr(&out));
        let t = stdout(&out);
        assert!(t.starts_with(id), "{id}: {t}");
        assert!(t.contains("How it can be wrong"), "{id}: {t}");
    }
}

#[test]
fn explain_unknown_id_is_an_error_with_the_implemented_list() {
    let out = run(&["explain", "SX99"]);
    assert_eq!(out.status.code(), Some(2));
    let e = stderr(&out);
    assert!(e.contains("unknown generator id"), "{e}");
    assert!(e.contains("SX01"), "the message lists what exists: {e}");
}

#[test]
fn every_ledger_subcommand_is_a_clean_not_implemented_error() {
    for args in [
        vec!["ledger", "show"],
        vec!["ledger", "kill", "abc", "--reason", "test"],
        vec!["ledger", "promote", "abc"],
        vec!["ledger", "import", "--file", "x.json"],
    ] {
        let out = run(&args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(
            stderr(&out).contains("not implemented"),
            "{args:?}: {}",
            stderr(&out)
        );
    }
}

#[test]
fn an_unknown_framework_is_rejected_by_every_target_taking_command() {
    for cmd in ["scan", "coverage", "map"] {
        let out = run(&[cmd, &f(), "--framework", "cobol"]);
        assert_eq!(out.status.code(), Some(2), "{cmd}");
        assert!(stderr(&out).contains("unknown framework"), "{cmd}");
    }
    let out = run(&["falsify", "x", "--emit", ".", "--framework", "cobol"]);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn a_missing_target_is_an_error_not_an_empty_run() {
    let out = run(&["scan", "definitely/not/here", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("cannot read target"),
        "{}",
        stderr(&out)
    );
}

// ---------------------------------------------------------------------------
// parameter plumbing
// ---------------------------------------------------------------------------

#[test]
fn an_unknown_param_name_is_rejected_before_scanning() {
    let out = run(&["scan", &f(), "--param", "SX01.nope=1"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("unknown parameter"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn a_param_without_an_equals_sign_is_rejected() {
    let out = run(&["scan", &f(), "--param", "SX06.min_support"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("name=value"), "{}", stderr(&out));
}

#[test]
fn a_non_numeric_param_value_is_rejected() {
    let out = run(&["scan", &f(), "--param", "SX06.min_support=abc"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("not a number"), "{}", stderr(&out));
}

#[test]
fn a_negative_param_value_is_rejected() {
    let out = run(&["scan", &f(), "--param", "SX06.min_support=-1"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("finite non-negative"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn a_params_file_is_merged_with_repeatable_params() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("params.json");
    std::fs::write(&path, r#"{"SX01.sibling_share_min": 0.0}"#).unwrap();
    let out = run(&[
        "scan",
        &f(),
        "--experimental",
        "--json",
        "--params",
        path.to_str().unwrap(),
        "--param",
        "SX06.min_support=2",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["schema"], "suspect.run/v1");
}

#[test]
fn a_missing_params_file_names_the_path_in_the_error() {
    let out = run(&["scan", &f(), "--params", "no/such/params.json"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("cannot read --params"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn a_params_file_that_is_not_an_object_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("params.json");
    std::fs::write(&path, "[1, 2, 3]").unwrap();
    let out = run(&["scan", &f(), "--params", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).contains("must be a JSON object"),
        "{}",
        stderr(&out)
    );
}

// ---------------------------------------------------------------------------
// output formats
// ---------------------------------------------------------------------------

#[test]
fn map_json_is_the_map_schema_and_text_is_not_json() {
    let json = run(&["map", &f(), "--json"]);
    assert!(json.status.success());
    let v: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(v["schema"], "suspect.map/v1");
    assert!(v["instructions"].as_array().unwrap().len() >= 4);

    let text = run(&["map", &f(), "--text"]);
    assert!(text.status.success());
    assert!(stdout(&text).starts_with("suspect map - account-constraint map"));
}

#[test]
fn format_flags_are_mutually_exclusive() {
    for cmd in ["scan", "map", "coverage"] {
        let out = run(&[cmd, &f(), "--json", "--text"]);
        assert_eq!(out.status.code(), Some(2), "{cmd}");
    }
    let out = run(&["scan", &f(), "--json", "--sarif"]);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn dump_ir_wins_over_the_format_flags_and_is_plain_ir() {
    let out = run(&["scan", &f(), "--dump-ir", "--json"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(v["entry_points"].is_array());
    assert!(v["schema"].is_null(), "--dump-ir is the IR, not a run");
}

#[test]
fn sarif_carries_every_implemented_generator_as_a_note_rule() {
    let out = run(&["scan", &f(), "--sarif", "--experimental"]);
    assert!(out.status.success());
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let rules = v["runs"][0]["tool"]["driver"]["rules"].as_array().unwrap();
    assert!(rules.len() >= 7, "{rules:?}");
    for r in rules {
        assert_eq!(r["defaultConfiguration"]["level"], "note");
    }
    assert_eq!(v["runs"][0]["tool"]["driver"]["name"], "suspect");
}

// ---------------------------------------------------------------------------
// falsify / card
// ---------------------------------------------------------------------------

#[test]
fn falsify_refuses_an_id_that_is_not_in_the_run() {
    let dir = tempfile::tempdir().unwrap();
    let out = run(&[
        "falsify",
        "SX01-nope",
        "--emit",
        dir.path().to_str().unwrap(),
        "--target",
        &f(),
    ]);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("not in this run"), "{}", stderr(&out));
}

#[test]
fn card_embeds_the_hypothesis_and_an_answer_schema() {
    let scan = run(&["scan", &f(), "--json", "--experimental"]);
    let v: serde_json::Value = serde_json::from_slice(&scan.stdout).unwrap();
    let id = v["hypotheses"][0]["id"].as_str().unwrap().to_string();
    let out = run(&["card", &id, "--target", &f()]);
    assert!(out.status.success(), "{}", stderr(&out));
    let c: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(c["schema"], "suspect.card/v1");
    assert_eq!(c["hypothesis"]["id"], id);
    assert!(c["answer_schema"]["refuted"].is_string());
    assert_eq!(c["tool"]["name"], "suspect");
}

// ---------------------------------------------------------------------------
// falsify writes well-formed artefacts
// ---------------------------------------------------------------------------

#[test]
fn falsify_emits_a_consistent_claim_set() {
    let dir = tempfile::tempdir().unwrap();
    let scan = run(&["scan", &f(), "--json", "--experimental"]);
    let v: serde_json::Value = serde_json::from_slice(&scan.stdout).unwrap();
    let id = v["hypotheses"][0]["id"].as_str().unwrap().to_string();

    let out = run(&[
        "falsify",
        &id,
        "--emit",
        dir.path().to_str().unwrap(),
        "--target",
        &f(),
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    let md = std::fs::read_to_string(dir.path().join("FALSIFY.md")).unwrap();
    assert!(md.contains(&id), "the falsifier names the hypothesis");
    let claims = std::fs::read_to_string(dir.path().join("claims.yaml")).unwrap();
    assert!(claims.contains("schema: realism-gate.claims/v1"));
    let stub = std::fs::read_to_string(dir.path().join("finding-stub.md")).unwrap();
    assert!(!stub.to_lowercase().contains("severity"));
}

// ---------------------------------------------------------------------------
// adversarial inputs through the real binary
// ---------------------------------------------------------------------------

#[test]
fn an_empty_directory_scans_to_a_valid_empty_run() {
    let dir = tempfile::tempdir().unwrap();
    let out = run(&["scan", dir.path().to_str().unwrap(), "--json"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["schema"], "suspect.run/v1");
    assert_eq!(v["loc"].as_u64().unwrap(), 0);
    assert_eq!(v["hypotheses"].as_array().unwrap().len(), 0);
}

#[test]
fn non_utf8_source_is_a_warning_not_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let mut fh = std::fs::File::create(dir.path().join("bad.rs")).unwrap();
    fh.write_all(&[0xff, 0xfe, 0x00, 0x01]).unwrap();
    let out = run(&["scan", dir.path().to_str().unwrap(), "--json"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("not read as UTF-8"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn a_zero_budget_marks_every_hypothesis_beyond_budget() {
    let out = run(&["scan", &f(), "--experimental", "--budget", "0", "--json"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["budget"].as_u64().unwrap(), 0);
    for h in v["hypotheses"].as_array().unwrap() {
        assert_eq!(h["within_budget"], false);
    }
}

#[test]
fn a_very_large_budget_keeps_every_hypothesis_within_budget() {
    let out = run(&[
        "scan",
        &f(),
        "--experimental",
        "--budget",
        "100000",
        "--json",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    for h in v["hypotheses"].as_array().unwrap() {
        assert_eq!(h["within_budget"], true);
    }
}

/// R6 P0.4: the full mutants run `48668789555` (main `43ff10f`) reported
/// `src/bin/suspect-mcp.rs: replace main -> std::process::ExitCode with
/// Default::default()` as MISSED. `ExitCode::default()` is `SUCCESS`, so the
/// exit status cannot separate the two; the scaffold's stderr notice can.
#[test]
fn the_mcp_scaffold_says_it_registers_no_tools_and_exits_zero() {
    let out = Command::new(env!("CARGO_BIN_EXE_suspect-mcp"))
        .output()
        .expect("spawn suspect-mcp");
    assert!(out.status.success(), "{}", stderr(&out));
    let err = stderr(&out);
    assert!(
        err.contains("suspect-mcp: scaffold, no tools registered yet"),
        "{err}"
    );
    assert!(out.stdout.is_empty(), "{}", stdout(&out));
}
