mod support;
use support::{
    VAULT_AND_AUTHORITY, account, accounts, anchor, anchor_go, bound_to, guard_lines, map_of,
};
use suspect::scan::{FrameworkChoice, load_program};

const HAS_ONE: &str = "#[account(mut, has_one = authority)] pub vault: Account<'info, Vault>, pub authority: Signer<'info>,";

const WRITERS_A_AND_B: &str = "
pub fn a(ctx: Context<A>) -> Result<()> { ctx.accounts.vault.total = 1; Ok(()) }
pub fn b(ctx: Context<B>) -> Result<()> { ctx.accounts.vault.total = 2; Ok(()) }";

#[test]
fn a_state_field_with_the_name_of_an_account_is_not_that_account() {
    let m = map_of(&anchor_go(
        "require_keys_eq!(ctx.accounts.vault.admin, ctx.accounts.current.key());",
        "#[account(mut)] pub vault: Account<'info, Vault>, pub current: Signer<'info>, pub admin: UncheckedAccount<'info>,",
    ));
    assert_eq!(guard_lines(&m, "go", "admin"), Vec::<String>::new());
    assert_eq!(account(&m, "go", "admin")["unbound"], true);
    assert_eq!(bound_to(&m, "go", "vault"), ["current via field equality"]);
}

#[test]
fn an_account_compared_with_a_constant_is_not_unbound() {
    let fields = format!(
        "{VAULT_AND_AUTHORITY} pub other: UncheckedAccount<'info>, pub free: UncheckedAccount<'info>,"
    );
    let m = map_of(&anchor_go(
        "require_keys_eq!(ctx.accounts.other.key(), crate::ID);",
        &fields,
    ));
    assert_eq!(account(&m, "go", "other")["unbound"], false);
    assert_eq!(account(&m, "go", "free")["unbound"], true);
    let differs = map_of(&anchor_go(
        "require_keys_neq!(ctx.accounts.other.key(), crate::ID);",
        &fields,
    ));
    assert_eq!(account(&differs, "go", "other")["unbound"], true);
}

#[test]
fn a_writer_with_two_accounts_of_the_type_is_named_once_for_each_account() {
    let m = map_of(&anchor(
        WRITERS_A_AND_B,
        &(accounts("A", HAS_ONE)
            + &accounts(
                "B",
                "#[account(mut)] pub vault: Account<'info, Vault>, #[account(mut)] pub other: Account<'info, Vault>, pub authority: Signer<'info>,",
            )),
    ));
    let missing: Vec<&str> = m["disagreements"][0]["missing_in"]
        .as_array()
        .unwrap()
        .iter()
        .map(|at| at["account"].as_str().unwrap())
        .collect();
    assert_eq!(missing, ["vault", "other"]);
}

#[test]
fn two_programs_with_one_type_name_do_not_disagree_with_each_other() {
    let dir = tempfile::tempdir().unwrap();
    for (program, fields) in [("one", HAS_ONE), ("two", VAULT_AND_AUTHORITY)] {
        let src = dir.path().join("programs").join(program).join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(
            src.join("lib.rs"),
            anchor(
                &format!("pub fn go_{program}(ctx: Context<Go>) -> Result<()> {{ ctx.accounts.vault.total = 1; Ok(()) }}"),
                &accounts("Go", fields),
            ),
        )
        .unwrap();
    }
    let (program, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    let map = suspect::map::build(&program);
    assert_eq!(map.instructions.len(), 2);
    assert!(map.disagreements.is_empty());
}

#[test]
fn an_instruction_with_no_listed_accounts_lists_none() {
    let m = map_of(&anchor(
        "pub fn go(ctx: Context<Go>) -> Result<()> { Ok(()) }",
        "#[derive(Accounts)] pub struct Go {}",
    ));
    assert_eq!(m["summary"]["accounts"], 0);
    assert_eq!(m["instructions"][0]["accounts"], serde_json::json!([]));
}

#[test]
fn a_macro_that_is_not_expanded_is_listed_with_its_instruction() {
    let m = map_of(&anchor_go("check!(ctx);", VAULT_AND_AUTHORITY));
    let gaps = m["instructions"][0]["unresolved"].to_string();
    assert!(gaps.contains("macro `check!` is not expanded"), "{gaps}");
    assert_eq!(m["summary"]["unresolved"], 1);
    assert_eq!(account(&m, "go", "vault")["status"], "unknown");
}
