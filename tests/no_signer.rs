#![cfg(feature = "experimental")]

use serde_json::Value;
use suspect::frontend::anchor;
#[cfg(feature = "experimental")]
use suspect::frontend::native;
use suspect::ir::{Framework, Program};
use suspect::map;

const LINE: &str = "no signer: ";

fn program(accounts: &str, body: &str) -> Program {
    let src = format!(
        "use anchor_lang::prelude::*;\n\
         #[program]\npub mod demo {{\n    use super::*;\n    \
         pub fn go(ctx: Context<Go>, amount: u64) -> Result<()> {{\n{body}\nOk(())\n}}\n}}\n\
         #[derive(Accounts)]\npub struct Go<'info> {{\n{accounts}\n}}\n\
         #[account]\npub struct Vault {{ pub total: u64, pub authority: Pubkey }}\n"
    );
    anchor::parse_files(&[("src/lib.rs".to_string(), src)], None)
}

fn native_program(body: &str) -> Program {
    let src = format!(
        "use solana_program::{{account_info::{{next_account_info, AccountInfo}}, entrypoint::ProgramResult, pubkey::Pubkey}};\n\
         solana_program::entrypoint!(process_instruction);\n\
         pub fn process_instruction(program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {{\n\
             match data[0] {{ 0 => withdraw(program_id, accounts), _ => Err(ProgramError::InvalidArgument) }}\n\
         }}\n\
         fn withdraw(_p: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {{\n\
             let iter = &mut accounts.iter();\n\
             let vault = next_account_info(iter)?;\n\
             let to = next_account_info(iter)?;\n{body}\nOk(())\n}}\n"
    );
    native::parse_files(&[("src/lib.rs".to_string(), src)], Framework::Native, None)
}

fn line(p: &Program) -> Option<String> {
    let m = map::build(p);
    assert_eq!(m.instructions.len(), 1, "{:?}", m.instructions);
    let text = map::text(&m);
    let found = text
        .lines()
        .find(|l| l.trim_start().starts_with(LINE))
        .map(|l| l.trim().to_string());
    let json: Value = serde_json::from_str(&map::json(&m).unwrap()).unwrap();
    assert_eq!(
        json["instructions"][0].get("no_signer").is_some(),
        found.is_some(),
        "text and JSON disagree"
    );
    found
}

const TOKENS: &str = "#[account(mut)] pub from: Account<'info, TokenAccount>,\n\
                      #[account(mut)] pub to: Account<'info, TokenAccount>,\n\
                      pub token_program: Program<'info, Token>,";
const TRANSFER: &str = "let cpi = Transfer { from: ctx.accounts.from.to_account_info(), \
     to: ctx.accounts.to.to_account_info(), authority: ctx.accounts.authority.to_account_info() };\n\
     token::transfer(CpiContext::new(ctx.accounts.token_program.to_account_info(), cpi), amount)?;";

#[test]
fn a_transfer_with_no_signer_is_called_out() {
    let p = program(
        "#[account(mut)] pub vault: Account<'info, Vault>,\n#[account(mut)] pub to: SystemAccount<'info>,",
        "**ctx.accounts.vault.to_account_info().try_borrow_mut_lamports()? -= amount;\n\
         **ctx.accounts.to.to_account_info().try_borrow_mut_lamports()? += amount;",
    );
    let l = line(&p).expect("lamports move and nothing signs");
    assert!(l.contains("moves tokens or lamports"), "{l}");
    assert!(l.contains("src/lib.rs:"), "it names where: {l}");
}

#[test]
fn an_unchecked_authority_the_program_signs_for_is_not_a_signer() {
    let by_seeds = TRANSFER.replace(
        "CpiContext::new(ctx.accounts.token_program.to_account_info(), cpi)",
        "CpiContext::new_with_signer(ctx.accounts.token_program.to_account_info(), cpi, &[&[b\"a\"]])",
    );
    assert_ne!(by_seeds, TRANSFER);
    let authority = format!(
        "{TOKENS}
/// CHECK: none
pub authority: AccountInfo<'info>,"
    );
    let l = line(&program(&authority, &by_seeds)).expect("the program signs, no caller does");
    assert!(l.contains("moves tokens or lamports"), "{l}");
    let unchecked = authority.replace("AccountInfo<'info>", "UncheckedAccount<'info>");
    assert!(line(&program(&unchecked, &by_seeds)).is_some());
}

#[test]
fn an_unchecked_authority_the_token_program_needs_a_signature_from_is_a_signer() {
    let authority = format!(
        "{TOKENS}
/// CHECK: none
pub authority: AccountInfo<'info>,"
    );
    assert_eq!(line(&program(&authority, TRANSFER)), None);
}

#[test]
fn a_declared_signer_is_enough() {
    for authority in [
        "pub authority: Signer<'info>,",
        "/// CHECK: signs\n#[account(signer)] pub authority: AccountInfo<'info>,",
    ] {
        let p = program(&format!("{TOKENS}\n{authority}"), TRANSFER);
        assert_eq!(line(&p), None, "{authority}");
    }
}

#[test]
fn a_signer_check_in_the_body_is_enough() {
    let accounts = format!("{TOKENS}\n/// CHECK: below\npub authority: AccountInfo<'info>,");
    for check in [
        "if !ctx.accounts.authority.is_signer { return Err(ErrorCode::Nope.into()); }",
        "require!(ctx.accounts.authority.is_signer, ErrorCode::Nope);",
        // Also compares a key, so the frontend files it as a key comparison.
        "require!(ctx.accounts.authority.is_signer && ctx.accounts.authority.key() == ADMIN, ErrorCode::Nope);",
    ] {
        let p = program(&accounts, &format!("{check}\n{TRANSFER}"));
        assert_eq!(line(&p), None, "{check}");
    }
}

#[test]
fn an_instruction_that_moves_nothing_is_not_called_out() {
    let p = program(
        "#[account(mut)] pub vault: Account<'info, Vault>,",
        "ctx.accounts.vault.total = amount;",
    );
    assert_eq!(line(&p), None);
}

#[test]
fn closing_an_account_moves_its_lamports() {
    let p = program(
        "#[account(mut, close = to)] pub vault: Account<'info, Vault>,\n#[account(mut)] pub to: SystemAccount<'info>,",
        "msg!(\"closed\");",
    );
    assert!(
        line(&p)
            .expect("close moves lamports")
            .contains("moves tokens or lamports")
    );
}

#[test]
fn a_call_the_map_cannot_read_is_described_as_a_call() {
    let p = program(
        "#[account(mut)] pub vault: Account<'info, Vault>,",
        "invoke(&ix, &[ctx.accounts.vault.to_account_info()])?;",
    );
    let l = line(&p).expect("the callee may move value");
    assert!(l.contains("calls another program, which may move"), "{l}");
    assert!(!l.contains("this instruction moves"), "{l}");
}

#[test]
fn native_programs_are_read_the_same_way() {
    let moves = "**vault.try_borrow_mut_lamports()? -= 1;\n**to.try_borrow_mut_lamports()? += 1;";
    assert!(line(&native_program(moves)).is_some());
    let checked = format!(
        "if !to.is_signer {{ return Err(ProgramError::MissingRequiredSignature); }}\n{moves}"
    );
    assert_eq!(line(&native_program(&checked)), None);
}

#[test]
fn an_unresolved_body_makes_no_claim() {
    // The handler is not in the tree, so its checks were never read. The map
    // already prints that the body was not resolved.
    let src = "use anchor_lang::prelude::*;\n#[program]\npub mod demo {\n    use super::*;\n    \
               pub fn go(ctx: Context<Go>) -> Result<()> { elsewhere::handler(ctx) }\n}\n\
               #[derive(Accounts)]\npub struct Go<'info> {\n\
               #[account(mut, close = to)] pub vault: Account<'info, Vault>,\n\
               #[account(mut)] pub to: SystemAccount<'info>,\n}\n\
               #[account]\npub struct Vault { pub total: u64 }\n";
    let p = anchor::parse_files(&[("src/lib.rs".to_string(), src.to_string())], None);
    assert!(
        !p.entry_points[0].body_resolved,
        "the fixture must be unresolved"
    );
    assert_eq!(line(&p), None);
}

#[test]
fn the_line_carries_no_verdict() {
    let p = program(TOKENS, "invoke(&ix, &[])?;");
    let l = line(&p).unwrap().to_lowercase();
    for word in [
        "severity",
        "vulnerable",
        "exploit",
        "critical",
        "bug",
        "attack",
        "missing",
    ] {
        assert!(!l.contains(word), "{word:?} in {l}");
    }
}
