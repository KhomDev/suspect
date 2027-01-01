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

fn not_read(files: &[(&str, &str)]) -> Vec<String> {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(path, source)| (path.to_string(), source.to_string()))
        .collect();
    let program = suspect::frontend::anchor::parse_files(&files, None);
    suspect::map::build(&program).not_read
}

#[test]
fn a_module_whose_file_is_not_there_is_listed() {
    let lib = "mod missing;\n#[cfg(test)] mod checks;\n#[path = \"b.rs\"] mod moved;\nmod a { mod inner; }";
    let missing = "the file of module `missing` was not found [src/lib.rs:1]";
    let inner = "the file of module `inner` was not found [src/lib.rs:4]";
    assert_eq!(not_read(&[("src/lib.rs", lib)]), [missing, inner]);
    let inner_file = ("src/a/inner.rs", "");
    assert_eq!(not_read(&[("src/lib.rs", lib), inner_file]), [missing]);
    for file in [
        "src/missing.rs",
        "src/missing/mod.rs",
        "src\\missing.rs",
        "src/lib/missing.rs",
    ] {
        assert_eq!(
            not_read(&[("src/lib.rs", lib), inner_file, (file, "")]),
            Vec::<String>::new()
        );
    }
    assert_eq!(
        not_read(&[("src/lib.rs", lib), inner_file, ("other/missing.rs", "")]),
        [missing]
    );
    assert_eq!(
        not_read(&[("lib.rs", "mod x;"), ("x.rs", "mod y;"), ("x/y.rs", "")]),
        Vec::<String>::new()
    );
    assert_eq!(
        not_read(&[("src/lib.rs", "#[cfg(feature = \"more\")] mod missing;")]),
        [missing]
    );
    assert_eq!(
        not_read(&[("lib.rs", "mod x;")]),
        ["the file of module `x` was not found [lib.rs:1]"]
    );
}

#[test]
fn an_instruction_whose_accounts_were_not_found_is_not_said_to_need_no_signer() {
    let lib = |rest: &str| {
        format!(
            "use anchor_lang::prelude::*; #[program] pub mod p {{ use super::*;
             pub fn go(ctx: Context<Go>) -> Result<()> {{
                 **ctx.accounts.vault.to_account_info().try_borrow_mut_lamports()? -= 1; Ok(()) }} }}
             {rest}"
        )
    };
    let m = map_of(&lib(""));
    assert!(m["instructions"][0]["no_signer"].is_null(), "{m}");
    assert!(
        m["not_read"][0]
            .as_str()
            .unwrap()
            .contains("unknown Accounts struct Go")
    );
    for accounts in [
        "#[derive(Accounts)] pub struct Go<'info> { #[account(mut)] pub vault: UncheckedAccount<'info> }",
        "#[derive(Accounts)] pub struct Go {}",
    ] {
        let m = map_of(&lib(accounts));
        assert!(m["instructions"][0]["no_signer"].is_object(), "{m}");
    }
}

#[test]
fn a_file_that_cannot_be_parsed_is_listed_once_with_its_name() {
    let listed = not_read(&[("src/lib.rs", "fn (")]);
    assert_eq!(listed.len(), 1);
    assert!(
        listed[0].starts_with("src/lib.rs: parse error"),
        "{listed:?}"
    );
    assert_eq!(listed[0].matches("src/lib.rs").count(), 1, "{listed:?}");
}

#[test]
fn a_macro_that_may_declare_a_program_is_listed() {
    let listed = |source: &str| !not_read(&[("src/lib.rs", source)]).is_empty();
    assert_eq!(
        not_read(&[("src/lib.rs", "#[program] mod p { make! { a } }")]),
        ["macro `make!` is not expanded; it may declare instructions or accounts [src/lib.rs:1]"]
    );
    assert!(listed("#[program] mod p { mod q { make! { a } } }"));
    assert!(listed("make! { #[program] mod p {} }"));
    assert!(listed("make! { #[derive(Accounts)] struct Go {} }"));
    assert!(listed("make! { fn go(ctx: Context<Go>) {} }"));
    assert!(!listed("mod p { make! { a } }"));
    assert!(!listed(
        "declare_id!(\"11111111111111111111111111111111\");"
    ));
    assert!(!listed(
        "#[program] mod p { declare_id!(\"11111111111111111111111111111111\"); }"
    ));
    assert!(!listed(
        "macro_rules! make { () => { #[program] mod p {} } }"
    ));
}

#[test]
fn an_account_tied_only_by_a_transfer_under_a_condition_is_checked_sometimes() {
    let transfer = "token::transfer(CpiContext::new(ctx.accounts.program.to_account_info(), Transfer { from: ctx.accounts.from.to_account_info(), to: ctx.accounts.to.to_account_info(), authority: ctx.accounts.owner.to_account_info() }), 1)?;";
    let fields = "#[account(mut)] pub from: Account<'info, TokenAccount>, #[account(mut)] pub to: UncheckedAccount<'info>, pub owner: Signer<'info>, pub program: Program<'info, Token>,";
    for (body, status) in [
        (transfer.to_string(), "bound"),
        (format!("if n != 0 {{ {transfer} }}"), "sometimes"),
    ] {
        let m = map_of(&anchor_go(&body, fields));
        assert_eq!(account(&m, "go", "to")["status"], status, "{body}");
    }
}

fn compared(map: &serde_json::Value, account_name: &str) -> Vec<String> {
    account(map, "go", account_name)["compared"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|test| test["detail"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_test_that_picks_a_branch_is_listed_with_the_accounts_whose_key_it_reads() {
    let m = map_of(&anchor_go(
        "if ctx.accounts.vault.key() < ctx.accounts.other.key() { msg!(\"a\"); }",
        "pub vault: Account<'info, Vault>, pub other: Account<'info, Vault>, pub third: Account<'info, Vault>,",
    ));
    for one_of_the_two in ["vault", "other"] {
        let tests = compared(&m, one_of_the_two);
        assert!(
            tests.contains(&"vault.key() < other.key()".to_string()),
            "{tests:?}"
        );
    }
    assert_eq!(compared(&m, "third"), Vec::<String>::new());
}

#[test]
fn a_test_on_a_raw_account_is_not_listed_with_a_typed_account_it_only_reads() {
    let m = map_of(&anchor_go(
        "if ctx.accounts.raw.lamports() > ctx.accounts.vault.total { msg!(\"a\"); }",
        "pub vault: Account<'info, Vault>, pub raw: UncheckedAccount<'info>,",
    ));
    assert!(!compared(&m, "raw").is_empty());
    assert_eq!(compared(&m, "vault"), Vec::<String>::new());
}

#[test]
fn two_facts_of_one_account_are_no_relation_that_another_writer_leaves_out() {
    for one_account in [
        "require_keys_eq!(ctx.accounts.vault.admin, ctx.accounts.vault.key());",
        "require_keys_eq!(ctx.accounts.vault.admin, ctx.accounts.vault.authority);",
    ] {
        let writers = WRITERS_A_AND_B.replacen(
            "ctx.accounts.vault",
            &format!("{one_account} ctx.accounts.vault"),
            1,
        );
        let one_vault = "#[account(mut)] pub vault: Account<'info, Vault>,";
        let m = map_of(&anchor(
            &writers,
            &(accounts("A", one_vault)
                + &accounts(
                    "B",
                    &format!("{one_vault} pub admin: Signer<'info>, pub authority: Signer<'info>,"),
                )),
        ));
        assert!(!guard_lines(&m, "a", "vault").is_empty(), "{one_account}");
        assert_eq!(m["disagreements"].as_array().unwrap().len(), 0, "{m}");
    }
}

#[test]
fn an_alternative_that_compares_an_account_with_itself_is_not_the_relation_of_the_others() {
    for (relation, with_itself) in [
        (
            "ctx.accounts.vault.admin == ctx.accounts.other.key()",
            "ctx.accounts.vault.admin == ctx.accounts.vault.key()",
        ),
        (
            "ctx.accounts.vault.admin == ctx.accounts.other.authority",
            "ctx.accounts.vault.admin == ctx.accounts.vault.authority",
        ),
    ] {
        let writers = format!(
            "pub fn a(ctx: Context<A>) -> Result<()> {{ require!({relation}, E); ctx.accounts.vault.total = 1; Ok(()) }}
             pub fn b(ctx: Context<B>, n: u64) -> Result<()> {{ require!({with_itself} || n == 1, E); ctx.accounts.vault.total = 2; Ok(()) }}"
        );
        let both =
            "#[account(mut)] pub vault: Account<'info, Vault>, pub other: Account<'info, Vault>,";
        let m = map_of(&anchor(
            &writers,
            &(accounts("A", both) + &accounts("B", both)),
        ));
        let found = m["disagreements"].as_array().unwrap();
        assert_eq!(found.len(), 1, "{m}");
        assert_eq!(found[0]["missing_in"][0]["instruction"], "b", "{relation}");
        assert_eq!(found[0]["sometimes_in"].as_array().map_or(0, Vec::len), 0);
    }
}

#[test]
fn an_optional_signer_keeps_the_condition_that_its_constraint_states() {
    let helpers = "
pub fn may(who: &UncheckedAccount, total: u64) -> Result<bool> { if total == 1 { require!(who.is_signer, E); } Ok(true) }
pub fn must(who: &UncheckedAccount) -> Result<bool> { require!(who.is_signer, E); Ok(true) }";
    let go = "pub fn go(ctx: Context<Go>) -> Result<()> { Ok(()) }";
    let condition_of = |constraint: &str| {
        let fields = format!(
            "pub vault: Account<'info, Vault>, #[account(constraint = {constraint})] pub who: Option<UncheckedAccount<'info>>,"
        );
        let m = map_of(&anchor(
            go,
            &format!("{helpers}{}", accounts("Go", &fields)),
        ));
        let signer = &m["instructions"][0]["signers"][0];
        assert_eq!(signer["account"], "who", "{m}");
        signer["enforcement"]["condition"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(condition_of("may(&who, vault.total)?"), "vault.total == 1");
    assert_eq!(
        condition_of("must(&who)?"),
        "the optional account `who` is given"
    );
}
