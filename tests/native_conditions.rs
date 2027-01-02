#![cfg(feature = "experimental")]

mod support;
use support::{account, bound_to, entry_guards, guard_lines, map_of, native, unknown_reasons};

const READ_TWO: &str = "let it = &mut accounts.iter();
let vault = next_account_info(it)?;
let authority = next_account_info(it)?;
";

fn guards_on_vault(check: &str) -> Vec<String> {
    let m = map_of(&native(&format!("{READ_TWO}{check}\nOk(())"), ""));
    guard_lines(&m, "process_instruction", "vault")
}

#[test]
fn the_guard_states_what_a_passing_call_satisfies() {
    let reject = "{ return Err(ProgramError::InvalidArgument); }";
    for (check, guard) in [
        (
            format!("if vault.key != authority.key {reject}"),
            "key-eq vault.key == authority.key",
        ),
        (
            format!("if vault.key == authority.key {reject}"),
            "key-neq vault.key != authority.key",
        ),
        (
            format!("if vault.owner != program_id {reject}"),
            "owner-eq vault.owner == program_id",
        ),
        (
            format!("let ours = vault.owner == program_id; if !ours {reject}"),
            "owner-eq vault.owner == program_id",
        ),
    ] {
        assert_eq!(guards_on_vault(&check), [guard], "{check}");
    }
}

#[test]
fn a_comparison_that_rejects_nothing_is_no_guard() {
    for check in [
        "if vault.key == authority.key { msg!(\"same\"); }",
        "if vault.owner != program_id { msg!(\"warn\"); }",
        "let _same = vault.key == authority.key;",
    ] {
        assert_eq!(guards_on_vault(check), Vec::<String>::new(), "{check}");
    }
}

#[test]
fn a_helper_that_is_given_the_key_checks_the_account() {
    let m = map_of(&native(
        &format!("{READ_TWO}check_vault_address(program_id, vault.key)?;\nOk(())"),
        "fn check_vault_address(program_id: &Pubkey, found: &Pubkey) -> ProgramResult {
             let expected = Pubkey::find_program_address(&[b\"vault\"], program_id).0;
             if expected != *found { return Err(ProgramError::InvalidArgument); }
             Ok(())
         }",
    ));
    assert_eq!(
        guard_lines(&m, "process_instruction", "vault"),
        ["key-eq expected == *vault.key"]
    );
    assert_eq!(
        account(&m, "process_instruction", "vault")["unbound"],
        false
    );
    assert_eq!(
        account(&m, "process_instruction", "authority")["unbound"],
        true
    );
}

#[test]
fn a_state_field_that_ends_with_an_account_name_does_not_check_that_account() {
    let m = map_of(&native(
        "let it = &mut accounts.iter();
let mint = next_account_info(it)?;
let token_mint = next_account_info(it)?;
let state = State::load(data);
if *mint.key != state.token_mint { return Err(ProgramError::InvalidArgument); }
Ok(())",
        "",
    ));
    assert_eq!(
        guard_lines(&m, "process_instruction", "token_mint"),
        Vec::<String>::new()
    );
    assert_eq!(
        bound_to(&m, "process_instruction", "mint"),
        Vec::<String>::new()
    );
    assert_eq!(
        account(&m, "process_instruction", "token_mint")["unbound"],
        true
    );
}

#[test]
fn a_borrow_mut_of_the_data_field_is_a_write_at_its_own_line() {
    let m = map_of(&native(
        &format!("{READ_TWO}let mut raw = vault.data.borrow_mut();\nraw[0] = 1;\nOk(())"),
        "",
    ));
    let vault = account(&m, "process_instruction", "vault");
    assert_eq!(vault["writable"], true);
    let written = vault["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "mut")
        .unwrap();
    assert_eq!(written["span"]["start"], 7);
}

const REJECT: &str = "{ return Err(ProgramError::InvalidArgument); }";

#[test]
fn a_key_method_is_a_key_and_a_method_with_arguments_is_not() {
    assert_eq!(
        guards_on_vault(&format!("if vault.key() != authority.key() {REJECT}")),
        ["key-eq vault.key() == authority.key()"]
    );
    assert_eq!(
        guards_on_vault(&format!("if vault.owner(data) != *program_id {REJECT}")),
        Vec::<String>::new()
    );
}

#[test]
fn a_check_that_only_partly_rejects_is_kept_whole() {
    assert_eq!(
        guards_on_vault(&format!("if vault.key != authority.key && late {REJECT}")),
        ["require !(vault.key != authority.key && late)"]
    );
}

#[test]
fn a_seed_check_in_a_helper_counts_once_its_error_is_used() {
    let helper = "fn chk(program_id: &Pubkey, vault: &AccountInfo) -> ProgramResult {
             let (expected, bump) = Pubkey::find_program_address(&[b\"vault\"], program_id);
             if expected != *vault.key { return Err(ProgramError::InvalidArgument); }
             Ok(())
         }";
    for (calls, seeds) in [
        ("chk(program_id, vault);", 0),
        ("chk(program_id, vault); chk(program_id, vault)?;", 1),
    ] {
        let m = map_of(&native(&format!("{READ_TWO}{calls}\nOk(())"), helper));
        let found = account(&m, "process_instruction", "vault")["constraints"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["kind"] == "seeds")
            .count();
        assert_eq!(found, seeds, "{calls}: {m}");
    }
}

#[test]
fn only_a_borrow_of_the_data_writes_the_account() {
    for (field, writable) in [("data", true), ("other", false)] {
        let m = map_of(&native(
            &format!("{READ_TWO}let mut raw = vault.{field}.borrow_mut();\nOk(())"),
            "",
        ));
        assert_eq!(
            account(&m, "process_instruction", "vault")["writable"],
            writable,
            "{field}"
        );
    }
}

#[test]
fn a_branch_that_checks_no_account_is_no_unproven_check() {
    for (condition, reported) in [("vault.key != authority.key", 1), ("data.len() == 5", 0)] {
        let reasons = unknown_reasons(&native(
            &format!("{READ_TWO}if {condition} {{ return other(data); }}\nOk(())"),
            "",
        ));
        let found = reasons
            .iter()
            .filter(|r| r.contains("is not proven to reject"))
            .count();
        assert_eq!(found, reported, "{condition}: {reasons:?}");
    }
}

#[test]
fn a_required_condition_is_recorded_as_what_it_requires() {
    for (condition, recorded) in [
        ("amount > 0", vec!["require amount>0"]),
        ("same_key(vault)", vec!["key-eq same_key(vault)"]),
        ("same_address(vault)", vec!["key-eq same_address(vault)"]),
        (
            "allowed(vault.owner)",
            vec!["owner-eq allowed(vault.owner)"],
        ),
        ("authority.is_signer", vec!["signer authority.is_signer"]),
        ("ctx.payer.is_signer", vec!["signer ctx.payer.is_signer"]),
        ("authority.is_signer || amount > 0", vec![]),
        (
            "authority.is_signer || same_key(vault)",
            vec!["require authority.is_signer||same_key(vault)"],
        ),
        (
            "authority.is_signer || owner_ok(vault)",
            vec!["require authority.is_signer||owner_ok(vault)"],
        ),
        ("vault => late", vec!["require vault=>late"]),
    ] {
        let source = native(&format!("{READ_TWO}require!({condition});\nOk(())"), "");
        assert_eq!(
            entry_guards(&source, "process_instruction"),
            recorded,
            "{condition}"
        );
    }
}

#[test]
fn a_signer_in_one_side_of_an_or_is_not_required_to_sign() {
    let m = map_of(&native(
        &format!("{READ_TWO}require!(authority.is_signer || same_key(vault));\nOk(())"),
        "",
    ));
    assert_eq!(
        account(&m, "process_instruction", "authority")["signer"],
        false
    );
}
