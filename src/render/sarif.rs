use serde_json::{Value, json};

use crate::diff::{self, Diff};
use crate::map::Map;
use crate::run::Tool;

const DIFF_NOT_READ: &str = "suspect.diff/not-read";
const MAP_RULES: [(&str, &str); 7] = [
    (
        "suspect.map/caller-checked-account",
        "an account checked only against a value the caller passes, not another account or constant",
    ),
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
        "suspect.map/not-read",
        "source that was not read, so nothing is said about it",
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
            } else if let Some(g) = a.checked_only_against_caller() {
                results.push(result(
                    "suspect.map/caller-checked-account",
                    format!(
                        "instruction {}: account {} ({}) is compared only with a value the caller passes (`{}`)",
                        ins.name, a.name, a.kind, g.detail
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
        let locations = d
            .missing_in
            .iter()
            .chain(&d.sometimes_in)
            .chain(&d.enforced_in)
            .map(|site| location(&site.span.file, site.span.start, site.span.end))
            .collect();
        let enforced: Vec<&str> = d
            .enforced_in
            .iter()
            .map(|s| s.instruction.as_str())
            .collect();
        let without: String = d
            .places_without_it()
            .into_iter()
            .map(|(title, names)| format!("; {title}: {}", names.join(", ")))
            .collect();
        results.push(result(
            "suspect.map/disagreement",
            format!(
                "{}: {}; always enforced in: {}{without}. {}",
                d.state_type,
                d.relation,
                enforced.join(", "),
                d.note
            ),
            locations,
        ));
    }
    for file in &map.not_read {
        results.push(result(
            "suspect.map/not-read",
            format!("not read: {file}"),
            Vec::new(),
        ));
    }
    for spot in &map.blind_spots {
        results.push(result(
            "suspect.map/blind-spot",
            format!("blind spot: {spot}"),
            Vec::new(),
        ));
    }

    let rules = MAP_RULES.map(|(id, text)| rule(id.to_string(), text));
    document(
        &map.tool,
        &rules,
        json!({
            "schema": map.schema,
            "framework": map.framework,
            "support": map.support,
            "summary": map.summary,
        }),
        results,
    )
}

pub fn diff_sarif(diff: &Diff) -> anyhow::Result<String> {
    let id = |kind| format!("suspect.diff/{}", diff::kind_name(kind));
    let mut rules = diff::SECTIONS
        .map(|(kind, title)| rule(id(kind), title))
        .to_vec();
    rules.push(rule(DIFF_NOT_READ.to_string(), diff::FILES_NOT_READ));
    let unread = diff::files_not_read(diff).map(|(version, file)| {
        result(
            DIFF_NOT_READ,
            format!("{version} version: {}: {}", file.file, file.reason),
            vec![location(&file.file, 1, 1)],
        )
    });
    let results = diff
        .changes
        .iter()
        .map(|change| {
            let mut message = diff::instructions(change);
            for part in [Some(diff::headline(change)), change.reason.clone()]
                .into_iter()
                .flatten()
                .filter(|part| !part.is_empty())
            {
                message.push_str(": ");
                message.push_str(&part);
            }
            let at = change.new_span.as_ref().or(change.old_span.as_ref());
            result(
                &id(change.kind),
                message,
                at.map(|s| location(&s.file, s.start, s.end))
                    .into_iter()
                    .collect(),
            )
        })
        .chain(unread)
        .collect();
    document(
        &diff.tool,
        &rules,
        json!({
            "schema": diff.schema,
            "framework": diff.framework,
            "support": diff.support,
            "old": diff.old,
            "new": diff.new,
        }),
        results,
    )
}

fn rule(id: String, text: &str) -> Value {
    json!({
        "id": id,
        "shortDescription": { "text": text },
        "defaultConfiguration": { "level": "note" },
    })
}

fn document(
    tool: &Tool,
    rules: &[Value],
    properties: Value,
    results: Vec<Value>,
) -> anyhow::Result<String> {
    let doc = json!({
        "$schema": "https://docs.oasis-open.org/sarif/sarif/v2.1.0/os/schemas/sarif-schema-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": { "driver": {
                "name": tool.name,
                "version": tool.version,
                "informationUri": "https://github.com/KhomDev/suspect",
                "rules": rules
            }},
            "invocations": [{
                "executionSuccessful": true,
                "properties": properties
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

    #[cfg(feature = "experimental")]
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

    #[cfg(feature = "experimental")]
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

    #[cfg(feature = "experimental")]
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
        let mut want: Vec<(String, u64)> = d
            .enforced_in
            .iter()
            .chain(&d.missing_in)
            .map(|at| (at.span.file.clone(), at.span.start as u64))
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
