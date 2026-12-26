use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, anyhow, bail};
use clap::{Args, Parser, Subcommand};

use crate::render;
use crate::scan::{self, FrameworkChoice};

#[derive(Parser)]
#[command(
    name = "suspect",
    version,
    about = "Account-constraint map for Solana, Foundry (Solidity), Titanoboa/Moccasin (Vyper), Move (Sui/Aptos), and CosmWasm programs. Never a verdict."
)]
pub struct Cli {
    #[command(subcommand)]
    pub cmd: Cmd,
}

#[derive(Subcommand)]
pub enum Cmd {
    #[command(about = "Scan a target tree and print ranked hypotheses")]
    Scan(ScanArgs),
    #[command(about = "Explain why a generator exists and how it can be wrong")]
    Explain { id: String },
    #[command(about = "Emit the falsifier and the realism-gate/priorart hand-off for a hypothesis")]
    Falsify(FalsifyArgs),
    #[command(about = "Run the experiment a hypothesis names (Route L). Never a verdict")]
    Confirm(ConfirmArgs),
    #[command(about = "Print a bounded question card for a hypothesis")]
    Card(CardArgs),
    #[command(about = "Kill ledger (local, append-only). Not implemented in this build")]
    Ledger {
        #[command(subcommand)]
        cmd: LedgerCmd,
    },
    #[command(about = "Print only the coverage map")]
    Coverage(ScanArgs),
    #[command(
        about = "Print the account-constraint map: every account, the constraints and guards bound to it and where each was enforced, the accounts with no binding, and the cross-instruction disagreements. Never a verdict"
    )]
    Map(MapArgs),
}

#[derive(Args)]
pub struct MapArgs {
    #[arg(help = "Target directory or file")]
    #[arg(default_value = ".")]
    pub target: PathBuf,
    #[arg(
        help = "Framework/frontend: auto|anchor|native|pinocchio|foundry|solidity|vyper|moccasin|move|sui|aptos|cosmwasm"
    )]
    #[arg(long, alias = "frontend", default_value = "auto")]
    pub framework: String,
    #[arg(long, group = "format")]
    pub json: bool,
    #[arg(long, group = "format")]
    pub text: bool,
    #[arg(
        long,
        group = "format",
        help = "Emit the map as SARIF 2.1.0; every result is level note"
    )]
    pub sarif: bool,
}

#[derive(Args, Clone)]
pub struct ScanArgs {
    #[arg(help = "Target directory or file")]
    #[arg(default_value = ".")]
    pub target: PathBuf,
    #[arg(
        help = "Framework/frontend: auto|anchor|native|pinocchio|foundry|solidity|vyper|moccasin|move|sui|aptos|cosmwasm"
    )]
    #[arg(long, alias = "frontend", default_value = "auto")]
    pub framework: String,
    #[arg(help = "Top-K budget")]
    #[arg(long, default_value_t = 25)]
    pub budget: usize,
    #[arg(
        help = "Also emit hypotheses from generators that are gated off by default. Each such hypothesis carries `experimental: true` and its gate numbers"
    )]
    #[arg(long)]
    pub experimental: bool,
    #[arg(help = "priorart dossier (suspect.dossier demotion; not read in this build)")]
    #[arg(long)]
    pub dossier: Option<PathBuf>,
    #[arg(help = "Fork-diff prior, `repo@commit` (not used in this build)")]
    #[arg(long)]
    pub upstream: Option<String>,
    #[arg(help = "Kill ledger path (not used in this build)")]
    #[arg(long)]
    pub ledger: Option<PathBuf>,
    #[arg(help = "Print the IR JSON instead of a run")]
    #[arg(long = "dump-ir")]
    pub dump_ir: bool,
    #[arg(
        help = "Generator parameter override, `name=value` (repeatable). See `data/generator_params.json` for the names and their meanings"
    )]
    #[arg(long = "param", value_name = "NAME=VALUE")]
    pub param: Vec<String>,
    #[arg(help = "A JSON file of generator parameters (`{\"SX06.min_support\": 5}`)")]
    #[arg(long)]
    pub params: Option<PathBuf>,
    #[arg(long, group = "format")]
    pub json: bool,
    #[arg(long, group = "format")]
    pub sarif: bool,
    #[arg(long, group = "format")]
    pub text: bool,
}

#[derive(Args)]
pub struct ConfirmArgs {
    #[arg(help = "Hypothesis id from a run")]
    pub id: String,
    #[arg(help = "Program tree to rescan")]
    #[arg(long, default_value = ".")]
    pub program: PathBuf,
    #[arg(help = "Built program binary (.so). When omitted, target/deploy/*.so is tried")]
    #[arg(long)]
    pub so: Option<PathBuf>,
    #[arg(help = "Directory for the generated harness and the JSON result")]
    #[arg(long)]
    pub emit: PathBuf,
    #[arg(
        help = "Where this runs: public-ci | local. Recorded in the result; it does not check or restrict the target yet"
    )]
    #[arg(long)]
    pub location: String,
    #[arg(long, default_value_t = 200)]
    pub budget: usize,
    #[arg(help = "Include gated-off generators when resolving the hypothesis id")]
    #[arg(long, default_value_t = true)]
    pub experimental: bool,
    #[arg(help = "Write the harness but do not compile or run it")]
    #[arg(long)]
    pub emit_only: bool,
}

#[derive(Args)]
pub struct FalsifyArgs {
    #[arg(help = "Hypothesis id from a run")]
    pub id: String,
    #[arg(help = "Directory to emit FALSIFY.md, claims.yaml, the skeleton and the stub")]
    #[arg(long)]
    pub emit: PathBuf,
    #[arg(help = "Target tree to rescan for the hypothesis")]
    #[arg(long, default_value = ".")]
    pub target: PathBuf,
    #[arg(long, alias = "frontend", default_value = "auto")]
    pub framework: String,
    #[arg(long, default_value_t = 200)]
    pub budget: usize,
}

#[derive(Args)]
pub struct CardArgs {
    pub id: String,
    #[arg(long, default_value = ".")]
    pub target: PathBuf,
    #[arg(long, alias = "frontend", default_value = "auto")]
    pub framework: String,
    #[arg(long, default_value_t = 200)]
    pub budget: usize,
}

#[derive(Subcommand)]
pub enum LedgerCmd {
    Kill {
        id: String,
        #[arg(long)]
        reason: String,
    },
    Promote {
        id: String,
    },
    Import {
        #[arg(long)]
        file: PathBuf,
    },
    Show,
}

pub fn main_entry() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("suspect: {e:#}");
            ExitCode::from(2)
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.cmd {
        Cmd::Scan(args) => cmd_scan(args, false),
        Cmd::Coverage(args) => cmd_scan(args, true),
        Cmd::Explain { id } => {
            println!("{}", explain(&id)?);
            Ok(())
        }
        Cmd::Falsify(args) => cmd_falsify(args),
        Cmd::Confirm(args) => cmd_confirm(args),
        Cmd::Card(args) => cmd_card(args),
        Cmd::Map(args) => cmd_map(args),
        Cmd::Ledger { cmd } => cmd_ledger(cmd),
    }
}

fn cmd_map(args: MapArgs) -> Result<()> {
    let fw = framework(&args.framework)?;
    let (program, warnings) = scan::load_program(&args.target, fw)?;
    for (path, msg) in &warnings {
        eprintln!("warning: {path}: {msg}");
    }
    let map = crate::map::build(&program);
    if args.json {
        print!("{}", crate::map::json(&map)?);
    } else if args.sarif {
        print!("{}", render::sarif::map_sarif(&map)?);
    } else {
        print!("{}", crate::map::text(&map));
    }
    Ok(())
}

fn framework(s: &str) -> Result<FrameworkChoice> {
    FrameworkChoice::parse(s).ok_or_else(|| {
        anyhow!("unknown framework {s:?}; expected auto|anchor|native|pinocchio|foundry|solidity|vyper|moccasin|move|sui|aptos|cosmwasm")
    })
}

fn cmd_scan(args: ScanArgs, coverage_only: bool) -> Result<()> {
    let mut overrides =
        crate::params::parse_assignments(&args.param).map_err(|e| anyhow!("{e}"))?;
    if let Some(path) = &args.params {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read --params {}", path.display()))?;
        overrides.extend(crate::params::parse_json(&text).map_err(|e| anyhow!("{e}"))?);
    }
    crate::params::install(overrides).map_err(|e| anyhow!("{e}"))?;
    if args.dossier.is_some() || args.upstream.is_some() || args.ledger.is_some() {
        eprintln!(
            "note: --dossier, --upstream and --ledger are accepted but not applied in this build"
        );
    }
    let fw = framework(&args.framework)?;
    let (run, program, warnings) =
        scan::scan_with(&args.target, fw, args.budget, args.experimental)?;
    for (path, msg) in &warnings {
        eprintln!("warning: {path}: {msg}");
    }

    if args.dump_ir {
        let mut s = serde_json::to_string_pretty(&program)?;
        s.push('\n');
        print!("{s}");
        return Ok(());
    }

    if coverage_only {
        if args.json {
            // Same envelope as `run` and `map`, so every document this tool
            // prints names its own contract version.
            let doc = serde_json::json!({
                "schema": crate::coverage::SCHEMA,
                "tool": { "name": "suspect", "version": crate::VERSION },
                "coverage": run.coverage,
            });
            let mut s = serde_json::to_string_pretty(&doc)?;
            s.push('\n');
            print!("{s}");
            return Ok(());
        }
        println!("{}", run.coverage.summary);
        for row in &run.coverage.rows {
            let state = if let Some(r) = &row.not_examined_reason {
                if r.starts_with("read by the map") {
                    r.clone()
                } else {
                    format!("not read: {r}")
                }
            } else if row.parked {
                "parked".to_string()
            } else {
                "examined".to_string()
            };
            println!("{:<24} {}", row.entry_point, state);
        }
        return Ok(());
    }

    let out = if args.json {
        render::json(&run)?
    } else if args.sarif {
        render::sarif(&run)?
    } else if !args.experimental && crate::gate::enabled_ids().is_empty() {
        render::text_map_first(&run, &crate::map::build(&program))
    } else {
        render::text(&run)
    };
    print!("{out}");
    Ok(())
}

fn cmd_confirm(args: ConfirmArgs) -> Result<()> {
    let location = crate::confirm::Location::parse(&args.location)?;
    let result = crate::confirm::confirm(crate::confirm::ConfirmArgs {
        id: args.id,
        program: args.program,
        so: args.so,
        emit: args.emit.clone(),
        location,
        budget: args.budget,
        experimental: args.experimental,
        emit_only: args.emit_only,
    })?;
    std::fs::create_dir_all(&args.emit)?;
    let path = args.emit.join("confirm.json");
    let mut s = serde_json::to_string_pretty(&result)?;
    s.push('\n');
    std::fs::write(&path, &s)?;
    print!("{s}");
    Ok(())
}

fn cmd_falsify(args: FalsifyArgs) -> Result<()> {
    let fw = framework(&args.framework)?;
    let (run, program, _w) = scan::scan_with(&args.target, fw, args.budget, true)?;
    crate::falsify::emit(&run, program.framework, &args.id, &args.emit)
        .with_context(|| format!("falsify {}", args.id))?;
    println!("wrote falsifier for {} to {}", args.id, args.emit.display());
    Ok(())
}

fn cmd_card(args: CardArgs) -> Result<()> {
    let fw = framework(&args.framework)?;
    let (run, program, _w) = scan::scan_with(&args.target, fw, args.budget, true)?;
    let h = run
        .hypotheses
        .iter()
        .chain(run.parked.iter())
        .find(|h| h.id == args.id)
        .ok_or_else(|| anyhow!("hypothesis id {} is not in this run", args.id))?;
    let card = serde_json::json!({
        "schema": "suspect.card/v1",
        "tool": { "name": "suspect", "version": crate::VERSION },
        "hypothesis": h,
        "answer_schema": {
            "supported": "the hypothesis holds",
            "refuted": "reason class: by-design | unreachable | out-of-scope | duplicate",
            "unclear": "not enough evidence",
        },
        "framework": format!("{:?}", program.framework),
    });
    println!("{}", serde_json::to_string_pretty(&card)?);
    Ok(())
}

fn cmd_ledger(cmd: LedgerCmd) -> Result<()> {
    match cmd {
        LedgerCmd::Show => bail!("ledger support is not implemented in this build"),
        LedgerCmd::Kill { .. } => bail!("ledger support is not implemented in this build"),
        LedgerCmd::Promote { .. } => bail!("ledger support is not implemented in this build"),
        LedgerCmd::Import { .. } => bail!("ledger support is not implemented in this build"),
    }
}

pub fn explain(id: &str) -> Result<String> {
    let text = match id {
        "SX01" => {
            "SX01 constraint lattice (cross-instruction consistency diff).\n\
             Why: most Solana access-control bugs are an instruction that writes a shared \
             account while a sibling instruction checks a relation it skips. The program \
             disagrees with itself; the deviant instruction is the hypothesis.\n\
             How it can be wrong: the relation may be enforced in a helper the frontend did \
             not follow; the `has_one` field names may differ per instruction; two logical \
             accounts may share a type and be conflated (returned as one type-level diff)."
        }
        "SX02" => {
            "SX02 missing-constraint baseline.\n\
             Why: each account role needs a minimum constraint set (owner/discriminator for \
             writable state, canonical bump for a PDA, a signer bound to an authority field). \
             SX02 compares what the role needs with what the instruction enforces.\n\
             How it can be wrong: Anchor's typed deserialiser already enforces owner and \
             discriminator; the baseline is only meaningful for untyped accounts and missing \
             relations. A manually written `require!` the frontend did not model can enforce \
             the same check."
        }
        "SX06" => {
            "SX06 deviant co-update mining.\n\
             Why: Engler et al. (SOSP 2001) on DeFi state. Mine co-update rules from the \
             program's own write sets; the entry point that writes one and not the other is \
             a shadow-accounting hypothesis. Rules with support < 3 are not used.\n\
             How it can be wrong: the two fields may be independent by design on that path; \
             the write may happen in a helper not followed; a small program yields no rule."
        }
        "SX07" => {
            "SX07 rounding direction on value paths.\n\
             Why: integer arithmetic truncates, and the direction decides who pays for it. A \
             division whose truncated quotient is multiplied afterwards (`(a / b) * c`) is \
             short by up to `c - 1` units per call, and an unchecked `as uN` cast of a quotient \
             throws away the high bits. Both are silent, repeatable losses on a value path.\n\
             How it can be wrong: the truncation may be intended and unclaimable (a metric, or \
             a bootstrap branch); the multiply-first form may overflow and rounding down first \
             is the documented floor; a bound check before the cast is not modelled as a guard."
        }
        "SX08" => {
            "SX08 lifecycle and initialisation.\n\
             Why: an account that can be re-initialised, revived after close, pre-funded before \
             create, or grown without writing the new bytes hands a caller state the program \
             believes it controls.\n\
             How it can be wrong: Anchor >= 0.29 zeroes a closed account's data and the runtime \
             zeroes realloc'd bytes, so those two shapes are often false; `init_if_needed` is \
             usually deliberate, and a lamport guard written in a helper may be missed."
        }
        "SX21" => {
            "SX21 privileged-state and authority lifecycle.\n\
             Why: an authority slot a program stores and later trusts must be writable only by \
             its current holder, and a mint or freeze authority a sibling migration path \
             revokes was meant to be revoked on the creation path too.\n\
             How it can be wrong: the authorisation may live in a helper the frontend did not \
             follow, a field named like an authority may hold something else, a multisig or \
             program-signed holder is legitimate, and rule 2 reads the handler text for a \
             `set_authority(.., None)` revoke rather than the IR."
        }
        "SX22" => {
            "SX22 account mutability.\n\
             Why: an account a path must write can be accepted read-only, and an account it must \
             not write can be handed to a CPI as writable. Either way the path fails or the \
             write is silently skipped while the program records it as done.\n\
             How it can be wrong: the callee may validate its own metas (a hard error, not a \
             silent skip); a read-only handle on a `mut` account can be deliberate; rules 2 and \
             3 read the anchor-v2 `cpi_handle`/`cpi_handle_mut` accessors, so a program on the \
             older `.to_account_info()` API is silent rather than clean."
        }
        other => bail!(
            "unknown generator id {other:?}; this build implements {}",
            crate::generators::implemented_ids().join(", ")
        ),
    };
    Ok(text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explain_known_and_unknown() {
        assert!(explain("SX01").unwrap().contains("constraint lattice"));
        assert!(explain("SX99").is_err());
    }

    #[test]
    fn every_implemented_generator_explains_itself() {
        for id in crate::generators::implemented_ids() {
            let text = explain(id).unwrap_or_else(|e| panic!("{id}: {e}"));
            assert!(text.starts_with(id), "{id}: {text}");
            assert!(
                text.contains("How it can be wrong"),
                "{id} must say how it can be wrong"
            );
        }
    }

    #[test]
    fn framework_parser() {
        assert_eq!(framework("auto").unwrap(), FrameworkChoice::Auto);
        assert!(framework("cobol").is_err());
    }
}
