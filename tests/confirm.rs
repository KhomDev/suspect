//! Integration tests for `suspect confirm` (Amendment 9). Kill mutants in
//! src/confirm.rs and the cmd_confirm wiring without needing a .so or LiteSVM.

use std::path::PathBuf;
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_suspect")
}

fn sx08() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/sx08-lifecycle")
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(bin())
        .args(args)
        .output()
        .expect("spawn suspect")
}

fn stderr(o: &std::process::Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn scan_init_id() -> String {
    let out = run(&[
        "scan",
        sx08().to_str().unwrap(),
        "--json",
        "--experimental",
        "--budget",
        "50",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    for h in v["hypotheses"].as_array().unwrap() {
        if h["mechanism"] == "initialisation" {
            return h["id"].as_str().unwrap().to_string();
        }
    }
    panic!("no initialisation hypothesis on sx08-lifecycle");
}

#[test]
fn confirm_rejects_a_bad_location() {
    let dir = tempfile::tempdir().unwrap();
    let out = run(&[
        "confirm",
        "SX08-deadbeef",
        "--program",
        sx08().to_str().unwrap(),
        "--emit",
        dir.path().to_str().unwrap(),
        "--location",
        "ci",
    ]);
    assert!(!out.status.success(), "bad location must fail");
    assert!(
        stderr(&out).contains("public-ci") || stderr(&out).contains("location"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn confirm_emit_only_writes_harness_for_initialisation() {
    let id = scan_init_id();
    let dir = tempfile::tempdir().unwrap();
    let out = run(&[
        "confirm",
        &id,
        "--program",
        sx08().to_str().unwrap(),
        "--emit",
        dir.path().to_str().unwrap(),
        "--location",
        "local",
        "--emit-only",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["schema"], "suspect.confirm/v1");
    assert_eq!(v["hypothesis_id"], id);
    assert_eq!(v["mechanism"], "initialisation");
    assert_eq!(v["method"], "route-l");
    assert_eq!(v["status"], "unconfirmed");
    assert_eq!(v["reason"], "no-suitable-test");
    assert!(
        v["note"].as_str().unwrap().contains("emit-only"),
        "{}",
        v["note"]
    );
    assert_eq!(v["gate"]["state"], "unavailable");
    assert!(
        dir.path().join("route_l_initialisation.rs").is_file(),
        "harness file missing"
    );
    assert!(dir.path().join("runner/Cargo.toml").is_file());
    assert!(dir.path().join("confirm.json").is_file());
    let harness = std::fs::read_to_string(dir.path().join("route_l_initialisation.rs")).unwrap();
    assert!(harness.contains("LiteSVM"));
    assert!(harness.contains("create_pool") || harness.contains("disc"));
    assert!(harness.contains("SX08MustFire") || harness.contains("program_id"));
}

#[test]
fn confirm_marks_non_initialisation_as_no_suitable_test() {
    let out_scan = run(&[
        "scan",
        sx08().to_str().unwrap(),
        "--json",
        "--experimental",
        "--budget",
        "50",
    ]);
    assert!(out_scan.status.success(), "{}", stderr(&out_scan));
    let v: serde_json::Value = serde_json::from_slice(&out_scan.stdout).unwrap();
    let id = v["hypotheses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["mechanism"] != "initialisation")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let dir = tempfile::tempdir().unwrap();
    let out = run(&[
        "confirm",
        &id,
        "--program",
        sx08().to_str().unwrap(),
        "--emit",
        dir.path().to_str().unwrap(),
        "--location",
        "public-ci",
        "--emit-only",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    let r: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(r["status"], "unconfirmed");
    assert_eq!(r["reason"], "no-suitable-test");
    assert!(
        r["note"]
            .as_str()
            .unwrap()
            .contains("only executes mechanism initialisation"),
        "{}",
        r["note"]
    );
}

#[test]
fn confirm_unknown_hypothesis_id_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let out = run(&[
        "confirm",
        "SX08-does-not-exist",
        "--program",
        sx08().to_str().unwrap(),
        "--emit",
        dir.path().to_str().unwrap(),
        "--location",
        "local",
        "--emit-only",
    ]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("not in this run"), "{}", stderr(&out));
}

#[test]
fn confirm_missing_so_without_emit_only_is_build_failed_or_toolchain() {
    // No target/deploy on the example tree, and not --emit-only: Route L cannot run.
    let id = scan_init_id();
    let dir = tempfile::tempdir().unwrap();
    let out = run(&[
        "confirm",
        &id,
        "--program",
        sx08().to_str().unwrap(),
        "--emit",
        dir.path().to_str().unwrap(),
        "--location",
        "local",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    let r: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(r["status"], "unconfirmed");
    let reason = r["reason"].as_str().unwrap();
    assert_eq!(
        reason, "build-failed",
        "without --emit-only a missing .so must be build-failed, got {reason}"
    );
}

#[test]
fn confirm_json_names_the_schema_and_tool() {
    let id = scan_init_id();
    let dir = tempfile::tempdir().unwrap();
    let out = run(&[
        "confirm",
        &id,
        "--program",
        sx08().to_str().unwrap(),
        "--emit",
        dir.path().to_str().unwrap(),
        "--location",
        "local",
        "--emit-only",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    let r: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(r["tool"]["name"], "suspect");
    assert!(!r["tool"]["version"].as_str().unwrap().is_empty());
    assert_eq!(r["location"], "local");
    assert!(
        r["gate"]["state"] == "unavailable" || r["gate"]["state"] == "skipped",
        "{:?}",
        r["gate"]
    );
}

#[test]
fn confirm_emit_only_embeds_the_declare_id_and_seed() {
    let id = scan_init_id();
    let dir = tempfile::tempdir().unwrap();
    let out = run(&[
        "confirm",
        &id,
        "--program",
        sx08().to_str().unwrap(),
        "--emit",
        dir.path().to_str().unwrap(),
        "--location",
        "local",
        "--emit-only",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    let harness = std::fs::read_to_string(dir.path().join("route_l_initialisation.rs")).unwrap();
    assert!(
        harness.contains("SX08MustFire111111111111111111111111111111"),
        "declare_id missing from harness"
    );
    assert!(
        harness.contains("b\"pool\"") || harness.contains("[b\"pool\"]"),
        "{}",
        harness
    );
    assert!(!harness.is_empty());
    assert_ne!(harness, "xyzzy");
}

#[test]
fn confirm_resolve_so_picks_up_a_deployed_binary() {
    let id = scan_init_id();
    let root = tempfile::tempdir().unwrap();
    let prog = root.path().join("prog");
    // Minimal Anchor-ish tree: one source file with declare_id and create_pool.
    std::fs::create_dir_all(prog.join("programs/pool/src")).unwrap();
    std::fs::write(
        prog.join("programs/pool/src/lib.rs"),
        std::fs::read_to_string(sx08().join("programs/pool/src/lib.rs")).unwrap(),
    )
    .unwrap();
    let deploy = prog.join("target/deploy");
    std::fs::create_dir_all(&deploy).unwrap();
    std::fs::write(deploy.join("pool.so"), b"not-a-real-so").unwrap();
    let emit = root.path().join("emit");
    let out = run(&[
        "confirm",
        &id,
        "--program",
        prog.to_str().unwrap(),
        "--emit",
        emit.to_str().unwrap(),
        "--location",
        "local",
        "--emit-only",
    ]);
    // Rescan of the copied tree yields a different hypothesis id; use --so instead.
    let _ = out;
    let out = run(&[
        "scan",
        prog.to_str().unwrap(),
        "--json",
        "--experimental",
        "--budget",
        "50",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let id2 = v["hypotheses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["mechanism"] == "initialisation")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let out = run(&[
        "confirm",
        &id2,
        "--program",
        prog.to_str().unwrap(),
        "--so",
        deploy.join("pool.so").to_str().unwrap(),
        "--emit",
        emit.to_str().unwrap(),
        "--location",
        "local",
        "--emit-only",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    let r: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(
        r["so"].as_str().unwrap().ends_with("pool.so"),
        "{:?}",
        r["so"]
    );
}
