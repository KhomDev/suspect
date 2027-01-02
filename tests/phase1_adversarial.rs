use suspect::map::{self, AccountStatus};
use suspect::scan::{FrameworkChoice, load_program};

const HEADER: &str = r#"use anchor_lang::prelude::*;
declare_id!("11111111111111111111111111111111");
#[account] pub struct Vault { pub authority: Pubkey }
#[error_code] pub enum E { Bad }
"#;

const STD_ACCOUNTS: &str = r#"#[derive(Accounts)] pub struct P<'info> {
    #[account(mut)] pub vault: Account<'info, Vault>,
    #[account(mut)] pub authority: Signer<'info>,
}"#;

fn map_case(body: &str, extra: &str, accounts: &str) -> map::Map {
    let src = format!(
        "{HEADER}{extra}
#[program]
pub mod m {{
    use super::*;
    pub fn withdraw(ctx: Context<P>, claimed: Pubkey, flag: bool, mode: u8, n: u64) -> Result<()> {{
        {body}
        **ctx.accounts.vault.to_account_info().try_borrow_mut_lamports()? -= 1;
        Ok(())
    }}
}}
{accounts}
"
    );
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), src).unwrap();
    let (prog, _) = load_program(dir.path(), FrameworkChoice::Anchor).unwrap();
    map::build(&prog)
}

fn account_status(m: &map::Map, name: &str) -> AccountStatus {
    m.instructions[0]
        .accounts
        .iter()
        .find(|a| a.name == name)
        .unwrap_or_else(|| panic!("account {name} not found"))
        .status
}

#[test]
fn adversarial_cases_never_produce_false_bound_or_false_always() {
    let not_bound_cases: &[(&str, &str, &str, &str)] = &[
        (
            "self_compare",
            "require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.vault.authority);",
            "",
            STD_ACCOUNTS,
        ),
        (
            "suffix_slice",
            "require!(ctx.accounts.vault.authority.to_bytes()[16..] == ctx.accounts.authority.key().to_bytes()[16..], E::Bad);",
            "",
            STD_ACCOUNTS,
        ),
        (
            "slice_0_31",
            "require!(ctx.accounts.vault.authority.to_bytes()[0..31] == ctx.accounts.authority.key().to_bytes()[0..31], E::Bad);",
            "",
            STD_ACCOUNTS,
        ),
        (
            "slice_1_32",
            "require!(ctx.accounts.vault.authority.to_bytes()[1..32] == ctx.accounts.authority.key().to_bytes()[1..32], E::Bad);",
            "",
            STD_ACCOUNTS,
        ),
        (
            "inequality",
            "require!(ctx.accounts.vault.authority != ctx.accounts.authority.key(), E::Bad);",
            "",
            STD_ACCOUNTS,
        ),
        (
            "early_return_ok",
            "if flag { return Ok(()); } require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key());",
            "",
            STD_ACCOUNTS,
        ),
        (
            "match_early_ok",
            "match mode { 0 => return Ok(()), _ => {} } require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key());",
            "",
            STD_ACCOUNTS,
        ),
        (
            "if_false_dead_branch",
            "if false { require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key()); }",
            "",
            STD_ACCOUNTS,
        ),
        (
            "dropped_helper_result",
            "let _ = check_auth(&ctx.accounts.vault, &ctx.accounts.authority);",
            "fn check_auth(v: &Account<Vault>, a: &Signer) -> Result<()> { require_keys_eq!(v.authority, a.key()); Ok(()) }",
            STD_ACCOUNTS,
        ),
        (
            "swallowed_ok",
            "let _ = check_auth(&ctx.accounts.vault, &ctx.accounts.authority).ok();",
            "fn check_auth(v: &Account<Vault>, a: &Signer) -> Result<()> { require_keys_eq!(v.authority, a.key()); Ok(()) }",
            STD_ACCOUNTS,
        ),
        (
            "generic_noop",
            "verify(ctx.accounts.vault.authority, ctx.accounts.authority.key())?;",
            "fn verify<T>(_a: T, _b: T) -> Result<()> { Ok(()) }",
            STD_ACCOUNTS,
        ),
        (
            "shadowed_local_vault",
            "let vault = FakeVault { authority: ctx.accounts.authority.key() }; require_keys_eq!(vault.authority, ctx.accounts.authority.key());",
            "struct FakeVault { authority: Pubkey }",
            STD_ACCOUNTS,
        ),
        (
            "reassigned_local",
            "let mut k = ctx.accounts.authority.key(); k = ctx.accounts.vault.authority; require_keys_eq!(ctx.accounts.vault.authority, k);",
            "",
            STD_ACCOUNTS,
        ),
        (
            "inverted_if_err",
            "if ctx.accounts.vault.authority == ctx.accounts.authority.key() { return err!(E::Bad); }",
            "",
            STD_ACCOUNTS,
        ),
        (
            "attr_or_true",
            "",
            "",
            "#[derive(Accounts)] pub struct P<'info> { #[account(mut, constraint = vault.authority == authority.key() || true)] pub vault: Account<'info, Vault>, #[account(mut)] pub authority: Signer<'info>, }",
        ),
        (
            "uncalled_closure",
            "let f = || -> Result<()> { require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key()); Ok(()) }; let _ = f;",
            "",
            STD_ACCOUNTS,
        ),
        (
            "dropped_closure_result",
            "let f = || -> Result<()> { require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key()); Ok(()) }; let _ = f();",
            "",
            STD_ACCOUNTS,
        ),
        (
            "loop_may_not_run",
            "for _ in 0..n { require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key()); }",
            "",
            STD_ACCOUNTS,
        ),
        (
            "option_if_let",
            "if let Some(a) = &ctx.accounts.authority { require_keys_eq!(ctx.accounts.vault.authority, a.key()); }",
            "",
            "#[derive(Accounts)] pub struct P<'info> { #[account(mut)] pub vault: Account<'info, Vault>, pub authority: Option<Signer<'info>>, }",
        ),
        (
            "account_loader_partial_slice",
            "let v = ctx.accounts.vault.load()?; require!(v.authority.to_bytes()[..4] == ctx.accounts.authority.key().to_bytes()[..4], E::Bad);",
            "",
            "#[derive(Accounts)] pub struct P<'info> { #[account(mut)] pub vault: AccountLoader<'info, Vault>, #[account(mut)] pub authority: Signer<'info>, }",
        ),
        (
            "cpi_unknown_program",
            "other_program::cpi::do_thing(CpiContext::new(ctx.accounts.other.to_account_info(), other_program::cpi::accounts::DoThing { vault: ctx.accounts.vault.to_account_info() }))?;",
            "",
            "#[derive(Accounts)] pub struct P<'info> { #[account(mut)] pub vault: Account<'info, Vault>, #[account(mut)] pub authority: Signer<'info>, pub other: UncheckedAccount<'info>, }",
        ),
    ];

    for (name, body, extra, accounts) in not_bound_cases {
        let m = map_case(body, extra, accounts);
        let status = account_status(&m, "vault");
        assert_ne!(
            status,
            AccountStatus::Bound,
            "case {name} falsely marked vault as Bound"
        );
    }

    let bound_twins: &[(&str, &str, &str, &str)] = &[
        (
            "called_closure",
            "(|| -> Result<()> { require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key()); Ok(()) })()?;",
            "",
            STD_ACCOUNTS,
        ),
        (
            "option_ok_or",
            "let a = ctx.accounts.authority.as_ref().ok_or(E::Bad)?; require_keys_eq!(ctx.accounts.vault.authority, a.key());",
            "",
            "#[derive(Accounts)] pub struct P<'info> { #[account(mut)] pub vault: Account<'info, Vault>, pub authority: Option<Signer<'info>>, }",
        ),
        (
            "account_loader_full_key",
            "let v = ctx.accounts.vault.load()?; require_keys_eq!(v.authority, ctx.accounts.authority.key());",
            "",
            "#[derive(Accounts)] pub struct P<'info> { #[account(mut)] pub vault: AccountLoader<'info, Vault>, #[account(mut)] pub authority: Signer<'info>, }",
        ),
    ];

    for (name, body, extra, accounts) in bound_twins {
        let m = map_case(body, extra, accounts);
        let status = account_status(&m, "vault");
        assert_eq!(
            status,
            AccountStatus::Bound,
            "twin case {name} should keep vault Bound"
        );
    }
}

#[test]
fn phase1_mutant_killers() {
    // kills turbofish_preserves_key -> false
    let m = map_case(
        "require!(ctx.accounts.vault.authority.to_bytes().try_into::<[u8; 32]>().unwrap() == ctx.accounts.authority.key().to_bytes().try_into::<[u8; 32]>().unwrap(), E::Bad);",
        "",
        STD_ACCOUNTS,
    );
    assert_eq!(account_status(&m, "vault"), AccountStatus::Bound);

    // kills preserves_key_type || -> && across _, &[u8], [u8; 32], Vec<u8>
    for ty in ["_", "&[u8]", "[u8; 32]", "Vec<u8>"] {
        let m = map_case(
            &format!(
                "let a: {ty} = ctx.accounts.vault.authority.to_bytes().into(); let b: {ty} = ctx.accounts.authority.key().to_bytes().into(); require!(a == b, E::Bad);"
            ),
            "",
            STD_ACCOUNTS,
        );
        assert_eq!(
            account_status(&m, "vault"),
            AccountStatus::Bound,
            "type {ty} should preserve key"
        );
    }

    // kills is_u8_array_of_len & is_32_byte_value mutants
    let arr_accounts = "#[derive(Accounts)] pub struct P<'info> { #[account(mut)] pub vault: Account<'info, ArrVault>, #[account(mut)] pub authority: Signer<'info>, }";
    let arr_extra = "#[account] pub struct ArrVault { pub raw32: [u8; 32], pub raw64: [u8; 64], pub count: u64 }";
    let m32 = map_case(
        "require!(ctx.accounts.vault.raw32[..32] == ctx.accounts.authority.key().to_bytes()[..32], E::Bad);",
        arr_extra,
        arr_accounts,
    );
    assert_eq!(account_status(&m32, "vault"), AccountStatus::Bound);
    let m64 = map_case(
        "require!(ctx.accounts.vault.raw64[..32] == ctx.accounts.authority.key().to_bytes()[..32], E::Bad);",
        arr_extra,
        arr_accounts,
    );
    assert_ne!(account_status(&m64, "vault"), AccountStatus::Bound);
    let mu64 = map_case(
        "require!(ctx.accounts.vault.count[..32] == ctx.accounts.authority.key().to_bytes()[..32], E::Bad);",
        arr_extra,
        arr_accounts,
    );
    assert_ne!(account_status(&mu64, "vault"), AccountStatus::Bound);

    // kills views_the_same_data -> true (unknown free function on raw bytes must emit unresolved)
    let m_view = map_case(
        "let d = ctx.accounts.vault.to_account_info().try_borrow_data()?; let _ = unknown_raw_fn(&d);",
        "",
        STD_ACCOUNTS,
    );
    assert!(
        m_view.instructions[0]
            .unresolved
            .iter()
            .any(|u| u.reason.contains("unknown_raw_fn")),
        "expected unknown_raw_fn in unresolved: {:?}",
        m_view.instructions[0].unresolved
    );

    // kills extract_cfg_attr_lists < -> > (3-part cfg_attr) and single-part cfg_attr
    let cfg3_accounts = r#"#[derive(Accounts)] pub struct P<'info> { #[cfg_attr(feature = "strict", doc = "x", account(mut, has_one = authority))] #[cfg_attr(feature = "empty")] pub vault: Account<'info, Vault>, #[account(mut)] pub authority: Signer<'info>, }"#;
    let m_cfg3 = map_case("", "", cfg3_accounts);
    assert_eq!(account_status(&m_cfg3, "vault"), AccountStatus::Sometimes);

    // kills is_check_macro_name -> true (non-check import must not shadow msg!)
    let m_msg = map_case(
        r#"msg!("ok"); require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key());"#,
        "use other_crate::msg;",
        STD_ACCOUNTS,
    );
    assert!(
        !m_msg.instructions[0]
            .unresolved
            .iter()
            .any(|u| u.reason.contains("msg!")),
        "msg! should not be shadowed: {:?}",
        m_msg.instructions[0].unresolved
    );

    // kills collect_block_macros -> () (macro_rules! inside function body)
    let m_blk = map_case(
        "macro_rules! require { ($c:expr, $e:expr) => { if !$c { msg!('w'); } }; } require!(ctx.accounts.vault.authority == ctx.accounts.authority.key(), E::Bad);",
        "",
        STD_ACCOUNTS,
    );
    assert_ne!(account_status(&m_blk, "vault"), AccountStatus::Bound);
}
