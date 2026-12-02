//! R5 E3: a relation declared on one account binds both accounts, and a name
//! coincidence binds nothing. Synthetic fixtures, written for this test.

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

fn bound(m: &Value, name: &str) -> Vec<String> {
    m["instructions"][0]["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == name)
        .unwrap_or_else(|| panic!("no account {name}"))["bound_to"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["account"].as_str().unwrap().to_string())
        .collect()
}

fn unbound(m: &Value) -> Vec<String> {
    m["instructions"][0]["unbound_accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect()
}

fn program(accounts: &str) -> String {
    format!(
        r#"use anchor_lang::prelude::*;
declare_id!("Vau1t11111111111111111111111111111111111111");
#[program]
pub mod demo {{
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> {{ Ok(()) }}
}}
#[derive(Accounts)]
pub struct Go<'info> {{
{accounts}
}}
#[account] pub struct Vault {{ pub owner: Pubkey }}
#[account] pub struct Config {{ pub treasury: Pubkey, pub owner: Pubkey }}
"#
    )
}

#[test]
fn a_field_constraint_binds_the_account_it_names_back_to_the_declarer() {
    let m = map_of(&program(
        r#"    #[account(mut, constraint = vault.owner == holder.key())]
    pub vault: Account<'info, Vault>,
    pub holder: UncheckedAccount<'info>,"#,
    ));
    assert_eq!(bound(&m, "vault"), ["holder"]);
    assert_eq!(bound(&m, "holder"), ["vault"]);
    assert!(unbound(&m).is_empty(), "{:?}", unbound(&m));
}

#[test]
fn address_equal_to_a_field_binds_the_account_that_holds_the_field() {
    let m = map_of(&program(
        r#"    #[account(address = config.treasury)]
    pub treasury: UncheckedAccount<'info>,
    pub config: Account<'info, Config>,"#,
    ));
    assert_eq!(bound(&m, "treasury"), ["config"], "not a self-binding");
    assert_eq!(bound(&m, "config"), ["treasury"]);
    // The `ctx.accounts.` spelling reads the same field.
    let m = map_of(&program(
        r#"    #[account(address = ctx.accounts.config.treasury)]
    pub treasury: UncheckedAccount<'info>,
    pub config: Account<'info, Config>,"#,
    ));
    assert_eq!(bound(&m, "treasury"), ["config"]);
}

#[test]
fn address_equal_to_a_key_call_still_binds_that_account() {
    let m = map_of(&program(
        r#"    #[account(address = mint.key())]
    pub token: UncheckedAccount<'info>,
    pub mint: UncheckedAccount<'info>,"#,
    ));
    assert_eq!(bound(&m, "token"), ["mint"]);
    assert_eq!(bound(&m, "mint"), ["token"]);
}

#[test]
fn a_field_of_something_that_is_not_an_account_binds_nothing() {
    // `crate::ADMIN.treasury` has no account as its first segment.
    let m = map_of(&program(
        r#"    #[account(address = crate::ADMIN.treasury)]
    pub treasury: UncheckedAccount<'info>,
    pub config: Account<'info, Config>,"#,
    ));
    assert!(
        bound(&m, "treasury").is_empty(),
        "{:?}",
        bound(&m, "treasury")
    );
    assert!(bound(&m, "config").is_empty());
}

#[test]
fn seeds_naming_an_account_bind_it_back() {
    let m = map_of(&program(
        r#"    #[account(seeds = [b"p", pool.key().as_ref()], bump)]
    pub pda: UncheckedAccount<'info>,
    pub pool: UncheckedAccount<'info>,"#,
    ));
    assert_eq!(bound(&m, "pool"), ["pda"]);
    assert_eq!(bound(&m, "pda"), ["pool"]);
}

#[test]
fn an_unrelated_account_stays_unbound() {
    let m = map_of(&program(
        r#"    #[account(mut, constraint = vault.owner == holder.key())]
    pub vault: Account<'info, Vault>,
    pub holder: UncheckedAccount<'info>,
    pub stray: UncheckedAccount<'info>,"#,
    ));
    assert_eq!(unbound(&m), ["stray"]);
    assert!(bound(&m, "stray").is_empty());
}

#[test]
fn a_method_call_on_an_account_is_not_a_field_read() {
    // `config.treasury_key()` is a call the frontend cannot see through, so it
    // binds nothing; only a plain field path does.
    let m = map_of(&program(
        r#"    #[account(address = config.treasury_key())]
    pub treasury: UncheckedAccount<'info>,
    pub config: Account<'info, Config>,"#,
    ));
    assert!(
        bound(&m, "treasury").is_empty(),
        "{:?}",
        bound(&m, "treasury")
    );
    assert!(bound(&m, "config").is_empty());
}
