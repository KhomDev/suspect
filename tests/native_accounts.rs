#![cfg(feature = "experimental")]

mod support;
use support::{account, account_names, guard_lines, map_of, native, unknown_reasons};
use suspect::scan::{FrameworkChoice, load_program};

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

#[test]
fn a_raw_entrypoint_rejects_with_an_exit_code() {
    let m = map_of(
        "use solana_program::account_info::{next_account_info, AccountInfo};
#[no_mangle]
pub unsafe extern \"C\" fn entrypoint(input: *mut u8) -> u64 {
    let (program_id, accounts, data) = solana_program::entrypoint::deserialize(input);
    let it = &mut accounts.iter();
    let vault = next_account_info(it).unwrap();
    if vault.owner != program_id { return 1; }
    0
}",
    );
    assert_eq!(
        guard_lines(&m, "entrypoint", "vault"),
        ["owner-eq vault.owner == program_id"]
    );
}

#[test]
fn an_arm_is_read_through_the_call_that_takes_the_accounts() {
    let m = map_of(&native(
        "match Ix::unpack(data)? {
    Ix::A => { log_data(data); w(program_id, accounts) }
    _ => log_data(data),
}",
        &format!(
            "{HANDLERS}fn log_data(data: &[u8]) -> ProgramResult {{ Err(ProgramError::InvalidArgument) }}"
        ),
    ));
    assert_eq!(instruction_names(&m), ["A"]);
    assert_eq!(account_names(&m, "A"), ["vault"]);
}

#[test]
fn an_inline_arm_is_located_at_the_arm() {
    let source = native(
        "match Ix::unpack(data)? {
    Ix::Write => {
        let it = &mut accounts.iter();
        let vault = next_account_info(it)?;
        Ok(())
    }
}",
        "",
    );
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("lib.rs"), source).unwrap();
    let (program, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    let arm = &program.entry_points[0];
    assert_eq!((arm.span.start, arm.span.end), (5, 9));
    assert_eq!(arm.handler_spans, std::slice::from_ref(&arm.span));
}

fn dispatch_to_run(items: &str) -> Vec<String> {
    let source = native(
        "match Ix::unpack(data)? { Ix::A => run(program_id, accounts), _ => Err(ProgramError::InvalidArgument) }",
        items,
    );
    account_names(&map_of(&source), "A")
}

fn run_reading(account: &str) -> String {
    format!(
        "pub fn run(program_id: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {{ let it = &mut accounts.iter(); let {account} = next_account_info(it)?; Ok(()) }}"
    )
}

#[test]
fn a_call_goes_to_the_nearest_function_of_that_name() {
    let (near, far) = (run_reading("near"), run_reading("far"));
    for items in [
        format!("mod a {{ {near} }}"),
        format!("{near}\nmod a {{ {far} }}"),
        format!("mod a {{ {far} }}\nmod b {{ {near} }}\nuse a::*; use b::run;"),
        format!("mod a {{ {far} }}\nmod b {{ {near} }}\nuse b::*;"),
    ] {
        assert_eq!(dispatch_to_run(&items), ["near"], "{items}");
    }
}

#[test]
fn only_an_index_into_the_account_list_is_an_account() {
    let m = map_of(&native(
        "let vault = &accounts[0]; let tag = &data[0]; Ok(())",
        "",
    ));
    assert_eq!(account_names(&m, "process_instruction"), ["vault"]);
}

#[test]
fn a_tuple_lists_only_its_account_reads() {
    let source = native(
        "let it = &mut accounts.iter();
let (vault, amount, authority) = (next_account_info(it)?, 5, next_account_info(it)?);
Ok(())",
        "",
    );
    assert_eq!(
        account_names(&map_of(&source), "process_instruction"),
        ["vault", "authority"]
    );
    assert_eq!(unknown_reasons(&source), Vec::<String>::new());
}

#[test]
fn an_iterator_handed_to_a_function_is_an_unknown() {
    for (taken, unlisted) in [
        ("&mut accounts.iter()", 1),
        ("&mut accounts.into_iter()", 1),
        ("accounts.len()", 0),
    ] {
        let reasons = unknown_reasons(&native(
            &format!("let vault = &accounts[0]; let it = {taken}; ext::read(it)?; Ok(())"),
            "",
        ));
        let found = reasons
            .iter()
            .filter(|r| r.contains("reads accounts from `it`"))
            .count();
        assert_eq!(found, unlisted, "{taken}: {reasons:?}");
    }
}

fn helper_chain(length: usize) -> String {
    let mut out: String = (1..length)
        .map(|i| {
            format!(
                "fn f{i}(accounts: &[AccountInfo]) -> ProgramResult {{ f{}(accounts) }}\n",
                i + 1
            )
        })
        .collect();
    out += &format!("fn f{length}(accounts: &[AccountInfo]) -> ProgramResult {{ Ok(()) }}\n");
    out
}

#[test]
fn a_call_graph_that_is_cut_short_is_an_unknown() {
    const DEEPEST: usize = 5;
    for (length, cut) in [(DEEPEST, false), (DEEPEST + 1, true)] {
        let reasons = unknown_reasons(&native(
            "let vault = &accounts[0]; f1(accounts)",
            &helper_chain(length),
        ));
        assert_eq!(
            reasons.iter().any(|r| r.contains("the call graph passes")),
            cut,
            "{length}: {reasons:?}"
        );
    }
}

#[test]
fn an_ambiguous_call_is_reported_once() {
    let twins = "mod a { pub fn twin() {} }\nmod b { pub fn twin() {} }";
    let reasons = unknown_reasons(&native(
        "let vault = &accounts[0]; chk(accounts); chk(accounts)?; Ok(())",
        &format!(
            "fn chk(accounts: &[AccountInfo]) -> ProgramResult {{ twin(); twin(); Ok(()) }}\n{twins}"
        ),
    ));
    let found = reasons
        .iter()
        .filter(|r| r.contains("ambiguous call `twin`"))
        .count();
    assert_eq!(found, 1, "{reasons:?}");
}
