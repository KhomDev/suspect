use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

const VERDICT_WORDS: [&str; 4] = ["severity", "vulnerable", "exploitab", "critical"];

struct Mapped {
    text: String,
    #[allow(dead_code)]
    json: String,
    value: Value,
}

fn write_tree(dir: &Path, files: &[(&str, &str)]) {
    for (name, body) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }
}

fn run_map(dir: &Path, json: bool) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_suspect"));
    cmd.args(["map", dir.to_str().unwrap()]);
    cmd.arg(if json { "--json" } else { "--full" });
    cmd.output().expect("spawn suspect map")
}

fn map_tree(files: &[(&str, &str)]) -> Mapped {
    let dir = tempfile::tempdir().unwrap();
    write_tree(dir.path(), files);
    let text_a = run_map(dir.path(), false);
    let json_a = run_map(dir.path(), true);
    let text_b = run_map(dir.path(), false);
    let json_b = run_map(dir.path(), true);
    for (label, out) in [("text", &text_a), ("json", &json_a)] {
        assert!(
            out.status.success(),
            "{label} map exited with {:?}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert_eq!(
        text_a.stdout, text_b.stdout,
        "text map is not byte-identical across two runs"
    );
    assert_eq!(
        json_a.stdout, json_b.stdout,
        "JSON map is not byte-identical across two runs"
    );
    let text = String::from_utf8(text_a.stdout).expect("text map is UTF-8");
    let json = String::from_utf8(json_a.stdout).expect("JSON map is UTF-8");
    for (label, out) in [("text", &text), ("json", &json)] {
        let low = out.to_lowercase();
        for word in VERDICT_WORDS {
            assert!(
                !low.contains(word),
                "{label} map contains verdict word {word:?}"
            );
        }
    }
    let value: Value = serde_json::from_str(&json).expect("JSON map parses");
    assert_eq!(value["schema"], "suspect.map/v2");
    Mapped { text, json, value }
}

fn instruction<'a>(m: &'a Mapped, name: &str) -> &'a Value {
    let all = m.value["instructions"].as_array().expect("instructions");
    let hits: Vec<&Value> = all.iter().filter(|i| i["name"] == name).collect();
    assert_eq!(
        hits.len(),
        1,
        "expected one instruction named {name}, found {}: {:?}",
        hits.len(),
        all.iter().map(|i| i["name"].clone()).collect::<Vec<_>>()
    );
    hits[0]
}

fn account<'a>(ix: &'a Value, name: &str) -> &'a Value {
    let all = ix["accounts"].as_array().expect("accounts");
    all.iter()
        .find(|a| a["name"] == name)
        .unwrap_or_else(|| panic!("instruction {} has no account {name}: {all:?}", ix["name"]))
}

fn account_names(ix: &Value) -> Vec<String> {
    ix["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap().to_string())
        .collect()
}

fn constraint_details(acct: &Value) -> Vec<String> {
    acct["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["detail"].as_str().unwrap().to_string())
        .collect()
}

fn guard_kinds(acct: &Value) -> Vec<String> {
    acct["guards"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["kind"].as_str().unwrap().to_string())
        .collect()
}

fn bound_accounts(acct: &Value) -> Vec<String> {
    acct["bound_to"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["account"].as_str().unwrap().to_string())
        .collect()
}

fn has_no_signer(ix: &Value) -> bool {
    ix.get("no_signer").is_some_and(|v| !v.is_null())
}

fn unknown_count(m: &Mapped) -> usize {
    let in_instructions: usize = m.value["instructions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["unresolved"].as_array().unwrap().len())
        .sum();
    in_instructions + m.value["not_read"].as_array().unwrap().len()
}

const LOADER: &[(&str, &str)] = &[(
    "src/lib.rs",
    r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn bare(ctx: Context<Bare>, amount: u64) -> Result<()> {
        let mut v = ctx.accounts.vault.load_mut()?;
        v.total += amount;
        Ok(())
    }
    pub fn constrained(ctx: Context<Constrained>, amount: u64) -> Result<()> {
        let mut v = ctx.accounts.vault.load_mut()?;
        v.total += amount;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Bare<'info> {
    pub vault: AccountLoader<'info, Vault>,
    pub authority: Signer<'info>,
}
#[derive(Accounts)]
pub struct Constrained<'info> {
    #[account(mut, has_one = authority)]
    pub vault: AccountLoader<'info, Vault>,
    pub authority: Signer<'info>,
}
#[account(zero_copy)]
#[repr(C)]
pub struct Vault { pub total: u64, pub authority: Pubkey }
"#,
)];

const GLOB: &[(&str, &str)] = &[
    (
        "src/lib.rs",
        r#"
use anchor_lang::prelude::*;
mod handlers;
#[program]
pub mod demo {
    use super::*;
    pub fn withdraw(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
        withdraw_impl(ctx, amount)
    }
}
pub use handlers::*;
#[derive(Accounts)]
pub struct Withdraw<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub total: u64, pub authority: Pubkey }
"#,
    ),
    (
        "src/handlers.rs",
        r#"
use anchor_lang::prelude::*;
use crate::Withdraw;
pub fn withdraw_impl(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
    require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key());
    ctx.accounts.vault.total -= amount;
    Ok(())
}
"#,
    ),
];

const DUPLICATE_UNQUALIFIED: &[(&str, &str)] = &[
    (
        "src/lib.rs",
        r#"
use anchor_lang::prelude::*;
mod a;
mod b;
#[program]
pub mod demo {
    use super::*;
    pub fn withdraw(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
        withdraw(ctx, amount)
    }
}
#[derive(Accounts)]
pub struct Withdraw<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub total: u64, pub authority: Pubkey }
"#,
    ),
    (
        "src/a.rs",
        r#"
use anchor_lang::prelude::*;
use crate::Withdraw;
pub fn withdraw(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
    require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key());
    ctx.accounts.vault.total -= amount;
    Ok(())
}
"#,
    ),
    (
        "src/b.rs",
        r#"
use anchor_lang::prelude::*;
use crate::Withdraw;
pub fn withdraw(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
    ctx.accounts.vault.total -= amount;
    Ok(())
}
"#,
    ),
];

const DUPLICATE_QUALIFIED: &[(&str, &str)] = &[
    (
        "src/lib.rs",
        r#"
use anchor_lang::prelude::*;
mod a;
mod b;
#[program]
pub mod demo {
    use super::*;
    pub fn withdraw(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
        a::withdraw(ctx, amount)
    }
    pub fn drain(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
        b::withdraw(ctx, amount)
    }
}
#[derive(Accounts)]
pub struct Withdraw<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub total: u64, pub authority: Pubkey }
"#,
    ),
    (
        "src/a.rs",
        r#"
use anchor_lang::prelude::*;
use crate::Withdraw;
pub fn withdraw(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
    require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key());
    ctx.accounts.vault.total -= amount;
    Ok(())
}
"#,
    ),
    (
        "src/b.rs",
        r#"
use anchor_lang::prelude::*;
use crate::Withdraw;
pub fn withdraw(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
    ctx.accounts.vault.total -= amount;
    Ok(())
}
"#,
    ),
];

const REMAINING: &[(&str, &str)] = &[(
    "src/lib.rs",
    r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn route(ctx: Context<Route>, amount: u64) -> Result<()> {
        for acc in ctx.remaining_accounts.iter() {
            invoke(
                &Instruction { program_id: *acc.key, accounts: vec![], data: vec![] },
                &[acc.clone(), ctx.accounts.authority.to_account_info()],
            )?;
        }
        let dest = &ctx.remaining_accounts[0];
        **ctx.accounts.vault.to_account_info().try_borrow_mut_lamports()? -= amount;
        **dest.try_borrow_mut_lamports()? += amount;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Route<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    /// CHECK: forwarded
    pub authority: AccountInfo<'info>,
}
#[account]
pub struct Vault { pub total: u64, pub authority: Pubkey }
"#,
)];

const INIT_IF_NEEDED: &[(&str, &str)] = &[(
    "src/lib.rs",
    r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn deposit(ctx: Context<Deposit>, amount: u64) -> Result<()> {
        ctx.accounts.vault.total += amount;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Deposit<'info> {
    #[account(init_if_needed, payer = authority, space = 8 + 40, seeds = [b"vault", authority.key().as_ref()], bump)]
    pub vault: Account<'info, Vault>,
    #[account(mut)]
    pub authority: Signer<'info>,
    pub system_program: Program<'info, System>,
}
#[account]
pub struct Vault { pub total: u64, pub authority: Pubkey }
"#,
)];

const IF_ELSE: &[(&str, &str)] = &[(
    "src/lib.rs",
    r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn swap(ctx: Context<Swap>, amount: u64, a_to_b: bool) -> Result<()> {
        ctx.accounts.vault.total += amount;
        Ok(())
    }
}
#[derive(Accounts)]
#[instruction(amount: u64, a_to_b: bool)]
pub struct Swap<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    #[account(
        constraint = if a_to_b { user_a.is_signer } else { user_b.is_signer },
        constraint = if a_to_b { vault.owner_a == user_a.key() } else { vault.owner_b == user_b.key() },
    )]
    /// CHECK: direction
    pub user_a: AccountInfo<'info>,
    /// CHECK: direction
    pub user_b: AccountInfo<'info>,
}
#[account]
pub struct Vault { pub total: u64, pub owner_a: Pubkey, pub owner_b: Pubkey }
"#,
)];

#[cfg(feature = "experimental")]
const NATIVE_TAGS: &[(&str, &str)] = &[(
    "src/lib.rs",
    r#"
use solana_program::{account_info::{next_account_info, AccountInfo}, entrypoint::ProgramResult, program_error::ProgramError, pubkey::Pubkey};
solana_program::entrypoint!(process_instruction);
pub fn process_instruction(program_id: &Pubkey, accounts: &[AccountInfo], instruction_data: &[u8]) -> ProgramResult {
    match instruction_data[0] {
        0 => initialize(program_id, accounts),
        1 => withdraw(program_id, accounts),
        _ => Err(ProgramError::InvalidInstructionData),
    }
}
fn initialize(_p: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault = next_account_info(iter)?;
    let authority = next_account_info(iter)?;
    if !authority.is_signer { return Err(ProgramError::MissingRequiredSignature); }
    Ok(())
}
fn withdraw(_p: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault = next_account_info(iter)?;
    let to = next_account_info(iter)?;
    **vault.try_borrow_mut_lamports()? -= 1;
    **to.try_borrow_mut_lamports()? += 1;
    Ok(())
}
"#,
)];

const LAMPORTS: &[(&str, &str)] = &[(
    "src/lib.rs",
    r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn drain(ctx: Context<Drain>, amount: u64) -> Result<()> {
        **ctx.accounts.vault.to_account_info().lamports.borrow_mut() -= amount;
        **ctx.accounts.to.to_account_info().lamports.borrow_mut() += amount;
        Ok(())
    }
    pub fn drain_try(ctx: Context<Drain>, amount: u64) -> Result<()> {
        **ctx.accounts.vault.to_account_info().try_borrow_mut_lamports()? -= amount;
        **ctx.accounts.to.to_account_info().try_borrow_mut_lamports()? += amount;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Drain<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    #[account(mut)]
    pub to: SystemAccount<'info>,
}
#[account]
pub struct Vault { pub total: u64 }
"#,
)];

const SIGNER_READS: &[(&str, &str)] = &[(
    "src/lib.rs",
    r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn logged(ctx: Context<Go>, amount: u64) -> Result<()> {
        msg!("signed: {}", ctx.accounts.authority.is_signer);
        **ctx.accounts.vault.to_account_info().try_borrow_mut_lamports()? -= amount;
        **ctx.accounts.to.to_account_info().try_borrow_mut_lamports()? += amount;
        Ok(())
    }
    pub fn branch_no_reject(ctx: Context<Go>, amount: u64) -> Result<()> {
        if ctx.accounts.authority.is_signer {
            ctx.accounts.vault.total += 1;
        }
        **ctx.accounts.vault.to_account_info().try_borrow_mut_lamports()? -= amount;
        **ctx.accounts.to.to_account_info().try_borrow_mut_lamports()? += amount;
        Ok(())
    }
    pub fn inverted(ctx: Context<Go>, amount: u64) -> Result<()> {
        require!(ctx.accounts.authority.is_signer == false, ErrorCode::Nope);
        **ctx.accounts.vault.to_account_info().try_borrow_mut_lamports()? -= amount;
        **ctx.accounts.to.to_account_info().try_borrow_mut_lamports()? += amount;
        Ok(())
    }
    pub fn rejected(ctx: Context<Go>, amount: u64) -> Result<()> {
        if !ctx.accounts.authority.is_signer { return Err(ErrorCode::Nope.into()); }
        **ctx.accounts.vault.to_account_info().try_borrow_mut_lamports()? -= amount;
        **ctx.accounts.to.to_account_info().try_borrow_mut_lamports()? += amount;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    #[account(mut)]
    pub to: SystemAccount<'info>,
    /// CHECK: read
    pub authority: AccountInfo<'info>,
}
#[account]
pub struct Vault { pub total: u64 }
#[error_code]
pub enum ErrorCode { Nope }
"#,
)];

fn deep_nesting(depth: usize) -> String {
    format!(
        "use anchor_lang::prelude::*;\n#[program]\npub mod demo {{\n    use super::*;\n    pub fn go(ctx: Context<Go>) -> Result<()> {{ let x = {}1{}; Ok(()) }}\n}}\n#[derive(Accounts)]\npub struct Go<'info> {{\n    #[account(mut)]\n    pub vault: Account<'info, Vault>,\n}}\n#[account]\npub struct Vault {{ pub total: u64 }}\n",
        "(".repeat(depth),
        ")".repeat(depth)
    )
}

#[cfg(feature = "experimental")]
fn all_fixtures() -> Vec<(&'static str, Vec<(&'static str, String)>)> {
    let fixed: Vec<(&'static str, &[(&str, &str)])> = vec![
        ("loader", LOADER),
        ("glob", GLOB),
        ("duplicate_unqualified", DUPLICATE_UNQUALIFIED),
        ("duplicate_qualified", DUPLICATE_QUALIFIED),
        ("remaining", REMAINING),
        ("init_if_needed", INIT_IF_NEEDED),
        ("if_else", IF_ELSE),
        ("native_tags", NATIVE_TAGS),
        ("lamports", LAMPORTS),
        ("signer_reads", SIGNER_READS),
    ];
    let mut out: Vec<(&'static str, Vec<(&'static str, String)>)> = fixed
        .into_iter()
        .map(|(name, files)| {
            (
                name,
                files.iter().map(|(p, b)| (*p, (*b).to_string())).collect(),
            )
        })
        .collect();
    out.push(("deep_300", vec![("src/lib.rs", deep_nesting(300))]));
    out.push(("deep_20000", vec![("src/lib.rs", deep_nesting(20_000))]));
    out
}

#[cfg(feature = "experimental")]
fn borrowed<'a>(files: &'a [(&'static str, String)]) -> Vec<(&'a str, &'a str)> {
    files.iter().map(|(p, b)| (*p, b.as_str())).collect()
}

#[cfg(feature = "experimental")]
#[test]
fn every_adversarial_fixture_is_deterministic_and_carries_no_verdict() {
    for (name, files) in all_fixtures() {
        let m = map_tree(&borrowed(&files));
        assert!(m.text.starts_with("suspect map"), "{name}: {}", m.text);
        assert!(!m.json.is_empty(), "{name}");
    }
}

#[test]
fn account_loader_with_constraints_keeps_mut_and_has_one() {
    let m = map_tree(LOADER);
    let ix = instruction(&m, "constrained");
    let vault = account(ix, "vault");
    assert_eq!(vault["kind"], "AccountLoader<Vault>");
    assert_eq!(vault["writable"], true);
    let details = constraint_details(vault);
    assert!(details.iter().any(|d| d == "mut"), "{details:?}");
    assert!(
        details.iter().any(|d| d == "has_one = authority"),
        "{details:?}"
    );
    assert!(
        bound_accounts(vault).iter().any(|b| b == "authority"),
        "{vault}"
    );
    assert_eq!(account(ix, "authority")["signer"], true);
}

#[test]
fn account_loader_without_constraints_is_listed_and_does_not_crash() {
    let m = map_tree(LOADER);
    let ix = instruction(&m, "bare");
    assert_eq!(account_names(ix), ["vault", "authority"]);
    let vault = account(ix, "vault");
    assert_eq!(vault["kind"], "AccountLoader<Vault>");
    assert_eq!(ix["body_resolved"], true);
    assert_eq!(account(ix, "authority")["signer"], true);
}

#[test]
fn account_loader_type_alias_is_classified_as_account_loader() {
    let src = r#"
use anchor_lang::prelude::*;
pub type VaultLoader<'info> = AccountLoader<'info, Vault>;
#[program]
pub mod loader_alias {
    use super::*;
    pub fn touch(ctx: Context<Touch>) -> Result<()> {
        let mut v = ctx.accounts.vault.load_mut()?;
        v.amount = 1;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Touch<'info> {
    #[account(mut)]
    pub vault: VaultLoader<'info>,
    pub authority: Signer<'info>,
}
#[account(zero_copy)]
pub struct Vault { pub amount: u64 }
"#;
    let m = map_tree(&[("src/lib.rs", src)]);
    let vault = account(instruction(&m, "touch"), "vault");
    assert_eq!(vault["kind"], "AccountLoader<Vault>");
    assert_eq!(vault["writable"], true);
}

#[test]
fn glob_reexported_handler_is_resolved_with_its_helper_check() {
    let m = map_tree(GLOB);
    let ix = instruction(&m, "withdraw");
    assert_eq!(ix["body_resolved"], true, "{ix}");
    assert!(
        ix["handler"].as_str().unwrap().ends_with("withdraw_impl"),
        "handler resolved through the glob: {}",
        ix["handler"]
    );
    let vault = account(ix, "vault");
    assert!(guard_kinds(vault).iter().any(|k| k == "key-eq"), "{vault}");
    assert!(
        bound_accounts(vault).iter().any(|b| b == "authority"),
        "{vault}"
    );
}

#[test]
fn duplicate_unqualified_handler_names_are_unknown_not_silently_resolved() {
    let m = map_tree(DUPLICATE_UNQUALIFIED);
    let ix = instruction(&m, "withdraw");
    assert_eq!(account_names(ix), ["vault", "authority"]);
    let vault = account(ix, "vault");
    assert!(
        guard_kinds(vault).is_empty(),
        "an ambiguous callee must not lend its check to the instruction: {vault}"
    );
    assert!(
        !bound_accounts(vault).iter().any(|b| b == "authority"),
        "{vault}"
    );
    assert!(
        unknown_count(&m) >= 1 || ix["body_resolved"] == false,
        "the ambiguity must be reported as Unknown: {}",
        m.text
    );
}

#[test]
fn duplicate_handler_names_in_different_modules_resolve_by_module_path() {
    let m = map_tree(DUPLICATE_QUALIFIED);
    let checked = instruction(&m, "withdraw");
    let unchecked = instruction(&m, "drain");
    assert_eq!(checked["handler"], "a::withdraw");
    assert_eq!(unchecked["handler"], "b::withdraw");
    assert!(
        guard_kinds(account(checked, "vault"))
            .iter()
            .any(|k| k == "key-eq"),
        "{checked}"
    );
    assert!(
        guard_kinds(account(unchecked, "vault")).is_empty(),
        "b::withdraw has no key check, so none may be borrowed from a::withdraw: {unchecked}"
    );
    let d = &m.value["disagreements"].as_array().unwrap();
    assert!(
        d.iter().any(|x| x["missing_in"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["instruction"] == "drain")),
        "{d:?}"
    );
}

#[test]
fn remaining_accounts_and_dynamic_cpi_keep_declared_accounts_and_report_unknowns() {
    let m = map_tree(REMAINING);
    let ix = instruction(&m, "route");
    assert_eq!(account_names(ix), ["vault", "authority"]);
    assert_eq!(ix["body_resolved"], true);
    let sinks = ix["sinks"].as_array().unwrap();
    assert!(sinks.iter().any(|s| s == "invoke"), "{sinks:?}");
    assert!(
        unknown_count(&m) >= 1,
        "accounts reached through remaining_accounts are not declared, so the map must count an Unknown: {}",
        m.text
    );
}

#[test]
fn init_if_needed_keeps_its_constraint_payer_and_seed_binding() {
    let m = map_tree(INIT_IF_NEEDED);
    let ix = instruction(&m, "deposit");
    assert_eq!(account_names(ix), ["vault", "authority", "system_program"]);
    let vault = account(ix, "vault");
    let details = constraint_details(vault);
    assert!(details.iter().any(|d| d == "init_if_needed"), "{details:?}");
    assert!(
        details.iter().any(|d| d == "payer = authority"),
        "{details:?}"
    );
    assert!(
        details.iter().any(|d| d.starts_with("seeds = ")),
        "{details:?}"
    );
    assert!(
        bound_accounts(vault).iter().any(|b| b == "authority"),
        "{vault}"
    );
    assert_eq!(vault["writable"], true);
}

#[test]
fn direction_dependent_if_else_constraints_are_recorded_with_both_branches() {
    let m = map_tree(IF_ELSE);
    let ix = instruction(&m, "swap");
    assert_eq!(account_names(ix), ["vault", "user_a", "user_b"]);
    let details: Vec<String> = ix["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(constraint_details)
        .collect();
    let signer = details
        .iter()
        .find(|d| d.contains("is_signer"))
        .unwrap_or_else(|| panic!("direction-dependent signer constraint missing: {details:?}"));
    assert!(
        signer.contains("user_a") && signer.contains("user_b"),
        "{signer}"
    );
    let owner = details
        .iter()
        .find(|d| d.contains("owner_a"))
        .unwrap_or_else(|| panic!("direction-dependent owner constraint missing: {details:?}"));
    assert!(
        owner.contains("owner_b") && owner.contains("user_b"),
        "{owner}"
    );
}

#[cfg(feature = "experimental")]
#[test]
fn native_numeric_tag_dispatch_splits_instructions_and_reads_signer_and_lamports() {
    let m = map_tree(NATIVE_TAGS);
    assert_eq!(m.value["framework"], "native");
    let init = instruction(&m, "initialize");
    let withdraw = instruction(&m, "withdraw");
    assert_eq!(account_names(init), ["vault", "authority"]);
    assert_eq!(account_names(withdraw), ["vault", "to"]);
    assert_eq!(account(init, "authority")["signer"], true, "{init}");
    assert!(!has_no_signer(init), "{init}");
    assert_eq!(account(withdraw, "vault")["writable"], true, "{withdraw}");
    assert!(
        has_no_signer(withdraw),
        "withdraw moves lamports with try_borrow_mut_lamports and checks no signer: {withdraw}"
    );
}

#[test]
fn anchor_try_borrow_mut_lamports_without_signer_is_called_out() {
    let m = map_tree(LAMPORTS);
    assert!(has_no_signer(instruction(&m, "drain_try")));
}

#[test]
fn anchor_lamports_borrow_mut_does_not_crash_and_lists_accounts() {
    let m = map_tree(LAMPORTS);
    let ix = instruction(&m, "drain");
    assert_eq!(account_names(ix), ["vault", "to"]);
    assert_eq!(ix["body_resolved"], true);
}

#[test]
fn eng_gate_anchor_lamports_borrow_mut_without_signer_is_called_out() {
    let m = map_tree(LAMPORTS);
    let ix = instruction(&m, "drain");
    assert!(
        has_no_signer(ix),
        "**lamports.borrow_mut() moves lamports exactly as try_borrow_mut_lamports does: {ix}"
    );
}

#[test]
fn rejecting_is_signer_check_suppresses_the_no_signer_line() {
    let m = map_tree(SIGNER_READS);
    let ix = instruction(&m, "rejected");
    assert!(!has_no_signer(ix), "{ix}");
    assert!(
        guard_kinds(account(ix, "authority"))
            .iter()
            .any(|k| k == "signer"),
        "{ix}"
    );
}

#[test]
fn is_signer_only_logged_does_not_count_as_a_signer_check() {
    let m = map_tree(SIGNER_READS);
    assert!(has_no_signer(instruction(&m, "logged")));
}

#[test]
fn eng_gate_is_signer_read_in_a_non_rejecting_branch_is_not_a_signer_check() {
    let m = map_tree(SIGNER_READS);
    let ix = instruction(&m, "branch_no_reject");
    assert!(
        has_no_signer(ix),
        "reading is_signer in a branch that rejects nothing does not require a signature: {ix}"
    );
}

#[test]
fn eng_gate_require_is_signer_equals_false_is_not_a_signer_check() {
    let m = map_tree(SIGNER_READS);
    let ix = instruction(&m, "inverted");
    assert!(
        has_no_signer(ix),
        "require!(is_signer == false) requires the account NOT to sign: {ix}"
    );
}

#[test]
fn deep_nesting_beyond_the_parser_limit_is_reported_not_crashed_on() {
    for depth in [257usize, 300, 20_000] {
        let src = deep_nesting(depth);
        let m = map_tree(&[("src/lib.rs", src.as_str())]);
        assert!(
            unknown_count(&m) >= 1,
            "depth {depth}: the refused file must be counted as Unknown: {}",
            m.text
        );
        assert!(
            m.value["instructions"].as_array().unwrap().is_empty(),
            "depth {depth}: a file the parser refused must not yield instructions"
        );
    }
}

#[test]
fn nesting_at_the_parser_limit_is_still_mapped() {
    let src = deep_nesting(200);
    let m = map_tree(&[("src/lib.rs", src.as_str())]);
    assert_eq!(account_names(instruction(&m, "go")), ["vault"]);
}

#[test]
fn r7_require_keys_neq_preserves_inequality_polarity() {
    let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod swap_demo {
    use super::*;
    pub fn swap(ctx: Context<Swap>) -> Result<()> {
        require_keys_neq!(ctx.accounts.from_vault.key(), ctx.accounts.to_vault.key());
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Swap<'info> {
    #[account(mut)]
    pub from_vault: Account<'info, Vault>,
    #[account(mut)]
    pub to_vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub amount: u64 }
"#;
    let m = map_tree(&[("src/lib.rs", src)]);
    assert!(
        m.text.contains("from_vault.key() != to_vault.key()"),
        "expected key inequality in map text:\n{}",
        m.text
    );
    let ix = instruction(&m, "swap");
    let from = account(ix, "from_vault");
    assert!(
        guard_kinds(from).iter().any(|k| k == "key-neq"),
        "expected key-neq guard on from_vault: {from}"
    );
}

#[cfg(feature = "experimental")]
#[test]
fn r7_native_rejecting_err_arm_is_not_an_instruction() {
    let src = r#"
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint::ProgramResult,
    program_error::ProgramError,
    pubkey::Pubkey,
};
pub fn process_instruction(
    _program_id: &Pubkey,
    accounts: &[AccountInfo],
    data: &[u8],
) -> ProgramResult {
    let iter = &mut accounts.iter();
    let signer = next_account_info(iter)?;
    if !signer.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    match data.first().copied().ok_or(ProgramError::InvalidInstructionData) {
        Ok(0) => handle_zero(accounts),
        Err(_) => Err(ProgramError::InvalidInstructionData),
        _ => Err(ProgramError::InvalidInstructionData),
    }
}
fn handle_zero(accounts: &[AccountInfo]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let _signer = next_account_info(iter)?;
    let vault = next_account_info(iter)?;
    **vault.try_borrow_mut_lamports()? -= 1;
    Ok(())
}
"#;
    let m = map_tree(&[("src/lib.rs", src)]);
    let ixs = m.value["instructions"].as_array().unwrap();
    assert!(
        !ixs.iter().any(|i| i["name"] == "Err"),
        "rejecting Err(_) arm must not be emitted as an instruction: {ixs:?}"
    );
    let h = instruction(&m, "Ok");
    assert_eq!(
        account(h, "_signer")["signer"],
        true,
        "entrypoint pre-dispatch is_signer must propagate to dispatched handler: {h}"
    );
    assert!(
        !m.text.contains("no signer:"),
        "pre-dispatch signer must suppress no signer line:\n{}",
        m.text
    );
}

#[test]
fn r7_primitive_usize_from_is_not_an_unresolved_crate_call() {
    let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod prim_demo {
    use super::*;
    pub fn calc(ctx: Context<Calc>, idx: u8) -> Result<()> {
        let i = usize::from(idx);
        ctx.accounts.state.count = u64::from(idx) + (i as u64);
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Calc<'info> {
    #[account(mut)]
    pub state: Account<'info, State>,
    pub authority: Signer<'info>,
}
#[account]
pub struct State { pub count: u64 }
"#;
    let m = map_tree(&[("src/lib.rs", src)]);
    assert_eq!(
        unknown_count(&m),
        0,
        "primitive From::from must not create IR Unknowns:\n{}",
        m.text
    );
}

#[test]
fn r7_map_sarif_is_valid_deterministic_and_note_only() {
    let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod sarif_demo {
    use super::*;
    pub fn drain(ctx: Context<Drain>) -> Result<()> {
        **ctx.accounts.vault.to_account_info().lamports.borrow_mut() -= 1;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Drain<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
}
#[account]
pub struct Vault { pub amount: u64 }
"#;
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), src).unwrap();
    let run = || {
        let out = Command::new(env!("CARGO_BIN_EXE_suspect"))
            .args(["map", "--sarif"])
            .arg(dir.path())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "sarif failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let s1 = run();
    let s2 = run();
    assert_eq!(s1, s2, "SARIF output must be byte-identical");
    let v: Value = serde_json::from_str(&s1).unwrap();
    assert_eq!(v["version"], "2.1.0");
    let results = v["runs"][0]["results"].as_array().unwrap();
    assert!(
        !results.is_empty(),
        "expected at least one SARIF note result"
    );
    for r in results {
        assert_eq!(
            r["level"], "note",
            "every map SARIF result must be level note: {r}"
        );
    }
}
