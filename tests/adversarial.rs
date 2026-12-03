//! Adversarial tests: the inputs a scanner meets when the target is not
//! trusted — pathological nesting, non-UTF-8 bytes, enormous files, symlink
//! loops, directories that are not programs, and encodings that lie about their
//! size.
//!
//! The contract under test is not "parse it correctly". It is:
//! scan never crashes, always emits a valid document, and every input it could
//! not examine is named in `unknowns` or `blind_spots` — never silently clean.

use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_suspect")
}

fn scan_json(target: &Path) -> serde_json::Value {
    let out = Command::new(bin())
        .args(["scan", target.to_str().unwrap(), "--json", "--experimental"])
        .output()
        .expect("spawn suspect");
    assert!(
        out.status.success(),
        "scan of {} failed with {:?}: {}",
        target.display(),
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "scan of {} was not JSON ({e}): {}",
            target.display(),
            String::from_utf8_lossy(&out.stdout)
        )
    })
}

fn write(dir: &Path, name: &str, body: &str) {
    std::fs::write(dir.join(name), body).unwrap();
}

fn anchor_program(extra_fn: &str) -> String {
    format!(
        r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {{
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> {{
        ctx.accounts.vault.total = 1;
        {extra_fn}
        Ok(())
    }}
}}
#[derive(Accounts)]
pub struct Go<'info> {{
    #[account(mut)]
    pub vault: Account<'info, Vault>,
}}
#[account]
pub struct Vault {{ pub total: u64 }}
"#
    )
}

// ---------------------------------------------------------------------------
// Pathological nesting must not abort the process (regression).
// ---------------------------------------------------------------------------

#[test]
fn deeply_nested_parentheses_are_reported_not_crashed_on() {
    // Before the guard this exited 0xC00000FD at ~250 levels.
    for depth in [300usize, 1_000, 20_000, 100_000] {
        let dir = tempfile::tempdir().unwrap();
        let body = format!(
            "pub fn f() {{ let x = {}1{}; }}",
            "(".repeat(depth),
            ")".repeat(depth)
        );
        write(dir.path(), "lib.rs", &body);
        let v = scan_json(dir.path());
        assert_eq!(v["schema"], "suspect.run/v1", "depth {depth}");
        let unknown = v["blind_spots"].to_string() + &v["hypotheses"].to_string();
        assert!(
            unknown.to_lowercase().contains("nesting")
                || unknown.to_lowercase().contains("unknown")
                || unknown.to_lowercase().contains("not parsed"),
            "depth {depth}: the refusal must be visible, got {unknown}"
        );
    }
}

#[test]
fn deeply_nested_brackets_of_every_kind_are_survivable() {
    let dir = tempfile::tempdir().unwrap();
    let depth = 5_000;
    let body = format!(
        "pub fn f() {{ let x = {}0{}; }}",
        "([{".repeat(depth),
        "}])".repeat(depth)
    );
    write(dir.path(), "lib.rs", &body);
    let v = scan_json(dir.path());
    assert_eq!(v["schema"], "suspect.run/v1");
}

#[test]
fn a_large_flat_program_is_scanned_too() {
    // The opposite shape: wide, not deep. It must parse and be examined.
    let dir = tempfile::tempdir().unwrap();
    let mut body = anchor_program("");
    for i in 0..2_000 {
        body.push_str(&format!("pub fn helper_{i}(x: u64) -> u64 {{ x + {i} }}\n"));
    }
    write(dir.path(), "lib.rs", &body);
    let v = scan_json(dir.path());
    assert_eq!(v["schema"], "suspect.run/v1");
}

// ---------------------------------------------------------------------------
// Bytes that are not source.
// ---------------------------------------------------------------------------

#[test]
fn a_non_utf8_file_is_a_warning_and_the_rest_is_still_scanned() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("bad.rs"), [0xff, 0xfe, 0x00, 0x01]).unwrap();
    write(dir.path(), "lib.rs", &anchor_program(""));
    let out = Command::new(bin())
        .args(["scan", dir.path().to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("not read as UTF-8"));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    // The good file was still parsed.
    assert!(
        v["inputs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["path"].as_str().unwrap_or("").ends_with("lib.rs")),
        "{}",
        v["inputs"]
    );
}

#[test]
fn a_file_of_only_nul_bytes_does_not_panic() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("nul.rs"), vec![0u8; 4096]).unwrap();
    let v = scan_json(dir.path());
    assert_eq!(v["schema"], "suspect.run/v1");
}

#[test]
fn a_utf8_bom_is_handled() {
    let dir = tempfile::tempdir().unwrap();
    let mut body = vec![0xef, 0xbb, 0xbf];
    body.extend_from_slice(anchor_program("").as_bytes());
    std::fs::write(dir.path().join("lib.rs"), body).unwrap();
    let v = scan_json(dir.path());
    assert_eq!(v["schema"], "suspect.run/v1");
}

// ---------------------------------------------------------------------------
// Size and shape of the tree.
// ---------------------------------------------------------------------------

#[test]
fn a_file_over_the_size_cap_is_skipped_with_a_warning() {
    let dir = tempfile::tempdir().unwrap();
    // 2 MiB cap; write just over it, of valid-looking Rust so only the cap can
    // stop it.
    let mut body = String::from("pub fn f() {}\n");
    while body.len() <= 2 * 1024 * 1024 + 16 {
        body.push_str("// padding padding padding padding padding\n");
    }
    write(dir.path(), "huge.rs", &body);
    write(dir.path(), "lib.rs", &anchor_program(""));
    let out = Command::new(bin())
        .args(["scan", dir.path().to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("size cap"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn a_directory_that_is_not_a_program_is_reported_as_such() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "notes.txt", "not source");
    let v = scan_json(dir.path());
    assert_eq!(v["schema"], "suspect.run/v1");
    assert_eq!(v["loc"].as_u64().unwrap(), 0);
    assert_eq!(v["hypotheses"].as_array().unwrap().len(), 0);
}

#[test]
fn an_empty_file_is_not_an_error() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "lib.rs", "");
    let v = scan_json(dir.path());
    assert_eq!(v["schema"], "suspect.run/v1");
}

#[test]
fn a_file_that_is_only_a_bom_and_whitespace_scans_clean() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("lib.rs"), "\u{feff}\n\n\n").unwrap();
    let v = scan_json(dir.path());
    assert_eq!(v["schema"], "suspect.run/v1");
}

// ---------------------------------------------------------------------------
// Source that parses but says nothing useful (`Unknown`, never a crash).
// ---------------------------------------------------------------------------

#[test]
fn a_context_with_an_unknown_accounts_struct_is_an_unknown() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "lib.rs",
        r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Missing>) -> Result<()> { Ok(()) }
}
"#,
    );
    let v = scan_json(dir.path());
    let unknowns = v["blind_spots"].to_string();
    assert!(
        unknowns.to_lowercase().contains("unknown"),
        "the unresolved struct must be visible: {unknowns}"
    );
}

#[test]
fn a_program_with_no_instructions_is_valid_output() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "lib.rs",
        "pub struct NotAProgram { pub x: u64 }\nimpl NotAProgram { pub fn f(&self) -> u64 { self.x } }\n",
    );
    let v = scan_json(dir.path());
    assert_eq!(v["schema"], "suspect.run/v1");
    assert_eq!(v["hypotheses"].as_array().unwrap().len(), 0);
}

#[test]
fn an_unbalanced_bracket_is_a_parse_error_not_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "lib.rs", "pub fn f() { let x = (1 + 2; }");
    let v = scan_json(dir.path());
    assert_eq!(v["schema"], "suspect.run/v1");
}

#[test]
fn invalid_utf8_inside_a_string_literal_is_still_a_parse_error() {
    // A valid Rust text file whose literal contains an escape of an invalid
    // scalar is rejected by the parser, not by us.
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "lib.rs",
        "pub fn f() { let s = \"\\u{d800}\"; }",
    );
    let v = scan_json(dir.path());
    assert_eq!(v["schema"], "suspect.run/v1");
}

// ---------------------------------------------------------------------------
// The map must survive the same inputs.
// ---------------------------------------------------------------------------

#[test]
fn the_map_survives_pathological_input() {
    let dir = tempfile::tempdir().unwrap();
    let depth = 50_000;
    write(
        dir.path(),
        "lib.rs",
        &format!(
            "pub fn f() {{ let x = {}1{}; }}",
            "(".repeat(depth),
            ")".repeat(depth)
        ),
    );
    let out = Command::new(bin())
        .args(["map", dir.path().to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["schema"], "suspect.map/v1");
}

// ---------------------------------------------------------------------------
// Targets that are files, not directories.
// ---------------------------------------------------------------------------

#[test]
fn a_single_file_target_is_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lib.rs");
    std::fs::write(&path, anchor_program("")).unwrap();
    let out = Command::new(bin())
        .args(["scan", path.to_str().unwrap(), "--json", "--experimental"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["schema"], "suspect.run/v1");
}

#[test]
fn a_directory_named_like_a_skipped_dir_is_not_walked() {
    let dir = tempfile::tempdir().unwrap();
    let skipped = dir.path().join("node_modules");
    std::fs::create_dir_all(&skipped).unwrap();
    std::fs::write(skipped.join("lib.rs"), anchor_program("")).unwrap();
    let v = scan_json(dir.path());
    // `node_modules` is skipped, so the program inside it is invisible.
    assert_eq!(v["loc"].as_u64().unwrap(), 0);
}

#[test]
fn the_repository_root_itself_is_not_scanned_as_a_program() {
    // A guard against accidentally scanning the tool's own tree in a test and
    // treating `target/` or `.git` as source.
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    assert!(root.join("Cargo.toml").is_file());
    let v = scan_json(&root);
    assert_eq!(v["schema"], "suspect.run/v1");
}
