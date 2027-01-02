use std::path::Path;

use anyhow::{Context, Result};
use walkdir::WalkDir;

#[cfg(feature = "experimental")]
use crate::coverage;
#[cfg(feature = "experimental")]
use crate::facts::Facts;
use crate::frontend::anchor;
#[cfg(feature = "experimental")]
use crate::frontend::{cosmwasm, foundry, move_lang, native, vyper};
#[cfg(feature = "experimental")]
use crate::generators;
use crate::ir::{FileNotRead, Framework, Program, Unknown};
#[cfg(feature = "experimental")]
use crate::rank;
#[cfg(feature = "experimental")]
use crate::run::{Input, Run, Tool};

const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;

const TOO_LARGE: &str = "file exceeds the size cap; skipped";
const NOT_UTF8: &str = "not read as UTF-8";
const PARSE_ABORTED: &str = "parse aborted";
const NOT_PARSED: [&str; 3] = ["parse error: ", "syn parse error: ", "nesting "];
type SourceFile = (String, String);
type Warning = (String, String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameworkChoice {
    Auto,
    Anchor,
    Native,
    Pinocchio,
    Solidity,
    Vyper,
    Move,
    Cosmwasm,
}

impl FrameworkChoice {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "auto" => Self::Auto,
            "anchor" => Self::Anchor,
            "native" => Self::Native,
            "pinocchio" => Self::Pinocchio,
            "solidity" | "sol" | "foundry" => Self::Solidity,
            "vyper" | "vy" | "moccasin" | "titanoboa" | "boa" => Self::Vyper,
            "move" | "sui" | "aptos" => Self::Move,
            "cosmwasm" | "cw" => Self::Cosmwasm,
            _ => return None,
        })
    }
}

fn collect(target: &Path) -> Result<(Vec<SourceFile>, Vec<Warning>)> {
    let root = target
        .canonicalize()
        .with_context(|| format!("cannot read target {}", target.display()))?;
    let mut files = Vec::new();
    let mut warnings = Vec::new();
    let mut vendored = Vec::new();

    let walk = WalkDir::new(&root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            let skipped = e.depth() > 0 && is_skipped_dir(e.path());
            if skipped && e.file_name() == "vendor" && e.file_type().is_dir() {
                vendored.push(rel(&root, e.path()));
            }
            !skipped
        });
    for entry in walk {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                warnings.push(("walk".into(), e.to_string()));
                continue;
            }
        };
        if entry.path_is_symlink() {
            warnings.push((
                rel(&root, entry.path()),
                "symbolic link; not followed".into(),
            ));
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if ext != "rs" && ext != "sol" && ext != "vy" && ext != "move" {
            continue;
        }
        if entry.metadata().map(|m| m.len()).unwrap_or(0) > MAX_FILE_BYTES {
            warnings.push((rel(&root, path), TOO_LARGE.into()));
            continue;
        }
        match std::fs::read_to_string(path) {
            Ok(src) => files.push((rel(&root, path), src)),
            Err(e) => warnings.push((rel(&root, path), format!("{NOT_UTF8}: {e}"))),
        }
    }
    warnings.extend(
        vendored
            .into_iter()
            .map(|dir| (dir, "vendored directory; not read".to_string())),
    );
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok((files, warnings))
}

fn is_skipped_dir(p: &Path) -> bool {
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    matches!(
        name,
        "target"
            | ".git"
            | ".corpus"
            | "node_modules"
            | "vendor"
            | ".github"
            | ".venv"
            | "__pycache__"
            | "out"
            | "cache"
    )
}

fn rel(root: &Path, p: &Path) -> String {
    let inside = p.strip_prefix(root).unwrap_or(p);
    let named = if inside.as_os_str().is_empty() {
        p.file_name().map_or(p, Path::new)
    } else {
        inside
    };
    named.to_string_lossy().replace('\\', "/")
}

fn cargo_manifests(target: &Path) -> Vec<(String, String)> {
    let Ok(root) = target.canonicalize() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in WalkDir::new(&root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !is_skipped_dir(e.path()))
        .flatten()
    {
        if !entry.file_type().is_file() || entry.file_name() != "Cargo.toml" {
            continue;
        }
        if entry.metadata().map(|m| m.len()).unwrap_or(0) > MAX_FILE_BYTES {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(entry.path()) {
            out.push((rel(&root, entry.path()), text));
        }
        if out.len() >= 64 {
            break;
        }
    }
    out.sort_by(|a: &(String, String), b: &(String, String)| a.0.cmp(&b.0));
    out
}

fn anchor_version_from(files: &[(String, String)]) -> Option<String> {
    // A tree may hold several programs; a v2 dependency anywhere makes the
    // tree v2, because the frontend must read the newest syntax it meets.
    let mut found: Option<(bool, String)> = None;
    for (path, text) in files {
        if path.rsplit('/').next() != Some("Cargo.toml") {
            continue;
        }
        for line in text.lines() {
            let l = line.trim();
            if l.starts_with('#') {
                continue;
            }
            let Some(rest) = l.strip_prefix("anchor-lang") else {
                continue;
            };
            let is_v2 = rest.starts_with("-v2");
            let rest = rest.trim_start_matches("-v2").trim_start();
            let Some(rest) = rest.strip_prefix('=') else {
                continue;
            };
            let tail = match rest.find("version") {
                Some(i) => &rest[i..],
                None => rest,
            };
            let version = match first_quoted(tail) {
                Some(v) if looks_like_a_version(&v) => v,
                _ if is_v2 => "2".to_string(),
                _ => String::new(),
            };
            if version.is_empty() {
                continue;
            }
            let better = match &found {
                None => true,
                Some((had_v2, _)) => is_v2 && !had_v2,
            };
            if better {
                found = Some((is_v2, version));
            }
        }
    }
    found.map(|(_, v)| v)
}

fn first_quoted(s: &str) -> Option<String> {
    let start = s.find('"')? + 1;
    let rest = &s[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn looks_like_a_version(s: &str) -> bool {
    !s.contains("://")
        && s.chars()
            .next()
            .map(|c| c.is_ascii_digit() || c == '^' || c == '~' || c == '=' || c == '*')
            .unwrap_or(false)
        && s.chars().any(|c| c.is_ascii_digit())
}

#[cfg(feature = "experimental")]
fn is_evm_non_source_path(rel_path: &str) -> bool {
    let normalized = rel_path.replace('\\', "/");
    for seg in ["lib", "test", "tests", "script", "scripts"] {
        if normalized.starts_with(&format!("{seg}/")) || normalized.contains(&format!("/{seg}/")) {
            return true;
        }
    }
    false
}

#[cfg(feature = "experimental")]
fn filter_evm_sources(
    files: &[SourceFile],
    ext: &str,
    single_file_target: bool,
) -> Vec<SourceFile> {
    let matching: Vec<SourceFile> = files
        .iter()
        .filter(|(p, _)| p.ends_with(ext))
        .cloned()
        .collect();
    if single_file_target {
        return matching;
    }
    let filtered: Vec<SourceFile> = matching
        .iter()
        .filter(|(p, _)| !is_evm_non_source_path(p))
        .cloned()
        .collect();
    if filtered.is_empty() {
        matching
    } else {
        filtered
    }
}

fn named_manifests(target: &Path, file_name: &str) -> Vec<(String, String)> {
    let Ok(root) = target.canonicalize() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in WalkDir::new(&root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| !is_skipped_dir(e.path()))
        .flatten()
    {
        if !entry.file_type().is_file() || entry.file_name() != file_name {
            continue;
        }
        if entry.metadata().map(|m| m.len()).unwrap_or(0) > MAX_FILE_BYTES {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(entry.path()) {
            out.push((rel(&root, entry.path()), text));
        }
        if out.len() >= 64 {
            break;
        }
    }
    out.sort_by(|a: &(String, String), b: &(String, String)| a.0.cmp(&b.0));
    out
}

#[cfg(feature = "experimental")]
fn is_move_non_source_path(rel_path: &str) -> bool {
    let normalized = rel_path.replace('\\', "/");
    for seg in ["tests", "test", "build", "examples"] {
        if normalized.starts_with(&format!("{seg}/")) || normalized.contains(&format!("/{seg}/")) {
            return true;
        }
    }
    false
}

#[cfg(feature = "experimental")]
fn filter_move_sources(files: &[SourceFile], single_file_target: bool) -> Vec<SourceFile> {
    let matching: Vec<SourceFile> = files
        .iter()
        .filter(|(p, _)| p.ends_with(".move"))
        .cloned()
        .collect();
    if single_file_target {
        return matching;
    }
    let filtered: Vec<SourceFile> = matching
        .iter()
        .filter(|(p, _)| !is_move_non_source_path(p))
        .cloned()
        .collect();
    if filtered.is_empty() {
        matching
    } else {
        filtered
    }
}

#[cfg(feature = "experimental")]
fn is_cosmwasm_non_source_path(rel_path: &str) -> bool {
    let normalized = rel_path.replace('\\', "/");
    for seg in ["tests", "test", "benches", "examples"] {
        if normalized.starts_with(&format!("{seg}/")) || normalized.contains(&format!("/{seg}/")) {
            return true;
        }
    }
    false
}

#[cfg(feature = "experimental")]
fn filter_cosmwasm_sources(files: &[SourceFile], single_file_target: bool) -> Vec<SourceFile> {
    let matching: Vec<SourceFile> = files
        .iter()
        .filter(|(p, _)| p.ends_with(".rs"))
        .cloned()
        .collect();
    if single_file_target {
        return matching;
    }
    let filtered: Vec<SourceFile> = matching
        .iter()
        .filter(|(p, _)| !is_cosmwasm_non_source_path(p))
        .cloned()
        .collect();
    if filtered.is_empty() {
        matching
    } else {
        filtered
    }
}

fn manifest_has_crate(manifests: &[(String, String)], crate_name: &str) -> bool {
    manifests.iter().any(|(_, text)| {
        text.lines().any(|line| {
            let trimmed = line.trim();
            !trimmed.starts_with('#') && trimmed.contains(crate_name)
        })
    })
}

fn is_cosmwasm_repo(manifests: &[(String, String)], files: &[SourceFile]) -> bool {
    let has_solana_manifest = manifest_has_crate(manifests, "anchor-lang")
        || manifest_has_crate(manifests, "solana-program")
        || manifest_has_crate(manifests, "pinocchio")
        || manifest_has_crate(manifests, "steel-api")
        || manifest_has_crate(manifests, "steel ");
    if has_solana_manifest {
        return false;
    }
    let has_solana_source = files.iter().any(|(p, s)| {
        p.ends_with(".rs")
            && (s.contains("solana_program")
                || s.contains("anchor_lang")
                || s.contains("pinocchio::")
                || s.contains("solana_account_view"))
    });
    if has_solana_source {
        return false;
    }
    if manifest_has_crate(manifests, "cosmwasm-std") {
        return true;
    }
    files
        .iter()
        .any(|(p, s)| p.ends_with(".rs") && s.contains("cosmwasm_std"))
}

fn has_project_file(target: &Path, name: &str) -> bool {
    target.is_dir() && target.join(name).is_file()
}

#[cfg(feature = "experimental")]
fn parse_remapping_entry(raw: &str) -> Option<(Option<String>, String, String)> {
    let line = raw.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let (lhs, rhs) = line.split_once('=')?;
    let target = rhs.trim().replace('\\', "/");
    if target.is_empty() {
        return None;
    }
    let lhs = lhs.trim();
    if let Some((ctx, prefix)) = lhs.split_once(':') {
        let p = prefix.trim().replace('\\', "/");
        if p.is_empty() {
            return None;
        }
        Some((Some(ctx.trim().replace('\\', "/")), p, target))
    } else {
        let p = lhs.replace('\\', "/");
        if p.is_empty() {
            return None;
        }
        Some((None, p, target))
    }
}

#[cfg(feature = "experimental")]
fn load_foundry_remappings(target: &Path) -> Vec<(Option<String>, String, String)> {
    let mut out = Vec::new();
    if !target.is_dir() {
        return out;
    }
    if let Ok(text) = std::fs::read_to_string(target.join("remappings.txt")) {
        for line in text.lines() {
            if let Some(entry) = parse_remapping_entry(line) {
                out.push(entry);
            }
        }
    }
    if let Ok(text) = std::fs::read_to_string(target.join("foundry.toml")) {
        let mut in_array = false;
        let mut buf = String::new();
        for line in text.lines() {
            let trimmed = line.split('#').next().unwrap_or("").trim();
            if !in_array {
                if let Some(rest) = trimmed.strip_prefix("remappings") {
                    let rest = rest.trim_start();
                    if let Some(after_eq) = rest.strip_prefix('=') {
                        buf.push_str(after_eq);
                        if after_eq.contains(']') {
                            in_array = false;
                        } else if after_eq.contains('[') {
                            in_array = true;
                        }
                    }
                }
            } else {
                buf.push(' ');
                buf.push_str(trimmed);
                if trimmed.contains(']') {
                    in_array = false;
                }
            }
        }
        if let (Some(start), Some(end)) = (buf.find('['), buf.rfind(']'))
            && end > start
        {
            for part in buf[start + 1..end].split(',') {
                let item = part.trim().trim_matches('"').trim_matches('\'');
                if let Some(entry) = parse_remapping_entry(item) {
                    out.push(entry);
                }
            }
        }
    }
    out
}

#[cfg(feature = "experimental")]
fn cosmwasm_crate_names(
    manifests: &[(String, String)],
) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    for (rel_path, text) in manifests {
        let norm = rel_path.replace('\\', "/");
        let crate_root = norm
            .strip_suffix("/Cargo.toml")
            .unwrap_or(if norm == "Cargo.toml" { "" } else { &norm })
            .to_string();
        let mut in_pkg = false;
        for line in text.lines() {
            let t = line.split('#').next().unwrap_or("").trim();
            if t.starts_with('[') {
                in_pkg = t == "[package]";
                continue;
            }
            if in_pkg
                && let Some(rest) = t.strip_prefix("name")
                && let Some(val) = rest.trim_start().strip_prefix('=')
            {
                let pkg = val.trim().trim_matches('"').trim_matches('\'').to_string();
                if !pkg.is_empty() {
                    out.insert(crate_root.clone(), pkg);
                }
                break;
            }
        }
    }
    out
}

#[cfg(not(feature = "experimental"))]
fn framework_label(fw: Framework) -> &'static str {
    match fw {
        Framework::Anchor => "Anchor",
        Framework::Native => "native Solana",
        Framework::Pinocchio => "Pinocchio",
        Framework::Solidity => "Solidity",
        Framework::Vyper => "Vyper",
        Framework::Move => "Move",
        Framework::Cosmwasm => "CosmWasm",
    }
}

pub fn load_program(target: &Path, choice: FrameworkChoice) -> Result<(Program, Vec<Warning>)> {
    let single_file_target = target.is_file();
    let (files, mut warnings) = collect(target)?;
    let manifests = cargo_manifests(target);
    let move_manifests = named_manifests(target, "Move.toml");
    let has_move_toml = has_project_file(target, "Move.toml") || !move_manifests.is_empty();
    let has_move = files.iter().any(|(p, _)| p.ends_with(".move"));
    let has_foundry_toml = has_project_file(target, "foundry.toml");
    let has_moccasin_toml = has_project_file(target, "moccasin.toml");
    let has_anchor = files
        .iter()
        .any(|(_, s)| s.contains("#[program]") || s.contains("anchor_lang"));
    let has_sol = files.iter().any(|(p, _)| p.ends_with(".sol"));
    let has_vy = files.iter().any(|(p, _)| p.ends_with(".vy"));
    let has_cosmwasm = is_cosmwasm_repo(&manifests, &files);
    // R3 B4: Pinocchio programs use `program_entrypoint!`/`AccountView` and no
    // Anchor macro, so they would otherwise be labelled native.
    let has_pinocchio = files.iter().any(|(_, s)| {
        s.contains("pinocchio")
            || s.contains(" program_entrypoint!")
            || s.starts_with("program_entrypoint!")
            || s.contains("\nprogram_entrypoint!")
            || s.contains("AccountView")
            || s.contains("solana_account_view")
    });

    let framework = match choice {
        FrameworkChoice::Auto => {
            if has_anchor {
                Framework::Anchor
            } else if has_move_toml || has_move {
                Framework::Move
            } else if has_foundry_toml || (has_sol && !has_vy) {
                Framework::Solidity
            } else if has_moccasin_toml || has_vy {
                Framework::Vyper
            } else if has_sol {
                Framework::Solidity
            } else if has_cosmwasm {
                Framework::Cosmwasm
            } else if has_pinocchio {
                Framework::Pinocchio
            } else {
                Framework::Native
            }
        }
        FrameworkChoice::Anchor => Framework::Anchor,
        FrameworkChoice::Native => Framework::Native,
        FrameworkChoice::Pinocchio => Framework::Pinocchio,
        FrameworkChoice::Solidity => Framework::Solidity,
        FrameworkChoice::Vyper => Framework::Vyper,
        FrameworkChoice::Move => Framework::Move,
        FrameworkChoice::Cosmwasm => Framework::Cosmwasm,
    };

    let mut program = match framework {
        Framework::Anchor => {
            let version = anchor_version_from(&manifests);
            let rs: Vec<(String, String)> = files
                .iter()
                .filter(|(p, _)| p.ends_with(".rs"))
                .cloned()
                .collect();
            let mut p = anchor::parse_files(&rs, version.clone());
            p.framework_variant = version.as_deref().map(|v| {
                let major = v
                    .trim_start_matches(|c: char| !c.is_ascii_digit())
                    .split(|c: char| !c.is_ascii_digit())
                    .next()
                    .unwrap_or("");
                if major.parse::<u32>().unwrap_or(1) >= 2 {
                    "anchor-v2".to_string()
                } else {
                    "anchor".to_string()
                }
            });
            // A mixed tree (metaplex: Anchor bubblegum plus the native
            // token-metadata processor) is read by both frontends. Entry points
            // the Anchor frontend already resolved are not duplicated.
            if tree_has_native_entrypoint(&rs) {
                #[cfg(feature = "experimental")]
                {
                    let native = native::parse_files(&rs, Framework::Native, None);
                    for ep in native.entry_points {
                        if !p.entry_points.iter().any(|e| e.span == ep.span) {
                            p.entry_points.push(ep);
                        }
                    }
                    for st in native.state_types {
                        if !p.state_types.iter().any(|s| s.name == st.name) {
                            p.state_types.push(st);
                        }
                    }
                    p.unknowns.extend(native.unknowns);
                    p.entry_points.sort_by(|a, b| {
                        (&a.span.file, a.span.start, &a.name).cmp(&(
                            &b.span.file,
                            b.span.start,
                            &b.name,
                        ))
                    });
                }
                #[cfg(not(feature = "experimental"))]
                {
                    let note = "native entrypoint! found alongside Anchor code; the native part was not read (rebuild with --features experimental to include the experimental native frontend)";
                    p.unknowns.push(Unknown::new(note));
                    warnings.push((rel(target, target), note.to_string()));
                }
            }
            p
        }
        #[cfg(feature = "experimental")]
        Framework::Native | Framework::Pinocchio => {
            let rs: Vec<(String, String)> = files
                .iter()
                .filter(|(p, _)| p.ends_with(".rs"))
                .cloned()
                .collect();
            native::parse_files(&rs, framework, None)
        }
        #[cfg(feature = "experimental")]
        Framework::Solidity => {
            let sol = filter_evm_sources(&files, ".sol", single_file_target);
            let variant = if has_foundry_toml {
                Some("foundry".to_string())
            } else {
                Some("solidity".to_string())
            };
            let remappings = load_foundry_remappings(target);
            foundry::parse_files_with_remappings(&sol, variant, &remappings)
        }
        #[cfg(feature = "experimental")]
        Framework::Vyper => {
            let vy = filter_evm_sources(&files, ".vy", single_file_target);
            let variant = if has_moccasin_toml {
                Some("moccasin".to_string())
            } else {
                Some("vyper".to_string())
            };
            vyper::parse_files(&vy, variant)
        }
        #[cfg(feature = "experimental")]
        Framework::Move => {
            let mv = filter_move_sources(&files, single_file_target);
            let variant = move_lang::detect_dialect(&move_manifests, &mv);
            move_lang::parse_files(&mv, variant)
        }
        #[cfg(feature = "experimental")]
        Framework::Cosmwasm => {
            let cw = filter_cosmwasm_sources(&files, single_file_target);
            let crate_names = cosmwasm_crate_names(&manifests);
            cosmwasm::parse_files_with_crates(&cw, Some("cosmwasm".to_string()), crate_names)
        }
        #[cfg(not(feature = "experimental"))]
        other => {
            let _ = single_file_target;
            anyhow::bail!(
                "{} is experimental and not included in the default build (Anchor only); rebuild with `--features experimental` to enable it",
                framework_label(other)
            );
        }
    };
    program.files_not_read = files_not_parsed(&program.unknowns, &files);
    program
        .files_not_read
        .extend(files_not_opened(target, framework, &warnings));
    program.files_not_read.sort();
    program.unknowns.extend(
        warnings
            .iter()
            .map(|(path, why)| crate::ir::Unknown::new(format!("{path}: {why}"))),
    );
    if program.entry_points.is_empty() && !program.files.is_empty() {
        warnings.push((
            rel(target, target),
            "no entry points found in scanned source files".to_string(),
        ));
    }
    Ok((program, warnings))
}

fn files_not_parsed(unknowns: &[Unknown], files: &[SourceFile]) -> Vec<FileNotRead> {
    let why = |path: &str| {
        unknowns.iter().find_map(|unknown| {
            let reason = unknown.reason.as_str();
            if reason.starts_with(PARSE_ABORTED) {
                return Some(reason);
            }
            let reason = reason.strip_prefix(path)?.strip_prefix(": ")?;
            let is_about_the_file = NOT_PARSED.iter().any(|start| reason.starts_with(start));
            is_about_the_file.then_some(reason)
        })
    };
    files
        .iter()
        .filter_map(|(path, src)| {
            Some(FileNotRead {
                file: path.clone(),
                reason: why(path)?.to_string(),
                sha256: crate::sha256::hex(src.as_bytes()),
            })
        })
        .collect()
}

fn files_not_opened(target: &Path, framework: Framework, warnings: &[Warning]) -> Vec<FileNotRead> {
    let extension = match framework {
        Framework::Solidity => ".sol",
        Framework::Vyper => ".vy",
        Framework::Move => ".move",
        Framework::Anchor | Framework::Native | Framework::Pinocchio | Framework::Cosmwasm => ".rs",
    };
    warnings
        .iter()
        .filter(|(path, why)| {
            path.ends_with(extension) && (why.starts_with(NOT_UTF8) || why == TOO_LARGE)
        })
        .map(|(path, why)| {
            let bytes = std::fs::read(target.join(path)).or_else(|_| std::fs::read(target));
            FileNotRead {
                file: path.clone(),
                reason: why.clone(),
                sha256: crate::sha256::hex(&bytes.unwrap_or_default()),
            }
        })
        .collect()
}

fn tree_has_native_entrypoint(files: &[(String, String)]) -> bool {
    files.iter().any(|(_, s)| {
        s.contains("entrypoint!(process_instruction")
            || s.contains("entrypoint!(")
            || s.contains("program_entrypoint!")
    })
}

#[cfg(feature = "experimental")]
pub fn build_run(program: Program, budget: usize) -> Run {
    build_run_with(program, budget, false)
}

#[cfg(feature = "experimental")]
pub fn build_run_with(program: Program, budget: usize, experimental: bool) -> Run {
    let facts = Facts::build(&program);
    let mut all = generators::run_all(&program, &facts);
    if experimental {
        for h in &mut all {
            crate::gate::annotate(h);
        }
    } else {
        all.retain(|h| crate::gate::is_enabled(&h.generator));
    }
    rank::enrich(&program, &mut all);
    rank::apply(&rank::DEFAULT, &mut all);
    let (mut reached, mut parked): (Vec<_>, Vec<_>) =
        all.into_iter().partition(|h| h.sink.is_reached());
    rank::rank_reached(&mut reached, budget);
    parked.sort_by(|a, b| a.id.cmp(&b.id));
    let cov = coverage::build_with(&program, &facts, experimental);

    let inputs: Vec<Input> = if program.sources.is_empty() {
        program
            .files
            .iter()
            .map(|f| Input::of(f.clone(), f.as_bytes()))
            .collect()
    } else {
        program
            .sources
            .iter()
            .map(|(f, src)| Input::of(f.clone(), src.as_bytes()))
            .collect()
    };

    let loc = program.loc;
    let hypotheses_total = reached.len();
    let hypotheses_beyond_budget = reached.iter().filter(|h| !h.within_budget).count();
    let per_kloc = if loc > 0 {
        ((hypotheses_total as f64) * 1000.0 / loc as f64 * 1000.0).round() / 1000.0
    } else {
        0.0
    };

    let mut blind_spots = vec![
        "hypotheses, not findings: no severity, no exploitability verdict, no score beyond the rank".into(),
        "offline: deployed state (admin-set config, live oracle accounts, upgrade authority, deployed program hashes) is invisible".into(),
        "deterministic and offline: no network, no LLM, no wall-clock field".into(),
    ];
    if cov.cells_not_examined > 0 {
        blind_spots.push(cov.summary.clone());
    }
    if program.all_unknowns().next().is_some() {
        let n = program.all_unknowns().count();
        blind_spots.push(format!(
            "{n} IR Unknown(s): resolution failed and is reported, never guessed"
        ));
    }
    if !crate::facts::is_supported(program.framework) {
        blind_spots.push(format!(
            "framework {:?} is not supported in this build",
            program.framework
        ));
    }
    let disabled: Vec<&str> = generators::implemented_ids()
        .iter()
        .copied()
        .filter(|id| !crate::gate::is_enabled(id))
        .collect();
    if experimental {
        if !disabled.is_empty() {
            blind_spots.push(format!(
                "experimental: {} generator(s) are gated off by default; their hypotheses carry `experimental: true` and their construction-precision numbers (--experimental)",
                disabled.join(", ")
            ));
        }
    } else if !disabled.is_empty() {
        blind_spots.push(format!(
            "{} generator(s) are gated off by default (construction precision below the 50% gate); --experimental includes them with their numbers",
            disabled.join(", ")
        ));
    }

    Run {
        schema: Run::schema_id().to_string(),
        tool: Tool {
            name: "suspect".into(),
            version: crate::VERSION.to_string(),
        },
        inputs,
        budget,
        hypotheses: reached,
        parked,
        loc,
        hypotheses_total,
        hypotheses_beyond_budget,
        hypotheses_per_kloc: per_kloc,
        coverage: cov,
        blind_spots,
    }
}

#[cfg(feature = "experimental")]
pub fn scan(
    target: &Path,
    choice: FrameworkChoice,
    budget: usize,
) -> Result<(Run, Program, Vec<Warning>)> {
    scan_with(target, choice, budget, false)
}

#[cfg(feature = "experimental")]
pub fn scan_with(
    target: &Path,
    choice: FrameworkChoice,
    budget: usize,
    experimental: bool,
) -> Result<(Run, Program, Vec<Warning>)> {
    let (program, warnings) = load_program(target, choice)?;
    let run = build_run_with(program.clone(), budget, experimental);
    Ok((run, program, warnings))
}

#[cfg(all(test, feature = "experimental"))]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn scans_a_tiny_anchor_tree() {
        let dir = tempdir().unwrap();
        let src = r#"
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> {
        let v = &mut ctx.accounts.vault;
        v.total = 1;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub authority: Pubkey, pub total: u64 }
"#;
        fs::write(dir.path().join("lib.rs"), src).unwrap();
        let (run, program, _w) = scan(dir.path(), FrameworkChoice::Auto, 25).unwrap();
        assert_eq!(program.framework, Framework::Anchor);
        assert_eq!(
            run.hypotheses.len(),
            run.hypotheses.iter().filter(|h| !h.id.is_empty()).count()
        );
        assert_eq!(run.schema, "suspect.run/v1");
    }

    #[test]
    fn solidity_and_vyper_projects_are_detected_and_parsed() {
        let sol_dir = tempdir().unwrap();
        fs::write(sol_dir.path().join("foundry.toml"), "[profile.default]\n").unwrap();
        fs::create_dir_all(sol_dir.path().join("src")).unwrap();
        fs::write(
            sol_dir.path().join("src/Vault.sol"),
            "contract V { address owner; function ping() external { owner = msg.sender; } }",
        )
        .unwrap();
        let (run, program, _w) = scan(sol_dir.path(), FrameworkChoice::Auto, 25).unwrap();
        assert_eq!(program.framework, Framework::Solidity);
        assert_eq!(program.framework_variant.as_deref(), Some("foundry"));
        assert_eq!(program.entry_points.len(), 1);
        assert!(!run.blind_spots.iter().any(|s| s.contains("not supported")));

        let vy_dir = tempdir().unwrap();
        fs::write(
            vy_dir.path().join("moccasin.toml"),
            "[project]\nsrc = 'src'\n",
        )
        .unwrap();
        fs::create_dir_all(vy_dir.path().join("src")).unwrap();
        fs::write(
            vy_dir.path().join("src/Vault.vy"),
            "owner: public(address)\n@external\ndef ping():\n    self.owner = msg.sender\n",
        )
        .unwrap();
        let (vy_run, vy_program, _w) = scan(vy_dir.path(), FrameworkChoice::Auto, 25).unwrap();
        assert_eq!(vy_program.framework, Framework::Vyper);
        assert_eq!(vy_program.framework_variant.as_deref(), Some("moccasin"));
        assert_eq!(vy_program.entry_points.len(), 1);
        assert!(
            !vy_run
                .blind_spots
                .iter()
                .any(|s| s.contains("not supported"))
        );
    }
}

#[cfg(all(test, feature = "experimental"))]
mod extra_tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn framework_choice_parses_every_variant() {
        assert_eq!(FrameworkChoice::parse("auto"), Some(FrameworkChoice::Auto));
        assert_eq!(
            FrameworkChoice::parse("anchor"),
            Some(FrameworkChoice::Anchor)
        );
        assert_eq!(
            FrameworkChoice::parse("native"),
            Some(FrameworkChoice::Native)
        );
        assert_eq!(
            FrameworkChoice::parse("pinocchio"),
            Some(FrameworkChoice::Pinocchio)
        );
        assert_eq!(
            FrameworkChoice::parse("solidity"),
            Some(FrameworkChoice::Solidity)
        );
        assert_eq!(
            FrameworkChoice::parse("sol"),
            Some(FrameworkChoice::Solidity)
        );
        assert_eq!(FrameworkChoice::parse("cobol"), None);
    }

    #[test]
    fn empty_target_has_zero_loc_and_per_kloc() {
        let dir = tempdir().unwrap();
        let (run, program, _w) = scan(dir.path(), FrameworkChoice::Auto, 25).unwrap();
        assert_eq!(program.loc, 0);
        assert_eq!(run.hypotheses_per_kloc, 0.0);
        assert_eq!(run.loc, 0);
    }

    #[test]
    fn skipped_directories_are_not_walked() {
        assert!(is_skipped_dir(std::path::Path::new("target")));
        assert!(is_skipped_dir(std::path::Path::new(".git")));
        assert!(is_skipped_dir(std::path::Path::new("node_modules")));
        assert!(!is_skipped_dir(std::path::Path::new("src")));
    }

    #[test]
    fn oversized_file_is_skipped_with_a_warning() {
        let dir = tempdir().unwrap();
        let big = "a".repeat((MAX_FILE_BYTES + 1) as usize);
        fs::write(dir.path().join("big.rs"), big).unwrap();
        fs::write(dir.path().join("ok.rs"), "pub fn f() {}").unwrap();
        let (_run, program, warnings) = scan(dir.path(), FrameworkChoice::Auto, 25).unwrap();
        assert_eq!(program.files, vec!["ok.rs".to_string()]);
        assert!(
            warnings
                .iter()
                .any(|(p, m)| p == "big.rs" && m.contains("size cap"))
        );
    }

    #[test]
    fn a_file_exactly_at_the_cap_is_kept() {
        // Kills a `>` -> `>=` flip on the size cap.
        let dir = tempdir().unwrap();
        let pad = (MAX_FILE_BYTES as usize).saturating_sub(2);
        let exact = format!("//{}", "a".repeat(pad));
        assert_eq!(exact.len() as u64, MAX_FILE_BYTES);
        fs::write(dir.path().join("exact.rs"), exact).unwrap();
        let (_run, program, _w) = scan(dir.path(), FrameworkChoice::Auto, 25).unwrap();
        assert_eq!(program.files, vec!["exact.rs".to_string()]);
    }

    #[test]
    fn a_large_but_under_cap_file_is_read() {
        // 1.1 MB: under the 2 MB cap, above any plausible mutation of the
        // `2 * 1024 * 1024` constant.
        let dir = tempdir().unwrap();
        let body = format!("//{}", "a".repeat(1_100_000));
        fs::write(dir.path().join("big.rs"), body).unwrap();
        let (_run, program, _w) = scan(dir.path(), FrameworkChoice::Auto, 25).unwrap();
        assert_eq!(program.files, vec!["big.rs".to_string()]);
    }

    #[test]
    fn only_rust_solidity_and_vyper_sources_are_collected() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("a.txt"), "not source").unwrap();
        fs::write(dir.path().join("b.rs"), "pub fn f() {}").unwrap();
        fs::write(dir.path().join("C.sol"), "contract C {}").unwrap();
        fs::write(dir.path().join("D.vy"), "owner: public(address)\n").unwrap();
        let (files, _w) = collect(dir.path()).unwrap();
        let names: Vec<&str> = files.iter().map(|(f, _)| f.as_str()).collect();
        assert!(names.contains(&"b.rs"));
        assert!(names.contains(&"C.sol"));
        assert!(names.contains(&"D.vy"));
        assert!(!names.contains(&"a.txt"));
    }

    #[test]
    fn every_skipped_directory_name_is_recognised() {
        for name in [
            "target",
            ".git",
            ".corpus",
            "node_modules",
            "vendor",
            ".github",
        ] {
            assert!(is_skipped_dir(std::path::Path::new(name)), "{name}");
        }
        assert!(!is_skipped_dir(std::path::Path::new("programs")));
    }

    fn unread(program: &Program) -> Vec<(&str, &str)> {
        program
            .files_not_read
            .iter()
            .map(|f| (f.file.as_str(), f.reason.split(": ").next().unwrap()))
            .collect()
    }

    #[test]
    fn every_frontend_names_the_files_it_could_not_parse() {
        let deep = format!("fn f() {{ {}1{} }}", "(".repeat(900), ")".repeat(900));
        let deep_move = format!("module a::m {{ {}{} }}", "(".repeat(900), ")".repeat(900));
        for (choice, file, source, reason) in [
            (FrameworkChoice::Anchor, "a.rs", "fn (", "parse error"),
            (FrameworkChoice::Native, "a.rs", "fn (", "parse error"),
            (FrameworkChoice::Cosmwasm, "a.rs", "fn (", "syn parse error"),
            (FrameworkChoice::Anchor, "a.rs", &deep, "nesting exceeds"),
            (FrameworkChoice::Cosmwasm, "a.rs", &deep, "nesting depth"),
            (FrameworkChoice::Move, "a.move", &deep_move, "nesting depth"),
        ] {
            let dir = tempdir().unwrap();
            fs::write(dir.path().join(file), source).unwrap();
            fs::write(dir.path().join("fine.rs"), "fn fine() {}").unwrap();
            let (program, _) = load_program(dir.path(), choice).unwrap();
            let found = unread(&program);
            assert_eq!(found.len(), 1, "{found:?}");
            assert_eq!(found[0].0, file);
            assert!(found[0].1.starts_with(reason), "{found:?}");
        }
    }

    #[test]
    fn a_file_of_another_language_or_a_place_inside_a_file_is_not_an_unread_file() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("a.sol"), [0xff, 0xfe, 0x00]).unwrap();
        fs::write(dir.path().join("lib.rs"), "mod missing; other!{}").unwrap();
        let (program, _) = load_program(dir.path(), FrameworkChoice::Anchor).unwrap();
        assert!(program.unknowns.len() > 1, "{:?}", program.unknowns);
        assert_eq!(unread(&program), []);
    }

    #[test]
    fn a_file_over_the_size_cap_is_not_read_and_keeps_its_own_hash() {
        let dir = tempdir().unwrap();
        let big = " ".repeat(MAX_FILE_BYTES as usize + 1);
        fs::write(dir.path().join("big.rs"), &big).unwrap();
        fs::write(dir.path().join("whole.rs"), &big[1..]).unwrap();
        for target in [dir.path().to_path_buf(), dir.path().join("big.rs")] {
            let (program, _) = load_program(&target, FrameworkChoice::Anchor).unwrap();
            assert_eq!(program.files_not_read.len(), 1, "{}", target.display());
            assert_eq!(program.files_not_read[0].reason, TOO_LARGE);
            assert_eq!(
                program.files_not_read[0].sha256,
                crate::sha256::hex(big.as_bytes())
            );
        }
    }

    #[test]
    fn when_parsing_is_given_up_no_file_counts_as_read() {
        let files = [("a.rs".to_string(), String::new())];
        let unknowns = [Unknown::new("parse aborted: no thread")];
        assert_eq!(files_not_parsed(&unknowns, &files).len(), 1);
        assert_eq!(files_not_parsed(&[], &files), []);
    }

    #[test]
    fn non_utf8_source_is_reported_not_read() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("bad.rs"), [0xff, 0xfe, 0x00]).unwrap();
        let (_run, program, warnings) = scan(dir.path(), FrameworkChoice::Anchor, 25).unwrap();
        assert!(program.files.is_empty());
        assert_eq!(unread(&program), [("bad.rs", "not read as UTF-8")]);
        assert_eq!(
            program.files_not_read[0].sha256,
            crate::sha256::hex(&[0xff, 0xfe, 0x00])
        );
        assert!(
            warnings
                .iter()
                .any(|(p, m)| p == "bad.rs" && m.contains("UTF-8"))
        );
    }

    // R3 B1: the framework variant comes from Cargo.toml, and the frontend it
    // describes (a reference context, lifetime-less types) still resolves.
    const V2_TREE_LIB: &str = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: &mut Context<Go>) -> Result<()> {
        ctx.accounts.vault.total = 1;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Go {
    #[account(mut)]
    pub vault: Account<Vault>,
    pub authority: Signer,
}
#[account]
pub struct Vault { pub authority: Pubkey, pub total: u64 }
"#;

    #[test]
    fn anchor_version_comes_from_cargo_toml() {
        let files = vec![
            (
                "programs/demo/Cargo.toml".to_string(),
                "[dependencies]\nanchor-lang = { version = \"2.0.0\", features = [\"idl\"] }\n"
                    .to_string(),
            ),
            (
                "programs/demo/src/lib.rs".to_string(),
                V2_TREE_LIB.to_string(),
            ),
        ];
        assert_eq!(anchor_version_from(&files).as_deref(), Some("2.0.0"));
        let plain = vec![(
            "Cargo.toml".to_string(),
            "[dependencies]\nanchor-lang = \"0.31.1\"\n".to_string(),
        )];
        assert_eq!(anchor_version_from(&plain).as_deref(), Some("0.31.1"));
        assert_eq!(
            anchor_version_from(&[(
                "Cargo.toml".to_string(),
                "[package]\nname = \"x\"\n".to_string()
            )]),
            None
        );
    }

    #[test]
    fn cargo_manifests_reads_only_files_named_cargo_toml() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("Cargo.toml"),
            "[dependencies]\nanchor-lang = \"0.31.1\"\n",
        )
        .unwrap();
        fs::write(dir.path().join("package.toml"), "name = \"x\"\n").unwrap();
        let manifests = cargo_manifests(dir.path());
        assert_eq!(
            manifests
                .iter()
                .map(|(p, _)| p.as_str())
                .collect::<Vec<_>>(),
            vec!["Cargo.toml"]
        );
    }

    #[test]
    fn every_manifest_under_the_cap_is_collected() {
        let dir = tempdir().unwrap();
        for crate_dir in ["alpha", "beta"] {
            fs::create_dir_all(dir.path().join(crate_dir)).unwrap();
            fs::write(
                dir.path().join(crate_dir).join("Cargo.toml"),
                "[package]\nname = \"x\"\n",
            )
            .unwrap();
        }
        let manifests = cargo_manifests(dir.path());
        assert_eq!(manifests.len(), 2);
        assert_eq!(manifests[0].0, "alpha/Cargo.toml");
        assert_eq!(manifests[1].0, "beta/Cargo.toml");
    }

    #[test]
    fn a_manifest_exactly_at_the_cap_is_read() {
        let dir = tempdir().unwrap();
        let head = "[dependencies]\nanchor-lang = \"2.0.0\"\n";
        let text = format!("{head}{}", "#".repeat(MAX_FILE_BYTES as usize - head.len()));
        assert_eq!(text.len() as u64, MAX_FILE_BYTES);
        fs::write(dir.path().join("Cargo.toml"), &text).unwrap();
        let manifests = cargo_manifests(dir.path());
        assert_eq!(manifests.len(), 1);
        assert_eq!(anchor_version_from(&manifests).as_deref(), Some("2.0.0"));
    }

    #[test]
    fn an_oversized_manifest_is_skipped() {
        let dir = tempdir().unwrap();
        let text = format!(
            "[dependencies]\nanchor-lang = \"2.0.0\"\n{}",
            "#".repeat(MAX_FILE_BYTES as usize)
        );
        assert!(text.len() as u64 > MAX_FILE_BYTES);
        fs::write(dir.path().join("Cargo.toml"), &text).unwrap();
        assert!(cargo_manifests(dir.path()).is_empty());
    }

    #[test]
    fn a_v2_requirement_wins_over_a_git_url() {
        let files = vec![(
            "programs/a/Cargo.toml".to_string(),
            "[dependencies]\nanchor-lang-v2 = { git = \"https://example.invalid/anchor\" }\n"
                .to_string(),
        )];
        assert_eq!(anchor_version_from(&files).as_deref(), Some("2"));
    }

    #[test]
    fn a_git_requirement_is_not_a_version() {
        let files = vec![(
            "Cargo.toml".to_string(),
            "[dependencies]\nanchor-lang = { git = \"https://example.invalid/anchor\" }\n"
                .to_string(),
        )];
        assert_eq!(anchor_version_from(&files), None);
    }

    #[test]
    fn the_first_plain_requirement_wins() {
        let files = vec![
            (
                "a/Cargo.toml".to_string(),
                "[dependencies]\nanchor-lang = \"0.31.1\"\n".to_string(),
            ),
            (
                "b/Cargo.toml".to_string(),
                "[dependencies]\nanchor-lang = \"0.29.0\"\n".to_string(),
            ),
        ];
        assert_eq!(anchor_version_from(&files).as_deref(), Some("0.31.1"));
    }

    #[test]
    fn a_version_requirement_starts_with_a_digit_or_a_range_operator() {
        for v in ["0.31.1", "^0.31", "~1.2", "=1.2", "*1.2"] {
            assert!(looks_like_a_version(v), "{v}");
        }
        for v in ["abc", "v0.31", "", "git+https://example.invalid/x"] {
            assert!(!looks_like_a_version(v), "{v}");
        }
    }

    const PAYOUT_TREE: &str = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn withdraw(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
        token_interface::transfer_checked(ctx.accounts.withdraw_ctx(), amount, 6)?;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Withdraw<'info> {
    #[account(mut)]
    pub state: Account<'info, State>,
    #[account(mut)]
    pub destination: UncheckedAccount<'info>,
    pub token_program: Interface<'info, TokenInterface>,
}
#[account]
pub struct State { pub authority: Pubkey, pub dest: Pubkey, pub total: u64 }
"#;

    #[test]
    fn a_scanned_tree_reports_hypotheses_per_kloc() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("lib.rs"), PAYOUT_TREE).unwrap();
        let (run, program, _w) = scan_with(dir.path(), FrameworkChoice::Auto, 25, true).unwrap();
        assert!(program.loc > 0);
        assert!(!run.hypotheses.is_empty());
        assert!(run.hypotheses_per_kloc > 0.0);
    }

    #[test]
    fn v2_tree_records_the_variant_and_resolves_the_instruction() {
        let dir = tempdir().unwrap();
        let prog = dir.path().join("programs/demo");
        fs::create_dir_all(prog.join("src")).unwrap();
        fs::write(
            prog.join("Cargo.toml"),
            "[package]\nname = \"demo\"\n[dependencies]\nanchor-lang = \"2.0.0\"\n",
        )
        .unwrap();
        fs::write(prog.join("src/lib.rs"), V2_TREE_LIB).unwrap();
        let (_run, program, _w) = scan(dir.path(), FrameworkChoice::Auto, 25).unwrap();
        assert_eq!(program.framework, Framework::Anchor);
        assert_eq!(program.anchor_version.as_deref(), Some("2.0.0"));
        assert_eq!(program.framework_variant.as_deref(), Some("anchor-v2"));
        let ep = &program.entry_points[0];
        assert_eq!(ep.accounts_type.as_deref(), Some("Go"));
        assert_eq!(ep.accounts.len(), 2);
    }

    // ------------------------------------------------------------------
    // R3 B6: the survivors of run `46886848519` (shard 3, this file)
    // ------------------------------------------------------------------

    #[test]
    fn tree_has_native_entrypoint_reads_each_marker() {
        let files = |s: &str| vec![("a.rs".to_string(), s.to_string())];
        assert!(tree_has_native_entrypoint(&files(
            "entrypoint!(process_instruction);"
        )));
        assert!(tree_has_native_entrypoint(&files("entrypoint!(run);")));
        assert!(tree_has_native_entrypoint(&files(
            "program_entrypoint!(run);"
        )));
        assert!(!tree_has_native_entrypoint(&files("fn main() {}")));
        assert!(!tree_has_native_entrypoint(&[]));
    }

    const ANCHOR_HALF: &str = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> {
        let vault = &mut ctx.accounts.vault;
        vault.total = 1;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
}
#[account]
pub struct Vault { pub total: u64 }
"#;

    const NATIVE_HALF: &str = r#"
use solana_program::{account_info::{next_account_info, AccountInfo}, pubkey::Pubkey, entrypoint::ProgramResult};
entrypoint!(process_instruction);
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault = next_account_info(iter)?;
    **vault.try_borrow_mut_lamports()? -= 1;
    Ok(())
}
#[repr(C)]
pub struct NativeState { pub total: u64 }
"#;

    #[test]
    fn a_mixed_tree_merges_the_native_entry_point_and_state() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("anchor.rs"), ANCHOR_HALF).unwrap();
        fs::write(dir.path().join("native.rs"), NATIVE_HALF).unwrap();
        let (_run, program, _w) = scan(dir.path(), FrameworkChoice::Auto, 25).unwrap();
        assert_eq!(program.framework, Framework::Anchor);
        let names: Vec<&str> = program
            .entry_points
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert!(names.contains(&"go"), "{names:?}");
        assert!(
            names.contains(&"process_instruction"),
            "the native entry point is merged in: {names:?}"
        );
        assert_eq!(names.len(), 2, "no duplicates: {names:?}");
        assert_eq!(
            program
                .state_types
                .iter()
                .filter(|s| s.name == "NativeState")
                .count(),
            1,
            "{:?}",
            program.state_types
        );
    }

    #[test]
    fn a_pinocchio_marker_alone_selects_the_pinocchio_framework() {
        let view = tempdir().unwrap();
        fs::write(
            view.path().join("lib.rs"),
            "pub fn f(a: &AccountView) { let _ = a; }",
        )
        .unwrap();
        let (_run, program, _w) = scan(view.path(), FrameworkChoice::Auto, 25).unwrap();
        assert_eq!(
            program.framework,
            Framework::Pinocchio,
            "`AccountView` alone is a Pinocchio marker"
        );

        let entry = tempdir().unwrap();
        fs::write(
            entry.path().join("lib.rs"),
            "program_entrypoint!(process_instruction);",
        )
        .unwrap();
        let (_run, program, _w) = scan(entry.path(), FrameworkChoice::Auto, 25).unwrap();
        assert_eq!(
            program.framework,
            Framework::Pinocchio,
            "`program_entrypoint!` alone is a Pinocchio marker"
        );
    }

    #[test]
    fn an_unexamined_cell_is_named_in_the_blind_spots() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("lib.rs"),
            r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> {
        mystery_helper(ctx.accounts.vault.to_account_info())
    }
}
#[derive(Accounts)]
pub struct Go<'info> {
    pub vault: Account<'info, Vault>,
}
#[account]
pub struct Vault { pub total: u64 }
"#,
        )
        .unwrap();
        let (run, _program, _w) = scan(dir.path(), FrameworkChoice::Auto, 25).unwrap();
        assert!(
            run.blind_spots.iter().any(|s| s.contains("cells read")),
            "{:?}",
            run.blind_spots
        );
    }
    #[test]
    fn parses_move_and_cosmwasm_framework_choices() {
        assert_eq!(FrameworkChoice::parse("move"), Some(FrameworkChoice::Move));
        assert_eq!(FrameworkChoice::parse("sui"), Some(FrameworkChoice::Move));
        assert_eq!(FrameworkChoice::parse("aptos"), Some(FrameworkChoice::Move));
        assert_eq!(
            FrameworkChoice::parse("cosmwasm"),
            Some(FrameworkChoice::Cosmwasm)
        );
        assert_eq!(
            FrameworkChoice::parse("cw"),
            Some(FrameworkChoice::Cosmwasm)
        );
    }

    #[test]
    fn autodetects_move_and_skips_tests_and_build_dirs() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("Move.toml"),
            "[package]\nname = \"vault\"\n[dependencies]\nSui = { git = \"https://github.com/MystenLabs/sui.git\" }\n",
        )
        .unwrap();
        fs::create_dir_all(dir.path().join("sources")).unwrap();
        fs::create_dir_all(dir.path().join("tests")).unwrap();
        fs::create_dir_all(dir.path().join("build")).unwrap();
        fs::write(
            dir.path().join("sources/vault.move"),
            "module demo::vault {
    public struct V has key { id: UID }
    public entry fun go(v: &mut V) {}
}",
        )
        .unwrap();
        fs::write(
            dir.path().join("tests/vault_tests.move"),
            "module demo::vault_tests { public entry fun ignored_test() {} }",
        )
        .unwrap();
        fs::write(
            dir.path().join("build/compiled.move"),
            "module demo::compiled { public entry fun ignored_build() {} }",
        )
        .unwrap();

        let (program, _w) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
        assert_eq!(program.framework, Framework::Move);
        assert_eq!(program.framework_variant.as_deref(), Some("sui-move"));
        assert_eq!(program.entry_points.len(), 1);
        assert_eq!(program.entry_points[0].name, "go");
    }

    #[test]
    fn autodetects_cosmwasm_and_never_misdetects_solana() {
        let cw_dir = tempdir().unwrap();
        fs::write(
            cw_dir.path().join("Cargo.toml"),
            "[package]\nname = \"cw-vault\"\n[dependencies]\ncosmwasm-std = \"2.0\"\n",
        )
        .unwrap();
        fs::create_dir_all(cw_dir.path().join("src")).unwrap();
        fs::write(
            cw_dir.path().join("src/contract.rs"),
            "use cosmwasm_std::{entry_point, DepsMut, Env, MessageInfo, Response}; #[entry_point] pub fn execute(deps: DepsMut, _env: Env, _info: MessageInfo, _msg: ExecuteMsg) -> Result<Response, Error> { Ok(Response::new()) }",
        )
        .unwrap();
        let (cw_prog, _w) = load_program(cw_dir.path(), FrameworkChoice::Auto).unwrap();
        assert_eq!(cw_prog.framework, Framework::Cosmwasm);
        assert_eq!(cw_prog.entry_points.len(), 1);

        let sol_dir = tempdir().unwrap();
        fs::write(
            sol_dir.path().join("Cargo.toml"),
            "[package]\nname = \"sol-prog\"\n[dependencies]\nsolana-program = \"2.0\"\n# not cosmwasm-std\n",
        )
        .unwrap();
        fs::create_dir_all(sol_dir.path().join("src")).unwrap();
        fs::write(
            sol_dir.path().join("src/lib.rs"),
            "use solana_program::entrypoint::ProgramResult; pub fn go() -> ProgramResult { Ok(()) }",
        )
        .unwrap();
        let (sol_prog, _w) = load_program(sol_dir.path(), FrameworkChoice::Auto).unwrap();
        assert_eq!(sol_prog.framework, Framework::Native);
    }

    #[test]
    fn named_manifests_respects_size_cap_and_count_cap() {
        let dir = tempdir().unwrap();
        let exact = "#".repeat(MAX_FILE_BYTES as usize);
        let over = "#".repeat(MAX_FILE_BYTES as usize + 1);
        fs::create_dir_all(dir.path().join("exact")).unwrap();
        fs::create_dir_all(dir.path().join("over")).unwrap();
        fs::write(dir.path().join("exact/Move.toml"), &exact).unwrap();
        fs::write(dir.path().join("over/Move.toml"), &over).unwrap();
        let found = named_manifests(dir.path(), "Move.toml");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, "exact/Move.toml");

        let many = tempdir().unwrap();
        for i in 0..70 {
            let sub = many.path().join(format!("p{i:02}"));
            fs::create_dir_all(&sub).unwrap();
            fs::write(sub.join("Move.toml"), "[package]\nname = \"p\"\n").unwrap();
        }
        let capped = named_manifests(many.path(), "Move.toml");
        assert_eq!(capped.len(), 64);
    }

    #[test]
    fn manifest_has_crate_ignores_comments_and_matches_active_lines() {
        let commented = vec![(
            "Cargo.toml".to_string(),
            "[dependencies]\n# cosmwasm-std = \"2.0\"\n".to_string(),
        )];
        assert!(!manifest_has_crate(&commented, "cosmwasm-std"));
        let active = vec![(
            "Cargo.toml".to_string(),
            "[dependencies]\ncosmwasm-std = \"2.0\"\n".to_string(),
        )];
        assert!(manifest_has_crate(&active, "cosmwasm-std"));
    }

    #[test]
    fn is_cosmwasm_repo_rejects_every_solana_manifest_and_source_marker() {
        let cw_manifest = vec![(
            "Cargo.toml".to_string(),
            "[dependencies]\ncosmwasm-std = \"2.0\"\n".to_string(),
        )];
        assert!(is_cosmwasm_repo(&cw_manifest, &[]));

        for crate_name in [
            "anchor-lang",
            "solana-program",
            "pinocchio",
            "steel-api",
            "steel ",
        ] {
            let manifests = vec![(
                "Cargo.toml".to_string(),
                format!("[dependencies]\ncosmwasm-std = \"2.0\"\n{crate_name}= \"1.0\"\n"),
            )];
            assert!(
                !is_cosmwasm_repo(&manifests, &[]),
                "expected false for manifest crate {crate_name}"
            );
        }

        for marker in [
            "solana_program",
            "anchor_lang",
            "pinocchio::",
            "solana_account_view",
        ] {
            let files = vec![(
                "src/lib.rs".to_string(),
                format!("use cosmwasm_std::Response; // {marker}"),
            )];
            assert!(
                !is_cosmwasm_repo(&[], &files),
                "expected false for source marker {marker}"
            );
        }
    }

    #[test]
    fn load_program_detects_nested_move_manifest_without_move_sources() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join("pkg")).unwrap();
        fs::write(
            dir.path().join("pkg/Move.toml"),
            "[package]\nname = \"nested\"\n",
        )
        .unwrap();
        let (prog, _w) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
        assert_eq!(prog.framework, Framework::Move);
    }

    #[test]
    fn manifests_in_skipped_directories_are_not_read() {
        for root in ["project", "vendor"] {
            let dir = tempdir().unwrap();
            let root = dir.path().join(root);
            fs::create_dir_all(root.join("target/dep")).unwrap();
            fs::write(root.join("Cargo.toml"), "[package]").unwrap();
            fs::write(root.join("target/dep/Cargo.toml"), "[package]").unwrap();
            let found: Vec<String> = cargo_manifests(&root).into_iter().map(|m| m.0).collect();
            assert_eq!(found, ["Cargo.toml"]);
        }
    }

    #[test]
    fn pr41_parse_remapping_entry_variants() {
        assert_eq!(parse_remapping_entry(""), None);
        assert_eq!(parse_remapping_entry("   "), None);
        assert_eq!(parse_remapping_entry("# comment = foo"), None);
        assert_eq!(parse_remapping_entry("no_equals_sign"), None);
        assert_eq!(parse_remapping_entry("@oz/="), None);
        assert_eq!(parse_remapping_entry("=lib/oz/"), None);
        assert_eq!(parse_remapping_entry("ctx:=lib/oz/"), None);
        assert_eq!(
            parse_remapping_entry(" @oz/ = lib\\oz\\ "),
            Some((None, "@oz/".to_string(), "lib/oz/".to_string()))
        );
        assert_eq!(
            parse_remapping_entry("src/app: @oz/ = lib/oz/"),
            Some((
                Some("src/app".to_string()),
                "@oz/".to_string(),
                "lib/oz/".to_string()
            ))
        );
    }

    #[test]
    fn pr41_load_foundry_remappings_variants() {
        let dir = tempdir().unwrap();
        let file_path = dir.path().join("not_a_dir.sol");
        fs::write(&file_path, "").unwrap();
        assert!(load_foundry_remappings(&file_path).is_empty());

        fs::write(
            dir.path().join("remappings.txt"),
            "# header\n\n@a/=lib/a/\nctx:@b/=lib/b/\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("foundry.toml"),
            r#"
[profile.default]
# remappings = ["@commented/=lib/bad/"]
remappings = [
    "@single/=lib/single/", # inline comment
    '@quoted/=lib/quoted/',
    "app/:@ctx/=lib/ctx/"
]
"#,
        )
        .unwrap();
        let got = load_foundry_remappings(dir.path());
        assert_eq!(
            got,
            vec![
                (None, "@a/".to_string(), "lib/a/".to_string()),
                (
                    Some("ctx".to_string()),
                    "@b/".to_string(),
                    "lib/b/".to_string()
                ),
                (None, "@single/".to_string(), "lib/single/".to_string()),
                (None, "@quoted/".to_string(), "lib/quoted/".to_string()),
                (
                    Some("app/".to_string()),
                    "@ctx/".to_string(),
                    "lib/ctx/".to_string()
                ),
            ]
        );

        // Single-line remappings array and empty/inverted brackets
        let dir2 = tempdir().unwrap();
        fs::write(
            dir2.path().join("foundry.toml"),
            "remappings = ['@one/=src/one/'] # inline\n",
        )
        .unwrap();
        assert_eq!(
            load_foundry_remappings(dir2.path()),
            vec![(None, "@one/".to_string(), "src/one/".to_string())]
        );

        let dir3 = tempdir().unwrap();
        fs::write(dir3.path().join("foundry.toml"), "remappings = []\n").unwrap();
        assert!(load_foundry_remappings(dir3.path()).is_empty());

        let dir4 = tempdir().unwrap();
        fs::write(dir4.path().join("foundry.toml"), "remappings = ][\n").unwrap();
        assert!(load_foundry_remappings(dir4.path()).is_empty());
    }

    #[test]
    fn pr41_cosmwasm_crate_names_variants() {
        let manifests = vec![
            (
                "Cargo.toml".to_string(),
                "[package] # comment\nname = 'root-pkg' # inline\n".to_string(),
            ),
            (
                "contracts/alpha/Cargo.toml".to_string(),
                "[dependencies]\nname = \"wrong\"\n[package]\n# name = \"commented\"\nname = \"alpha-crate\"\n".to_string(),
            ),
            (
                "contracts/ws/Cargo.toml".to_string(),
                "[package]\nname.workspace = true\n".to_string(),
            ),
            (
                "contracts/empty/Cargo.toml".to_string(),
                "[package]\nname = \"\"\n".to_string(),
            ),
        ];
        let names = cosmwasm_crate_names(&manifests);
        assert_eq!(names.get("").map(|s| s.as_str()), Some("root-pkg"));
        assert_eq!(
            names.get("contracts/alpha").map(|s| s.as_str()),
            Some("alpha-crate")
        );
        assert!(!names.contains_key("contracts/ws"));
        assert!(!names.contains_key("contracts/empty"));
    }
}
