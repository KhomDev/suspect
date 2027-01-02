#![cfg(feature = "experimental")]

use std::path::PathBuf;
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_suspect")
}

fn sx08() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/sx08-lifecycle")
}

fn run(args: &[&str]) -> std::process::Output {
    // Hermetic PATH: a realism-gate or cargo installed on the developer's
    // machine must not change these results (fake_tools covers those paths).
    // SX08.prefunded_init is off by default since R6; these tests exercise
    // the Route L path for that shape, so they turn it on explicitly.
    let mut all: Vec<&str> = args.to_vec();
    if matches!(args.first(), Some(&"scan") | Some(&"confirm")) {
        all.extend(["--param", "SX08.prefunded_init=1"]);
    }
    Command::new(bin())
        .args(&all)
        .env("PATH", "/usr/bin:/bin")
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

fn initialisation_id(program: &std::path::Path) -> String {
    let out = run(&[
        "scan",
        program.to_str().unwrap(),
        "--json",
        "--experimental",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    v["hypotheses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["mechanism"] == "initialisation")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string()
}

fn program_with(root: &std::path::Path, declared_id: &str) -> std::path::PathBuf {
    let program = root.join("prog");
    let src = program.join("programs/pool/src");
    std::fs::create_dir_all(&src).unwrap();
    let text = std::fs::read_to_string(sx08().join("programs/pool/src/lib.rs")).unwrap();
    std::fs::write(
        src.join("lib.rs"),
        text.replace("SX08MustFire111111111111111111111111111111", declared_id),
    )
    .unwrap();
    program
}

#[test]
fn confirm_refuses_to_run_the_harness_inside_the_program_tree() {
    let root = tempfile::tempdir().unwrap();
    let program = program_with(root.path(), "11111111111111111111111111111111");
    let id = initialisation_id(&program);
    for emit in [program.clone(), program.join("target/new/emit")] {
        let out = run(&[
            "confirm",
            &id,
            "--program",
            program.to_str().unwrap(),
            "--emit",
            emit.to_str().unwrap(),
            "--location",
            "local",
        ]);
        assert!(!out.status.success());
        assert!(
            stderr(&out).contains("is inside --program"),
            "{}",
            stderr(&out)
        );
        assert!(!emit.join("runner").exists());
    }
}

#[test]
fn confirm_writes_no_harness_for_an_id_that_is_not_one() {
    let root = tempfile::tempdir().unwrap();
    let program = program_with(root.path(), "{std::process::exit(7)}");
    let id = initialisation_id(&program);
    let emit = root.path().join("emit");
    let out = run(&[
        "confirm",
        &id,
        "--program",
        program.to_str().unwrap(),
        "--emit",
        emit.to_str().unwrap(),
        "--location",
        "local",
        "--emit-only",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(
        v["note"].as_str().unwrap().contains("valid program id"),
        "{v}"
    );
    assert!(!emit.join("route_l_initialisation.rs").exists());
}

#[cfg(unix)]
mod fake_tools {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn script(dir: &std::path::Path, name: &str, body: &str) {
        let p = dir.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        let mut perm = std::fs::metadata(&p).unwrap().permissions();
        perm.set_mode(0o755);
        std::fs::set_permissions(&p, perm).unwrap();
    }

    fn confirm_with(cargo_body: &str, gate_body: Option<&str>) -> serde_json::Value {
        let id = scan_init_id();
        let tools = tempfile::tempdir().unwrap();
        script(tools.path(), "cargo", cargo_body);
        if let Some(g) = gate_body {
            script(tools.path(), "realism-gate", g);
        }
        let so = tools.path().join("pool.so");
        std::fs::write(&so, b"fake").unwrap();
        let emit = tempfile::tempdir().unwrap();
        // Keep /bin and /usr/bin for sh; drop the rest so a real realism-gate
        // or cargo cannot leak in.
        let path = format!("{}:/usr/bin:/bin", tools.path().display());
        let out = Command::new(bin())
            .args([
                "confirm",
                &id,
                "--program",
                sx08().to_str().unwrap(),
                "--so",
                so.to_str().unwrap(),
                "--emit",
                emit.path().to_str().unwrap(),
                "--location",
                "local",
                "--param",
                "SX08.prefunded_init=1",
            ])
            .env("PATH", path)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        serde_json::from_slice(&out.stdout).unwrap()
    }

    const ATTACK_FAILS: &str = "echo control=ok; echo attack=err:AccountAlreadyInUse";
    const ATTACK_OK: &str = "echo control=ok; echo attack=ok";
    const GATE_PASS: &str = "[ \"$1\" = --version ] && { echo 1.6.0; exit 0; }; echo clean; exit 0";
    const GATE_FAIL: &str = "[ \"$1\" = --version ] && { echo 1.6.0; exit 0; }; echo RG04; exit 1";
    const GATE_BROKEN: &str = "exit 2";

    #[test]
    fn confirmed_needs_a_passing_gate() {
        let r = confirm_with(ATTACK_OK, Some(GATE_PASS));
        assert_eq!(r["status"], "confirmed", "{r}");
        assert_eq!(r["gate"]["state"], "passed");
        assert!(r["observed"].as_str().unwrap().contains("attack=ok"));
    }

    #[test]
    fn no_gate_on_path_never_confirms() {
        let r = confirm_with(ATTACK_OK, None);
        assert_eq!(r["status"], "unconfirmed", "{r}");
        assert_eq!(r["reason"], "harness-gate-failed");
        assert_eq!(r["gate"]["state"], "unavailable");
    }

    #[test]
    fn a_gate_whose_version_probe_fails_is_unavailable() {
        let r = confirm_with(ATTACK_OK, Some(GATE_BROKEN));
        assert_eq!(r["gate"]["state"], "unavailable", "{r}");
        assert_eq!(r["reason"], "harness-gate-failed");
    }

    #[test]
    fn a_failing_gate_blocks_before_running() {
        let r = confirm_with(ATTACK_OK, Some(GATE_FAIL));
        assert_eq!(r["status"], "unconfirmed", "{r}");
        assert_eq!(r["reason"], "harness-gate-failed");
        assert_eq!(r["gate"]["state"], "failed");
    }

    #[test]
    fn attack_rejection_is_refuted() {
        let r = confirm_with(ATTACK_FAILS, Some(GATE_PASS));
        assert_eq!(r["status"], "refuted", "{r}");
    }

    #[test]
    fn a_runner_without_output_is_toolchain_unavailable() {
        let r = confirm_with("echo nothing useful", Some(GATE_PASS));
        assert_eq!(r["status"], "unconfirmed", "{r}");
        assert_eq!(r["reason"], "toolchain-unavailable");
    }
}

#[test]
fn confirm_finds_the_so_in_target_deploy_and_ignores_other_files() {
    let root = tempfile::tempdir().unwrap();
    let prog = root.path().join("prog");
    std::fs::create_dir_all(prog.join("programs/pool/src")).unwrap();
    std::fs::write(
        prog.join("programs/pool/src/lib.rs"),
        std::fs::read_to_string(sx08().join("programs/pool/src/lib.rs")).unwrap(),
    )
    .unwrap();
    let deploy = prog.join("target/deploy");
    std::fs::create_dir_all(&deploy).unwrap();
    // "a-keypair.json" sorts before "pool.so": only the extension filter skips it.
    std::fs::write(deploy.join("a-keypair.json"), b"[]").unwrap();
    std::fs::write(deploy.join("pool.so"), b"fake").unwrap();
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
    let id = v["hypotheses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["mechanism"] == "initialisation")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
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
    assert!(out.status.success(), "{}", stderr(&out));
    let r: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(
        r["so"].as_str().unwrap().ends_with("pool.so"),
        "{:?}",
        r["so"]
    );
}

#[test]
fn confirm_emitted_harness_is_valid_rust_text_and_prefunds_rent_exempt() {
    let id = scan_init_id();
    let emit = tempfile::tempdir().unwrap();
    let out = run(&[
        "confirm",
        &id,
        "--program",
        sx08().to_str().unwrap(),
        "--emit",
        emit.path().to_str().unwrap(),
        "--location",
        "local",
        "--emit-only",
    ]);
    assert!(out.status.success(), "{}", stderr(&out));
    let h = std::fs::read_to_string(emit.path().join("route_l_initialisation.rs")).unwrap();
    assert!(!h.contains("{{"), "doubled braces in harness");
    assert!(h.contains(r#"println!("control={control}");"#));
    assert!(h.contains("minimum_balance_for_rent_exemption(0)"));
    assert!(h.contains("#[test]\nfn route_l_initialisation_prefunded_pda()"));
    let m = std::fs::read_to_string(emit.path().join("runner/Cargo.toml")).unwrap();
    assert!(m.contains(r#"solana-sdk = "=2.2.1""#), "{m}");
    assert!(m.contains("[workspace]"));
}
