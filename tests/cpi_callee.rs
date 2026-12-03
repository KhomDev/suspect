//! R5 E2: a relation the CPI callee enforces is a binding in the map, stated as
//! `enforced in: cpi-callee`, and only for the forms the frontend models.

use std::path::PathBuf;

use serde_json::Value;
use suspect::map;
use suspect::scan::{FrameworkChoice, load_program};

fn map_of(src: &str) -> Value {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), src).unwrap();
    let (program, _w) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    serde_json::to_value(map::build(&program)).unwrap()
}

fn account<'a>(m: &'a Value, name: &str) -> &'a Value {
    m["instructions"][0]["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == name)
        .unwrap_or_else(|| panic!("no account {name}"))
}

fn bound_to(m: &Value, name: &str) -> Vec<String> {
    account(m, name)["bound_to"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            format!(
                "{} via {}",
                b["account"].as_str().unwrap(),
                b["via"].as_str().unwrap()
            )
        })
        .collect()
}

fn fixture() -> String {
    std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("examples/cpi-callee-binds/programs/vault/src/lib.rs"),
    )
    .unwrap()
}

#[test]
fn a_token_transfer_binds_authority_to_source_and_destination_to_source() {
    let m = map_of(&fixture());
    assert_eq!(
        bound_to(&m, "pool"),
        [
            "pool_authority via cpi-callee spl_token::transfer",
            "recipient via cpi-callee spl_token::transfer"
        ]
    );
    assert_eq!(
        bound_to(&m, "recipient"),
        ["pool via cpi-callee spl_token::transfer"]
    );
    assert_eq!(
        bound_to(&m, "pool_authority"),
        ["pool via cpi-callee spl_token::transfer"]
    );
    let guards = account(&m, "pool")["guards"].as_array().unwrap();
    assert!(
        guards
            .iter()
            .all(|g| g["enforced_at"] == "cpi-callee" && g["kind"] == "cpi-callee")
    );
    assert_eq!(guards.len(), 2);
    // The callee table says what it does not validate, and the token program itself stays unbound.
    assert_eq!(account(&m, "token_program")["unbound"], true);
}

#[test]
fn the_same_cpi_with_an_unmodelled_form_binds_nothing() {
    // The accounts are not named in a `Transfer { .. }` literal, so the frontend
    // does not know which account plays which role: no binding is claimed.
    let src = fixture().replace(
        "let cpi = Transfer {\n            from: ctx.accounts.pool.to_account_info(),\n            to: ctx.accounts.recipient.to_account_info(),\n            authority: ctx.accounts.pool_authority.to_account_info(),\n        };",
        "let cpi = ctx.accounts.make_transfer();",
    );
    assert_ne!(src, fixture(), "the fixture changed shape");
    let m = map_of(&src);
    assert!(
        bound_to(&m, "pool").is_empty(),
        "{:?}",
        bound_to(&m, "pool")
    );
    assert!(bound_to(&m, "recipient").is_empty());
}

#[test]
fn the_same_account_in_two_roles_binds_nothing_to_itself() {
    let src = fixture().replace(
        "to: ctx.accounts.recipient.to_account_info(),",
        "to: ctx.accounts.pool.to_account_info(),",
    );
    assert_ne!(src, fixture());
    let m = map_of(&src);
    assert!(
        !bound_to(&m, "pool").iter().any(|b| b.starts_with("pool ")),
        "{:?}",
        bound_to(&m, "pool")
    );
}

#[test]
fn a_system_transfer_has_no_callee_relation() {
    let src = r#"use anchor_lang::prelude::*;
use anchor_lang::system_program::{self, Transfer};
declare_id!("Vau1t11111111111111111111111111111111111111");
#[program]
pub mod vault {
    use super::*;
    pub fn pay(ctx: Context<Pay>, amount: u64) -> Result<()> {
        let cpi = Transfer {
            from: ctx.accounts.payer.to_account_info(),
            to: ctx.accounts.dest.to_account_info(),
        };
        system_program::transfer(CpiContext::new(ctx.accounts.system_program.to_account_info(), cpi), amount)
    }
}
#[derive(Accounts)]
pub struct Pay<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,
    #[account(mut)]
    pub dest: SystemAccount<'info>,
    pub system_program: Program<'info, System>,
}
"#;
    let m = map_of(src);
    assert!(
        bound_to(&m, "payer")
            .iter()
            .all(|b| !b.contains("cpi-callee")),
        "{:?}",
        bound_to(&m, "payer")
    );
    assert!(
        bound_to(&m, "dest")
            .iter()
            .all(|b| !b.contains("cpi-callee"))
    );
}
