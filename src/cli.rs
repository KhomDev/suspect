use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::anyhow;
use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};

use crate::diff::{self, ChangeKind};
use crate::render;
use crate::scan::{self, FrameworkChoice};

#[derive(Parser)]
#[command(
    name = "suspect",
    version,
    about = if cfg!(feature = "experimental") { "Maps which checks bind each account in an Anchor program, and shows when a change removes one. It asks questions; it never gives a verdict. Other frameworks are experimental." } else { "Maps which checks bind each account in an Anchor program, and shows when a change removes one. It asks questions; it never gives a verdict." }
)]
pub struct Cli {
    #[command(subcommand)]
    pub cmd: Cmd,
}

#[derive(Subcommand)]
pub enum Cmd {
    #[cfg(feature = "experimental")]
    #[command(hide = true)]
    #[command(about = "Experimental and frozen: print ranked hypotheses for a target tree")]
    Scan(ScanArgs),
    #[cfg(feature = "experimental")]
    #[command(hide = true)]
    #[command(
        about = "Experimental and frozen: explain why a generator exists and how it can be wrong"
    )]
    Explain { id: String },
    #[cfg(feature = "experimental")]
    #[command(hide = true)]
    #[command(about = "Experimental and frozen: emit the falsifier for a hypothesis")]
    Falsify(FalsifyArgs),
    #[cfg(feature = "experimental")]
    #[command(hide = true)]
    #[command(about = "Experimental and frozen: run the experiment a hypothesis names")]
    Confirm(ConfirmArgs),
    #[cfg(feature = "experimental")]
    #[command(hide = true)]
    #[command(about = "Experimental and frozen: print a question card for a hypothesis")]
    Card(CardArgs),
    #[cfg(feature = "experimental")]
    #[command(hide = true)]
    #[command(about = "Experimental and frozen: print what the hypothesis generators examined")]
    Coverage(ScanArgs),
    #[command(
        about = if cfg!(feature = "experimental") { "Map every account of every instruction: what checks it, on which paths, and what no check was found for. Anchor is supported; every other framework is experimental" } else { "Map every account of every instruction of an Anchor program: what checks it, on which paths, and what no check was found for" }
    )]
    Map(MapArgs),
    #[command(
        about = "Show which account checks a change removes, weakens or adds, instruction by instruction",
        after_help = DIFF_EXIT_CODES
    )]
    Diff(DiffArgs),
    #[command(about = "Start the MCP server over stdio; the same as running suspect-mcp")]
    Mcp,
}

const DIFF_EXIT_CODES: &str = "Exit codes:
  0  the two versions were compared
  2  an error: a path, a revision or an argument was wrong, and nothing was compared; or --fail-on was
     given and a file of the new version that is not the same in the old one could not be read
  3  --fail-on was given and the diff holds a change of one of those kinds";
const FOUND_WHAT_FAIL_ON_NAMES: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum FailOn {
    Loss,
    Removed,
    Weakened,
    Unbound,
    NoSigner,
    Changed,
    Unclear,
    Added,
    Strengthened,
    InstructionRemoved,
    InstructionAdded,
}

impl FailOn {
    pub fn kinds(self) -> &'static [ChangeKind] {
        match self {
            Self::Loss => &[
                ChangeKind::Removed,
                ChangeKind::Weakened,
                ChangeKind::Unbound,
                ChangeKind::NoSigner,
                ChangeKind::Changed,
                ChangeKind::Unclear,
            ],
            Self::Removed => &[ChangeKind::Removed],
            Self::Weakened => &[ChangeKind::Weakened],
            Self::Unbound => &[ChangeKind::Unbound],
            Self::NoSigner => &[ChangeKind::NoSigner],
            Self::Changed => &[ChangeKind::Changed],
            Self::Unclear => &[ChangeKind::Unclear],
            Self::Added => &[ChangeKind::Added],
            Self::Strengthened => &[ChangeKind::Strengthened],
            Self::InstructionRemoved => &[ChangeKind::InstructionRemoved],
            Self::InstructionAdded => &[ChangeKind::InstructionAdded],
        }
    }
}

#[derive(Args)]
pub struct DiffArgs {
    #[arg(
        help = "The old and the new version, as two directories or files; with --git, the repository instead (default: the current directory)"
    )]
    #[arg(num_args = 0..=2, value_name = "PATH")]
    pub paths: Vec<PathBuf>,
    #[arg(
        long,
        value_name = "OLD..NEW",
        help = "Compare two revisions of a git repository; the working tree is not read or changed"
    )]
    pub git: Option<String>,
    #[arg(
        help = "auto|anchor, or an experimental frontend: native|pinocchio|foundry|solidity|vyper|moccasin|move|sui|aptos|cosmwasm"
    )]
    #[arg(long, alias = "frontend", default_value = "auto")]
    pub framework: String,
    #[arg(
        long,
        value_enum,
        value_delimiter = ',',
        value_name = "KIND",
        help = "Exit with code 3 when the diff holds a change of this kind; `loss` covers every kind that can hide a lost or undecidable check (removed, weakened, unbound, no-signer, changed, unclear)"
    )]
    pub fail_on: Vec<FailOn>,
    #[arg(
        long,
        group = "format",
        help = "Emit the diff as JSON (suspect.diff/v1)"
    )]
    pub json: bool,
    #[arg(
        long,
        group = "format",
        help = "Print the diff as text; this is the default"
    )]
    pub text: bool,
    #[arg(
        long,
        group = "format",
        help = "Emit the diff as SARIF 2.1.0; every result is level note"
    )]
    pub sarif: bool,
}

#[derive(Args)]
pub struct MapArgs {
    #[arg(help = "Target directory or file")]
    #[arg(default_value = ".")]
    pub target: PathBuf,
    #[arg(
        help = "auto|anchor, or an experimental frontend: native|pinocchio|foundry|solidity|vyper|moccasin|move|sui|aptos|cosmwasm"
    )]
    #[arg(long, alias = "frontend", default_value = "auto")]
    pub framework: String,
    #[arg(
        long,
        group = "format",
        help = "Print every account, its checks, and the lines that were examined"
    )]
    pub full: bool,
    #[arg(
        long,
        group = "format",
        value_name = "NAME",
        help = "Print one instruction in full, with the disagreements that name it"
    )]
    pub instruction: Option<String>,
    #[arg(
        long,
        group = "format",
        help = "Print only what could not be read or followed, instruction by instruction"
    )]
    pub unresolved: bool,
    #[arg(
        long,
        group = "format",
        help = "Emit the whole map as JSON (suspect.map/v2)"
    )]
    pub json: bool,
    #[arg(
        long,
        group = "format",
        help = "Print the one-screen summary; this is the default"
    )]
    pub text: bool,
    #[arg(
        long,
        group = "format",
        help = "Emit the map as SARIF 2.1.0; every result is level note"
    )]
    pub sarif: bool,
}

#[cfg(feature = "experimental")]
#[derive(Args, Clone)]
pub struct ScanArgs {
    #[arg(help = "Target directory or file")]
    #[arg(default_value = ".")]
    pub target: PathBuf,
    #[arg(
        help = "auto|anchor, or an experimental frontend: native|pinocchio|foundry|solidity|vyper|moccasin|move|sui|aptos|cosmwasm"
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

#[cfg(feature = "experimental")]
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
    #[arg(
        help = "Generator parameter override (repeatable), as for scan; needed for shapes that are off by default"
    )]
    #[arg(long = "param", value_name = "NAME=VALUE")]
    pub param: Vec<String>,
}

#[cfg(feature = "experimental")]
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

#[cfg(feature = "experimental")]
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

pub fn main_entry() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("suspect: {e:#}");
            ExitCode::from(2)
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode> {
    match cli.cmd {
        Cmd::Diff(args) => return cmd_diff(args),
        Cmd::Mcp => return cmd_mcp(),
        #[cfg(feature = "experimental")]
        Cmd::Scan(args) => cmd_scan(args, false),
        #[cfg(feature = "experimental")]
        Cmd::Coverage(args) => cmd_scan(args, true),
        #[cfg(feature = "experimental")]
        Cmd::Explain { id } => {
            println!("{}", explain(&id)?);
            Ok(())
        }
        #[cfg(feature = "experimental")]
        Cmd::Falsify(args) => cmd_falsify(args),
        #[cfg(feature = "experimental")]
        Cmd::Confirm(args) => cmd_confirm(args),
        #[cfg(feature = "experimental")]
        Cmd::Card(args) => cmd_card(args),
        Cmd::Map(args) => cmd_map(args),
    }?;
    Ok(ExitCode::SUCCESS)
}

fn cmd_mcp() -> Result<ExitCode> {
    let name = format!("suspect-mcp{}", std::env::consts::EXE_SUFFIX);
    let server = std::env::current_exe()?.with_file_name(name);
    let status = std::process::Command::new(&server)
        .status()
        .with_context(|| format!("cannot start {}", server.display()))?;
    Ok(if status.success() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(2)
    })
}

fn cmd_diff(args: DiffArgs) -> Result<ExitCode> {
    let fw = framework(&args.framework)?;
    let load = |path: &Path, label: &str| -> Result<crate::ir::Program> {
        let (program, warnings) =
            scan::load_program(path, fw).with_context(|| format!("cannot read {label}"))?;
        for (path, msg) in &warnings {
            eprintln!("warning: {label}: {path}: {msg}");
        }
        Ok(program)
    };
    let (labels, old, new) = match (&args.git, args.paths.as_slice()) {
        (Some(range), repo) if repo.len() < 2 => {
            let repo = repo.first().map_or(Path::new("."), PathBuf::as_path);
            let range = diff::git::range(range)?;
            let read = |rev: &str| -> Result<crate::ir::Program> {
                let dir = tempfile::tempdir().context("cannot make a temporary directory")?;
                diff::git::checkout(repo, rev, dir.path())?;
                load(dir.path(), rev)
            };
            let (old, new) = (read(&range.old)?, read(&range.new)?);
            ((range.old, range.new), old, new)
        }
        (None, [old, new]) => {
            let label = |path: &Path| path.display().to_string().replace('\\', "/");
            let labels = (label(old), label(new));
            let (old, new) = (load(old, &labels.0)?, load(new, &labels.1)?);
            (labels, old, new)
        }
        (Some(_), _) => bail!("with --git, give one repository, not two paths"),
        (None, _) => bail!("give the old and the new version, or --git <old-rev>..<new-rev>"),
    };
    let diff = diff::build(
        &diff::Source {
            label: &labels.0,
            program: &old,
        },
        &diff::Source {
            label: &labels.1,
            program: &new,
        },
    )?;
    if args.json {
        print!("{}", diff::json(&diff)?);
    } else if args.sarif {
        print!("{}", render::sarif::diff_sarif(&diff)?);
    } else {
        print!("{}", diff::text(&diff));
    }
    let not_compared: Vec<String> = diff
        .new_files_not_compared()
        .iter()
        .map(|file| format!("{} ({})", file.file, file.reason))
        .collect();
    if !args.fail_on.is_empty() && !not_compared.is_empty() {
        bail!(
            "--fail-on cannot be decided, because these files of the new version were not read: {}",
            not_compared.join(", ")
        );
    }
    let kinds: Vec<ChangeKind> = args
        .fail_on
        .iter()
        .flat_map(|f| f.kinds().iter().copied())
        .collect();
    Ok(if diff.has_any(&kinds) {
        ExitCode::from(FOUND_WHAT_FAIL_ON_NAMES)
    } else {
        ExitCode::SUCCESS
    })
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
    } else if args.full {
        print!("{}", crate::map::text(&map));
    } else if let Some(name) = &args.instruction {
        print!("{}", crate::map::one_instruction(&map, name)?);
    } else if args.unresolved {
        print!("{}", crate::map::unresolved(&map));
    } else {
        print!("{}", crate::map::summary(&map));
    }
    Ok(())
}

fn framework(s: &str) -> Result<FrameworkChoice> {
    FrameworkChoice::parse(s).ok_or_else(|| {
        anyhow!("unknown framework {s:?}; expected auto|anchor|native|pinocchio|foundry|solidity|vyper|moccasin|move|sui|aptos|cosmwasm")
    })
}

#[cfg(feature = "experimental")]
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

#[cfg(feature = "experimental")]
fn cmd_confirm(args: ConfirmArgs) -> Result<()> {
    let overrides = crate::params::parse_assignments(&args.param).map_err(|e| anyhow!("{e}"))?;
    crate::params::install(overrides).map_err(|e| anyhow!("{e}"))?;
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

#[cfg(feature = "experimental")]
fn cmd_falsify(args: FalsifyArgs) -> Result<()> {
    let fw = framework(&args.framework)?;
    let (run, program, _w) = scan::scan_with(&args.target, fw, args.budget, true)?;
    crate::falsify::emit(&run, program.framework, &args.id, &args.emit)
        .with_context(|| format!("falsify {}", args.id))?;
    println!("wrote falsifier for {} to {}", args.id, args.emit.display());
    Ok(())
}

#[cfg(feature = "experimental")]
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

#[cfg(feature = "experimental")]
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

    #[cfg(feature = "experimental")]
    #[test]
    fn explain_known_and_unknown() {
        assert!(explain("SX01").unwrap().contains("constraint lattice"));
        assert!(explain("SX99").is_err());
    }

    #[cfg(feature = "experimental")]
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
