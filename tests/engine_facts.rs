use std::collections::BTreeSet;

use suspect::checks::{Check, Enforcement, Unresolved};
use suspect::ir::EntryPoint;
use suspect::scan::{FrameworkChoice, load_program};

fn names(accounts: &BTreeSet<String>) -> String {
    accounts.iter().cloned().collect::<Vec<_>>().join(",")
}

fn check_line(check: &Check) -> String {
    let mut out = format!("{:?} {:?}: {}", check.at, check.kind, check.text);
    if let Some(on) = &check.declared_on {
        out += &format!(" @{on}");
    }
    if !check.identifies.is_empty() {
        out += &format!(" | is {}", names(&check.identifies));
    }
    if !check.identifies_in_some.is_empty() {
        out += &format!(" | may be {}", names(&check.identifies_in_some));
    }
    if !check.compares_the_key_of.is_subset(&check.identifies) {
        out += &format!(" | reads the key of {}", names(&check.compares_the_key_of));
    }
    for bond in &check.bonds {
        out += &format!(" | {}~{} {}", bond.accounts.0, bond.accounts.1, bond.via);
    }
    if let Some(signer) = &check.signer {
        out += &format!(" | signs {signer}");
    }
    match &check.enforcement {
        Enforcement::Always => {}
        Enforcement::Sometimes { condition, .. } => out += &format!(" | if {condition}"),
        Enforcement::Unknown { reason } => out += &format!(" | unknown: {reason}"),
    }
    out
}

fn gap_line(gap: &Unresolved) -> String {
    let signer = if gap.may_check_signer {
        " or signer"
    } else {
        ""
    };
    format!("? {} | {}{signer}", gap.reason, names(&gap.accounts))
}

fn entry(source: &str) -> EntryPoint {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), source).unwrap();
    let (program, _) = load_program(dir.path(), FrameworkChoice::Anchor).unwrap();
    let found = program.entry_points.iter().find(|ep| ep.name == "go");
    found
        .unwrap_or_else(|| panic!("no instruction in {source}"))
        .clone()
}

fn lines_of(source: &str) -> Vec<String> {
    let report = entry(source).checks.unwrap();
    let gaps = report.unresolved.iter().map(gap_line);
    let mut out: Vec<String> = report.checks.iter().map(check_line).chain(gaps).collect();
    out.sort();
    out
}

const CASES: &str = "tests/engine_cases.txt";
const TITLE: &str = "## ";
const ITEMS: &str = "-- items";
const FIELDS: &str = "-- accounts";
const FACTS: &str = "-- facts";

const PROGRAM: &str = "use anchor_lang::prelude::*;
#[program] pub mod p { use super::*;
#[ACCESS]
pub fn go(ctx: Context<Go>, n: u64, key: Pubkey) -> Result<()> {
BODY
}
}
#[derive(Accounts)] pub struct Go<'info> {
ACCOUNTS
}
#[account] pub struct Vault { pub admin: Pubkey, pub owner: Pubkey, pub total: u64, pub open: bool,
    pub keys: Vec<Pubkey>, pub pair: [Pubkey; 2], pub inner: Inner }
#[account] pub struct Config { pub verifier: Pubkey, pub admin: Pubkey }
pub struct Inner { pub boss: Pubkey, pub level: u8 }
ITEMS
";

const ACCOUNTS: &str = "#[account(mut)] pub vault: Account<'info, Vault>,
pub config: Account<'info, Config>,
pub token: Account<'info, TokenAccount>,
pub mint: Account<'info, Mint>,
pub who: UncheckedAccount<'info>,
pub other: UncheckedAccount<'info>,";

struct Case {
    given: String,
    facts: Vec<String>,
}

impl Case {
    fn part(&self, name: &str) -> Option<String> {
        let mut inside = false;
        let mut out = Vec::new();
        for line in self.given.lines() {
            if line.starts_with("-- ") || line.starts_with(TITLE) {
                inside = line == name;
            } else if inside {
                out.push(line);
            }
        }
        (!out.is_empty()).then(|| out.join("\n"))
    }

    fn body(&self) -> String {
        let lines = self.given.lines().skip(1);
        let body: Vec<&str> = lines.take_while(|line| !line.starts_with("-- ")).collect();
        body.join("\n")
    }

    fn source(&self) -> String {
        let body = self.body();
        let ends_itself = body.contains("//ends");
        let body = if ends_itself { body } else { body + "\nOk(())" };
        let access = self.part("-- access");
        let access = access.map_or(String::new(), |a| format!("#[access_control({a})]"));
        PROGRAM
            .replace("#[ACCESS]", &access)
            .replace("BODY", &body)
            .replace(
                "ACCOUNTS",
                &self.part(FIELDS).unwrap_or(ACCOUNTS.to_string()),
            )
            .replace("ITEMS", &self.part(ITEMS).unwrap_or_default())
            .replace("@ ", "\0")
            .replace('@', "ctx.accounts.")
            .replace('\0', "@ ")
    }

    fn found(&self) -> Vec<String> {
        let mut out = lines_of(&self.source());
        if self.part(FIELDS).is_none() {
            out.retain(|line| !line.starts_with("Attribute"));
        }
        out
    }
}

fn cases(text: &str) -> Vec<Case> {
    let starts = text.match_indices(TITLE).map(|(at, _)| at);
    let ends = starts.clone().skip(1).chain([text.len()]);
    starts
        .zip(ends)
        .map(|(start, end)| {
            let (given, facts) = text[start..end]
                .split_once(FACTS)
                .unwrap_or((&text[start..end], ""));
            Case {
                given: given.trim_end().to_string(),
                facts: facts.trim().lines().map(str::to_string).collect(),
            }
        })
        .collect()
}

#[test]
fn every_case_gives_exactly_the_facts_written_under_it() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(CASES);
    let text = std::fs::read_to_string(&path).unwrap().replace('\r', "");
    let cases = cases(&text);
    if std::env::var("UPDATE_GOLDEN").is_ok() {
        let written: Vec<String> = cases
            .iter()
            .map(|case| format!("{}\n{FACTS}\n{}\n", case.given, case.found().join("\n")))
            .collect();
        std::fs::write(&path, written.join("\n")).unwrap();
        return;
    }
    let wrong: Vec<String> = cases
        .iter()
        .filter(|case| case.found() != case.facts)
        .map(|case| format!("{}\nfound:\n{}", case.given, case.found().join("\n")))
        .collect();
    assert!(cases.len() > 100, "{} cases", cases.len());
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}
