#![cfg(feature = "experimental")]

use suspect::map;
use suspect::scan::{FrameworkChoice, scan};

fn write_temp_crate(name: &str, lib_rs: &str, cargo_toml: &str) -> std::path::PathBuf {
    let dir =
        std::env::temp_dir().join(format!("suspect_polarity_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).expect("create temp src dir");
    std::fs::write(dir.join("Cargo.toml"), cargo_toml).expect("write Cargo.toml");
    std::fs::write(dir.join("src/lib.rs"), lib_rs).expect("write src/lib.rs");
    dir
}

#[test]
fn three_instruction_anchor_reproducer_reports_checked_not_inverted() {
    let lib_rs = r#"
use anchor_lang::prelude::*;

#[program]
pub mod repro {
    use super::*;

    pub fn checked(ctx: Context<Act>) -> Result<()> {
        if ctx.accounts.vault.authority != ctx.accounts.authority.key() {
            return err!(E::Unauthorized);
        }
        ctx.accounts.vault.total = 1;
        Ok(())
    }

    pub fn only_logs(ctx: Context<Act>) -> Result<()> {
        if ctx.accounts.vault.authority != ctx.accounts.authority.key() {
            msg!("mismatch");
        }
        ctx.accounts.vault.total = 2;
        Ok(())
    }

    pub fn bypass(ctx: Context<Act>) -> Result<()> {
        require!(
            ctx.accounts.vault.authority == ctx.accounts.authority.key()
                || ctx.accounts.vault.total == 0,
            E::Unauthorized
        );
        ctx.accounts.vault.total = 3;
        Ok(())
    }
}

#[derive(Accounts)]
pub struct Act<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}

#[account]
pub struct Vault {
    pub authority: Pubkey,
    pub total: u64,
}

#[error_code]
pub enum E {
    Unauthorized,
}
"#;
    let cargo_toml = r#"[package]
name = "repro"
version = "0.1.0"
edition = "2021"

[dependencies]
anchor-lang = "0.30"
"#;
    let dir = write_temp_crate("anchor_repro", lib_rs, cargo_toml);
    let outcome = scan(&dir, FrameworkChoice::Auto, 0).expect("scan repro");
    let m = map::build(&outcome.1);
    let rendered = map::text(&m);
    let _ = std::fs::remove_dir_all(&dir);

    println!("=== ANCHOR REPRODUCER MAP ===\n{rendered}");

    let d = m
        .disagreements
        .iter()
        .chain(&m.minority_relations)
        .find(|d| d.state_type == "Vault" && d.relation.contains("authority == authority.key()"))
        .unwrap_or_else(|| panic!("missing Vault authority disagreement:\n{rendered}"));
    assert_eq!(names(&d.enforced_in), ["checked"]);
    assert_eq!(names(&d.missing_in), ["only_logs"]);
    assert_eq!(names(&d.sometimes_in), ["bypass"]);
    assert!(m.disagreements.is_empty(), "one of three is a minority");
}

#[test]
fn native_rejection_condition_reports_enforced_equality_not_inequality() {
    let lib_rs = r#"
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint::ProgramResult,
    program_error::ProgramError,
    pubkey::Pubkey,
};

pub fn process_instruction(
    _program_id: &Pubkey,
    accounts: &[AccountInfo],
    _data: &[u8],
) -> ProgramResult {
    let it = &mut accounts.iter();
    let vault = next_account_info(it)?;
    let authority = next_account_info(it)?;
    if vault.key != authority.key {
        return Err(ProgramError::InvalidArgument);
    }
    Ok(())
}
"#;
    let cargo_toml = r#"[package]
name = "native_repro"
version = "0.1.0"
edition = "2021"

[dependencies]
solana-program = "1.18"
"#;
    let dir = write_temp_crate("native_repro", lib_rs, cargo_toml);
    let outcome = scan(&dir, FrameworkChoice::Auto, 0).expect("scan native repro");
    let m = map::build(&outcome.1);
    let rendered = map::text(&m);
    let _ = std::fs::remove_dir_all(&dir);

    assert!(
        rendered.contains("vault.key == authority.key"),
        "{rendered}"
    );
    assert!(
        !rendered.contains("vault.key != authority.key"),
        "{rendered}"
    );
}

fn names(sites: &[suspect::map::Site]) -> Vec<&str> {
    sites.iter().map(|at| at.instruction.as_str()).collect()
}
