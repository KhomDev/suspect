//! R5 §3.2: negative fixtures that kill mutants the complete CI run reported as
//! MISSED. Generator parameters are installed once per process, so the
//! parameter-dependent ones run through the binary with `--param`.

use std::process::Command;

fn scan(src: &str, params: &[&str]) -> serde_json::Value {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), src).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_suspect"));
    cmd.args([
        "scan",
        dir.path().to_str().unwrap(),
        "--json",
        "--experimental",
    ]);
    for p in params {
        cmd.args(["--param", p]);
    }
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn sx22_ids(v: &serde_json::Value) -> Vec<String> {
    v["hypotheses"]
        .as_array()
        .unwrap()
        .iter()
        .chain(v["parked"].as_array().unwrap().iter())
        .filter(|h| h["generator"] == "SX22")
        .map(|h| h["id"].as_str().unwrap().to_string())
        .collect()
}

const HEADER: &str = "use anchor_lang::prelude::*;\n#[program]\npub mod demo {\n use super::*;\n";

/// A `mut` vault handed to the CPI read-only (cpi_readonly_for_mut).
fn readonly_vault() -> String {
    format!(
        "{HEADER} pub fn deploy(ctx: &mut Context<Deploy>, amount: u64) -> Result<()> {{\n\
             let cpi = CpiContext::new(\n\
                 ctx.accounts.other_program.address(),\n\
                 Other::Deposit {{\n\
                     state: ctx.accounts.state.cpi_handle_mut(),\n\
                     source_vault: ctx.accounts.vault.cpi_handle(),\n\
                 }},\n\
             );\n\
             other::cpi::deposit(cpi, amount)?;\n\
             Ok(())\n\
         }} }}\n\
         #[derive(Accounts)]\npub struct Deploy {{ #[account(mut)] pub state: Account<State>, #[account(mut)] pub vault: UncheckedAccount, pub other_program: UncheckedAccount }}\n\
         #[account]\npub struct State {{ pub total: u64 }}\n"
    )
}

/// A read-only account handed to the CPI writable (cpi_writable_for_readonly).
fn writable_readonly() -> String {
    format!(
        "{HEADER} pub fn deploy(ctx: &mut Context<Deploy>) -> Result<()> {{\n\
             let cpi = CpiContext::new(\n\
                 ctx.accounts.other_program.address(),\n\
                 Other::Deposit {{ state: ctx.accounts.state.cpi_handle_mut(), destination: ctx.accounts.dest.cpi_handle_mut() }},\n\
             );\n\
             other::cpi::deposit(cpi, 1)?;\n\
             Ok(())\n\
         }} }}\n\
         #[derive(Accounts)]\npub struct Deploy {{ #[account(mut)] pub state: Account<State>, pub dest: UncheckedAccount, pub other_program: UncheckedAccount }}\n\
         #[account]\npub struct State {{ pub total: u64 }}\n"
    )
}

#[test]
fn each_cpi_handle_shape_fires_with_the_other_one_switched_off() {
    // (on, off) and (off, on) both proceed; only (off, off) returns early.
    let a = scan(&readonly_vault(), &["SX22.cpi_writable_for_readonly=0"]);
    assert_eq!(sx22_ids(&a).len(), 1, "{a}");
    let b = scan(&writable_readonly(), &["SX22.cpi_readonly_for_mut=0"]);
    assert_eq!(sx22_ids(&b).len(), 1, "{b}");
    let neither_a = scan(
        &readonly_vault(),
        &[
            "SX22.cpi_writable_for_readonly=0",
            "SX22.cpi_readonly_for_mut=0",
        ],
    );
    assert!(sx22_ids(&neither_a).is_empty());
    // A shape switched off does not fire even when the other is on.
    let off = scan(&readonly_vault(), &["SX22.cpi_readonly_for_mut=0"]);
    assert!(sx22_ids(&off).is_empty(), "{off}");
}
