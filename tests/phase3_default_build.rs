#![cfg(not(feature = "experimental"))]

use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::Value;
use suspect::map;
use suspect::scan::{FrameworkChoice, load_program};

#[cfg(not(feature = "experimental"))]
#[test]
fn default_build_rejects_non_anchor_frameworks_and_names_the_feature() {
    let cases: &[(&str, &str, &str, FrameworkChoice)] = &[
        (
            "src/lib.rs",
            "use solana_program::account_info::AccountInfo;
solana_program::entrypoint!(process_instruction);
pub fn process_instruction() {}",
            "native Solana",
            FrameworkChoice::Auto,
        ),
        (
            "src/lib.rs",
            "use pinocchio::entrypoint;
program_entrypoint!(process);
pub fn process() {}",
            "Pinocchio",
            FrameworkChoice::Auto,
        ),
        (
            "src/Vault.sol",
            "contract Vault { address owner; function withdraw() external {} }",
            "Solidity",
            FrameworkChoice::Auto,
        ),
        (
            "src/Vault.vy",
            "@external
def withdraw():
    pass
",
            "Vyper",
            FrameworkChoice::Auto,
        ),
        (
            "sources/vault.move",
            "module demo::vault { public fun withdraw() {} }",
            "Move",
            FrameworkChoice::Auto,
        ),
        (
            "src/lib.rs",
            "use cosmwasm_std::{DepsMut, Env, MessageInfo, Response};
pub fn execute(_d: DepsMut, _e: Env, _i: MessageInfo) -> Response { Response::new() }",
            "CosmWasm",
            FrameworkChoice::Auto,
        ),
        (
            "src/lib.rs",
            "#[program] pub mod m {}",
            "Solidity",
            FrameworkChoice::Solidity,
        ),
    ];

    for (rel, src, expected_label, choice) in cases {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(rel);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, src).unwrap();

        let err = load_program(dir.path(), *choice).unwrap_err();
        let msg = format!("{err:#}");
        assert!(
            msg.contains("--features experimental"),
            "error for {expected_label} must name --features experimental, got: {msg}"
        );
        assert!(
            msg.contains(expected_label),
            "error must name framework {expected_label}, got: {msg}"
        );
    }
}

#[cfg(not(feature = "experimental"))]
#[test]
fn mixed_anchor_and_native_entrypoint_reports_native_part_was_not_read() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(
        dir.path().join("src/lib.rs"),
        r#"
use anchor_lang::prelude::*;
declare_id!("11111111111111111111111111111111");

#[program]
pub mod mixed {
    use super::*;
    pub fn withdraw(ctx: Context<Withdraw>) -> Result<()> {
        **ctx.accounts.vault.to_account_info().try_borrow_mut_lamports()? -= 1;
        Ok(())
    }
}

#[derive(Accounts)]
pub struct Withdraw<'info> {
    #[account(mut, has_one = authority)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}

#[account]
pub struct Vault {
    pub authority: Pubkey,
}
"#,
    )
    .unwrap();
    std::fs::write(
        dir.path().join("src/native_entry.rs"),
        "solana_program::entrypoint!(process_instruction);
pub fn process_instruction() {}
",
    )
    .unwrap();

    let (program, warnings) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    assert!(
        warnings
            .iter()
            .any(|(_, w)| w.contains("native part was not read")
                && w.contains("--features experimental")),
        "expected warning saying native part was not read, got: {warnings:?}"
    );
    assert!(
        program
            .unknowns
            .iter()
            .any(|u| u.reason.contains("native part was not read")
                && u.reason.contains("--features experimental")),
        "expected program.unknowns saying native part was not read, got: {:?}",
        program.unknowns
    );
    let m = map::build(&program);
    assert_eq!(m.instructions.len(), 1);
    assert_eq!(m.instructions[0].name, "withdraw");

    let out = Command::new(env!("CARGO_BIN_EXE_suspect"))
        .args(["map", "--unresolved"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("native part was not read"),
        "CLI stderr must warn about unread native entrypoint, got: {stderr}"
    );
}

#[cfg(not(feature = "experimental"))]
#[test]
fn default_cli_exposes_only_map_diff_mcp() {
    let help = Command::new(env!("CARGO_BIN_EXE_suspect"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(help.status.success());
    let stdout = String::from_utf8_lossy(&help.stdout);
    for cmd in ["map", "diff", "mcp"] {
        assert!(stdout.contains(cmd), "help missing {cmd}: {stdout}");
    }
    for removed in ["scan", "falsify", "confirm", "explain", "card", "coverage"] {
        let res = Command::new(env!("CARGO_BIN_EXE_suspect"))
            .arg(removed)
            .output()
            .unwrap();
        assert!(
            !res.status.success(),
            "default build should not accept removed subcommand {removed}"
        );
    }
}

#[cfg(not(feature = "experimental"))]
#[test]
fn default_mcp_schema_lists_only_auto_and_anchor_frameworks() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_suspect-mcp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let req = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}
{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}
"#;
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(req.as_bytes())
        .unwrap();
    drop(child.stdin.take());
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let list_line = stdout.lines().nth(1).expect("tools/list response");
    let v: Value = serde_json::from_str(list_line).unwrap();
    let map_tool = v["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "suspect_map")
        .unwrap();
    let fw_enum: Vec<&str> = map_tool["inputSchema"]["properties"]["framework"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap())
        .collect();
    assert_eq!(fw_enum, vec!["auto", "anchor"]);
}
