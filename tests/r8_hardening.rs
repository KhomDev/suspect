use std::path::Path;
use std::process::Command;

use serde_json::Value;

const NATIVE_PDA_HELPER: &str = r#"
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint::ProgramResult,
    program_error::ProgramError,
    pubkey::Pubkey,
};

solana_program::entrypoint!(process_instruction);

pub fn process_instruction(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    instruction_data: &[u8],
) -> ProgramResult {
    match instruction_data[0] {
        0 => init_tree(program_id, accounts),
        1 => append_leaves(program_id, accounts),
        _ => Err(ProgramError::InvalidInstructionData),
    }
}

fn create_and_check_pda<'a>(
    program_id: &Pubkey,
    seeds: &[&[u8]],
    passed_in_pda: &AccountInfo<'a>,
) -> Result<u8, ProgramError> {
    let (derived_pubkey, bump) = Pubkey::find_program_address(seeds, program_id);
    if derived_pubkey != *passed_in_pda.key {
        return Err(ProgramError::InvalidSeeds);
    }
    Ok(bump)
}

fn create_and_try_initialize_tmp_storage_pda<'a>(
    program_id: &Pubkey,
    tree: &AccountInfo<'a>,
    authority: &AccountInfo<'a>,
) -> ProgramResult {
    create_and_check_pda(program_id, &[b"tree", authority.key.as_ref()], tree)?;
    Ok(())
}

fn init_tree(program_id: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let tree = next_account_info(iter)?;
    let authority = next_account_info(iter)?;
    if !authority.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    create_and_try_initialize_tmp_storage_pda(program_id, tree, authority)
}

fn append_leaves(program_id: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let tree = next_account_info(iter)?;
    let authority = next_account_info(iter)?;
    let (expected, _bump) =
        Pubkey::find_program_address(&[b"tree", authority.key.as_ref()], program_id);
    if expected != *tree.key {
        return Err(ProgramError::InvalidSeeds);
    }
    if !authority.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    Ok(())
}
"#;

const STDLIB_SHADOW_CHAIN: &str = r#"
use anchor_lang::prelude::*;

declare_id!("Shdw111111111111111111111111111111111111111");

#[program]
pub mod shadow {
    use super::*;

    pub fn add_liquidity(ctx: Context<AddLiquidity>, amount: u64) -> Result<()> {
        let pool = &mut ctx.accounts.pool;
        let slot = pool
            .custodies
            .iter()
            .position(|c| c.mint == ctx.accounts.custody_mint.key());
        let index = slot.ok_or(ErrorCode::Missing)?;
        let maybe = pool.custodies.get(index).map(|c| c.amount);
        pool.total = pool
            .total
            .checked_add(maybe.ok_or(ErrorCode::Missing)?)
            .ok_or(ErrorCode::Missing)?;
        pool.total = pool.total.checked_add(amount).ok_or(ErrorCode::Missing)?;
        Ok(())
    }

    pub fn approve_transaction(ctx: Context<Approve>) -> Result<()> {
        let tx = &mut ctx.accounts.transaction;
        let approved = tx
            .signers
            .iter()
            .position(|s| *s == ctx.accounts.member.key())
            .ok_or(ErrorCode::Missing)?;
        tx.approved[approved] = true;
        Ok(())
    }
}

#[derive(Accounts)]
pub struct AddLiquidity<'info> {
    #[account(mut, has_one = authority)]
    pub pool: Account<'info, Pool>,
    pub custody_mint: AccountInfo<'info>,
    pub authority: Signer<'info>,
}

#[derive(Accounts)]
pub struct Approve<'info> {
    #[account(mut)]
    pub transaction: Account<'info, MsTransaction>,
    pub member: Signer<'info>,
}

#[account]
pub struct Pool {
    pub authority: Pubkey,
    pub total: u64,
    pub custodies: Vec<Custody>,
}

impl Pool {
    pub fn position(&self, mint: Pubkey) -> Option<usize> {
        self.custodies.iter().position(|c| c.mint == mint)
    }
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone)]
pub struct Custody {
    pub mint: Pubkey,
    pub amount: u64,
}

#[account]
pub struct MsTransaction {
    pub signers: Vec<Pubkey>,
    pub approved: Vec<bool>,
}

impl MsTransaction {
    pub fn ok(&self) -> bool {
        self.approved.iter().all(|a| *a)
    }
}

#[error_code]
pub enum ErrorCode {
    Missing,
}
"#;

const COMPOSITE_VALIDATE: &str = r#"
use anchor_lang::prelude::*;

declare_id!("Comp111111111111111111111111111111111111111");

#[program]
pub mod composite {
    use super::*;

    #[access_control(ctx.accounts.validate())]
    pub fn claim_rewards(ctx: Context<ClaimRewards>) -> Result<()> {
        ctx.accounts.stake.stake.rewards = 0;
        Ok(())
    }

    #[access_control(ctx.accounts.validate())]
    pub fn rescue_tokens(ctx: Context<RescueTokens>) -> Result<()> {
        ctx.accounts.stake.rewards = 0;
        Ok(())
    }
}

#[derive(Accounts)]
pub struct ClaimRewards<'info> {
    pub stake: StakeAccounts<'info>,
    #[account(mut)]
    pub rewards_token_mint: AccountInfo<'info>,
    pub authority: Signer<'info>,
}

impl<'info> ClaimRewards<'info> {
    pub fn validate(&self) -> Result<()> {
        self.stake.validate()?;
        require_keys_eq!(self.rewards_token_mint.key(), self.stake.mint_wrapper.key());
        Ok(())
    }
}

#[derive(Accounts)]
pub struct StakeAccounts<'info> {
    #[account(mut, has_one = authority)]
    pub stake: Account<'info, Stake>,
    pub mint_wrapper: AccountInfo<'info>,
    pub authority: Signer<'info>,
}

impl<'info> StakeAccounts<'info> {
    pub fn validate(&self) -> Result<()> {
        require_keys_eq!(self.stake.mint, self.mint_wrapper.key());
        Ok(())
    }
}

#[derive(Accounts)]
pub struct RescueTokens<'info> {
    #[account(mut)]
    pub stake: Account<'info, Stake>,
    pub miner_token_account: AccountInfo<'info>,
    pub token_vault: AccountInfo<'info>,
    pub authority: Signer<'info>,
}

impl<'info> RescueTokens<'info> {
    pub fn validate(&self) -> Result<()> {
        assert_keys_neq!(self.miner_token_account.key(), self.token_vault.key());
        Ok(())
    }
}

#[account]
pub struct Stake {
    pub authority: Pubkey,
    pub mint: Pubkey,
    pub rewards: u64,
}
"#;

const WORKSPACE_MANIFEST: &str = "[workspace]\nmembers = [\"programs/*\"]\nresolver = \"2\"\n";

const ALPHA_LIB: &str = r#"
use anchor_lang::prelude::*;

declare_id!("Alph111111111111111111111111111111111111111");

mod instructions;
pub use instructions::*;

#[program]
pub mod alpha {
    use super::*;

    pub fn withdraw(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
        instructions::withdraw(ctx, amount)
    }

    pub fn withdraw_fees(ctx: Context<WithdrawFees>, amount: u64) -> Result<()> {
        instructions::withdraw_fees(ctx, amount)
    }
}
"#;

const ALPHA_INSTRUCTIONS: &str = r#"
use anchor_lang::prelude::*;

pub fn withdraw(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
    ctx.accounts.vault.amount -= amount;
    Ok(())
}

pub fn withdraw_fees(ctx: Context<WithdrawFees>, amount: u64) -> Result<()> {
    ctx.accounts.vault.amount -= amount;
    Ok(())
}

#[derive(Accounts)]
pub struct Withdraw<'info> {
    #[account(mut, has_one = authority)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}

#[derive(Accounts)]
pub struct WithdrawFees<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}

#[account]
pub struct Vault {
    pub authority: Pubkey,
    pub amount: u64,
}
"#;

const GAMMA_LIB: &str = r#"
use anchor_lang::prelude::*;

declare_id!("Gamm111111111111111111111111111111111111111");

mod state;
use state::*;

#[program]
pub mod gamma {
    use super::*;

    pub fn close_pool(ctx: Context<ClosePool>) -> Result<()> {
        ctx.accounts.pool.amount = 0;
        Ok(())
    }
}

#[derive(Accounts)]
pub struct ClosePool<'info> {
    #[account(mut, has_one = admin)]
    pub pool: Account<'info, Pool>,
    pub admin: Signer<'info>,
}
"#;

const GAMMA_STATE: &str = r#"
use anchor_lang::prelude::*;

#[account]
pub struct Pool {
    pub admin: Pubkey,
    pub amount: u64,
}
"#;

fn write_tree(dir: &Path, files: &[(&str, &str)]) {
    for (name, body) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }
}

fn run_map(dir: &Path, format: &str) -> Vec<u8> {
    let out = Command::new(env!("CARGO_BIN_EXE_suspect"))
        .arg("map")
        .arg(dir)
        .arg(format)
        .output()
        .expect("spawn suspect map");
    assert!(
        out.status.success(),
        "suspect map {} {} exited with {:?}: {}",
        dir.display(),
        format,
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

fn assert_three_identical_runs(dir: &Path, label: &str) {
    for format in ["--text", "--json", "--sarif"] {
        let a = run_map(dir, format);
        let b = run_map(dir, format);
        let c = run_map(dir, format);
        assert!(!a.is_empty(), "{label}: {format} output is empty");
        assert_eq!(a, b, "{label}: {format} differs between run 1 and 2");
        assert_eq!(b, c, "{label}: {format} differs between run 2 and 3");
    }
}

fn map_json(dir: &Path) -> Value {
    serde_json::from_slice(&run_map(dir, "--json")).expect("map JSON parses")
}

fn unknown_count(dir: &Path) -> usize {
    let text = String::from_utf8(run_map(dir, "--text")).unwrap();
    text.lines()
        .find_map(|l| {
            let rest = l.strip_prefix("blind spot: ")?;
            let (n, tail) = rest.split_once(' ')?;
            tail.starts_with("IR Unknown(s)")
                .then(|| n.parse().unwrap())
        })
        .unwrap_or(0)
}

fn instruction<'a>(map: &'a Value, name: &str) -> &'a Value {
    let hits: Vec<&Value> = map["instructions"]
        .as_array()
        .expect("instructions")
        .iter()
        .filter(|i| i["name"] == name)
        .collect();
    assert_eq!(hits.len(), 1, "expected one instruction named {name}");
    hits[0]
}

fn account<'a>(ix: &'a Value, name: &str) -> &'a Value {
    ix["accounts"]
        .as_array()
        .expect("accounts")
        .iter()
        .find(|a| a["name"] == name)
        .unwrap_or_else(|| panic!("instruction {} has no account {name}", ix["name"]))
}

fn bound_to(acct: &Value) -> Vec<String> {
    acct["bound_to"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["account"].as_str().unwrap().to_string())
        .collect()
}

fn single_file(src: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write_tree(dir.path(), &[("src/lib.rs", src)]);
    dir
}

fn workspace() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write_tree(
        dir.path(),
        &[
            ("Cargo.toml", WORKSPACE_MANIFEST),
            ("programs/alpha/src/lib.rs", ALPHA_LIB),
            ("programs/alpha/src/instructions.rs", ALPHA_INSTRUCTIONS),
            ("programs/gamma/src/lib.rs", GAMMA_LIB),
            ("programs/gamma/src/state.rs", GAMMA_STATE),
        ],
    );
    dir
}

#[test]
fn stdlib_shadowed_method_chains_map_deterministically_in_every_format() {
    let dir = single_file(STDLIB_SHADOW_CHAIN);
    assert_three_identical_runs(dir.path(), "stdlib shadow chain");
    let map = map_json(dir.path());
    assert_eq!(map["schema"], "suspect.map/v1");
    assert_eq!(map["framework"], "anchor");
    let names: Vec<&str> = map["instructions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["add_liquidity", "approve_transaction"]);
    let pool = account(instruction(&map, "add_liquidity"), "pool");
    assert!(
        bound_to(pool).contains(&"authority".to_string()),
        "has_one = authority on pool must survive the shadowed chain: {pool}"
    );
}

#[test]
fn native_pda_helper_fixture_maps_deterministically_and_lists_both_instructions() {
    let dir = single_file(NATIVE_PDA_HELPER);
    assert_three_identical_runs(dir.path(), "native PDA helper");
    let map = map_json(dir.path());
    assert_eq!(map["framework"], "native");
    let names: Vec<&str> = map["instructions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"init_tree"), "{names:?}");
    assert!(names.contains(&"append_leaves"), "{names:?}");
    let leaves = instruction(&map, "append_leaves");
    let accounts: Vec<&str> = leaves["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert_eq!(accounts, ["tree", "authority"]);
}

#[test]
fn composite_anchor_accounts_with_validate_parse_without_panic_or_unknown_explosion() {
    let dir = single_file(COMPOSITE_VALIDATE);
    assert_three_identical_runs(dir.path(), "composite validate");
    let map = map_json(dir.path());
    let claim = instruction(&map, "claim_rewards");
    let nested: Vec<&str> = claim["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    for expected in [
        "stake.stake",
        "stake.mint_wrapper",
        "stake.authority",
        "rewards_token_mint",
        "authority",
    ] {
        assert!(
            nested.contains(&expected),
            "composite field {expected} missing from claim_rewards: {nested:?}"
        );
    }
    let rescue = instruction(&map, "rescue_tokens");
    let miner = account(rescue, "miner_token_account");
    assert!(
        bound_to(miner).contains(&"token_vault".to_string()),
        "assert_keys_neq! in rescue_tokens validate must bind miner_token_account to token_vault: {miner}"
    );
    let unknowns = unknown_count(dir.path());
    assert!(
        unknowns <= 1,
        "composite Accounts fixture produced {unknowns} IR unknowns"
    );
}

#[test]
fn multi_file_workspace_scan_reads_every_program_file_deterministically() {
    let dir = workspace();
    assert_three_identical_runs(dir.path(), "multi-file workspace");
    let map = map_json(dir.path());
    let inputs: Vec<&str> = map["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        inputs,
        [
            "programs/alpha/src/instructions.rs",
            "programs/alpha/src/lib.rs",
            "programs/gamma/src/lib.rs",
            "programs/gamma/src/state.rs",
        ]
    );
    let withdraw = instruction(&map, "withdraw");
    assert_eq!(
        bound_to(account(withdraw, "vault")),
        ["authority"],
        "has_one declared in the alpha instructions module must be attached"
    );
    let close = instruction(&map, "close_pool");
    assert_eq!(close["span"]["file"], "programs/gamma/src/lib.rs");
    assert_eq!(bound_to(account(close, "pool")), ["admin"]);
    let fees = instruction(&map, "withdraw_fees");
    assert!(bound_to(account(fees, "vault")).is_empty());
}

#[test]
fn workspace_member_scanned_alone_matches_its_slice_of_the_workspace_map() {
    let dir = workspace();
    let whole = map_json(dir.path());
    let alpha = map_json(&dir.path().join("programs/alpha"));
    let pick = |map: &Value, name: &str| -> Value {
        let ix = instruction(map, name);
        Value::Array(
            ix["accounts"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| {
                    serde_json::json!({
                        "name": a["name"],
                        "bound_to": bound_to(a),
                        "unbound": a["unbound"],
                    })
                })
                .collect(),
        )
    };
    for name in ["withdraw", "withdraw_fees"] {
        assert_eq!(
            pick(&whole, name),
            pick(&alpha, name),
            "{name} differs between the workspace scan and the member scan"
        );
    }
}

#[test]
fn r8_target_fixtures_emit_note_only_sarif() {
    for (label, src) in [
        ("native PDA helper", NATIVE_PDA_HELPER),
        ("stdlib shadow chain", STDLIB_SHADOW_CHAIN),
        ("composite validate", COMPOSITE_VALIDATE),
    ] {
        let dir = single_file(src);
        let sarif: Value = serde_json::from_slice(&run_map(dir.path(), "--sarif")).unwrap();
        assert_eq!(sarif["version"], "2.1.0", "{label}");
        for result in sarif["runs"][0]["results"].as_array().unwrap() {
            assert_eq!(result["level"], "note", "{label}: {result}");
        }
    }
}
