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

const STDLIB_BINARY_SEARCH_OK: &str = r#"
use anchor_lang::prelude::*;

declare_id!("Bsrc111111111111111111111111111111111111111");

#[program]
pub mod bsearch {
    use super::*;

    pub fn approve(ctx: Context<Approve>, member: Pubkey) -> Result<()> {
        let tx = &mut ctx.accounts.transaction;
        let found = tx.approved.binary_search(&member).ok();
        let idx = found.ok_or(ErrorCode::Missing)?;
        tx.count = tx.count.checked_add(idx as u64).ok_or(ErrorCode::Missing)?;
        Ok(())
    }

    pub fn locate(ctx: Context<Locate>, key: Pubkey) -> Result<()> {
        let pool = &mut ctx.accounts.pool;
        let pos = pool.custodies.binary_search_by_key(&key, |c| c.mint).ok();
        pool.total = pos.ok_or(ErrorCode::Missing)? as u64;
        Ok(())
    }
}

#[derive(Accounts)]
pub struct Approve<'info> {
    #[account(mut)]
    pub transaction: Account<'info, MsTransaction>,
}

#[derive(Accounts)]
pub struct Locate<'info> {
    #[account(mut)]
    pub pool: Account<'info, Pool>,
}

#[account]
pub struct MsTransaction {
    pub approved: Vec<Pubkey>,
    pub count: u64,
}

impl MsTransaction {
    pub fn ok(&self) -> bool {
        !self.approved.is_empty()
    }
}

#[account]
pub struct Pool {
    pub total: u64,
    pub custodies: Vec<Custody>,
}

impl Pool {
    pub fn ok(&self) -> bool {
        self.total > 0
    }

    pub fn position(&self) -> usize {
        0
    }
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone)]
pub struct Custody {
    pub mint: Pubkey,
}

#[error_code]
pub enum ErrorCode {
    Missing,
}
"#;

const TWO_CRATE_MERGE_MINE: &str = r#"
use anchor_lang::prelude::*;

declare_id!("Merg111111111111111111111111111111111111111");

#[program]
pub mod merge_mine {
    use super::*;

    #[access_control(ctx.accounts.validate())]
    pub fn claim_rewards(ctx: Context<ClaimRewards>) -> Result<()> {
        ctx.accounts.stake.mm.pool = ctx.accounts.reward_vault.owner;
        Ok(())
    }
}

#[derive(Accounts)]
pub struct ClaimRewards<'info> {
    pub reward_vault: Account<'info, Vault>,
    pub stake: QuarryStake<'info>,
}

#[derive(Accounts)]
pub struct QuarryStake<'info> {
    #[account(mut)]
    pub mm: Account<'info, MergeMiner>,
    pub miner: Account<'info, Miner>,
}

#[account]
pub struct Vault {
    pub owner: Pubkey,
}

#[account]
pub struct MergeMiner {
    pub pool: Pubkey,
}

#[account]
pub struct Miner {
    pub authority: Pubkey,
}

impl<'info> ClaimRewards<'info> {
    pub fn validate(&self) -> Result<()> {
        self.stake.validate()?;
        assert_keys_eq!(self.reward_vault.owner, self.stake.mm);
        Ok(())
    }
}

impl<'info> QuarryStake<'info> {
    pub fn validate(&self) -> Result<()> {
        assert_keys_eq!(self.mm, self.miner.authority);
        Ok(())
    }
}
"#;

const TWO_CRATE_MINE: &str = r#"
use anchor_lang::prelude::*;

declare_id!("Mine111111111111111111111111111111111111111");

#[program]
pub mod mine {
    use super::*;

    pub fn claim_rewards(ctx: Context<ClaimRewards>) -> Result<()> {
        ctx.accounts.miner.authority = ctx.accounts.miner.key();
        Ok(())
    }
}

#[derive(Accounts)]
pub struct ClaimRewards<'info> {
    #[account(mut)]
    pub miner: Account<'info, Miner>,
}

#[account]
pub struct Miner {
    pub authority: Pubkey,
}
"#;

const DISAGREEMENT_NEQ_CPI: &str = r#"
use anchor_lang::prelude::*;
use anchor_spl::token::{self, Token, TokenAccount, Transfer};

declare_id!("Disa111111111111111111111111111111111111111");

#[program]
pub mod disagree {
    use super::*;

    #[access_control(ctx.accounts.validate())]
    pub fn rescue_tokens(ctx: Context<RescueTokens>) -> Result<()> {
        token::transfer(
            CpiContext::new(
                ctx.accounts.token_program.to_account_info(),
                Transfer {
                    from: ctx.accounts.miner_token_account.to_account_info(),
                    to: ctx.accounts.destination_token_account.to_account_info(),
                    authority: ctx.accounts.miner.to_account_info(),
                },
            ),
            ctx.accounts.miner_token_account.amount,
        )
    }

    pub fn withdraw_tokens(ctx: Context<WithdrawTokens>, amount: u64) -> Result<()> {
        ctx.accounts.miner.balance -= amount;
        Ok(())
    }
}

#[derive(Accounts)]
pub struct RescueTokens<'info> {
    #[account(mut)]
    pub miner: Account<'info, Miner>,
    pub authority: Signer<'info>,
    #[account(mut)]
    pub miner_token_account: Account<'info, TokenAccount>,
    #[account(mut)]
    pub destination_token_account: Account<'info, TokenAccount>,
    pub token_program: Program<'info, Token>,
}

impl<'info> RescueTokens<'info> {
    pub fn validate(&self) -> Result<()> {
        assert_keys_eq!(self.miner.authority, self.authority);
        assert_keys_neq!(self.miner.token_vault_key, self.miner_token_account);
        assert_keys_neq!(self.miner.token_vault_key, self.destination_token_account);
        Ok(())
    }
}

#[derive(Accounts)]
pub struct WithdrawTokens<'info> {
    #[account(mut, has_one = authority)]
    pub miner: Account<'info, Miner>,
    pub authority: Signer<'info>,
    #[account(mut)]
    pub miner_vault: Account<'info, TokenAccount>,
}

#[account]
pub struct Miner {
    pub authority: Pubkey,
    pub token_vault_key: Pubkey,
    pub balance: u64,
}
"#;

fn dump_ir(dir: &Path) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_suspect"))
        .arg("scan")
        .arg(dir)
        .arg("--dump-ir")
        .output()
        .expect("spawn suspect scan --dump-ir");
    assert!(
        out.status.success(),
        "suspect scan --dump-ir {} exited with {:?}: {}",
        dir.display(),
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("IR JSON parses")
}

fn ir_unknown_reasons(dir: &Path) -> Vec<(String, String, String)> {
    let ir = dump_ir(dir);
    let mut out = Vec::new();
    let mut push = |owner: &str, u: &Value| {
        out.push((
            owner.to_string(),
            u["reason"].as_str().unwrap_or("").to_string(),
            u["span"]["file"].as_str().unwrap_or("").to_string(),
        ));
    };
    for u in ir["unknowns"].as_array().into_iter().flatten() {
        push("<program>", u);
    }
    for ep in ir["entry_points"].as_array().expect("entry_points") {
        let name = ep["name"].as_str().unwrap_or("");
        for u in ep["unknowns"].as_array().into_iter().flatten() {
            push(name, u);
        }
    }
    out
}

fn constraint_kinds(acct: &Value) -> Vec<(String, String)> {
    acct["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["kind"].as_str().unwrap().to_string(),
                c["detail"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn bindings(acct: &Value) -> Vec<(String, String)> {
    acct["bound_to"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            (
                b["account"].as_str().unwrap().to_string(),
                b["via"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn guard_details(acct: &Value) -> Vec<String> {
    acct["guards"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["detail"].as_str().unwrap().to_string())
        .collect()
}

fn instruction_in_file<'a>(map: &'a Value, name: &str, file: &str) -> &'a Value {
    let hits: Vec<&Value> = map["instructions"]
        .as_array()
        .expect("instructions")
        .iter()
        .filter(|i| i["name"] == name && i["span"]["file"] == file)
        .collect();
    assert_eq!(
        hits.len(),
        1,
        "expected one instruction named {name} in {file}, got {}",
        hits.len()
    );
    hits[0]
}

fn account_names(ix: &Value) -> Vec<String> {
    ix["accounts"]
        .as_array()
        .expect("accounts")
        .iter()
        .map(|a| a["name"].as_str().unwrap().to_string())
        .collect()
}

fn two_crate_workspace() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write_tree(
        dir.path(),
        &[
            ("Cargo.toml", WORKSPACE_MANIFEST),
            ("programs/merge-mine/src/lib.rs", TWO_CRATE_MERGE_MINE),
            ("programs/mine/src/lib.rs", TWO_CRATE_MINE),
        ],
    );
    dir
}

#[test]
fn native_pda_helper_binds_derived_account_with_canonical_seeds_and_address() {
    let dir = single_file(NATIVE_PDA_HELPER);
    let map = map_json(dir.path());
    assert_eq!(map["framework"], "native");
    assert_eq!(map["summary"]["unbound_accounts"], 0);
    for name in ["init_tree", "append_leaves"] {
        let ix = instruction(&map, name);
        let tree = account(ix, "tree");
        assert_eq!(
            tree["unbound"], false,
            "{name}: PDA-derived tree must no longer be unbound: {tree}"
        );
        assert!(
            !ix["unbound_accounts"]
                .as_array()
                .unwrap()
                .iter()
                .any(|u| u == "tree" || u["name"] == "tree"),
            "{name}: tree listed in unbound_accounts: {}",
            ix["unbound_accounts"]
        );
        let kinds = constraint_kinds(tree);
        assert!(
            kinds
                .iter()
                .any(|(k, d)| k == "seeds" && d.contains("bump = canonical")),
            "{name}: tree must carry canonical seeds constraint, got {kinds:?}"
        );
        assert!(
            kinds
                .iter()
                .any(|(k, d)| k == "address" && d.contains("tree . key")),
            "{name}: tree must carry the address constraint from the PDA key check, got {kinds:?}"
        );
        assert!(
            tree["guards"].as_array().unwrap().iter().any(
                |g| g["kind"] == "key-eq" && g["detail"].as_str().unwrap().contains("tree.key")
            ),
            "{name}: tree must keep the key-eq guard of the PDA check: {tree}"
        );
    }
    let leaves = constraint_kinds(account(instruction(&map, "append_leaves"), "tree"));
    assert!(
        leaves
            .iter()
            .any(|(k, d)| k == "seeds" && d.contains("b\"tree\"") && d.contains("authority . key")),
        "append_leaves seeds must name the literal and authority key: {leaves:?}"
    );
    let text = String::from_utf8(run_map(dir.path(), "--text")).unwrap();
    assert!(
        !text.contains("accounts with no binding to anything: tree"),
        "init_tree tree must not be printed as unbound:\n{text}"
    );
    let reasons = ir_unknown_reasons(dir.path());
    assert!(
        reasons.is_empty(),
        "native PDA helper fixture must resolve without IR unknowns: {reasons:?}"
    );
}

#[test]
fn stdlib_position_and_ok_chains_emit_no_struct_method_unknowns() {
    for (label, src) in [
        ("iter position shadow", STDLIB_SHADOW_CHAIN),
        ("binary_search ok shadow", STDLIB_BINARY_SEARCH_OK),
    ] {
        let dir = single_file(src);
        let reasons = ir_unknown_reasons(dir.path());
        let spurious: Vec<&(String, String, String)> = reasons
            .iter()
            .filter(|(_, r, _)| {
                (r.contains("`position`") || r.contains("`ok`") || r.contains("`binary_search"))
                    && r.contains("unresolved receiver")
            })
            .collect();
        assert!(
            spurious.is_empty(),
            "{label}: stdlib receiver chains must not be attributed to Pool::position / MsTransaction::ok: {spurious:?}"
        );
        assert!(
            reasons.is_empty(),
            "{label}: expected zero IR unknowns, got {reasons:?}"
        );
        assert_eq!(
            unknown_count(dir.path()),
            0,
            "{label}: map text reports IR unknowns"
        );
    }
    let dir = single_file(STDLIB_SHADOW_CHAIN);
    let map = map_json(dir.path());
    let pool = account(instruction(&map, "add_liquidity"), "pool");
    assert_eq!(bound_to(pool), ["authority"]);
}

#[test]
fn composite_validate_propagates_nested_stake_guards_and_bindings() {
    let dir = single_file(COMPOSITE_VALIDATE);
    let map = map_json(dir.path());
    let claim = instruction(&map, "claim_rewards");
    let stake = account(claim, "stake.stake");
    let wrapper = account(claim, "stake.mint_wrapper");
    assert_eq!(stake["unbound"], false, "{stake}");
    assert_eq!(wrapper["unbound"], false, "{wrapper}");
    let stake_bindings = bindings(stake);
    assert!(
        stake_bindings.contains(&("stake.mint_wrapper".into(), "field equality".into())),
        "nested StakeAccounts::validate must bind stake.stake to stake.mint_wrapper: {stake_bindings:?}"
    );
    assert!(
        stake_bindings.contains(&("stake.mint_wrapper".into(), "guard `key-eq`".into())),
        "nested validate key-eq guard must reach stake.stake: {stake_bindings:?}"
    );
    assert!(
        guard_details(stake)
            .iter()
            .any(|d| d.contains("stake.stake.mint") && d.contains("stake.mint_wrapper")),
        "nested guard must be rewritten onto the stake.* path: {:?}",
        guard_details(stake)
    );
    let wrapper_bindings = bindings(wrapper);
    for expected in [
        ("stake.stake", "guard `key-eq`"),
        ("rewards_token_mint", "key equality"),
        ("rewards_token_mint", "guard `key-eq`"),
    ] {
        assert!(
            wrapper_bindings.contains(&(expected.0.to_string(), expected.1.to_string())),
            "stake.mint_wrapper missing binding {expected:?}: {wrapper_bindings:?}"
        );
    }
    assert_eq!(unknown_count(dir.path()), 0);
    let reasons = ir_unknown_reasons(dir.path());
    assert!(
        !reasons.iter().any(|(_, r, _)| r.contains("`validate`")),
        "self.stake.validate() must resolve: {reasons:?}"
    );
}

#[test]
fn same_named_accounts_in_two_crates_keep_composite_validate_propagation() {
    let dir = two_crate_workspace();
    assert_three_identical_runs(dir.path(), "two-crate composite");
    let map = map_json(dir.path());
    let merge = instruction_in_file(&map, "claim_rewards", "programs/merge-mine/src/lib.rs");
    let names = account_names(merge);
    for expected in ["reward_vault", "stake.mm", "stake.miner"] {
        assert!(
            names.iter().any(|n| n == expected),
            "merge-mine claim_rewards must list {expected}, got {names:?}"
        );
    }
    let mm = bindings(account(merge, "stake.mm"));
    assert!(
        mm.contains(&("stake.miner".into(), "guard `key-eq`".into())),
        "nested QuarryStake::validate must bind stake.mm to stake.miner: {mm:?}"
    );
    assert!(
        mm.contains(&("reward_vault".into(), "guard `key-eq`".into())),
        "outer validate must bind stake.mm to reward_vault: {mm:?}"
    );
    let miner = bindings(account(merge, "stake.miner"));
    assert!(
        miner.contains(&("stake.mm".into(), "field equality".into()))
            && miner.contains(&("stake.mm".into(), "guard `key-eq`".into())),
        "stake.miner must receive the propagated nested binding: {miner:?}"
    );
    assert!(
        guard_details(account(merge, "stake.miner"))
            .iter()
            .any(|d| d.contains("stake.mm") && d.contains("stake.miner.authority")),
        "nested guard must carry the stake.* prefix: {:?}",
        guard_details(account(merge, "stake.miner"))
    );
    let mine = instruction_in_file(&map, "claim_rewards", "programs/mine/src/lib.rs");
    assert_eq!(
        account_names(mine),
        ["miner"],
        "the same-named ClaimRewards in programs/mine must not absorb merge-mine composite accounts"
    );
    let reasons = ir_unknown_reasons(dir.path());
    assert!(
        !reasons
            .iter()
            .any(|(_, r, f)| r.contains("`validate`") || f.contains("merge-mine")),
        "merge-mine self.stake.validate() must resolve with a same-named Accounts struct in another crate: {reasons:?}"
    );
}

#[test]
fn disagreement_keeps_assert_keys_neq_inequality_and_qualifies_cpi_binding() {
    let dir = single_file(DISAGREEMENT_NEQ_CPI);
    assert_three_identical_runs(dir.path(), "disagreement neq retention");
    let map = map_json(dir.path());
    let disagreements = map["disagreements"].as_array().expect("disagreements");
    let relations: Vec<&str> = disagreements
        .iter()
        .map(|d| d["relation"].as_str().unwrap())
        .collect();
    let cpi: Vec<&Value> = disagreements
        .iter()
        .filter(|d| {
            d["relation"]
                .as_str()
                .unwrap()
                .starts_with("spl_token::transfer binds it to miner_token_account")
        })
        .collect();
    assert_eq!(
        cpi.len(),
        1,
        "expected one CPI binding disagreement: {relations:?}"
    );
    assert_eq!(
        cpi[0]["relation"],
        "spl_token::transfer binds it to miner_token_account (with token_vault_key != miner_token_account.key())",
        "CPI binding disagreement must be qualified with the retained inequality"
    );
    assert_eq!(cpi[0]["state_type"], "Miner");
    assert_eq!(cpi[0]["enforced_in"], serde_json::json!(["rescue_tokens"]));
    assert_eq!(cpi[0]["missing_in"], serde_json::json!(["withdraw_tokens"]));
    for expected in [
        "token_vault_key != miner_token_account.key()",
        "token_vault_key != destination_token_account.key()",
    ] {
        let hit = disagreements
            .iter()
            .find(|d| d["relation"] == expected)
            .unwrap_or_else(|| {
                panic!("inequality {expected} dropped from disagreements: {relations:?}")
            });
        assert_eq!(hit["enforced_in"], serde_json::json!(["rescue_tokens"]));
        assert_eq!(hit["missing_in"], serde_json::json!(["withdraw_tokens"]));
    }
    for flipped in [
        "token_vault_key == miner_token_account.key()",
        "token_vault_key == destination_token_account.key()",
        "spl_token::transfer binds it to miner_token_account",
    ] {
        assert!(
            !relations.contains(&flipped),
            "polarity lost or CPI binding left unqualified: {flipped} in {relations:?}"
        );
    }
    let rescue = instruction(&map, "rescue_tokens");
    let miner = bindings(account(rescue, "miner"));
    assert!(
        miner.contains(&("miner_token_account".into(), "field inequality".into())),
        "rescue_tokens miner must record the field inequality: {miner:?}"
    );
    let text = String::from_utf8(run_map(dir.path(), "--text")).unwrap();
    assert!(
        text.contains(
            "spl_token::transfer binds it to miner_token_account (with token_vault_key != miner_token_account.key())"
        ),
        "text map must print the qualified CPI binding:\n{text}"
    );
}
