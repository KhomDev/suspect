use serde_json::{Value, json};

use crate::map::Map;

const RULES: [(&str, &str); 5] = [
    (
        "suspect.map/unbound-account",
        "an account with no binding to anything in this instruction",
    ),
    (
        "suspect.map/no-signer",
        "an instruction that moves value, or calls another program, where no account is declared or checked as a signer",
    ),
    (
        "suspect.map/disagreement",
        "a relation that one instruction enforces and another writer of the same state type does not",
    ),
    (
        "suspect.map/body-not-resolved",
        "an instruction whose handler body was not resolved, so its checks were not read",
    ),
    (
        "suspect.map/blind-spot",
        "a stated limit of what the map examined",
    ),
];

fn location(file: &str, start: u32, end: u32) -> Value {
    json!({
        "physicalLocation": {
            "artifactLocation": { "uri": file.replace('\\', "/") },
            "region": { "startLine": start.max(1), "endLine": end.max(start).max(1) }
        }
    })
}

fn result(rule: &str, message: String, locations: Vec<Value>) -> Value {
    json!({
        "ruleId": rule,
        "level": "note",
        "message": { "text": message },
        "locations": locations,
    })
}

pub fn map_sarif(map: &Map) -> anyhow::Result<String> {
    let rules: Vec<Value> = RULES
        .iter()
        .map(|(id, text)| {
            json!({
                "id": id,
                "shortDescription": { "text": text },
                "defaultConfiguration": { "level": "note" },
            })
        })
        .collect();

    let mut results = Vec::new();
    for ins in &map.instructions {
        if !ins.body_resolved {
            results.push(result(
                "suspect.map/body-not-resolved",
                format!(
                    "instruction {}: body not resolved: this instruction's accounts are listed, its checks are not",
                    ins.name
                ),
                vec![location(&ins.span.file, ins.span.start, ins.span.end)],
            ));
        }
        for a in &ins.accounts {
            if a.unbound {
                results.push(result(
                    "suspect.map/unbound-account",
                    format!(
                        "instruction {}: account {} ({}) has no binding to anything",
                        ins.name, a.name, a.kind
                    ),
                    vec![location(&a.span.file, a.span.start, a.span.end)],
                ));
            }
        }
        if let Some(n) = &ins.no_signer {
            results.push(result(
                "suspect.map/no-signer",
                format!("instruction {}: no signer: {}", ins.name, n.note),
                vec![location(&n.span.file, n.span.start, n.span.end)],
            ));
        }
    }
    for d in &map.disagreements {
        let locations = map
            .instructions
            .iter()
            .filter(|i| d.enforced_in.contains(&i.name) || d.missing_in.contains(&i.name))
            .map(|i| location(&i.span.file, i.span.start, i.span.end))
            .collect();
        results.push(result(
            "suspect.map/disagreement",
            format!(
                "{}: {}; enforced in: {}; missing in: {}. {}",
                d.state_type,
                d.relation,
                d.enforced_in.join(", "),
                d.missing_in.join(", "),
                d.note
            ),
            locations,
        ));
    }
    for spot in &map.blind_spots {
        results.push(result(
            "suspect.map/blind-spot",
            format!("blind spot: {spot}"),
            Vec::new(),
        ));
    }

    let doc = json!({
        "$schema": "https://docs.oasis-open.org/sarif/sarif/v2.1.0/os/schemas/sarif-schema-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": { "driver": {
                "name": map.tool.name,
                "version": map.tool.version,
                "informationUri": "https://github.com/KhomDev/suspect",
                "rules": rules
            }},
            "invocations": [{
                "executionSuccessful": true,
                "properties": {
                    "schema": map.schema,
                    "framework": map.framework,
                    "summary": map.summary,
                }
            }],
            "results": results
        }]
    });
    let mut s = serde_json::to_string_pretty(&doc)?;
    s.push('\n');
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchor_map(files: &[(&str, &str)]) -> crate::map::Map {
        let files: Vec<(String, String)> = files
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        crate::map::build(&crate::frontend::anchor::parse_files(&files, None))
    }

    fn native_map(src: &str) -> crate::map::Map {
        let p = crate::frontend::native::parse_files(
            &[("src/lib.rs".to_string(), src.to_string())],
            crate::ir::Framework::Native,
            None,
        );
        crate::map::build(&p)
    }

    fn results(m: &crate::map::Map) -> Vec<Value> {
        let v: Value = serde_json::from_str(&map_sarif(m).unwrap()).unwrap();
        v["runs"][0]["results"].as_array().unwrap().clone()
    }

    fn rule_ids(rs: &[Value]) -> Vec<String> {
        rs.iter()
            .map(|r| r["ruleId"].as_str().unwrap().to_string())
            .collect()
    }

    const NATIVE: &str = r#"
use solana_program::{account_info::{next_account_info, AccountInfo}, entrypoint::ProgramResult, pubkey::Pubkey};
solana_program::entrypoint!(process_instruction);
pub fn process_instruction(program_id: &Pubkey, accounts: &[AccountInfo], input: &[u8]) -> ProgramResult {
    let instruction = DemoInstruction::unpack(input)?;
    match instruction {
        DemoInstruction::Deposit => deposit(program_id, accounts),
        DemoInstruction::External => external_handler(program_id, accounts),
        _ => Err(ProgramError::InvalidInstructionData),
    }
}
fn deposit(_p: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    let mut d = vault_info.data.borrow_mut();
    d[0] = 1;
    Ok(())
}
"#;

    #[test]
    fn unresolved_bodies_and_unbound_accounts_are_reported_at_their_own_lines() {
        let m = native_map(NATIVE);
        let rs = results(&m);
        let unresolved: Vec<&Value> = rs
            .iter()
            .filter(|r| r["ruleId"] == "suspect.map/body-not-resolved")
            .collect();
        assert_eq!(unresolved.len(), 1, "{:?}", rule_ids(&rs));
        assert!(
            unresolved[0]["message"]["text"]
                .as_str()
                .unwrap()
                .starts_with("instruction External:"),
            "{}",
            unresolved[0]
        );
        let loc = &unresolved[0]["locations"][0]["physicalLocation"];
        assert_eq!(loc["artifactLocation"]["uri"], "src/lib.rs");
        assert_eq!(loc["region"]["startLine"], 8);
        assert_eq!(loc["region"]["endLine"], 8);

        let unbound: Vec<&Value> = rs
            .iter()
            .filter(|r| r["ruleId"] == "suspect.map/unbound-account")
            .collect();
        assert_eq!(unbound.len(), 1, "{:?}", rule_ids(&rs));
        let loc = &unbound[0]["locations"][0]["physicalLocation"];
        assert_eq!(loc["artifactLocation"]["uri"], "src/lib.rs");
        assert_eq!(loc["region"]["startLine"], 14);
    }

    #[test]
    fn a_location_never_starts_before_line_one_and_never_ends_before_it_starts() {
        assert_eq!(
            location("a\\b.rs", 0, 0),
            serde_json::json!({
                "physicalLocation": {
                    "artifactLocation": { "uri": "a/b.rs" },
                    "region": { "startLine": 1, "endLine": 1 }
                }
            })
        );
        assert_eq!(
            location("src/lib.rs", 9, 3)["physicalLocation"]["region"],
            serde_json::json!({ "startLine": 9, "endLine": 9 })
        );
        assert_eq!(
            location("src\\lib.rs", 2, 4)["physicalLocation"]["artifactLocation"]["uri"],
            "src/lib.rs"
        );
    }

    #[test]
    fn a_disagreement_points_at_every_instruction_that_enforces_or_misses_it() {
        let m = anchor_map(&[
            (
                "src/lib.rs",
                r#"
use anchor_lang::prelude::*;
mod a;
mod b;
#[program]
pub mod demo {
    use super::*;
    pub fn withdraw(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
        a::withdraw(ctx, amount)
    }
    pub fn drain(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
        b::withdraw(ctx, amount)
    }
}
#[derive(Accounts)]
pub struct Withdraw<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub total: u64, pub authority: Pubkey }
"#,
            ),
            (
                "src/a.rs",
                r#"
use anchor_lang::prelude::*;
use crate::Withdraw;
pub fn withdraw(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
    require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key());
    ctx.accounts.vault.total -= amount;
    Ok(())
}
"#,
            ),
            (
                "src/b.rs",
                r#"
use anchor_lang::prelude::*;
use crate::Withdraw;
pub fn withdraw(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
    ctx.accounts.vault.total -= amount;
    Ok(())
}
"#,
            ),
        ]);
        assert_eq!(m.disagreements.len(), 1, "{:?}", m.disagreements);
        let d = &m.disagreements[0];
        assert!(
            !d.enforced_in.is_empty() && !d.missing_in.is_empty(),
            "{d:?}"
        );
        let rs = results(&m);
        let dis: Vec<&Value> = rs
            .iter()
            .filter(|r| r["ruleId"] == "suspect.map/disagreement")
            .collect();
        assert_eq!(dis.len(), 1, "{:?}", rule_ids(&rs));
        let mut want: Vec<(String, u64)> = m
            .instructions
            .iter()
            .filter(|i| d.enforced_in.contains(&i.name) || d.missing_in.contains(&i.name))
            .map(|i| (i.span.file.clone(), i.span.start as u64))
            .collect();
        let mut got: Vec<(String, u64)> = dis[0]["locations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| {
                (
                    l["physicalLocation"]["artifactLocation"]["uri"]
                        .as_str()
                        .unwrap()
                        .to_string(),
                    l["physicalLocation"]["region"]["startLine"]
                        .as_u64()
                        .unwrap(),
                )
            })
            .collect();
        want.sort();
        got.sort();
        assert!(want.len() >= 2, "{want:?}");
        assert_eq!(got, want, "{d:?}");
    }
}
