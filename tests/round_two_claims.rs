mod support;

use serde_json::Value;
use support::{account, accounts, anchor, anchor_go, map_of, summary_of};

const TWO_ACCOUNTS: &str = "pub vault: Account<'info, Vault>, pub who: UncheckedAccount<'info>,";

fn reason_about(name: &str, source: &str) -> String {
    let map = map_of(source);
    let reasons: Vec<String> = map["instructions"][0]["unresolved"]
        .as_array()
        .unwrap()
        .iter()
        .map(|gap| gap["reason"].as_str().unwrap().to_string())
        .collect();
    reasons
        .iter()
        .find(|reason| reason.contains(name))
        .unwrap_or_else(|| panic!("no reason names {name}: {reasons:?}"))
        .clone()
}

fn go_calls(call: &str, items: &str) -> String {
    anchor_go(call, TWO_ACCOUNTS) + items
}

#[test]
fn a_method_whose_body_is_in_the_files_is_not_said_to_be_missing() {
    let trait_with_two_bodies = "
        pub trait Rewards { fn earned(&self, who: &Pubkey) -> u64; }
        pub struct One; pub struct Two;
        impl Rewards for One { fn earned(&self, who: &Pubkey) -> u64 { 1 } }
        impl Rewards for Two { fn earned(&self, who: &Pubkey) -> u64 { 2 } }
        pub fn pick(n: u64) -> Box<dyn Rewards> { if n == 0 { Box::new(One) } else { Box::new(Two) } }";
    let reason = reason_about(
        "earned",
        &go_calls(
            "pick(ctx.accounts.vault.total).earned(&ctx.accounts.who.key());",
            trait_with_two_bodies,
        ),
    );
    assert_eq!(
        reason,
        "the files read hold 2 bodies named `earned`, and which one runs here is not known"
    );
}

#[test]
fn a_body_in_a_trait_or_a_macro_counts_as_in_the_files() {
    let default_body = "pub trait Rewards { fn earned(&self, who: &Pubkey) -> u64 { 1 } }";
    let in_a_macro = "macro_rules! rewards { ($t:ty) => { impl $t { pub fn earned(&self, who: &Pubkey) -> u64 { 1 } } } }";
    for items in [default_body, in_a_macro] {
        let reason = reason_about(
            "earned",
            &go_calls("external::pick().earned(&ctx.accounts.who.key());", items),
        );
        assert_eq!(
            reason,
            "the files read hold a body named `earned`, but not proof that it is the one that runs here"
        );
    }
}

#[test]
fn a_method_without_any_body_in_the_files_is_said_to_have_none() {
    let only_declared = "pub trait Rewards { fn earned(&self, who: &Pubkey) -> u64; }";
    let reason = reason_about(
        "earned",
        &go_calls(
            "external::pick().earned(&ctx.accounts.who.key());",
            only_declared,
        ),
    );
    assert_eq!(reason, "the files read hold no body of method `earned`");
    let function = reason_about(
        "verify",
        &go_calls("external::verify(&ctx.accounts.who.key())?;", ""),
    );
    assert_eq!(
        function,
        "the files read hold no body of `external::verify`"
    );
}

const SHORTCUT: &str =
    "if external::delegate_of(&ctx.accounts.vault.to_account_info())?.key == ctx.accounts.who.key() { return Ok(()); }
     require!(ctx.accounts.vault.total > 0, ErrorCode::Bad);";

#[test]
fn an_account_that_opens_a_shortcut_is_not_listed_as_never_compared() {
    let fields = "pub vault: Account<'info, Vault>, pub who: UncheckedAccount<'info>, pub other: UncheckedAccount<'info>,";
    let source = anchor_go(SHORTCUT, fields);
    let map = map_of(&source);
    let who = account(&map, "go", "who");
    assert_eq!(who["unbound"], true, "{who}");
    let compared = who["compared"].as_array().unwrap();
    assert_eq!(compared.len(), 1, "{who}");
    assert!(
        compared[0]["detail"]
            .as_str()
            .unwrap()
            .contains("who.key()"),
        "{who}"
    );

    let summary = summary_of(&source);
    let lines_under = |title: &str| -> String {
        summary
            .lines()
            .skip_while(|line| !line.starts_with(title))
            .skip(1)
            .take_while(|line| line.starts_with(' '))
            .collect()
    };
    let compared_only = lines_under("tested only to pick a branch");
    assert!(compared_only.contains("go: who "), "{summary}");
    assert!(!compared_only.contains("other"), "{summary}");
    let never = lines_under("no check found for these accounts");
    assert!(
        never.contains("other") && !never.contains("who"),
        "{summary}"
    );
}

fn places(map: &Value, relation: &str, list: &str) -> Vec<String> {
    map["disagreements"]
        .as_array()
        .unwrap()
        .iter()
        .chain(map["minority_relations"].as_array().unwrap())
        .filter(|d| d["relation"] == relation)
        .flat_map(|d| d[list].as_array().unwrap().clone())
        .map(|site| site["instruction"].as_str().unwrap().to_string())
        .collect()
}

fn owner_rule(claim_attributes: &str, claim_check: &str) -> Value {
    map_of(&anchor(
        &format!(
            "pub fn approve(ctx: Context<ByArgument>, owner: Pubkey) -> Result<()> {{
                 require!(ctx.accounts.vault.owner == owner, ErrorCode::Bad); ctx.accounts.vault.total = 1; Ok(()) }}
             pub fn reject(ctx: Context<ByArgument>, owner: Pubkey) -> Result<()> {{
                 require!(ctx.accounts.vault.owner == owner, ErrorCode::Bad); ctx.accounts.vault.total = 2; Ok(()) }}
             pub fn claim(ctx: Context<Claim>, owner: Pubkey) -> Result<()> {{
                 require!({claim_check}, ErrorCode::Bad); ctx.accounts.vault.total = 3; Ok(()) }}"
        ),
        &(accounts(
            "ByArgument",
            "#[account(mut)] pub vault: Account<'info, Vault>, pub admin: Signer<'info>,",
        ) + &accounts(
            "Claim",
            &format!("#[account(mut{claim_attributes})] pub vault: Account<'info, Vault>, pub owner: UncheckedAccount<'info>, pub user: Signer<'info>,"),
        )),
    ))
}

#[test]
fn a_choice_between_other_relations_is_not_a_partial_check_of_this_one() {
    let user_is_one_of_two = "ctx.accounts.vault.owner == ctx.accounts.user.key() || ctx.accounts.vault.admin == ctx.accounts.user.key()";
    let tied_by_has_one = owner_rule(", has_one = owner", user_is_one_of_two);
    for list in ["missing_in", "sometimes_in"] {
        assert!(
            places(&tied_by_has_one, "owner == owner", list).is_empty(),
            "{list}: {}",
            tied_by_has_one["disagreements"]
        );
    }
    let not_tied = owner_rule("", user_is_one_of_two);
    assert!(places(&not_tied, "owner == owner", "sometimes_in").is_empty());
    assert_eq!(places(&not_tied, "owner == owner", "missing_in"), ["claim"]);

    let argument_is_one_of_two = owner_rule(
        "",
        "ctx.accounts.vault.owner == owner || ctx.accounts.vault.admin == ctx.accounts.user.key()",
    );
    assert_eq!(
        places(&argument_is_one_of_two, "owner == owner", "sometimes_in"),
        ["claim"]
    );
}

#[test]
fn a_shortcut_is_only_a_branch_whichever_way_round_it_is_written() {
    for test in [
        "ctx.accounts.vault.admin == ctx.accounts.who.key()",
        "ctx.accounts.vault.admin != ctx.accounts.who.key()",
        "external::delegate_of(&ctx.accounts.vault.to_account_info())?.key != ctx.accounts.who.key()",
    ] {
        let map = map_of(&anchor_go(
            &format!(
                "if {test} {{ return Ok(()); }} require!(ctx.accounts.vault.total > 0, ErrorCode::Bad);"
            ),
            TWO_ACCOUNTS,
        ));
        let who = account(&map, "go", "who");
        assert_eq!(who["guards"].as_array().unwrap().len(), 0, "{test}: {who}");
        assert_eq!(
            who["compared"].as_array().unwrap().len(),
            1,
            "{test}: {who}"
        );
        assert_eq!(who["status"], "unbound", "{test}: {who}");
    }
}

#[test]
fn a_state_test_of_an_unchecked_account_that_only_picks_a_branch_is_shown() {
    for test in [
        "ctx.accounts.who.get_lamports() == 0",
        "ctx.accounts.who.data_is_empty()",
        "!ctx.accounts.who.data_is_empty()",
    ] {
        let map = map_of(&anchor_go(
            &format!("if {test} {{ msg!(\"new\"); }}"),
            TWO_ACCOUNTS,
        ));
        let who = account(&map, "go", "who");
        assert_eq!(who["status"], "unbound", "{test}: {who}");
        assert_eq!(who["guards"].as_array().unwrap().len(), 0, "{test}: {who}");
        assert_eq!(
            who["compared"].as_array().map(Vec::len),
            Some(1),
            "{test}: {who}"
        );
    }
    let of_a_typed_account = map_of(&anchor_go(
        "if ctx.accounts.vault.total == 0 { msg!(\"empty\"); }",
        TWO_ACCOUNTS,
    ));
    assert!(account(&of_a_typed_account, "go", "vault")["compared"].is_null());
}

#[test]
fn a_required_value_that_is_read_from_an_account_belongs_to_that_account() {
    for check in [
        "require!(ctx.accounts.who.get_lamports() == 0, ErrorCode::Bad);",
        "require_eq!(ctx.accounts.who.data_len(), 165);",
    ] {
        let source = anchor_go(check, TWO_ACCOUNTS);
        let map = map_of(&source);
        let who = account(&map, "go", "who");
        assert_eq!(who["guards"].as_array().unwrap().len(), 1, "{check}: {who}");
        let summary = summary_of(&source);
        assert!(
            !summary.contains("no check found for these accounts"),
            "{check}: {summary}"
        );
    }
}

#[cfg(feature = "experimental")]
#[test]
fn a_native_entry_point_in_an_anchor_crate_is_labelled_experimental() {
    let mixed = anchor_go("ctx.accounts.vault.total += 1;", TWO_ACCOUNTS)
        + "entrypoint!(process_instruction);
           pub fn process_instruction(program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
               let it = &mut accounts.iter();
               let payer = next_account_info(it)?;
               if !payer.is_signer { return Err(ProgramError::MissingRequiredSignature); }
               Ok(())
           }";
    let map = map_of(&mixed);
    let labelled: Vec<(&str, bool)> = map["instructions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["name"].as_str().unwrap(),
                i["experimental"].as_bool().unwrap_or(false),
            )
        })
        .collect();
    assert_eq!(labelled, [("go", false), ("process_instruction", true)]);
    assert!(summary_of(&mixed).contains("experimental: a native entry point"));
}

#[test]
fn a_constraint_written_on_one_account_is_also_a_check_of_the_other_account_it_names() {
    let on_vault = |constraint: &str| {
        summary_of(&anchor_go(
            "ctx.accounts.vault.total += 1;",
            &format!(
                "#[account(mut, constraint = {constraint})] pub vault: Account<'info, Vault>, pub who: UncheckedAccount<'info>,"
            ),
        ))
    };
    for constraint in [
        "who.key() != Pubkey::default()",
        "vault.key() != who.key()",
        "who.lamports() > 0",
    ] {
        let summary = on_vault(constraint);
        assert!(
            !summary.contains("no check found for these accounts"),
            "{constraint}: {summary}"
        );
        assert!(
            summary.contains("go: who") && summary.contains("has only"),
            "{constraint}: {summary}"
        );
    }
    assert!(on_vault("vault.total > 0").contains("no check found for these accounts\n  go: who"));
}

#[test]
fn a_comparison_whose_other_branch_has_its_own_requirement_is_a_check_on_some_paths() {
    let with = |otherwise: &str| {
        summary_of(&anchor_go(
            &format!(
                "if ctx.accounts.who.key() == ctx.accounts.vault.authority {{ ctx.accounts.vault.total += 1; }} {otherwise}"
            ),
            "#[account(mut)] pub vault: Account<'info, Vault>, pub who: UncheckedAccount<'info>,",
        ))
    };
    for otherwise in [
        "else { require!(cfg!(feature = \"test\"), Bad::Bad); }",
        "else { require!(ctx.accounts.vault.total > 5, Bad::Bad); }",
    ] {
        let summary = with(otherwise);
        assert!(
            !summary.contains("tested only to pick a branch"),
            "{otherwise}: {summary}"
        );
        assert!(
            summary.contains("checked only on some paths\n  go: vault, who"),
            "{otherwise}: {summary}"
        );
    }
    for otherwise in ["", "else { ctx.accounts.vault.total += 2; }"] {
        let summary = with(otherwise);
        assert!(
            summary.contains("tested only to pick a branch"),
            "{otherwise}: {summary}"
        );
    }
}

#[test]
fn a_match_on_a_condition_is_read_like_an_if() {
    let handler = |choice: &str| {
        map_of(&anchor_go(
            &format!(
                "let is_owner = ctx.accounts.who.key() == ctx.accounts.vault.authority; {choice}"
            ),
            "#[account(mut)] pub vault: Account<'info, Vault>, pub who: UncheckedAccount<'info>,",
        ))
    };
    let rejecting = "return Err(error!(Bad::Bad));";
    let pairs = [
        (
            format!("match is_owner {{ true => {{}}, false => {{ {rejecting} }} }}"),
            format!("if is_owner {{}} else {{ {rejecting} }}"),
        ),
        (
            "match is_owner { false => { require!(ctx.accounts.vault.total > 5, Bad::Bad); }, true => {} }"
                .to_string(),
            "if !is_owner { require!(ctx.accounts.vault.total > 5, Bad::Bad); } else {}".to_string(),
        ),
    ];
    for (as_match, as_if) in pairs {
        let checks = |choice: &str| {
            account(&handler(choice), "go", "who")["guards"]
                .as_array()
                .unwrap()
                .iter()
                .map(|g| {
                    let when = &g["enforcement"];
                    format!("{} {} {}", g["detail"], when["state"], when["condition"])
                })
                .collect::<Vec<_>>()
        };
        let read = checks(&as_match);
        assert!(!read.is_empty(), "{as_match}");
        assert_eq!(read, checks(&as_if), "{as_match}");
    }
}

#[test]
fn the_owner_stored_in_an_account_is_not_printed_like_the_program_that_owns_it() {
    let first_guard = |check: &str| {
        let map = map_of(&anchor_go(
            check,
            "pub vault: Account<'info, Vault>, pub token: AccountInfo<'info>, pub who: Signer<'info>,",
        ));
        account(&map, "go", "token")["guards"][0]["detail"].clone()
    };
    assert_eq!(
        first_guard(
            "let t = SplTokenAccount::unpack(&ctx.accounts.token.data.borrow())?;
             if ctx.accounts.who.key != &t.owner { return Err(error!(Bad::Bad)); }"
        ),
        "token.owner == who.key()"
    );
    assert_eq!(
        first_guard("require!(ctx.accounts.token.owner == &spl_token::ID, Bad::Bad);"),
        "program that owns token == spl_token::ID"
    );
}

#[test]
fn the_program_of_a_derived_address_is_tied_to_that_address() {
    let by_attribute = anchor_go(
        "ctx.accounts.vault.total += 1;",
        "#[account(mut)] pub vault: Account<'info, Vault>,
         #[account(seeds = [b\"lib\"], bump, seeds::program = library_program)] pub library: AccountInfo<'info>,
         pub library_program: UncheckedAccount<'info>,",
    );
    let by_helper = |derived: &str| {
        anchor_go(
            &format!(
                "require!(ctx.accounts.vault.authority == {derived}, Bad::Bad); ctx.accounts.vault.total += 1;"
            ),
            "#[account(mut)] pub vault: Account<'info, Vault>, pub library_program: UncheckedAccount<'info>,",
        )
    };
    let sources = [
        by_attribute,
        by_helper(
            "Pubkey::create_program_address(&[b\"lib\", &[1]], &ctx.accounts.library_program.key()).map_err(|_| Bad::Bad)?",
        ),
        by_helper("Pubkey::find_program_address(&[b\"lib\"], ctx.accounts.library_program.key).0"),
    ];
    for source in sources {
        let summary = summary_of(&source);
        assert!(!summary.contains("library_program"), "{source}: {summary}");
    }
    let of_this_program = by_helper("Pubkey::find_program_address(&[b\"lib\"], ctx.program_id).0");
    assert!(
        summary_of(&of_this_program)
            .contains("no check found for these accounts\n  go: library_program")
    );
}

#[test]
fn a_call_that_gets_only_accounts_checked_to_be_read_only_moves_nothing() {
    let calls = |before: &str, call_with: &str, vault: &str| {
        summary_of(&anchor_go(
            &format!(
                "{before}
                 let cpi = CpiContext::new_with_signer(ctx.accounts.library.to_account_info(), other::cpi::accounts::Go {{ vault: ctx.accounts.vault.to_account_info() }}, seeds){call_with};
                 other::cpi::go(cpi)?;"
            ),
            &format!("{vault} pub vault: Account<'info, Vault>, pub library: UncheckedAccount<'info>,"),
        ))
    };
    let read_only = "#[account(constraint = !vault.to_account_info().is_writable @ Bad::Bad)]";
    let rejecting =
        "for account in ctx.remaining_accounts { require!(!account.is_writable, Bad::Bad) }";
    let rejecting_sometimes = "for account in ctx.remaining_accounts { if n > 1 { require!(!account.is_writable, Bad::Bad) } }";
    let rejecting_the_opposite =
        "for account in ctx.remaining_accounts { require!(account.is_writable, Bad::Bad) }";
    let all_of_them = ".with_remaining_accounts(ctx.remaining_accounts.to_vec())";
    let compares_a_picked_key = "let wanted = if n > 1 { ctx.accounts.vault.key() } else { ctx.accounts.library.key() }; require!(wanted == ADMIN, Bad::Bad);";
    for (before, call_with) in [
        ("", ""),
        (rejecting, all_of_them),
        (compares_a_picked_key, ""),
    ] {
        let summary = calls(before, call_with, read_only);
        assert!(
            !summary.contains("no signer is required"),
            "{before}: {summary}"
        );
    }
    let another_call = "invoke_signed(&ix, &infos, seeds)?;";
    let enters_unread_code = "outside::send(&ctx.accounts.vault.key())?;";
    for (before, call_with, vault) in [
        ("", "", ""),
        ("", "", "#[account(mut)]"),
        ("", all_of_them, read_only),
        (rejecting_sometimes, all_of_them, read_only),
        (rejecting_the_opposite, all_of_them, read_only),
        (rejecting, all_of_them, ""),
        (another_call, "", read_only),
        (enters_unread_code, "", read_only),
    ] {
        let summary = calls(before, call_with, vault);
        assert!(
            summary.contains("no signer is required"),
            "{before} {call_with} {vault}: {summary}"
        );
    }
}

#[test]
fn no_signer_is_not_claimed_when_the_accounts_struct_was_not_read() {
    let program = |parameters: &str, build: &str| {
        summary_of(&format!(
            "use anchor_lang::prelude::*;
             #[program] pub mod p {{ use super::*;
               pub fn send({parameters}, data: &[u8]) -> Result<()> {{
                 {build}
                 invoke(&ix, &infos)?;
                 Ok(())
               }}
             }}
             #[derive(Accounts)] pub struct Send<'info> {{ pub sender: Signer<'info> }}
             #[derive(Accounts)] pub struct Open<'info> {{ pub sender: UncheckedAccount<'info> }}"
        ))
    };
    let raw = "program_id: &Pubkey, accounts: &[AccountInfo]";
    for (parameters, build) in [
        (raw, ""),
        (raw, "Send::try_accounts(program_id, &mut rest, data)?;"),
        (
            "ctx: Context<Open>",
            "Send::try_accounts(program_id, &mut rest, data)?;",
        ),
        (
            "ctx: Context<Open>",
            "<Send as Accounts<Bumps>>::try_accounts(program_id, &mut rest, data)?;",
        ),
    ] {
        let summary = program(parameters, build);
        assert!(
            !summary.contains("no signer is required"),
            "{parameters} {build}: {summary}"
        );
    }
    let summary = program("ctx: Context<Open>", "");
    assert!(summary.contains("no signer is required"), "{summary}");
}

#[test]
fn a_comparison_handed_to_code_that_was_not_read_leaves_its_accounts_undecided() {
    let handed_over = |statement: &str| {
        summary_of(&anchor_go(
            statement,
            "pub vault: Account<'info, Vault>, pub cranker: UncheckedAccount<'info>, pub other: UncheckedAccount<'info>,",
        ))
    };
    let compared = "ctx.accounts.cranker.key() == ctx.accounts.vault.owner";
    for statement in [
        format!("check_condition!({compared}, InvalidCranker);"),
        format!("check_condition!(n > 0 && {compared}, InvalidCranker);"),
        format!("shared::ensure({compared})?;"),
        format!("let same = {compared}; shared::ensure(same)?;"),
    ] {
        let summary = handed_over(&statement);
        let absent = summary
            .split("\n\n")
            .find(|part| part.starts_with("no check found"));
        let absent = absent.unwrap_or_default();
        assert!(!absent.contains("cranker"), "{statement}: {summary}");
        assert!(absent.contains("other"), "{statement}: {summary}");
    }
    let unrelated = handed_over("check_condition!(n > 0, Bad);");
    assert!(unrelated.contains("go: cranker, other"), "{unrelated}");
}

#[test]
fn a_signature_test_handed_to_code_that_was_not_read_may_require_a_signer() {
    let moves = |statement: &str| {
        summary_of(&anchor_go(
            &format!("{statement} invoke(&ix, &infos)?;"),
            "pub user: UncheckedAccount<'info>,",
        ))
    };
    for statement in [
        "check_condition!(ctx.accounts.user.is_signer, NotASigner);",
        "check_condition!(n > 5 || ctx.accounts.user.is_signer, NotASigner);",
        "shared::ensure(!ctx.accounts.user.is_signer)?;",
    ] {
        let summary = moves(statement);
        assert!(
            !summary.contains("no signer is required"),
            "{statement}: {summary}"
        );
    }
    let unrelated = moves("check_condition!(n > 5, Bad);");
    assert!(unrelated.contains("no signer is required"), "{unrelated}");
}
