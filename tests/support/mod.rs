#![allow(dead_code)]

use serde_json::Value;
use suspect::map;
use suspect::scan::{FrameworkChoice, load_program};

const STATE: &str = "
#[account] pub struct Vault { pub authority: Pubkey, pub admin: Pubkey, pub owner: Pubkey, pub total: u64 }
#[account] pub struct Config { pub verifier: Pubkey, pub admin: Pubkey }
";

pub const VAULT_AND_AUTHORITY: &str =
    "#[account(mut)] pub vault: Account<'info, Vault>, pub authority: Signer<'info>,";

pub fn accounts(name: &str, fields: &str) -> String {
    format!("#[derive(Accounts)] pub struct {name}<'info> {{ {fields} }}\n")
}

pub fn anchor(instructions: &str, items: &str) -> String {
    format!(
        "use anchor_lang::prelude::*;\n#[program] pub mod p {{ use super::*;\n{instructions}\n}}\n{items}{STATE}"
    )
}

pub fn anchor_go(body: &str, fields: &str) -> String {
    anchor(
        &format!("pub fn go(ctx: Context<Go>) -> Result<()> {{ {body}\nOk(()) }}"),
        &accounts("Go", fields),
    )
}

pub fn native(body: &str, items: &str) -> String {
    format!(
        "use solana_program::{{account_info::{{next_account_info, AccountInfo}}, entrypoint, entrypoint::ProgramResult, pubkey::Pubkey, program_error::ProgramError}};
entrypoint!(process_instruction);
pub fn process_instruction(program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {{
{body}
}}
{items}"
    )
}

pub fn map_of(source: &str) -> Value {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), source).unwrap();
    let (program, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    serde_json::from_str(&map::json(&map::build(&program)).unwrap()).unwrap()
}

pub fn unknown_reasons(source: &str) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), source).unwrap();
    let (program, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    program.all_unknowns().map(|u| u.reason.clone()).collect()
}

pub fn entry_guards(source: &str, instruction_name: &str) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), source).unwrap();
    let (program, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    program
        .entry_points
        .iter()
        .find(|e| e.name == instruction_name)
        .unwrap()
        .guards
        .iter()
        .map(|g| {
            let kind = serde_json::to_value(g.kind).unwrap();
            format!("{} {}", kind.as_str().unwrap(), g.detail)
        })
        .collect()
}

pub fn instruction<'m>(map: &'m Value, name: &str) -> &'m Value {
    map["instructions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["name"] == name)
        .unwrap_or_else(|| panic!("no instruction {name}: {map}"))
}

pub fn account<'m>(map: &'m Value, instruction_name: &str, name: &str) -> &'m Value {
    instruction(map, instruction_name)["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == name)
        .unwrap_or_else(|| panic!("no account {name}: {map}"))
}

pub fn account_names(map: &Value, instruction_name: &str) -> Vec<String> {
    instruction(map, instruction_name)["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap().to_string())
        .collect()
}

pub fn bound_to(map: &Value, instruction_name: &str, name: &str) -> Vec<String> {
    let mut out: Vec<String> = account(map, instruction_name, name)["bound_to"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            format!(
                "{} via {}",
                b["account"].as_str().unwrap(),
                b["via"].as_str().unwrap()
            )
        })
        .collect();
    out.sort();
    out
}

pub fn guard_lines(map: &Value, instruction_name: &str, name: &str) -> Vec<String> {
    account(map, instruction_name, name)["guards"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            format!(
                "{} {}",
                g["kind"].as_str().unwrap(),
                g["detail"].as_str().unwrap()
            )
        })
        .collect()
}
