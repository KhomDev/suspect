mod support;
use support::{account, bound_to, guard_lines, map_of, native};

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
