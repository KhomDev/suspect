mod support;
use support::{account, account_names, guard_lines, map_of, native, unknown_reasons};

const SIGNED: &str =
    "if !authority.is_signer { return Err(ProgramError::MissingRequiredSignature); }\nOk(())";

fn instruction_names(map: &serde_json::Value) -> Vec<&str> {
    map["instructions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["name"].as_str().unwrap())
        .collect()
}

#[test]
fn accounts_taken_by_pattern_or_index_are_listed() {
    for read in [
        "let [vault, authority, _rest @ ..] = accounts else { return Err(ProgramError::NotEnoughAccountKeys); };",
        "let vault = &accounts[0]; let authority = &accounts[1];",
    ] {
        let m = map_of(&native(&format!("{read}\n{SIGNED}"), ""));
        assert_eq!(
            account_names(&m, "process_instruction"),
            ["vault", "authority"],
            "{read}"
        );
        assert_eq!(
            account(&m, "process_instruction", "authority")["signer"],
            true
        );
    }
}

#[test]
fn accounts_read_without_a_name_are_an_unknown() {
    let reasons = unknown_reasons(&native(
        "let it = &mut accounts.iter();
let a = A { vault: next_account_info(it)?, authority: next_account_info(it)? };
next_account_info(it)?;
Ok(())",
        "struct A<'a, 'b> { vault: &'a AccountInfo<'b>, authority: &'a AccountInfo<'b> }",
    ));
    assert!(
        reasons
            .iter()
            .any(|r| r.starts_with("3 `next_account_info` call(s)")),
        "{reasons:?}"
    );
}

const HANDLERS: &str = "
fn w(program_id: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult { let it = &mut accounts.iter(); let vault = next_account_info(it)?; Ok(()) }
fn check_admin(accounts: &[AccountInfo]) -> ProgramResult { let it = &mut accounts.iter(); let admin = next_account_info(it)?; if !admin.is_signer { return Err(ProgramError::MissingRequiredSignature); } Ok(()) }
fn d(program_id: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult { let it = &mut accounts.iter(); let treasury = next_account_info(it)?; Ok(()) }
";

#[test]
fn every_dispatch_arm_that_does_work_is_an_instruction() {
    let m = map_of(&native(
        "match Ix::unpack(data)? {
    Ix::A | Ix::B => w(program_id, accounts),
    Ix::C => { check_admin(accounts)?; w(program_id, accounts) }
    _ => d(program_id, accounts),
}",
        HANDLERS,
    ));
    assert_eq!(instruction_names(&m), ["A", "B", "C", "d"]);
    assert_eq!(account_names(&m, "C"), ["admin", "vault"]);
}

#[test]
fn an_arm_with_its_code_inline_lists_its_accounts() {
    let m = map_of(&native(
        "let it = &mut accounts.iter();
match Ix::unpack(data)? {
    Ix::Write => {
        let data_info = next_account_info(it)?;
        let authority = next_account_info(it)?;
        if !authority.is_signer { return Err(ProgramError::MissingRequiredSignature); }
        Ok(())
    }
    Ix::Close => {
        let data_info = next_account_info(it)?;
        let destination = next_account_info(it)?;
        Ok(())
    }
}",
        "",
    ));
    assert_eq!(instruction_names(&m), ["Write", "Close"]);
    assert_eq!(account_names(&m, "Write"), ["data_info", "authority"]);
    assert_eq!(account_names(&m, "Close"), ["data_info", "destination"]);
    assert_eq!(account(&m, "Write", "authority")["signer"], true);
}

#[test]
fn an_import_decides_between_two_functions_of_one_name() {
    let run = |account: &str| {
        format!(
            "pub fn run(program_id: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {{ let it = &mut accounts.iter(); let {account} = next_account_info(it)?; Ok(()) }}"
        )
    };
    let items = format!(
        "mod a {{ {} }}\nmod b {{ {} }}\n",
        run("wrong"),
        run("right")
    );
    let dispatch = "match Ix::unpack(data)? { Ix::A => run(program_id, accounts), _ => Err(ProgramError::InvalidArgument) }";
    let m = map_of(&native(dispatch, &format!("{items}use b::run;")));
    assert_eq!(account_names(&m, "A"), ["right"]);

    let reasons = unknown_reasons(&native(dispatch, &items));
    assert!(
        reasons
            .iter()
            .any(|r| r.contains("more than one definition")),
        "{reasons:?}"
    );
}

#[test]
fn a_check_before_the_dispatch_follows_the_position_and_not_the_name() {
    let m = map_of(&native(
        "let it = &mut accounts.iter();
let payer = next_account_info(it)?;
if !payer.is_signer { return Err(ProgramError::MissingRequiredSignature); }
match Ix::unpack(data)? {
    Ix::A => go(accounts),
    _ => Err(ProgramError::InvalidArgument),
}",
        "fn go(accounts: &[AccountInfo]) -> ProgramResult { let it = &mut accounts.iter(); let funder = next_account_info(it)?; let payer = next_account_info(it)?; Ok(()) }",
    ));
    assert_eq!(guard_lines(&m, "A", "funder"), ["signer funder.is_signer"]);
    assert_eq!(account(&m, "A", "payer")["signer"], false);
}
