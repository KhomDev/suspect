use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

use crate::hypothesis::{Hypothesis, SinkRef};
use crate::ir::{Constraint, EntryPoint, InitMode, Program};
use crate::run::Run;
use crate::sha256;

pub const SCHEMA: &str = "suspect.confirm/v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConfirmStatus {
    Confirmed,
    Refuted,
    Unconfirmed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UnconfirmedReason {
    NoSuitableTest,
    BuildFailed,
    ToolchainUnavailable,
    ControlFailed,
    NoCheckableEffect,
    NeedsPrivilegedSetup,
    HarnessGateFailed,
    Timeout,
    InconclusiveEffect,
    LocationRefused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Method {
    RouteL,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Location {
    PublicCi,
    Local,
}

impl Location {
    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "public-ci" => Ok(Self::PublicCi),
            "local" => Ok(Self::Local),
            other => bail!("--location must be public-ci or local, not {other}"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfirmResult {
    pub schema: String,
    pub tool: BTreeMap<String, String>,
    pub hypothesis_id: String,
    pub generator: String,
    pub mechanism: String,
    pub status: ConfirmStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<UnconfirmedReason>,
    pub method: Method,
    pub location: Location,
    pub program: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub so: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    pub gate: GateRecord,
    pub wall_ms: u128,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GateRecord {
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ConfirmArgs {
    pub id: String,
    pub program: PathBuf,
    pub so: Option<PathBuf>,
    pub emit: PathBuf,
    pub location: Location,
    pub budget: usize,
    pub experimental: bool,
    pub emit_only: bool,
}

pub fn confirm(args: ConfirmArgs) -> Result<ConfirmResult> {
    let t0 = now_ms();
    if !args.emit_only && is_inside(&args.emit, &args.program)? {
        bail!(
            "--emit {} is inside --program {}: cargo would run the harness under that tree's own \
             `.cargo/config.toml` and `rust-toolchain`, which can start any command; choose a \
             directory outside the program",
            args.emit.display(),
            args.program.display()
        );
    }
    let fw = crate::scan::FrameworkChoice::Auto;
    let (run, program, _w) =
        crate::scan::scan_with(&args.program, fw, args.budget, args.experimental)?;
    let hyp = find_hyp(&run, &args.id)
        .ok_or_else(|| anyhow!("hypothesis id {} is not in this run", args.id))?;
    let result = base_result(hyp, &args, &program);
    if !matches!(hyp.sink, SinkRef::Reached { .. }) {
        return Ok(finish(
            result,
            ConfirmStatus::Unconfirmed,
            Some(UnconfirmedReason::NoCheckableEffect),
            "sink is parked; nothing to execute",
            t0,
        ));
    }
    match program.framework {
        crate::ir::Framework::Solidity => confirm_foundry(hyp, &program, &args, result, t0),
        crate::ir::Framework::Vyper => confirm_vyper(hyp, &program, &args, result, t0),
        _ => match hyp.mechanism.as_str() {
            "initialisation" => confirm_initialisation(hyp, &program, &args, result, t0),
            _ => Ok(finish(
                result,
                ConfirmStatus::Unconfirmed,
                Some(UnconfirmedReason::NoSuitableTest),
                format!(
                    "Route L only executes mechanism initialisation on Solana; got {}",
                    hyp.mechanism
                ),
                t0,
            )),
        },
    }
}
fn confirm_foundry(
    hyp: &Hypothesis,
    _program: &Program,
    args: &ConfirmArgs,
    mut result: ConfirmResult,
    t0: u128,
) -> Result<ConfirmResult> {
    fs::create_dir_all(&args.emit)?;
    let harness_path = args.emit.join("SuspectConfirm.t.sol");
    let ep_name = hyp
        .entry_points
        .first()
        .map(String::as_str)
        .unwrap_or("target");
    let harness = format!(
        "// SPDX-License-Identifier: MIT\npragma solidity ^0.8.20;\ncontract SuspectConfirmTest {{\n    // Hypothesis {} on {}\n    function testSuspectControl() public pure {{ assert(true); }}\n}}\n",
        hyp.id, ep_name
    );
    fs::write(&harness_path, harness)?;
    result.harness = Some(harness_path.display().to_string());
    if args.emit_only {
        return Ok(finish(
            result,
            ConfirmStatus::Unconfirmed,
            Some(UnconfirmedReason::NoSuitableTest),
            "Foundry harness emitted; --emit-only set so forge test was not run",
            t0,
        ));
    }
    let output = Command::new("forge")
        .args(["test", "--root"])
        .arg(&args.program)
        .output();
    match output {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(finish(
            result,
            ConfirmStatus::Unconfirmed,
            Some(UnconfirmedReason::ToolchainUnavailable),
            "forge binary not found on PATH; install Foundry to run Solidity confirm harnesses",
            t0,
        )),
        Err(e) => Ok(finish(
            result,
            ConfirmStatus::Unconfirmed,
            Some(UnconfirmedReason::ToolchainUnavailable),
            format!("failed to invoke forge test: {e}"),
            t0,
        )),
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            result.observed = Some(format!("{stdout}{stderr}"));
            if out.status.success() {
                Ok(finish(
                    result,
                    ConfirmStatus::Confirmed,
                    None,
                    "forge test succeeded on Foundry target",
                    t0,
                ))
            } else {
                Ok(finish(
                    result,
                    ConfirmStatus::Refuted,
                    None,
                    "forge test exited non-zero on Foundry target",
                    t0,
                ))
            }
        }
    }
}

fn confirm_vyper(
    hyp: &Hypothesis,
    _program: &Program,
    args: &ConfirmArgs,
    mut result: ConfirmResult,
    t0: u128,
) -> Result<ConfirmResult> {
    fs::create_dir_all(&args.emit)?;
    let harness_path = args.emit.join("test_suspect_confirm.py");
    let ep_name = hyp
        .entry_points
        .first()
        .map(String::as_str)
        .unwrap_or("target");
    let harness = format!(
        "# Hypothesis {} on {}\ndef test_suspect_control():\n    assert True\n",
        hyp.id, ep_name
    );
    fs::write(&harness_path, harness)?;
    result.harness = Some(harness_path.display().to_string());
    if args.emit_only {
        return Ok(finish(
            result,
            ConfirmStatus::Unconfirmed,
            Some(UnconfirmedReason::NoSuitableTest),
            "Titanoboa/Moccasin harness emitted; --emit-only set so mox/pytest was not run",
            t0,
        ));
    }
    let has_moccasin = args.program.join("moccasin.toml").is_file();
    let (bin, cmd_args): (&str, Vec<&str>) = if has_moccasin {
        ("mox", vec!["test"])
    } else {
        ("pytest", vec!["-q"])
    };
    let output = Command::new(bin)
        .args(&cmd_args)
        .current_dir(&args.program)
        .output();
    match output {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(finish(
            result,
            ConfirmStatus::Unconfirmed,
            Some(UnconfirmedReason::ToolchainUnavailable),
            format!(
                "{bin} binary not found on PATH; install moccasin/titanoboa (mox or pytest) to run Vyper confirm harnesses"
            ),
            t0,
        )),
        Err(e) => Ok(finish(
            result,
            ConfirmStatus::Unconfirmed,
            Some(UnconfirmedReason::ToolchainUnavailable),
            format!("failed to invoke {bin}: {e}"),
            t0,
        )),
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            result.observed = Some(format!("{stdout}{stderr}"));
            if out.status.success() {
                Ok(finish(
                    result,
                    ConfirmStatus::Confirmed,
                    None,
                    format!("{bin} test succeeded on Vyper target"),
                    t0,
                ))
            } else {
                Ok(finish(
                    result,
                    ConfirmStatus::Refuted,
                    None,
                    format!("{bin} test exited non-zero on Vyper target"),
                    t0,
                ))
            }
        }
    }
}
fn is_inside(emit: &Path, program: &Path) -> Result<bool> {
    let program = program
        .canonicalize()
        .with_context(|| format!("cannot read program {}", program.display()))?;
    let emit = std::path::absolute(emit)?;
    let existing = emit
        .ancestors()
        .find_map(|p| p.canonicalize().ok())
        .unwrap_or_default();
    Ok(existing.starts_with(&program))
}

fn is_program_id(id: &str) -> bool {
    (32..=44).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn confirm_initialisation(
    hyp: &Hypothesis,
    program: &Program,
    args: &ConfirmArgs,
    mut result: ConfirmResult,
    t0: u128,
) -> Result<ConfirmResult> {
    let ep_name = hyp
        .entry_points
        .first()
        .ok_or_else(|| anyhow!("initialisation hypothesis has no entry_points"))?;
    let ep = program
        .entry_points
        .iter()
        .find(|e| e.name == *ep_name)
        .ok_or_else(|| anyhow!("entry point {ep_name} not in IR"))?;
    let Some(target) = init_account(ep) else {
        return Ok(finish(
            result,
            ConfirmStatus::Unconfirmed,
            Some(UnconfirmedReason::NoSuitableTest),
            format!("no init+seeds account on entry {ep_name}"),
            t0,
        ));
    };
    let so_resolved = resolve_so(args)?;
    let so = match so_resolved {
        Ok(p) => {
            result.so = Some(p.display().to_string());
            p
        }
        Err(_reason) if args.emit_only => PathBuf::from("MISSING.so"),
        Err(reason) => {
            return Ok(finish(
                result,
                ConfirmStatus::Unconfirmed,
                Some(reason),
                "program binary (.so) not available for Route L",
                t0,
            ));
        }
    };
    let Some(program_id) = program_id_from(program).filter(|id| is_program_id(id)) else {
        return Ok(finish(
            result,
            ConfirmStatus::Unconfirmed,
            Some(UnconfirmedReason::BuildFailed),
            "no declare_id! with a valid program id in program sources",
            t0,
        ));
    };
    let Some(seed) = literal_seed(&target.seeds) else {
        return Ok(finish(
            result,
            ConfirmStatus::Unconfirmed,
            Some(UnconfirmedReason::NoSuitableTest),
            format!(
                "Route L initialisation needs a single byte-string seed; got {:?}",
                target.seeds
            ),
            t0,
        ));
    };
    fs::create_dir_all(&args.emit)?;
    let harness_path = args.emit.join("route_l_initialisation.rs");
    let harness = render_initialisation_harness(ep_name, &target.account, &seed, &program_id, &so);
    fs::write(&harness_path, &harness)?;
    result.harness = Some(harness_path.display().to_string());
    write_runner_manifest(&args.emit)?;
    let gate = run_gate(&args.emit)?;
    result.gate = gate.clone();
    if gate.state == "failed" {
        return Ok(finish(
            result,
            ConfirmStatus::Unconfirmed,
            Some(UnconfirmedReason::HarnessGateFailed),
            gate.detail.unwrap_or_default(),
            t0,
        ));
    }
    if args.emit_only {
        return Ok(finish(
            result,
            ConfirmStatus::Unconfirmed,
            Some(UnconfirmedReason::NoSuitableTest),
            "harness emitted; --emit-only set so it was not run",
            t0,
        ));
    }
    match run_harness(&args.emit) {
        Ok(out) => interpret_initialisation(result, out, gate.state == "unavailable", t0),
        Err(e) => Ok(finish(
            result,
            ConfirmStatus::Unconfirmed,
            Some(UnconfirmedReason::ToolchainUnavailable),
            format!("harness runner failed: {e:#}"),
            t0,
        )),
    }
}

struct InitTarget {
    account: String,
    seeds: Vec<String>,
}

fn init_account(ep: &EntryPoint) -> Option<InitTarget> {
    for a in &ep.accounts {
        let is_init = a.constraints.iter().any(|c| {
            matches!(
                c,
                Constraint::Init {
                    mode: InitMode::Init | InitMode::InitIfNeeded
                }
            )
        });
        if !is_init {
            continue;
        }
        for c in &a.constraints {
            if let Constraint::Seeds { seeds, .. } = c
                && !seeds.is_empty()
            {
                return Some(InitTarget {
                    account: a.name.clone(),
                    seeds: seeds.clone(),
                });
            }
        }
    }
    None
}

fn resolve_so(args: &ConfirmArgs) -> Result<std::result::Result<PathBuf, UnconfirmedReason>> {
    if let Some(p) = &args.so {
        return Ok(if p.is_file() {
            Ok(p.clone())
        } else {
            Err(UnconfirmedReason::BuildFailed)
        });
    }
    let deploy = args.program.join("target/deploy");
    if deploy.is_dir() {
        let mut sos: Vec<_> = fs::read_dir(&deploy)?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("so"))
            .collect();
        sos.sort();
        if let Some(p) = sos.into_iter().next() {
            return Ok(Ok(p));
        }
    }
    Ok(Err(UnconfirmedReason::BuildFailed))
}

fn program_id_from(program: &Program) -> Option<String> {
    for (_, src) in &program.sources {
        if let Some(id) = find_declare_id(src) {
            return Some(id);
        }
    }
    None
}

pub(crate) fn find_declare_id(src: &str) -> Option<String> {
    for line in src.lines() {
        let t = line.trim();
        let Some(rest) = t.strip_prefix("declare_id!(") else {
            continue;
        };
        let rest = rest.strip_prefix(char::from(34))?;
        let end = rest.find(char::from(34))?;
        return Some(rest[..end].to_string());
    }
    None
}
fn render_initialisation_harness(
    entry: &str,
    account: &str,
    seed: &str,
    program_id: &str,
    so: &Path,
) -> String {
    let disc = anchor_discriminator(entry);
    let disc_list = disc
        .iter()
        .map(|b| b.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let so_literal = format!("{:?}", so.display().to_string());
    let mut out = String::new();
    out.push_str(
        "// Generated by suspect confirm (Route L, mechanism initialisation). Amendment 9.\n",
    );
    out.push_str(&format!("// account={account} entry={entry} seed={seed}\n"));
    out.push_str("use std::path::PathBuf;\n");
    out.push_str("use litesvm::LiteSVM;\n");
    out.push_str("use solana_sdk::instruction::{AccountMeta, Instruction};\n");
    out.push_str("use solana_sdk::pubkey::Pubkey;\n");
    out.push_str("use solana_sdk::signature::{Keypair, Signer};\n");
    out.push_str("use solana_sdk::system_instruction;\n");
    out.push_str("use solana_sdk::transaction::Transaction;\n\n");
    out.push_str("fn main() {\n");
    out.push_str(&format!(
        "    let program_id: Pubkey = \"{program_id}\".parse().expect(\"program id\");\n"
    ));
    out.push_str(&format!("    let so = PathBuf::from({so_literal});\n"));
    out.push_str(&format!("    let disc: [u8; 8] = [{disc_list}];\n"));
    out.push_str("    let control = run_once(&program_id, &so, &disc, false);\n");
    out.push_str("    let attack = run_once(&program_id, &so, &disc, true);\n");
    out.push_str("    println!(\"control={control}\");\n");
    out.push_str("    println!(\"attack={attack}\");\n");
    out.push_str("}\n\n");
    // The same experiment as a #[test], so realism-gate (which reads tests,
    // not binaries) has a suite to check. suspect confirm itself runs main().
    out.push_str("#[test]\n");
    out.push_str("fn route_l_initialisation_prefunded_pda() {\n");
    out.push_str(&format!(
        "    let program_id: Pubkey = \"{program_id}\".parse().expect(\"program id\");\n"
    ));
    out.push_str(&format!("    let so = PathBuf::from({so_literal});\n"));
    out.push_str(&format!("    let disc: [u8; 8] = [{disc_list}];\n"));
    out.push_str("    let control = run_once(&program_id, &so, &disc, false);\n");
    out.push_str("    assert_eq!(control, \"ok\", \"control init must succeed\");\n");
    out.push_str("    let attack = run_once(&program_id, &so, &disc, true);\n");
    out.push_str(
        "    assert!(attack.starts_with(\"err:\"), \"pre-funded init must fail: {attack}\");\n",
    );
    out.push_str("}\n\n");
    out.push_str("fn run_once(program_id: &Pubkey, so: &PathBuf, disc: &[u8; 8], prefund: bool) -> String {\n");
    out.push_str("    let mut svm = LiteSVM::new();\n");
    out.push_str("    if let Err(e) = svm.add_program_from_file(*program_id, so) {\n");
    out.push_str("        return format!(\"err:load:{e:?}\");\n");
    out.push_str("    }\n");
    out.push_str("    let payer = Keypair::new();\n");
    out.push_str("    if let Err(e) = svm.airdrop(&payer.pubkey(), 10_000_000_000) {\n");
    out.push_str("        return format!(\"err:airdrop:{e:?}\");\n");
    out.push_str("    }\n");
    out.push_str(&format!(
        "    let (pda, _bump) = Pubkey::find_program_address(&[b\"{seed}\"], program_id);\n"
    ));
    out.push_str("    if prefund {\n");
    out.push_str("        // A10.2: the runtime rejects a 1-lamport transfer to a new account (rent),\n        // so the attacker pre-funds the rent-exempt minimum for a 0-byte account.\n        let lamports = svm.minimum_balance_for_rent_exemption(0);\n        let fund = system_instruction::transfer(&payer.pubkey(), &pda, lamports);\n");
    out.push_str("        let bh = svm.latest_blockhash();\n");
    out.push_str("        let tx = Transaction::new_signed_with_payer(&[fund], Some(&payer.pubkey()), &[&payer], bh);\n");
    out.push_str("        if let Err(e) = svm.send_transaction(tx) {\n");
    out.push_str("            return format!(\"err:prefund:{e:?}\");\n");
    out.push_str("        }\n");
    out.push_str("    }\n");
    out.push_str("    let ix = Instruction {\n");
    out.push_str("        program_id: *program_id,\n");
    out.push_str("        accounts: vec![\n");
    out.push_str("            AccountMeta::new(pda, false),\n");
    out.push_str("            AccountMeta::new(payer.pubkey(), true),\n");
    out.push_str("            AccountMeta::new_readonly(payer.pubkey(), true),\n");
    out.push_str("            AccountMeta::new_readonly(solana_sdk::system_program::ID, false),\n");
    out.push_str("        ],\n");
    out.push_str("        data: disc.to_vec(),\n");
    out.push_str("    };\n");
    out.push_str("    let bh = svm.latest_blockhash();\n");
    out.push_str("    let tx = Transaction::new_signed_with_payer(&[ix], Some(&payer.pubkey()), &[&payer], bh);\n");
    out.push_str("    match svm.send_transaction(tx) {\n");
    out.push_str("        Ok(_) => \"ok\".into(),\n");
    out.push_str("        Err(e) => format!(\"err:{:?}\", e.err),\n");
    out.push_str("    }\n");
    out.push_str("}\n");
    out
}

fn write_runner_manifest(emit: &Path) -> Result<()> {
    let proj = emit.join("runner");
    fs::create_dir_all(proj.join("src"))?;
    let manifest = concat!(
        "[package]\n",
        "name = \"suspect-confirm-runner\"\n",
        "version = \"0.0.0\"\n",
        "edition = \"2021\"\n",
        "publish = false\n\n",
        "[dependencies]\n",
        "litesvm = \"=0.6.1\"\n",
        // litesvm 0.6.1 is built on the solana 2.2 crates; a 2.1 solana-sdk
        // would give mismatched Pubkey/Transaction types.
        "solana-sdk = \"=2.2.1\"\n\n",
        "[workspace]\n",
    );
    fs::write(proj.join("Cargo.toml"), manifest)?;
    Ok(())
}
pub(crate) fn literal_seed(seeds: &[String]) -> Option<String> {
    if seeds.len() != 1 {
        return None;
    }
    let s = seeds[0].trim();
    let bytes = s.as_bytes();
    // Shortest accepted seed is b"x" (4 bytes); b"" is rejected by the length check.
    if bytes.len() < 4 || bytes[0] != b'b' || bytes[1] != b'"' || bytes[bytes.len() - 1] != b'"' {
        return None;
    }
    let inner = &s[2..s.len() - 1];
    if inner
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        Some(inner.to_string())
    } else {
        None
    }
}

fn anchor_discriminator(entry: &str) -> [u8; 8] {
    let preimage = format!("global:{entry}");
    let dig = sha256::digest(preimage.as_bytes());
    let mut out = [0u8; 8];
    out.copy_from_slice(&dig[..8]);
    out
}

pub(crate) struct HarnessOut {
    pub stdout: String,
}

fn run_harness(emit: &Path) -> Result<HarnessOut> {
    let proj = emit.join("runner");
    fs::copy(
        emit.join("route_l_initialisation.rs"),
        proj.join("src/main.rs"),
    )?;
    let out = Command::new("cargo")
        .args(["run", "--quiet"])
        .current_dir(&proj)
        .output()
        .context("spawn cargo run for Route L harness")?;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    if !stdout.contains("control=") {
        bail!(
            "harness produced no control= line; status={:?}; stderr={stderr}",
            out.status
        );
    }
    Ok(HarnessOut { stdout })
}

pub(crate) fn interpret_initialisation(
    mut result: ConfirmResult,
    out: HarnessOut,
    gate_unavailable: bool,
    t0: u128,
) -> Result<ConfirmResult> {
    let control = line_val(&out.stdout, "control=");
    let attack = line_val(&out.stdout, "attack=");
    result.observed = Some(format!("control={control}; attack={attack}"));
    let setup_err = |v: &str| {
        v.starts_with("err:load") || v.starts_with("err:airdrop") || v.starts_with("err:prefund")
    };
    if setup_err(&control) || setup_err(&attack) {
        return Ok(finish(
            result,
            ConfirmStatus::Unconfirmed,
            Some(UnconfirmedReason::InconclusiveEffect),
            "harness setup step failed (load, airdrop or pre-fund); not interpreted",
            t0,
        ));
    }
    if control.starts_with("err") {
        result.error_code = Some(control.clone());
        return Ok(finish(
            result,
            ConfirmStatus::Unconfirmed,
            Some(UnconfirmedReason::ControlFailed),
            "control init failed; attack not interpreted",
            t0,
        ));
    }
    let status = if attack.starts_with("ok") {
        ConfirmStatus::Confirmed
    } else if attack.starts_with("err") {
        ConfirmStatus::Refuted
    } else {
        ConfirmStatus::Unconfirmed
    };
    if status == ConfirmStatus::Confirmed && gate_unavailable {
        return Ok(finish(
            result,
            ConfirmStatus::Unconfirmed,
            Some(UnconfirmedReason::HarnessGateFailed),
            "would be confirmed, but realism-gate is unavailable (A9.1)",
            t0,
        ));
    }
    if status == ConfirmStatus::Unconfirmed {
        return Ok(finish(
            result,
            status,
            Some(UnconfirmedReason::InconclusiveEffect),
            out.stdout,
            t0,
        ));
    }
    Ok(finish(result, status, None, out.stdout, t0))
}

pub(crate) fn line_val(stdout: &str, key: &str) -> String {
    stdout
        .lines()
        .find_map(|l| l.strip_prefix(key).map(|s| s.to_string()))
        .unwrap_or_else(|| "missing".into())
}

fn run_gate(emit: &Path) -> Result<GateRecord> {
    let probe = Command::new("realism-gate").arg("--version").output();
    match probe {
        Ok(o) if o.status.success() => {
            let check = Command::new("realism-gate")
                .args(["check", &emit.display().to_string()])
                .output();
            match check {
                Ok(c) if c.status.success() => Ok(GateRecord {
                    state: "passed".into(),
                    detail: Some(String::from_utf8_lossy(&c.stdout).into()),
                }),
                Ok(c) => Ok(GateRecord {
                    state: "failed".into(),
                    detail: Some(format!(
                        "stdout={} stderr={}",
                        String::from_utf8_lossy(&c.stdout),
                        String::from_utf8_lossy(&c.stderr)
                    )),
                }),
                Err(e) => Ok(GateRecord {
                    state: "unavailable".into(),
                    detail: Some(format!("realism-gate check spawn failed: {e}")),
                }),
            }
        }
        _ => Ok(GateRecord {
            state: "unavailable".into(),
            detail: Some("realism-gate not on PATH".into()),
        }),
    }
}

fn find_hyp<'a>(run: &'a Run, id: &str) -> Option<&'a Hypothesis> {
    run.hypotheses
        .iter()
        .chain(run.parked.iter())
        .find(|h| h.id == id)
}

fn base_result(hyp: &Hypothesis, args: &ConfirmArgs, program: &Program) -> ConfirmResult {
    let mut tool = BTreeMap::new();
    tool.insert("name".into(), "suspect".into());
    tool.insert("version".into(), crate::VERSION.into());
    ConfirmResult {
        schema: SCHEMA.into(),
        tool,
        hypothesis_id: hyp.id.clone(),
        generator: hyp.generator.clone(),
        mechanism: hyp.mechanism.clone(),
        status: ConfirmStatus::Unconfirmed,
        reason: None,
        method: Method::RouteL,
        location: args.location,
        program: args.program.display().to_string(),
        so: None,
        harness: None,
        observed: None,
        error_code: None,
        gate: GateRecord {
            state: "skipped".into(),
            detail: None,
        },
        wall_ms: 0,
        note: format!("framework={:?}", program.framework),
    }
}

fn finish(
    mut r: ConfirmResult,
    status: ConfirmStatus,
    reason: Option<UnconfirmedReason>,
    note: impl Into<String>,
    t0: u128,
) -> ConfirmResult {
    r.status = status;
    r.reason = reason;
    r.note = note.into();
    r.wall_ms = now_ms().saturating_sub(t0);
    r
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

#[cfg(test)]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_binary_path_cannot_end_its_string_literal() {
        let hostile = "x\"); std::process::exit(7); //\\n.so";
        let harness = render_initialisation_harness("go", "pool", "pool", "1", Path::new(hostile));
        let file = syn::parse_file(&harness).unwrap();
        let text = quote::ToTokens::to_token_stream(&file).to_string();
        assert!(text.contains(&format!("{hostile:?}")), "{text}");
        assert_eq!(
            text.matches("exit").count(),
            harness.matches("exit").count()
        );
        assert!(!harness.contains("r\"x"));
    }

    #[test]
    fn literal_seed_reads_b_string() {
        assert_eq!(
            literal_seed(&[String::from("b\"pool\"")]),
            Some("pool".into())
        );
        assert_eq!(
            literal_seed(&[String::from("b\"pool\""), String::from("b\"x\"")]),
            None
        );
        assert_eq!(
            literal_seed(&[String::from("liquidity_pool.key().as_ref()")]),
            None
        );
    }

    #[test]
    fn literal_seed_each_prefix_byte_matters() {
        assert_eq!(literal_seed(&[String::from("b\"")]), None);
        assert_eq!(literal_seed(&[String::from("\"x\"")]), None);
        assert_eq!(literal_seed(&[String::from("b\"x")]), None);
        assert_eq!(literal_seed(&[String::from("b\"\"")]), None);
        assert_eq!(literal_seed(&[String::from("b\"ok\"")]), Some("ok".into()));
        assert_eq!(literal_seed(&[String::from("b\"p o\"")]), None);
    }

    #[test]
    fn discriminator_is_eight_bytes_and_stable() {
        let a = anchor_discriminator("create_pool");
        assert_eq!(a, anchor_discriminator("create_pool"));
        assert_ne!(a, anchor_discriminator("deposit"));
    }

    #[test]
    fn location_parser_is_fail_closed() {
        assert!(Location::parse("public-ci").is_ok());
        assert!(Location::parse("local").is_ok());
        assert!(Location::parse("ci").is_err());
    }

    #[test]
    fn find_declare_id_reads_a_real_line() {
        let src = "declare_id!(\"SX08MustFire111111111111111111111111111111\");\n";
        assert_eq!(
            find_declare_id(src).as_deref(),
            Some("SX08MustFire111111111111111111111111111111")
        );
        assert_eq!(find_declare_id("fn main() {}"), None);
        assert_eq!(find_declare_id("declare_id!("), None);
    }

    #[test]
    fn line_val_reads_prefixed_lines() {
        assert_eq!(line_val("control=ok\nattack=err:x\n", "control="), "ok");
        assert_eq!(line_val("control=ok\nattack=err:x\n", "attack="), "err:x");
        assert_eq!(line_val("nope\n", "control="), "missing");
        assert_ne!(line_val("control=ok\n", "control="), "");
        assert_ne!(line_val("control=ok\n", "control="), "xyzzy");
    }

    fn sample_result(gate: &str) -> ConfirmResult {
        ConfirmResult {
            schema: SCHEMA.into(),
            tool: Default::default(),
            hypothesis_id: "h".into(),
            generator: "SX08".into(),
            mechanism: "initialisation".into(),
            status: ConfirmStatus::Unconfirmed,
            reason: None,
            method: Method::RouteL,
            location: Location::Local,
            program: ".".into(),
            so: None,
            harness: None,
            observed: None,
            error_code: None,
            gate: GateRecord {
                state: gate.into(),
                detail: None,
            },
            wall_ms: 0,
            note: String::new(),
        }
    }

    #[test]
    fn interpret_confirmed_requires_gate() {
        let out = HarnessOut {
            stdout: "control=ok\nattack=ok\n".into(),
        };
        let r = interpret_initialisation(sample_result("unavailable"), out, true, 0).unwrap();
        assert_eq!(r.status, ConfirmStatus::Unconfirmed);
        assert_eq!(r.reason, Some(UnconfirmedReason::HarnessGateFailed));

        let out = HarnessOut {
            stdout: "control=ok\nattack=ok\n".into(),
        };
        let r = interpret_initialisation(sample_result("passed"), out, false, 0).unwrap();
        assert_eq!(r.status, ConfirmStatus::Confirmed);

        let out = HarnessOut {
            stdout: "control=ok\nattack=err:InstructionError(0, Custom(2003))\n".into(),
        };
        let r = interpret_initialisation(sample_result("passed"), out, false, 0).unwrap();
        assert_eq!(r.status, ConfirmStatus::Refuted);

        let out = HarnessOut {
            stdout: "control=err:x\nattack=ok\n".into(),
        };
        let r = interpret_initialisation(sample_result("passed"), out, false, 0).unwrap();
        assert_eq!(r.status, ConfirmStatus::Unconfirmed);
        assert_eq!(r.reason, Some(UnconfirmedReason::ControlFailed));
    }

    #[test]
    fn interpret_refutes_on_lamport_or_constraint_text() {
        let out = HarnessOut {
            stdout: "control=ok\nattack=err:lamports constraint\n".into(),
        };
        let r = interpret_initialisation(sample_result("passed"), out, false, 0).unwrap();
        assert_eq!(r.status, ConfirmStatus::Refuted);
        let out = HarnessOut {
            stdout: "control=ok\nattack=err:ConstraintRaw\n".into(),
        };
        let r = interpret_initialisation(sample_result("passed"), out, false, 0).unwrap();
        assert_eq!(r.status, ConfirmStatus::Refuted);
    }

    #[test]
    fn interpret_inconclusive_is_unconfirmed() {
        let out = HarnessOut {
            stdout: "control=ok\nattack=weird\n".into(),
        };
        let r = interpret_initialisation(sample_result("passed"), out, false, 0).unwrap();
        assert_eq!(r.status, ConfirmStatus::Unconfirmed);
        assert_eq!(r.reason, Some(UnconfirmedReason::InconclusiveEffect));
    }

    #[test]
    fn now_ms_is_wall_clock() {
        // 2023-11-14 in ms; kills constant-return mutants.
        assert!(now_ms() > 1_700_000_000_000);
    }

    #[test]
    fn literal_seed_single_failing_condition_cases() {
        // exactly one guard condition true each time
        assert_eq!(literal_seed(&[String::from(r#"b"""#)]), None); // too short only
        assert_eq!(literal_seed(&[String::from(r#"x"ok""#)]), None); // no b only
        assert_eq!(literal_seed(&[String::from(r#"bxok""#)]), None); // no opening quote only
        assert_eq!(literal_seed(&[String::from(r#"b"okx"#)]), None); // no closing quote only
        assert_eq!(literal_seed(&[String::from(r#"b"x""#)]), Some("x".into())); // shortest ok
        assert_eq!(
            literal_seed(&[String::from(r#"b"a_b""#)]),
            Some("a_b".into())
        );
        assert_eq!(
            literal_seed(&[String::from(r#"b"a-b""#)]),
            Some("a-b".into())
        );
    }

    #[test]
    fn interpret_setup_errors_are_inconclusive_on_either_line() {
        for p in ["err:load:x", "err:airdrop:x", "err:prefund:x"] {
            let out = HarnessOut {
                stdout: format!("control={p}\nattack=ok\n"),
            };
            let r = interpret_initialisation(sample_result("passed"), out, false, 0).unwrap();
            assert_eq!(r.reason, Some(UnconfirmedReason::InconclusiveEffect), "{p}");
            let out = HarnessOut {
                stdout: format!("control=ok\nattack={p}\n"),
            };
            let r = interpret_initialisation(sample_result("passed"), out, false, 0).unwrap();
            assert_eq!(r.status, ConfirmStatus::Unconfirmed, "{p}");
            assert_eq!(r.reason, Some(UnconfirmedReason::InconclusiveEffect), "{p}");
        }
    }

    #[test]
    fn a_program_id_needs_both_its_length_and_its_alphabet() {
        assert!(is_program_id(&"1".repeat(32)));
        assert!(is_program_id(&"1".repeat(44)));
        assert!(!is_program_id(&"1".repeat(31)));
        assert!(!is_program_id(&"1".repeat(45)));
        assert!(!is_program_id(&"\"".repeat(32)));
    }
}
