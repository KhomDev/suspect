use std::collections::{BTreeMap, BTreeSet};

pub(crate) mod callers;

use super::guard_eval::{self, BoolExpr, GuardEvalResult, RequiredAtom, SyntaxStyle};
use crate::ir::{
    AccountKind, AccountParam, ArithKind, ArithSite, Constraint, EntryPoint, Framework, Guard,
    GuardKind, Param, ParamKind, Program, Sink, SinkArg, SinkKind, StateField, StateRef, StateType,
    Unknown,
};
use crate::span::Span;

const REENTRANCY_MODIFIERS: &[&str] = &[
    "nonReentrant",
    "lock",
    "noReentrant",
    "reentrancyGuard",
    "nonReentrantView",
];

#[derive(Debug, Clone)]
struct Tok {
    text: String,
    line: u32,
}

#[derive(Debug, Clone)]
struct ParsedParam {
    name: String,
    ty: String,
    line: u32,
}

#[derive(Debug, Clone)]
struct ParsedModifier {
    name: String,
    span: Span,
    body_tokens: Vec<Tok>,
}

#[derive(Debug, Clone)]
struct ParsedFunction {
    name: String,
    visibility: String,
    mutability: String,
    params: Vec<ParsedParam>,
    modifiers: Vec<(String, u32)>,
    span: Span,
    body_tokens: Vec<Tok>,
    body_resolved: bool,
}

#[derive(Debug, Clone)]
struct ParsedContract {
    name: String,
    kind: String,
    bases: Vec<String>,
    file: String,
    span: Span,
    state_vars: Vec<(String, String, u32)>,
    modifiers: Vec<ParsedModifier>,
    functions: Vec<ParsedFunction>,
}

#[derive(Debug, Clone, Default)]
struct BodyAnalysis {
    guards: Vec<Guard>,
    writes: Vec<StateRef>,
    reads: Vec<StateRef>,
    sinks: Vec<Sink>,
    arith: Vec<ArithSite>,
    caller_authorized: bool,
    caller_auth_fields: BTreeSet<String>,
    checked_params: BTreeSet<String>,
    called_helpers: BTreeSet<String>,
    called_super: BTreeSet<String>,
    unconditional_calls: Vec<callers::Call>,
    unknowns: Vec<Unknown>,
}

#[derive(Debug, Clone)]
enum SolImportKind {
    All,
    Namespace(String),
    Symbols(Vec<(String, String)>),
}

#[derive(Debug, Clone)]
struct SolImport {
    path: String,
    kind: SolImportKind,
}

enum BaseResolution {
    One(usize),
    Ambiguous,
    UnresolvedImport(String),
    Missing,
}

pub fn parse_files(files: &[(String, String)], variant: Option<String>) -> Program {
    parse_files_with_remappings(files, variant, &[])
}

pub fn parse_files_with_remappings(
    files: &[(String, String)],
    variant: Option<String>,
    remappings: &[(Option<String>, String, String)],
) -> Program {
    let mut program = Program::empty(Framework::Solidity);
    program.framework_variant = variant;

    let mut contracts: Vec<ParsedContract> = Vec::new();
    let mut imports_by_file: BTreeMap<String, Vec<SolImport>> = BTreeMap::new();
    let mut known_files: BTreeSet<String> = BTreeSet::new();

    for (raw_path, src) in files {
        let path = raw_path.replace('\\', "/");
        known_files.insert(path.clone());
        program.files.push(path.clone());
        program.loc += src.lines().count();
        program.sources.push((path.clone(), src.clone()));

        let tokens = tokenize(src);
        let file_imports = parse_imports(&tokens);
        imports_by_file.insert(path.clone(), file_imports);
        let (parsed, unknowns) = parse_contracts(&path, &tokens);
        contracts.extend(parsed);
        program.unknowns.extend(unknowns);
    }

    let scanned_libraries: BTreeSet<String> = contracts
        .iter()
        .filter(|c| c.kind == "library")
        .map(|c| c.name.clone())
        .collect();
    program.unknowns.retain(|u| {
        if let Some(rest) = u.reason.strip_prefix("library attachment `using ")
            && let Some(lib_name) = rest.strip_suffix("` not resolved")
        {
            return !scanned_libraries.contains(lib_name);
        }
        true
    });
    let mut name_counts: BTreeMap<String, usize> = BTreeMap::new();
    for c in &contracts {
        if c.kind != "interface" {
            *name_counts.entry(c.name.clone()).or_insert(0) += 1;
        }
    }

    let mut resolved_bases: Vec<Vec<usize>> = vec![Vec::new(); contracts.len()];
    let mut base_unknowns: Vec<Vec<Unknown>> = vec![Vec::new(); contracts.len()];
    for (i, c) in contracts.iter().enumerate() {
        for base in &c.bases {
            match resolve_base(
                i,
                base,
                &contracts,
                &imports_by_file,
                remappings,
                &known_files,
            ) {
                BaseResolution::One(idx) => resolved_bases[i].push(idx),
                BaseResolution::Ambiguous => {
                    base_unknowns[i].push(Unknown::at(
                        format!("ambiguous base contract `{base}` on `{}`", c.name),
                        c.span.clone(),
                    ));
                }
                BaseResolution::UnresolvedImport(import_path) => {
                    base_unknowns[i].push(Unknown::at(
                        format!(
                            "unresolved base contract `{base}` on `{}` (import `{import_path}` not in scan)",
                            c.name
                        ),
                        c.span.clone(),
                    ));
                }
                BaseResolution::Missing => {
                    base_unknowns[i].push(Unknown::at(
                        format!("unresolved base contract `{base}` on `{}`", c.name),
                        c.span.clone(),
                    ));
                }
            }
        }
    }

    let multi_contract = contracts
        .iter()
        .filter(|c| c.kind == "contract" || c.kind == "abstract")
        .count()
        > 1;

    for (i, c) in contracts.iter().enumerate() {
        if c.kind == "interface" {
            continue;
        }
        let state_vars = collect_inherited_state(i, &contracts, &resolved_bases);
        let state_type_name = qualified_contract_name(c, &name_counts);
        if !state_vars.is_empty() {
            program.state_types.push(StateType {
                name: state_type_name,
                span: c.span.clone(),
                fields: state_vars
                    .iter()
                    .map(|(name, ty, _)| StateField {
                        name: name.clone(),
                        ty: ty.clone(),
                    })
                    .collect(),
            });
        }
    }

    for (i, c) in contracts.iter().enumerate() {
        if c.kind == "interface" || c.kind == "library" {
            continue;
        }
        program.unknowns.extend(base_unknowns[i].iter().cloned());
        let state_vars = collect_inherited_state(i, &contracts, &resolved_bases);
        let state_names: BTreeSet<String> = state_vars.iter().map(|(n, _, _)| n.clone()).collect();
        let modifiers = collect_inherited_modifiers(i, &contracts, &resolved_bases);
        let helpers = collect_inherited_helpers(i, &contracts, &resolved_bases);
        let parent_methods = collect_parent_methods(i, &contracts, &resolved_bases);
        let functions = callers::Functions::of(i, &contracts, &resolved_bases);
        let state_type_name = qualified_contract_name(c, &name_counts);

        for f in &c.functions {
            if !is_entry_function(f) {
                continue;
            }
            let ep_name = if multi_contract {
                format!("{state_type_name}::{}", f.name)
            } else {
                f.name.clone()
            };
            let ep = build_entry_point(
                &ep_name,
                &state_type_name,
                c,
                f,
                &state_names,
                &modifiers,
                &helpers,
                &parent_methods,
                &functions,
            );
            program.entry_points.push(ep);
        }
    }

    if program.entry_points.is_empty() && !files.is_empty() && program.unknowns.is_empty() {
        program.unknowns.push(Unknown::new(
            "no Solidity entry points found in scanned source files",
        ));
    }

    program.entry_points.sort_by(|a, b| {
        (&a.span.file, a.span.start, &a.name).cmp(&(&b.span.file, b.span.start, &b.name))
    });
    program.state_types.sort_by(|a, b| {
        (&a.span.file, a.span.start, &a.name).cmp(&(&b.span.file, b.span.start, &b.name))
    });
    program
}

fn qualified_contract_name(c: &ParsedContract, name_counts: &BTreeMap<String, usize>) -> String {
    if name_counts.get(&c.name).copied().unwrap_or(0) > 1 {
        let stem = c.file.strip_suffix(".sol").unwrap_or(&c.file);
        format!("{stem}::{}", c.name)
    } else {
        c.name.clone()
    }
}

fn is_entry_function(f: &ParsedFunction) -> bool {
    if f.name == "constructor" {
        return false;
    }
    if matches!(f.mutability.as_str(), "view" | "pure") {
        return false;
    }
    matches!(f.visibility.as_str(), "external" | "public")
        || matches!(f.name.as_str(), "receive" | "fallback")
}

fn unquote_sol_string(s: &str) -> Option<String> {
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        Some(s[1..s.len() - 1].replace('\\', "/"))
    } else {
        None
    }
}

fn parse_imports(tokens: &[Tok]) -> Vec<SolImport> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < tokens.len() {
        if tokens[i].text != "import" {
            i += 1;
            continue;
        }
        let end = tokens[i + 1..]
            .iter()
            .position(|t| t.text == ";")
            .map(|off| i + 1 + off)
            .unwrap_or(tokens.len());
        let stmt = &tokens[i + 1..end];
        if !stmt.is_empty() {
            if let Some(path) = unquote_sol_string(&stmt[0].text) {
                if stmt.len() >= 3 && stmt[1].text == "as" && is_ident_word(&stmt[2].text) {
                    out.push(SolImport {
                        path,
                        kind: SolImportKind::Namespace(stmt[2].text.clone()),
                    });
                } else {
                    out.push(SolImport {
                        path,
                        kind: SolImportKind::All,
                    });
                }
            } else if stmt[0].text == "*"
                && stmt.len() >= 5
                && stmt[1].text == "as"
                && is_ident_word(&stmt[2].text)
                && stmt[3].text == "from"
                && let Some(path) = unquote_sol_string(&stmt[4].text)
            {
                out.push(SolImport {
                    path,
                    kind: SolImportKind::Namespace(stmt[2].text.clone()),
                });
            } else if stmt[0].text == "{"
                && let Some(close) = stmt.iter().position(|t| t.text == "}")
            {
                let from_idx = close + 1;
                if from_idx + 1 < stmt.len()
                    && stmt[from_idx].text == "from"
                    && let Some(path) = unquote_sol_string(&stmt[from_idx + 1].text)
                {
                    let mut syms = Vec::new();
                    let mut j = 1usize;
                    while j < close {
                        if is_ident_word(&stmt[j].text) {
                            let orig = stmt[j].text.clone();
                            if j + 2 < close
                                && stmt[j + 1].text == "as"
                                && is_ident_word(&stmt[j + 2].text)
                            {
                                syms.push((orig, stmt[j + 2].text.clone()));
                                j += 3;
                            } else {
                                syms.push((orig.clone(), orig));
                                j += 1;
                            }
                        } else {
                            j += 1;
                        }
                    }
                    if !syms.is_empty() {
                        out.push(SolImport {
                            path,
                            kind: SolImportKind::Symbols(syms),
                        });
                    }
                }
            }
        }
        i = (end + 1).min(tokens.len());
    }
    out
}

fn normalize_rel_path(path: &str) -> String {
    let mut stack: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            other => stack.push(other),
        }
    }
    stack.join("/")
}

fn resolve_sol_import_path(
    from_file: &str,
    import_path: &str,
    remappings: &[(Option<String>, String, String)],
    known_files: &BTreeSet<String>,
) -> Option<String> {
    let imp = import_path.replace('\\', "/");
    if imp.starts_with("./") || imp.starts_with("../") {
        let dir = from_file.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        let joined = if dir.is_empty() {
            imp.clone()
        } else {
            format!("{dir}/{imp}")
        };
        let norm = normalize_rel_path(&joined);
        if known_files.contains(&norm) {
            return Some(norm);
        }
    }

    let mut best: Option<(usize, String)> = None;
    for (ctx, prefix, target) in remappings {
        if let Some(c) = ctx
            && !from_file.starts_with(c.as_str())
        {
            continue;
        }
        if let Some(rest) = imp.strip_prefix(prefix.as_str()) {
            let candidate = normalize_rel_path(&format!("{target}{rest}"));
            if known_files.contains(&candidate) {
                let score = prefix.len();
                if best.as_ref().is_none_or(|(s, _)| score > *s) {
                    best = Some((score, candidate));
                }
            }
        }
    }
    if let Some((_, found)) = best {
        return Some(found);
    }

    let direct = normalize_rel_path(&imp);
    if known_files.contains(&direct) {
        return Some(direct);
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn collect_in_file_and_transitive(
    target_file: &str,
    symbol_name: &str,
    contracts: &[ParsedContract],
    imports_by_file: &BTreeMap<String, Vec<SolImport>>,
    remappings: &[(Option<String>, String, String)],
    known_files: &BTreeSet<String>,
    visited_files: &mut BTreeSet<String>,
    out: &mut Vec<usize>,
    unresolved_import: &mut Option<String>,
) {
    if !visited_files.insert(target_file.to_string()) {
        return;
    }
    for (idx, c) in contracts.iter().enumerate() {
        if c.file == target_file && c.name == symbol_name && !out.contains(&idx) {
            out.push(idx);
        }
    }
    if !out.is_empty() {
        return;
    }
    if let Some(imps) = imports_by_file.get(target_file) {
        for imp in imps {
            let resolved = resolve_sol_import_path(target_file, &imp.path, remappings, known_files);
            match &imp.kind {
                SolImportKind::All => {
                    if let Some(next_file) = resolved {
                        collect_in_file_and_transitive(
                            &next_file,
                            symbol_name,
                            contracts,
                            imports_by_file,
                            remappings,
                            known_files,
                            visited_files,
                            out,
                            unresolved_import,
                        );
                    } else if unresolved_import.is_none() {
                        *unresolved_import = Some(imp.path.clone());
                    }
                }
                SolImportKind::Symbols(syms) => {
                    for (orig, alias) in syms {
                        if alias == symbol_name {
                            if let Some(next_file) = resolved.as_ref() {
                                collect_in_file_and_transitive(
                                    next_file,
                                    orig,
                                    contracts,
                                    imports_by_file,
                                    remappings,
                                    known_files,
                                    visited_files,
                                    out,
                                    unresolved_import,
                                );
                            } else if unresolved_import.is_none() {
                                *unresolved_import = Some(imp.path.clone());
                            }
                        }
                    }
                }
                SolImportKind::Namespace(_) => {}
            }
        }
    }
}

fn resolve_base(
    caller_idx: usize,
    base: &str,
    contracts: &[ParsedContract],
    imports_by_file: &BTreeMap<String, Vec<SolImport>>,
    remappings: &[(Option<String>, String, String)],
    known_files: &BTreeSet<String>,
) -> BaseResolution {
    let caller = &contracts[caller_idx];

    if let Some((ns, sym)) = base.split_once('.') {
        let mut matches = Vec::new();
        let mut unresolved_ns: Option<String> = None;
        if let Some(imps) = imports_by_file.get(&caller.file) {
            for imp in imps {
                if let SolImportKind::Namespace(alias) = &imp.kind
                    && alias == ns
                {
                    if let Some(target_file) =
                        resolve_sol_import_path(&caller.file, &imp.path, remappings, known_files)
                    {
                        let mut visited = BTreeSet::new();
                        collect_in_file_and_transitive(
                            &target_file,
                            sym,
                            contracts,
                            imports_by_file,
                            remappings,
                            known_files,
                            &mut visited,
                            &mut matches,
                            &mut unresolved_ns,
                        );
                    } else if unresolved_ns.is_none() {
                        unresolved_ns = Some(imp.path.clone());
                    }
                }
            }
        }
        return match matches.len() {
            0 => unresolved_ns
                .map(BaseResolution::UnresolvedImport)
                .unwrap_or(BaseResolution::Missing),
            1 => BaseResolution::One(matches[0]),
            _ => BaseResolution::Ambiguous,
        };
    }

    // 1. Same file
    let same_file: Vec<usize> = contracts
        .iter()
        .enumerate()
        .filter(|(idx, c)| *idx != caller_idx && c.file == caller.file && c.name == base)
        .map(|(idx, _)| idx)
        .collect();
    if !same_file.is_empty() {
        return if same_file.len() == 1 {
            BaseResolution::One(same_file[0])
        } else {
            BaseResolution::Ambiguous
        };
    }

    // 2. Imports in caller's file (named/aliased first, then whole-file imports)
    let mut named_matches = Vec::new();
    let mut all_matches = Vec::new();
    let mut unresolved_named: Option<String> = None;
    let mut unresolved_all: Option<String> = None;
    if let Some(imps) = imports_by_file.get(&caller.file) {
        for imp in imps {
            let resolved =
                resolve_sol_import_path(&caller.file, &imp.path, remappings, known_files);
            match &imp.kind {
                SolImportKind::Symbols(syms) => {
                    for (orig, alias) in syms {
                        if alias == base {
                            if let Some(target_file) = resolved.as_ref() {
                                let mut visited = BTreeSet::new();
                                collect_in_file_and_transitive(
                                    target_file,
                                    orig,
                                    contracts,
                                    imports_by_file,
                                    remappings,
                                    known_files,
                                    &mut visited,
                                    &mut named_matches,
                                    &mut unresolved_named,
                                );
                            } else if unresolved_named.is_none() {
                                unresolved_named = Some(imp.path.clone());
                            }
                        }
                    }
                }
                SolImportKind::All => {
                    if let Some(target_file) = resolved {
                        let mut visited = BTreeSet::new();
                        collect_in_file_and_transitive(
                            &target_file,
                            base,
                            contracts,
                            imports_by_file,
                            remappings,
                            known_files,
                            &mut visited,
                            &mut all_matches,
                            &mut unresolved_all,
                        );
                    } else if unresolved_all.is_none() {
                        unresolved_all = Some(imp.path.clone());
                    }
                }
                SolImportKind::Namespace(_) => {}
            }
        }
    }
    if !named_matches.is_empty() {
        return if named_matches.len() == 1 {
            BaseResolution::One(named_matches[0])
        } else {
            BaseResolution::Ambiguous
        };
    }
    if let Some(imp_path) = unresolved_named {
        return BaseResolution::UnresolvedImport(imp_path);
    }
    if !all_matches.is_empty() {
        return if all_matches.len() == 1 {
            BaseResolution::One(all_matches[0])
        } else {
            BaseResolution::Ambiguous
        };
    }
    if let Some(imp_path) = unresolved_all {
        return BaseResolution::UnresolvedImport(imp_path);
    }

    // 3. Fallback: only when no import could supply the name
    let global: Vec<usize> = contracts
        .iter()
        .enumerate()
        .filter(|(idx, c)| *idx != caller_idx && c.name == base)
        .map(|(idx, _)| idx)
        .collect();
    match global.len() {
        0 => BaseResolution::Missing,
        1 => BaseResolution::One(global[0]),
        _ => BaseResolution::Ambiguous,
    }
}

fn collect_inherited_state(
    idx: usize,
    all: &[ParsedContract],
    resolved_bases: &[Vec<usize>],
) -> Vec<(String, String, u32)> {
    let mut visited = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    collect_state_rec(idx, all, resolved_bases, &mut visited, &mut seen, &mut out);
    out
}

fn collect_state_rec(
    idx: usize,
    all: &[ParsedContract],
    resolved_bases: &[Vec<usize>],
    visited: &mut BTreeSet<usize>,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<(String, String, u32)>,
) {
    if !visited.insert(idx) {
        return;
    }
    let c = &all[idx];
    for (name, ty, line) in &c.state_vars {
        if seen.insert(name.clone()) {
            out.push((name.clone(), ty.clone(), *line));
        }
    }
    for &bidx in resolved_bases[idx].iter().rev() {
        collect_state_rec(bidx, all, resolved_bases, visited, seen, out);
    }
}

fn collect_inherited_modifiers(
    idx: usize,
    all: &[ParsedContract],
    resolved_bases: &[Vec<usize>],
) -> BTreeMap<String, ParsedModifier> {
    let mut visited = BTreeSet::new();
    let mut out = BTreeMap::new();
    collect_modifiers_rec(idx, all, resolved_bases, &mut visited, &mut out);
    out
}

fn collect_modifiers_rec(
    idx: usize,
    all: &[ParsedContract],
    resolved_bases: &[Vec<usize>],
    visited: &mut BTreeSet<usize>,
    out: &mut BTreeMap<String, ParsedModifier>,
) {
    if !visited.insert(idx) {
        return;
    }
    let c = &all[idx];
    for m in &c.modifiers {
        out.entry(m.name.clone()).or_insert_with(|| m.clone());
    }
    for &bidx in resolved_bases[idx].iter().rev() {
        collect_modifiers_rec(bidx, all, resolved_bases, visited, out);
    }
}

fn collect_inherited_helpers(
    idx: usize,
    all: &[ParsedContract],
    resolved_bases: &[Vec<usize>],
) -> BTreeMap<String, ParsedFunction> {
    let mut visited = BTreeSet::new();
    let mut out = BTreeMap::new();
    collect_helpers_rec(idx, all, resolved_bases, &mut visited, &mut out);
    out
}

fn collect_helpers_rec(
    idx: usize,
    all: &[ParsedContract],
    resolved_bases: &[Vec<usize>],
    visited: &mut BTreeSet<usize>,
    out: &mut BTreeMap<String, ParsedFunction>,
) {
    if !visited.insert(idx) {
        return;
    }
    let c = &all[idx];
    for f in &c.functions {
        if matches!(f.visibility.as_str(), "internal" | "private") && f.body_resolved {
            out.entry(f.name.clone()).or_insert_with(|| f.clone());
        }
    }
    for &bidx in resolved_bases[idx].iter().rev() {
        collect_helpers_rec(bidx, all, resolved_bases, visited, out);
    }
}

fn collect_parent_methods(
    idx: usize,
    all: &[ParsedContract],
    resolved_bases: &[Vec<usize>],
) -> BTreeMap<String, ParsedFunction> {
    let mut visited = BTreeSet::new();
    visited.insert(idx);
    let mut out = BTreeMap::new();
    for &bidx in resolved_bases[idx].iter().rev() {
        collect_parent_methods_rec(bidx, all, resolved_bases, &mut visited, &mut out);
    }
    out
}

fn collect_parent_methods_rec(
    idx: usize,
    all: &[ParsedContract],
    resolved_bases: &[Vec<usize>],
    visited: &mut BTreeSet<usize>,
    out: &mut BTreeMap<String, ParsedFunction>,
) {
    if !visited.insert(idx) {
        return;
    }
    let c = &all[idx];
    for f in &c.functions {
        if f.body_resolved {
            out.entry(f.name.clone()).or_insert_with(|| f.clone());
        }
    }
    for &bidx in resolved_bases[idx].iter().rev() {
        collect_parent_methods_rec(bidx, all, resolved_bases, visited, out);
    }
}

#[allow(clippy::too_many_arguments)]
fn build_entry_point(
    ep_name: &str,
    state_type_name: &str,
    contract: &ParsedContract,
    func: &ParsedFunction,
    state_names: &BTreeSet<String>,
    modifiers: &BTreeMap<String, ParsedModifier>,
    helpers: &BTreeMap<String, ParsedFunction>,
    parent_methods: &BTreeMap<String, ParsedFunction>,
    functions: &callers::Functions,
) -> EntryPoint {
    let param_names: BTreeSet<String> = func.params.iter().map(|p| p.name.clone()).collect();
    let mut analysis = if func.body_resolved {
        analyze_body(&contract.file, &func.body_tokens, state_names, &param_names)
    } else {
        BodyAnalysis::default()
    };

    let mut handler_spans = Vec::new();
    let mut has_reentrancy_guard = false;

    for (mod_name, mod_line) in &func.modifiers {
        let mod_span = Span::new(&contract.file, *mod_line, *mod_line);
        if let Some(m) = modifiers.get(mod_name) {
            if is_reentrancy_modifier(mod_name) {
                has_reentrancy_guard = true;
                analysis.guards.push(Guard {
                    kind: GuardKind::Other,
                    detail: format!("modifier {mod_name} (self)"),
                    span: mod_span.clone(),
                });
            }
            handler_spans.push(m.span.clone());
            let m_res = analyze_body(&m.span.file, &m.body_tokens, state_names, &param_names);
            merge_analysis(&mut analysis, m_res);
        } else {
            analysis.unknowns.push(Unknown::at(
                format!("unresolved modifier `{mod_name}`"),
                mod_span,
            ));
        }
    }

    let mut visited_super = BTreeSet::new();
    let mut super_queue: Vec<String> = analysis.called_super.iter().cloned().collect();
    while let Some(sname) = super_queue.pop() {
        if !visited_super.insert(sname.clone()) {
            continue;
        }
        if let Some(pf) = parent_methods.get(&sname) {
            handler_spans.push(pf.span.clone());
            let p_res = analyze_body(&pf.span.file, &pf.body_tokens, state_names, &param_names);
            for next_s in &p_res.called_super {
                if !visited_super.contains(next_s) {
                    super_queue.push(next_s.clone());
                }
            }
            merge_analysis(&mut analysis, p_res);
        }
    }

    let mut visited_helpers = BTreeSet::new();
    let mut queue: Vec<String> = analysis.called_helpers.iter().cloned().collect();
    while let Some(hname) = queue.pop() {
        if !visited_helpers.insert(hname.clone()) {
            continue;
        }
        if let Some(hf) = helpers.get(&hname) {
            handler_spans.push(hf.span.clone());
            let h_res = analyze_body(&hf.span.file, &hf.body_tokens, state_names, &param_names);
            for next in &h_res.called_helpers {
                if !visited_helpers.contains(next) {
                    queue.push(next.clone());
                }
            }
            merge_analysis(&mut analysis, h_res);
        }
    }

    if !analysis.caller_authorized {
        let applied: Vec<&ParsedModifier> = func
            .modifiers
            .iter()
            .filter_map(|(name, _)| modifiers.get(name))
            .collect();
        let unresolved = functions.unresolved(&analysis.unconditional_calls, &applied);
        analysis.unknowns.extend(unresolved);
    }

    let mut accounts = Vec::new();

    let mut self_constraints = Vec::new();
    if !analysis.writes.is_empty() {
        self_constraints.push(Constraint::Mut);
    }
    for field in &analysis.caller_auth_fields {
        self_constraints.push(Constraint::Constraint {
            expr: format!("self.{field} == msg_sender.key()"),
        });
    }
    if has_reentrancy_guard {
        self_constraints.push(Constraint::Constraint {
            expr: "nonReentrant(self)".into(),
        });
    }
    accounts.push(AccountParam {
        name: "self".into(),
        kind: AccountKind::Typed {
            ty: state_type_name.to_string(),
        },
        writable: !analysis.writes.is_empty(),
        optional: false,
        constraints: self_constraints,
        span: func.span.clone(),
    });

    if analysis.caller_authorized {
        accounts.push(AccountParam {
            name: "msg_sender".into(),
            kind: AccountKind::Signer,
            writable: false,
            optional: false,
            constraints: vec![Constraint::Signer],
            span: func.span.clone(),
        });
    }

    let mut params = Vec::new();
    for p in &func.params {
        let p_span = Span::new(&contract.file, p.line, p.line);
        if is_address_like_type(&p.ty) {
            let mut constraints = Vec::new();
            if analysis.checked_params.contains(&p.name) {
                constraints.push(Constraint::Constraint {
                    expr: format!("checked({})", p.name),
                });
            }
            accounts.push(AccountParam {
                name: p.name.clone(),
                kind: if p.ty == "address" || p.ty == "address payable" {
                    AccountKind::UncheckedAccount
                } else {
                    AccountKind::Other { ty: p.ty.clone() }
                },
                writable: false,
                optional: false,
                constraints,
                span: p_span,
            });
        } else {
            params.push(Param {
                name: p.name.clone(),
                ty: p.ty.clone(),
                kind: classify_param_kind(&p.ty),
            });
        }
    }

    EntryPoint {
        checks: None,
        name: ep_name.to_string(),
        handler: format!("{state_type_name}::{}", func.name),
        body_resolved: func.body_resolved,
        span: func.span.clone(),
        accounts_type: Some(state_type_name.to_string()),
        params,
        accounts,
        writes: analysis.writes,
        reads: analysis.reads,
        sinks: analysis.sinks,
        arith: analysis.arith,
        guards: analysis.guards,
        uses_remaining_accounts: false,
        handler_spans,
        unknowns: analysis.unknowns,
    }
}

fn merge_analysis(dst: &mut BodyAnalysis, src: BodyAnalysis) {
    dst.guards.extend(src.guards);
    dst.writes.extend(src.writes);
    dst.reads.extend(src.reads);
    dst.sinks.extend(src.sinks);
    dst.arith.extend(src.arith);
    dst.caller_authorized |= src.caller_authorized;
    dst.caller_auth_fields.extend(src.caller_auth_fields);
    dst.checked_params.extend(src.checked_params);
    dst.called_helpers.extend(src.called_helpers);
    dst.called_super.extend(src.called_super);
    dst.unconditional_calls.extend(src.unconditional_calls);
    dst.unknowns.extend(src.unknowns);
}

fn is_reentrancy_modifier(name: &str) -> bool {
    REENTRANCY_MODIFIERS
        .iter()
        .any(|m| m.eq_ignore_ascii_case(name))
}

fn is_address_like_type(ty: &str) -> bool {
    let t = ty.trim();
    if t == "address" || t == "address payable" {
        return true;
    }
    if t.starts_with("uint")
        || t.starts_with("int")
        || t.starts_with("bytes")
        || t == "bool"
        || t == "string"
        || t.ends_with("[]")
    {
        return false;
    }
    t.chars().next().is_some_and(|c| c.is_ascii_uppercase())
}

fn classify_param_kind(ty: &str) -> ParamKind {
    let t = ty.trim();
    if t.starts_with("uint") || t.starts_with("int") {
        ParamKind::Numeric
    } else if t == "address" || t == "address payable" || t == "bytes32" {
        ParamKind::Identity
    } else {
        ParamKind::Other
    }
}

fn tokenize(src: &str) -> Vec<Tok> {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut line = 1u32;
    let mut out = Vec::new();

    while i < len {
        let b = bytes[i];
        if b == b'\n' {
            line += 1;
            i += 1;
            continue;
        }
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    line += 1;
                }
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }
        if b == b'"' || b == b'\'' {
            let quote = b;
            let start_line = line;
            let start = i;
            i += 1;
            while i < len && bytes[i] != quote {
                if bytes[i] == b'\\' && i + 1 < len {
                    if bytes[i + 1] == b'\n' {
                        line += 1;
                    }
                    i += 2;
                } else {
                    if bytes[i] == b'\n' {
                        line += 1;
                    }
                    i += 1;
                }
            }
            if i < len {
                i += 1;
            }
            out.push(Tok {
                text: String::from_utf8_lossy(&bytes[start..i]).into_owned(),
                line: start_line,
            });
            continue;
        }
        if is_ident_start(b) {
            let start = i;
            i += 1;
            while i < len && is_ident_cont(bytes[i]) {
                i += 1;
            }
            out.push(Tok {
                text: String::from_utf8_lossy(&bytes[start..i]).into_owned(),
                line,
            });
            continue;
        }
        if b.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
            {
                i += 1;
            }
            out.push(Tok {
                text: String::from_utf8_lossy(&bytes[start..i]).into_owned(),
                line,
            });
            continue;
        }
        if i + 1 < len {
            let two = &bytes[i..i + 2];
            if matches!(
                two,
                b"=="
                    | b"!="
                    | b"<="
                    | b">="
                    | b"&&"
                    | b"||"
                    | b"+="
                    | b"-="
                    | b"*="
                    | b"/="
                    | b"=>"
                    | b"++"
                    | b"--"
                    | b"<<"
                    | b">>"
            ) {
                out.push(Tok {
                    text: String::from_utf8_lossy(two).into_owned(),
                    line,
                });
                i += 2;
                continue;
            }
        }
        out.push(Tok {
            text: (b as char).to_string(),
            line,
        });
        i += 1;
    }

    out
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$'
}

fn is_ident_cont(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

fn find_matching(tokens: &[Tok], open_idx: usize, open: &str, close: &str) -> Option<usize> {
    if open_idx >= tokens.len() || tokens[open_idx].text != open {
        return None;
    }
    let mut depth = 0usize;
    for (i, t) in tokens.iter().enumerate().skip(open_idx) {
        if t.text == open {
            depth += 1;
        } else if t.text == close {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

fn parse_contracts(file: &str, tokens: &[Tok]) -> (Vec<ParsedContract>, Vec<Unknown>) {
    let mut out = Vec::new();
    let mut unknowns = Vec::new();
    let mut i = 0usize;

    while i < tokens.len() {
        let start_line = tokens[i].line;
        let kind = if tokens[i].text == "abstract"
            && i + 1 < tokens.len()
            && tokens[i + 1].text == "contract"
        {
            i += 2;
            "abstract".to_string()
        } else if matches!(
            tokens[i].text.as_str(),
            "contract" | "interface" | "library"
        ) {
            let k = tokens[i].text.clone();
            i += 1;
            k
        } else {
            i += 1;
            continue;
        };

        if i >= tokens.len() || !is_ident_word(&tokens[i].text) {
            continue;
        }
        let name = tokens[i].text.clone();
        i += 1;

        let mut bases = Vec::new();
        if i < tokens.len() && tokens[i].text == "is" {
            i += 1;
            while i < tokens.len() && tokens[i].text != "{" {
                if is_ident_word(&tokens[i].text) {
                    let mut base_name = tokens[i].text.clone();
                    i += 1;
                    while i + 1 < tokens.len()
                        && tokens[i].text == "."
                        && is_ident_word(&tokens[i + 1].text)
                    {
                        base_name.push('.');
                        base_name.push_str(&tokens[i + 1].text);
                        i += 2;
                    }
                    bases.push(base_name);
                    if i < tokens.len()
                        && tokens[i].text == "("
                        && let Some(close) = find_matching(tokens, i, "(", ")")
                    {
                        i = close + 1;
                        continue;
                    }
                } else {
                    i += 1;
                }
            }
        }

        if i >= tokens.len() || tokens[i].text != "{" {
            unknowns.push(Unknown::at(
                format!("unterminated contract header for {name}"),
                Span::new(file, start_line, start_line),
            ));
            continue;
        }
        let Some(close_brace) = find_matching(tokens, i, "{", "}") else {
            unknowns.push(Unknown::at(
                format!("unbalanced braces in contract {name}"),
                Span::new(file, start_line, start_line),
            ));
            break;
        };

        let end_line = tokens[close_brace].line;
        let body = &tokens[i + 1..close_brace];
        let record_using = kind != "interface" && kind != "library";
        let (state_vars, modifiers, functions) =
            parse_contract_body(file, body, record_using, &mut unknowns);
        out.push(ParsedContract {
            name,
            kind,
            bases,
            file: file.to_string(),
            span: Span::new(file, start_line, end_line),
            state_vars,
            modifiers,
            functions,
        });
        i = close_brace + 1;
    }

    (out, unknowns)
}

type StateVar = (String, String, u32);

fn parse_contract_body(
    file: &str,
    tokens: &[Tok],
    record_using: bool,
    unknowns: &mut Vec<Unknown>,
) -> (Vec<StateVar>, Vec<ParsedModifier>, Vec<ParsedFunction>) {
    let mut state_vars = Vec::new();
    let mut modifiers = Vec::new();
    let mut functions = Vec::new();
    let mut i = 0usize;

    while i < tokens.len() {
        let t = tokens[i].text.as_str();
        match t {
            "function" | "constructor" | "receive" | "fallback" => {
                let (func, next_i) = parse_function(file, tokens, i);
                if let Some(f) = func {
                    functions.push(f);
                }
                i = next_i.max(i + 1);
            }
            "modifier" => {
                let (m, next_i) = parse_modifier(file, tokens, i);
                if let Some(m) = m {
                    modifiers.push(m);
                }
                i = next_i.max(i + 1);
            }
            "struct" | "enum" => {
                i += 1;
                while i < tokens.len() && tokens[i].text != "{" && tokens[i].text != ";" {
                    i += 1;
                }
                if i < tokens.len() && tokens[i].text == "{" {
                    if let Some(close) = find_matching(tokens, i, "{", "}") {
                        i = close + 1;
                    } else {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            "using" => {
                if record_using && i + 1 < tokens.len() {
                    let lib_name = &tokens[i + 1].text;
                    let line = tokens[i].line;
                    unknowns.push(Unknown::at(
                        format!("library attachment `using {lib_name}` not resolved"),
                        Span::new(file, line, line),
                    ));
                }
                while i < tokens.len() && tokens[i].text != ";" {
                    i += 1;
                }
                i += 1;
            }
            "event" | "error" | "type" => {
                while i < tokens.len() && tokens[i].text != ";" {
                    i += 1;
                }
                i += 1;
            }
            _ => {
                let stmt_start = i;
                while i < tokens.len() && tokens[i].text != ";" && tokens[i].text != "{" {
                    i += 1;
                }
                if i < tokens.len() && tokens[i].text == ";" {
                    if let Some(sv) = parse_state_var(&tokens[stmt_start..i]) {
                        state_vars.push(sv);
                    }
                    i += 1;
                } else if i < tokens.len() && tokens[i].text == "{" {
                    if let Some(close) = find_matching(tokens, i, "{", "}") {
                        i = close + 1;
                    } else {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
        }
    }

    (state_vars, modifiers, functions)
}

fn parse_state_var(stmt: &[Tok]) -> Option<(String, String, u32)> {
    if stmt.len() < 2 {
        return None;
    }
    let eq_pos = stmt
        .iter()
        .position(|t| t.text == "=")
        .unwrap_or(stmt.len());
    let decl = &stmt[..eq_pos];
    if decl.len() < 2 {
        return None;
    }
    let name_tok = decl.last()?;
    if !is_ident_word(&name_tok.text) {
        return None;
    }
    let name = name_tok.text.clone();
    if matches!(
        name.as_str(),
        "public" | "private" | "internal" | "constant" | "immutable" | "override"
    ) {
        return None;
    }
    let ty_parts: Vec<&str> = decl[..decl.len() - 1]
        .iter()
        .map(|t| t.text.as_str())
        .filter(|s| {
            !matches!(
                *s,
                "public" | "private" | "internal" | "constant" | "immutable" | "override"
            )
        })
        .collect();
    if ty_parts.is_empty() {
        return None;
    }
    let ty = ty_parts.join(" ");
    Some((name, ty, name_tok.line))
}

fn parse_modifier(file: &str, tokens: &[Tok], start: usize) -> (Option<ParsedModifier>, usize) {
    let start_line = tokens[start].line;
    let mut i = start + 1;
    if i >= tokens.len() || !is_ident_word(&tokens[i].text) {
        return (None, i);
    }
    let name = tokens[i].text.clone();
    i += 1;
    if i < tokens.len()
        && tokens[i].text == "("
        && let Some(close) = find_matching(tokens, i, "(", ")")
    {
        i = close + 1;
    }
    while i < tokens.len() && tokens[i].text != "{" && tokens[i].text != ";" {
        i += 1;
    }
    if i < tokens.len() && tokens[i].text == ";" {
        return (None, i + 1);
    }
    if i >= tokens.len() || tokens[i].text != "{" {
        return (None, i);
    }
    let Some(close) = find_matching(tokens, i, "{", "}") else {
        return (None, tokens.len());
    };
    let end_line = tokens[close].line;
    let body_tokens = tokens[i + 1..close].to_vec();
    (
        Some(ParsedModifier {
            name,
            span: Span::new(file, start_line, end_line),
            body_tokens,
        }),
        close + 1,
    )
}

fn parse_function(file: &str, tokens: &[Tok], start: usize) -> (Option<ParsedFunction>, usize) {
    let start_line = tokens[start].line;
    let kw = tokens[start].text.as_str();
    let mut i = start + 1;
    let name = if kw == "function" {
        if i < tokens.len() && is_ident_word(&tokens[i].text) {
            let n = tokens[i].text.clone();
            i += 1;
            n
        } else {
            "fallback".to_string()
        }
    } else {
        kw.to_string()
    };

    let mut params = Vec::new();
    if i < tokens.len()
        && tokens[i].text == "("
        && let Some(close) = find_matching(tokens, i, "(", ")")
    {
        params = parse_param_list(&tokens[i + 1..close]);
        i = close + 1;
    }

    let mut visibility = if matches!(kw, "receive" | "fallback") {
        "external".to_string()
    } else {
        "public".to_string()
    };
    let mut mutability = String::new();
    let mut modifiers = Vec::new();

    while i < tokens.len() && tokens[i].text != "{" && tokens[i].text != ";" {
        let t = tokens[i].text.as_str();
        match t {
            "external" | "public" | "internal" | "private" => {
                visibility = t.to_string();
                i += 1;
            }
            "view" | "pure" | "payable" => {
                mutability = t.to_string();
                i += 1;
            }
            "virtual" | "override" => {
                i += 1;
                if i < tokens.len()
                    && tokens[i].text == "("
                    && let Some(close) = find_matching(tokens, i, "(", ")")
                {
                    i = close + 1;
                }
            }
            "returns" => {
                i += 1;
                if i < tokens.len()
                    && tokens[i].text == "("
                    && let Some(close) = find_matching(tokens, i, "(", ")")
                {
                    i = close + 1;
                }
            }
            _ => {
                if is_ident_word(t) {
                    let mod_name = t.to_string();
                    let mod_line = tokens[i].line;
                    i += 1;
                    if i < tokens.len()
                        && tokens[i].text == "("
                        && let Some(close) = find_matching(tokens, i, "(", ")")
                    {
                        i = close + 1;
                    }
                    modifiers.push((mod_name, mod_line));
                } else {
                    i += 1;
                }
            }
        }
    }

    if i < tokens.len() && tokens[i].text == ";" {
        let end_line = tokens[i].line;
        return (
            Some(ParsedFunction {
                name,
                visibility,
                mutability,
                params,
                modifiers,
                span: Span::new(file, start_line, end_line),
                body_tokens: Vec::new(),
                body_resolved: false,
            }),
            i + 1,
        );
    }

    if i >= tokens.len() || tokens[i].text != "{" {
        return (None, i);
    }

    let Some(close) = find_matching(tokens, i, "{", "}") else {
        return (None, tokens.len());
    };
    let end_line = tokens[close].line;
    let body_tokens = tokens[i + 1..close].to_vec();
    (
        Some(ParsedFunction {
            name,
            visibility,
            mutability,
            params,
            modifiers,
            span: Span::new(file, start_line, end_line),
            body_tokens,
            body_resolved: true,
        }),
        close + 1,
    )
}

fn parse_param_list(tokens: &[Tok]) -> Vec<ParsedParam> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut depth = 0usize;
    for i in 0..=tokens.len() {
        let at_comma = i < tokens.len() && tokens[i].text == "," && depth == 0;
        if i < tokens.len() {
            match tokens[i].text.as_str() {
                "(" | "[" => depth += 1,
                ")" | "]" => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        if at_comma || i == tokens.len() {
            let slice = &tokens[start..i];
            if slice.len() >= 2 {
                let last = &slice[slice.len() - 1];
                if is_ident_word(&last.text)
                    && !matches!(
                        last.text.as_str(),
                        "memory" | "calldata" | "storage" | "payable"
                    )
                {
                    let ty = slice[..slice.len() - 1]
                        .iter()
                        .map(|t| t.text.as_str())
                        .filter(|s| !matches!(*s, "memory" | "calldata" | "storage"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    if !ty.is_empty() {
                        out.push(ParsedParam {
                            name: last.text.clone(),
                            ty,
                            line: last.line,
                        });
                    }
                }
            }
            start = i + 1;
        }
    }
    out
}

fn analyze_body(
    file: &str,
    tokens: &[Tok],
    state_names: &BTreeSet<String>,
    param_names: &BTreeSet<String>,
) -> BodyAnalysis {
    let mut res = BodyAnalysis::default();
    let mut local_param_aliases: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut local_sender_aliases: BTreeSet<String> = BTreeSet::new();
    let mut local_var_aliases: BTreeMap<String, String> = BTreeMap::new();
    let mut local_storage_aliases: BTreeMap<String, (String, bool)> = BTreeMap::new();
    let mut cond_end_stack: Vec<usize> = Vec::new();
    let mut guard_suppress_end: usize = 0;
    let mut assembly_end: usize = 0;
    let mut seen_early_return = false;
    let mut early_return_guards: Vec<(String, Span)> = Vec::new();
    let mut i = 0usize;

    while i < tokens.len() {
        while cond_end_stack.last().is_some_and(|&end| i >= end) {
            cond_end_stack.pop();
        }
        let in_cond = !cond_end_stack.is_empty() || seen_early_return;
        let t = tokens[i].text.as_str();

        if is_ident_word(t)
            && i + 2 < tokens.len()
            && tokens[i + 1].text == "="
            && (i == 0 || tokens[i - 1].text != ".")
            && !state_names.contains(t)
        {
            let rhs_end = find_stmt_end(tokens, i + 2);
            let rhs = &tokens[i + 2..rhs_end];
            if let Some(aliased) = plain_param_copy(rhs, param_names, &local_param_aliases) {
                local_param_aliases
                    .entry(t.to_string())
                    .or_default()
                    .extend(aliased);
            }
            if is_plain_sender_copy(rhs, &local_sender_aliases) {
                local_sender_aliases.insert(t.to_string());
                local_var_aliases.remove(t);
            } else {
                local_sender_aliases.remove(t);
                if rhs.len() == 1 && is_ident_word(&rhs[0].text) {
                    local_var_aliases.insert(t.to_string(), rhs[0].text.clone());
                } else {
                    local_var_aliases.remove(t);
                }
            }
            let rhs_has_sender = has_msg_sender_or_alias(rhs, &local_sender_aliases);
            let is_storage_decl = i > 0 && tokens[i - 1].text == "storage";
            if is_storage_decl
                && let Some(sv_tok) = rhs.iter().find(|tok| state_names.contains(&tok.text))
            {
                local_storage_aliases.insert(t.to_string(), (sv_tok.text.clone(), rhs_has_sender));
            }
        }

        if (t == "require" || t == "assert")
            && i + 1 < tokens.len()
            && tokens[i + 1].text == "("
            && let Some(close) = find_matching(tokens, i + 1, "(", ")")
        {
            if i < guard_suppress_end {
                i = close + 1;
                continue;
            }
            let cond_tokens = first_arg_tokens(&tokens[i + 2..close]);
            let span = Span::new(file, tokens[i].line, tokens[close].line);
            let cond_str = tokens_to_expr_str(cond_tokens);
            if in_cond || guard_eval::has_conditional_expr(&cond_str, SyntaxStyle::CStyle) {
                res.unknowns.push(Unknown::at(
                    format!(
                        "conditional check: {}",
                        format_cond(cond_tokens, state_names)
                    ),
                    span,
                ));
            } else {
                res.unconditional_calls
                    .extend(callers::calls_that_must_agree(
                        file,
                        cond_tokens,
                        true,
                        &local_sender_aliases,
                    ));
                record_guard_via_eval(
                    cond_tokens,
                    true,
                    span,
                    state_names,
                    param_names,
                    &local_param_aliases,
                    &local_sender_aliases,
                    &local_var_aliases,
                    &mut res,
                );
            }
            i = close + 1;
            continue;
        }

        if t == "if"
            && i + 1 < tokens.len()
            && tokens[i + 1].text == "("
            && let Some(close) = find_matching(tokens, i + 1, "(", ")")
        {
            let cond_tokens = &tokens[i + 2..close];
            let branch_start = close + 1;
            let branch_end = find_branch_end(tokens, branch_start);
            let span = Span::new(file, tokens[i].line, tokens[close].line);
            let cond_str = tokens_to_expr_str(cond_tokens);
            if !in_cond && branch_reverts(tokens, branch_start) {
                res.unconditional_calls
                    .extend(callers::calls_that_must_agree(
                        file,
                        cond_tokens,
                        false,
                        &local_sender_aliases,
                    ));
            }
            if i < guard_suppress_end {
                cond_end_stack.push(branch_end);
            } else if !in_cond
                && let Some((combined, has_guard, summary, chain_end)) =
                    extract_sol_if_chain(tokens, i, state_names)
                && has_guard
            {
                let eval = guard_eval::evaluate_bool_expr(
                    &combined,
                    true,
                    &|s| is_sol_exact_sender_str(s, &local_sender_aliases),
                    &|s| sol_mentions_sender_str(s, &local_sender_aliases),
                    &|s| sol_canon_term(s, &local_sender_aliases, &local_var_aliases),
                );
                apply_sol_guard_eval(
                    &eval,
                    None,
                    Some(&summary),
                    span,
                    state_names,
                    param_names,
                    &local_param_aliases,
                    &local_sender_aliases,
                    &mut res,
                );
                guard_suppress_end = chain_end;
                cond_end_stack.push(chain_end);
            } else if branch_reverts(tokens, branch_start) {
                if in_cond || guard_eval::has_conditional_expr(&cond_str, SyntaxStyle::CStyle) {
                    res.unknowns.push(Unknown::at(
                        format!(
                            "conditional check: if ({}) revert",
                            format_cond(cond_tokens, state_names)
                        ),
                        span,
                    ));
                } else {
                    record_guard_via_eval(
                        cond_tokens,
                        false,
                        span,
                        state_names,
                        param_names,
                        &local_param_aliases,
                        &local_sender_aliases,
                        &local_var_aliases,
                        &mut res,
                    );
                }
            } else {
                if branch_early_returns(tokens, branch_start, branch_end) && !in_cond {
                    seen_early_return = true;
                    if !branch_has_sink_tokens(tokens, branch_start, branch_end)
                        && has_msg_sender_or_alias(cond_tokens, &local_sender_aliases)
                    {
                        early_return_guards.push((format_cond(cond_tokens, state_names), span));
                    }
                }
                cond_end_stack.push(branch_end);
            }
        }

        if t == "else" && tokens.get(i + 1).map(|x| x.text.as_str()) != Some("if") {
            let branch_end = find_branch_end(tokens, i + 1);
            cond_end_stack.push(branch_end);
        }

        if t == "try" || t == "catch" {
            let mut j = i + 1;
            while j < tokens.len() && tokens[j].text != "{" && tokens[j].text != ";" {
                if tokens[j].text == "("
                    && let Some(c) = find_matching(tokens, j, "(", ")")
                {
                    j = c + 1;
                } else {
                    j += 1;
                }
            }
            if j < tokens.len()
                && tokens[j].text == "{"
                && let Some(close) = find_matching(tokens, j, "{", "}")
            {
                cond_end_stack.push((close + 1).min(tokens.len()));
            }
        }

        if (t == "for" || t == "while")
            && i + 1 < tokens.len()
            && tokens[i + 1].text == "("
            && let Some(close) = find_matching(tokens, i + 1, "(", ")")
        {
            let branch_end = find_branch_end(tokens, close + 1);
            cond_end_stack.push(branch_end);
        }

        if t == "do" {
            let branch_end = find_branch_end(tokens, i + 1);
            cond_end_stack.push(branch_end);
        }

        if t == "super"
            && i + 3 < tokens.len()
            && tokens[i + 1].text == "."
            && is_ident_word(&tokens[i + 2].text)
            && tokens[i + 3].text == "("
        {
            res.called_super.insert(tokens[i + 2].text.clone());
        }

        if let Some((sv, indexes_sender)) = local_storage_aliases.get(t).cloned()
            && (i == 0 || tokens[i - 1].text != ".")
            && (i + 1 >= tokens.len() || tokens[i + 1].text != "=")
        {
            let (is_write, extra_sender) = inspect_state_access(tokens, i);
            let span = Span::new(file, tokens[i].line, tokens[i].line);
            if is_write {
                res.writes.push(StateRef {
                    account: "self".into(),
                    field: sv.clone(),
                    span: span.clone(),
                });
                if indexes_sender || extra_sender {
                    res.caller_authorized |= cond_end_stack.is_empty();
                    res.guards.push(Guard {
                        kind: GuardKind::KeyEq,
                        detail: format!("self.{sv}[msg_sender] scoped mutation"),
                        span,
                    });
                }
            }
        }

        if t == "delete" && i + 1 < tokens.len() && state_names.contains(&tokens[i + 1].text) {
            let field = tokens[i + 1].text.clone();
            res.writes.push(StateRef {
                account: "self".into(),
                field,
                span: Span::new(file, tokens[i].line, tokens[i + 1].line),
            });
            i += 2;
            continue;
        }

        if t == "assembly"
            && i + 1 < tokens.len()
            && (tokens[i + 1].text == "{" || tokens[i + 1].text == "(")
        {
            let span = Span::new(file, tokens[i].line, tokens[i].line);
            let opens = (i + 1..tokens.len()).find(|at| tokens[*at].text == "{");
            assembly_end = opens
                .and_then(|open| find_matching(tokens, open, "{", "}"))
                .unwrap_or(tokens.len());
            if !in_cond && tokens[i..assembly_end].iter().any(|t| t.text == "caller") {
                res.unknowns.push(Unknown::at(
                    format!(
                        "{}inline assembly that reads the caller",
                        callers::CALLER_CHECK_NOT_RESOLVED
                    ),
                    span.clone(),
                ));
            }
            res.unknowns
                .push(Unknown::at("inline assembly block not analyzed", span));
        }

        if t == "selfdestruct" && i + 1 < tokens.len() && tokens[i + 1].text == "(" {
            let span = Span::new(file, tokens[i].line, tokens[i].line);
            res.sinks.push(Sink {
                kind: SinkKind::Other {
                    name: "selfdestruct".into(),
                },
                target: "selfdestruct".into(),
                authority_signer: None,
                uses_signer_seeds: false,
                span,
                args: Vec::new(),
            });
        }

        if t == "." && i + 1 < tokens.len() {
            let method = tokens[i + 1].text.as_str();
            let receiver = if i > 0 {
                tokens[i - 1].text.clone()
            } else {
                String::new()
            };
            let line = tokens[i + 1].line;
            let span = Span::new(file, line, line);

            match method {
                "call" => {
                    let has_value = has_call_value(tokens, i + 2);
                    res.sinks.push(Sink {
                        kind: if has_value {
                            SinkKind::CallValue
                        } else {
                            SinkKind::Invoke
                        },
                        target: format!("{receiver}.call"),
                        authority_signer: None,
                        uses_signer_seeds: false,
                        span: span.clone(),
                        args: sink_target_arg(&receiver, param_names),
                    });
                    res.unknowns.push(Unknown::at(
                        format!("low-level `{receiver}.call` target/effects not resolved"),
                        span,
                    ));
                }
                "delegatecall" => {
                    res.sinks.push(Sink {
                        kind: SinkKind::Other {
                            name: "delegatecall".into(),
                        },
                        target: format!("{receiver}.delegatecall"),
                        authority_signer: None,
                        uses_signer_seeds: false,
                        span: span.clone(),
                        args: sink_target_arg(&receiver, param_names),
                    });
                    res.unknowns.push(Unknown::at(
                        format!("low-level `{receiver}.delegatecall` target/effects not resolved"),
                        span,
                    ));
                }
                "staticcall" => {
                    res.sinks.push(Sink {
                        kind: SinkKind::Invoke,
                        target: format!("{receiver}.staticcall"),
                        authority_signer: None,
                        uses_signer_seeds: false,
                        span: span.clone(),
                        args: sink_target_arg(&receiver, param_names),
                    });
                    res.unknowns.push(Unknown::at(
                        format!("low-level `{receiver}.staticcall` target/effects not resolved"),
                        span,
                    ));
                }
                "safeTransfer" | "safeTransferFrom" | "transferFrom" => {
                    res.sinks.push(Sink {
                        kind: SinkKind::Erc20Transfer,
                        target: format!("{receiver}.{method}"),
                        authority_signer: None,
                        uses_signer_seeds: false,
                        span,
                        args: sink_target_arg(&receiver, param_names),
                    });
                }
                "transfer" | "send" if i + 2 < tokens.len() && tokens[i + 2].text == "(" => {
                    let kind = if method == "send" || is_eth_transfer_receiver(tokens, i) {
                        SinkKind::CallValue
                    } else {
                        SinkKind::Erc20Transfer
                    };
                    res.sinks.push(Sink {
                        kind,
                        target: format!("{receiver}.{method}"),
                        authority_signer: None,
                        uses_signer_seeds: false,
                        span,
                        args: sink_target_arg(&receiver, param_names),
                    });
                }
                "mint" | "burn" if i + 2 < tokens.len() && tokens[i + 2].text == "(" => {
                    res.sinks.push(Sink {
                        kind: SinkKind::Other {
                            name: method.to_string(),
                        },
                        target: format!("{receiver}.{method}"),
                        authority_signer: None,
                        uses_signer_seeds: false,
                        span,
                        args: sink_target_arg(&receiver, param_names),
                    });
                }
                _ => {
                    if i + 2 < tokens.len()
                        && tokens[i + 2].text == "("
                        && is_ident_word(&receiver)
                        && !matches!(
                            receiver.as_str(),
                            "abi"
                                | "msg"
                                | "block"
                                | "tx"
                                | "type"
                                | "super"
                                | "this"
                                | "bytes"
                                | "string"
                                | "address"
                        )
                        && !matches!(method, "push" | "pop" | "concat")
                    {
                        let reason =
                            format!("library/external call `{receiver}.{method}` not resolved");
                        if !res.unknowns.iter().any(|u| u.reason == reason) {
                            res.unknowns.push(Unknown::at(reason, span));
                        }
                    }
                }
            }
        }

        if matches!(t, "_mint" | "_burn") && i + 1 < tokens.len() && tokens[i + 1].text == "(" {
            res.sinks.push(Sink {
                kind: SinkKind::Other {
                    name: t.trim_start_matches('_').to_string(),
                },
                target: t.to_string(),
                authority_signer: None,
                uses_signer_seeds: false,
                span: Span::new(file, tokens[i].line, tokens[i].line),
                args: Vec::new(),
            });
        }

        if !in_cond
            && i >= assembly_end
            && !is_conditional_call_site(tokens, i)
            && let Some(call) = callers::call_at(file, tokens, i, &local_sender_aliases, false)
        {
            res.unconditional_calls.push(call);
        }

        if is_ident_word(t)
            && i + 1 < tokens.len()
            && tokens[i + 1].text == "("
            && (i == 0 || tokens[i - 1].text != ".")
            && !matches!(
                t,
                "require"
                    | "assert"
                    | "revert"
                    | "if"
                    | "for"
                    | "while"
                    | "emit"
                    | "return"
                    | "keccak256"
                    | "abi"
                    | "address"
                    | "uint256"
                    | "int256"
                    | "bytes"
                    | "bytes32"
                    | "payable"
            )
        {
            if is_conditional_call_site(tokens, i) {
                res.unknowns.push(Unknown::at(
                    format!("conditional call: {t}()"),
                    Span::new(file, tokens[i].line, tokens[i].line),
                ));
            } else if !in_cond {
                res.called_helpers.insert(t.to_string());
            }
        }

        if state_names.contains(t) && (i == 0 || tokens[i - 1].text != ".") {
            let (is_write, indexes_msg_sender) = inspect_state_access(tokens, i);
            let span = Span::new(file, tokens[i].line, tokens[i].line);
            if is_write {
                res.writes.push(StateRef {
                    account: "self".into(),
                    field: t.to_string(),
                    span: span.clone(),
                });
                if indexes_msg_sender {
                    res.caller_authorized |= cond_end_stack.is_empty();
                    res.guards.push(Guard {
                        kind: GuardKind::KeyEq,
                        detail: format!("self.{t}[msg_sender] scoped mutation"),
                        span,
                    });
                }
            } else {
                res.reads.push(StateRef {
                    account: "self".into(),
                    field: t.to_string(),
                    span,
                });
            }
        }

        if t == "/" && i > 0 && i + 1 < tokens.len() {
            let expr = format!("{} / {}", tokens[i - 1].text, tokens[i + 1].text);
            res.arith.push(ArithSite {
                kind: ArithKind::Div,
                expr,
                lhs: None,
                operands: vec![tokens[i - 1].text.clone(), tokens[i + 1].text.clone()],
                span: Span::new(file, tokens[i].line, tokens[i].line),
            });
        }

        i += 1;
    }

    if !res.sinks.is_empty() && !res.caller_authorized {
        for (cond, span) in early_return_guards {
            res.unknowns.push(Unknown::at(
                format!(
                    "early return guard on `{cond}` protects subsequent sink without reverting"
                ),
                span,
            ));
        }
    }

    res
}

fn first_arg_tokens(tokens: &[Tok]) -> &[Tok] {
    let mut depth = 0usize;
    for (i, t) in tokens.iter().enumerate() {
        match t.text.as_str() {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            "," if depth == 0 => return &tokens[..i],
            _ => {}
        }
    }
    tokens
}

fn is_revert_token(t: &str) -> bool {
    t == "revert" || t == "revertWith"
}

fn find_stmt_end(tokens: &[Tok], start: usize) -> usize {
    let mut depth = 0usize;
    let limit = tokens.len().min(start + 64);
    for (i, tok) in tokens.iter().enumerate().take(limit).skip(start) {
        match tok.text.as_str() {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            ";" if depth == 0 => return i,
            _ => {}
        }
    }
    limit
}

fn branch_reverts(tokens: &[Tok], start: usize) -> bool {
    if start >= tokens.len() {
        return false;
    }
    if is_revert_token(&tokens[start].text) {
        return true;
    }
    if tokens[start].text == "{"
        && let Some(close) = find_matching(tokens, start, "{", "}")
    {
        return slice_has_top_level_revert(&tokens[start + 1..close]);
    }
    let end = find_stmt_end(tokens, start);
    slice_has_top_level_revert(&tokens[start..end])
}

fn slice_has_top_level_revert(tokens: &[Tok]) -> bool {
    let mut i = 0usize;
    while i < tokens.len() {
        let t = tokens[i].text.as_str();
        if is_revert_token(t) {
            return true;
        }
        if matches!(t, "if" | "for" | "while")
            && i + 1 < tokens.len()
            && tokens[i + 1].text == "("
            && let Some(close) = find_matching(tokens, i + 1, "(", ")")
        {
            i = find_branch_end(tokens, close + 1);
            continue;
        }
        if t == "else" {
            if tokens.get(i + 1).map(|x| x.text.as_str()) == Some("if") {
                i += 1;
            } else {
                i = find_branch_end(tokens, i + 1);
            }
            continue;
        }
        if t == "do" {
            i = find_branch_end(tokens, i + 1);
            continue;
        }
        if t == "try" || t == "catch" {
            let mut j = i + 1;
            while j < tokens.len() && tokens[j].text != "{" && tokens[j].text != ";" {
                if tokens[j].text == "("
                    && let Some(c) = find_matching(tokens, j, "(", ")")
                {
                    j = c + 1;
                } else {
                    j += 1;
                }
            }
            if j < tokens.len()
                && tokens[j].text == "{"
                && let Some(close) = find_matching(tokens, j, "{", "}")
            {
                i = close + 1;
                continue;
            }
        }
        if t == "{"
            && let Some(close) = find_matching(tokens, i, "{", "}")
        {
            i = close + 1;
            continue;
        }
        i += 1;
    }
    false
}

fn is_conditional_call_site(tokens: &[Tok], idx: usize) -> bool {
    let mut j = idx;
    let mut paren_depth = 0usize;
    while j > 0 {
        j -= 1;
        let t = tokens[j].text.as_str();
        match t {
            ")" | "]" => paren_depth += 1,
            "(" | "[" => paren_depth = paren_depth.saturating_sub(1),
            ";" | "{" | "}" if paren_depth == 0 => return false,
            "||" | "&&" | "?" | ":" if paren_depth == 0 => return true,
            _ => {}
        }
    }
    false
}

fn extract_sol_branch(
    tokens: &[Tok],
    start: usize,
    end: usize,
    state_names: &BTreeSet<String>,
) -> (BoolExpr, bool, String) {
    if start >= end || end > tokens.len() {
        return (BoolExpr::True, false, String::new());
    }
    let slice =
        if tokens[start].text == "{" && find_matching(tokens, start, "{", "}") == Some(end - 1) {
            &tokens[start + 1..end - 1]
        } else {
            &tokens[start..end]
        };
    if slice_has_top_level_revert(slice) {
        return (BoolExpr::False, true, "revert".to_string());
    }
    let mut exprs = Vec::new();
    let mut parts = Vec::new();
    let mut has_guard = false;
    let mut j = 0usize;
    while j < slice.len() {
        let t = slice[j].text.as_str();
        if (t == "require" || t == "assert")
            && j + 1 < slice.len()
            && slice[j + 1].text == "("
            && let Some(close) = find_matching(slice, j + 1, "(", ")")
        {
            let cond_tokens = first_arg_tokens(&slice[j + 2..close]);
            let cond_str = tokens_to_expr_str(cond_tokens);
            if !cond_str.is_empty()
                && !guard_eval::has_conditional_expr(&cond_str, SyntaxStyle::CStyle)
            {
                exprs.push(guard_eval::parse_bool_expr(&cond_str, SyntaxStyle::CStyle));
                parts.push(format_cond(cond_tokens, state_names));
                has_guard = true;
            }
            j = close + 1;
            continue;
        }
        if t == "if"
            && j + 1 < slice.len()
            && slice[j + 1].text == "("
            && let Some((nested_expr, nested_has, nested_sum, nested_end)) =
                extract_sol_if_chain(slice, j, state_names)
        {
            if nested_has {
                exprs.push(nested_expr);
                parts.push(nested_sum);
                has_guard = true;
            }
            j = nested_end;
            continue;
        }
        if matches!(t, "for" | "while")
            && j + 1 < slice.len()
            && slice[j + 1].text == "("
            && let Some(close) = find_matching(slice, j + 1, "(", ")")
        {
            j = find_branch_end(slice, close + 1);
            continue;
        }
        if t == "do" {
            j = find_branch_end(slice, j + 1);
            continue;
        }
        if t == "try" || t == "catch" {
            let mut k = j + 1;
            while k < slice.len() && slice[k].text != "{" && slice[k].text != ";" {
                if slice[k].text == "("
                    && let Some(c) = find_matching(slice, k, "(", ")")
                {
                    k = c + 1;
                } else {
                    k += 1;
                }
            }
            if k < slice.len()
                && slice[k].text == "{"
                && let Some(close) = find_matching(slice, k, "{", "}")
            {
                j = close + 1;
                continue;
            }
        }
        j += 1;
    }
    (
        guard_eval::combine_and(exprs),
        has_guard,
        parts.join(" && "),
    )
}

fn extract_sol_if_chain(
    tokens: &[Tok],
    start: usize,
    state_names: &BTreeSet<String>,
) -> Option<(BoolExpr, bool, String, usize)> {
    if start + 1 >= tokens.len() || tokens[start].text != "if" || tokens[start + 1].text != "(" {
        return None;
    }
    let mut branches: Vec<(BoolExpr, String, BoolExpr, String)> = Vec::new();
    let mut has_any_guard = false;
    let mut cur = start;
    loop {
        let close = find_matching(tokens, cur + 1, "(", ")")?;
        let cond_tokens = &tokens[cur + 2..close];
        let cond_str = tokens_to_expr_str(cond_tokens);
        if cond_str.is_empty() || guard_eval::has_conditional_expr(&cond_str, SyntaxStyle::CStyle) {
            return None;
        }
        let cond_expr = guard_eval::parse_bool_expr(&cond_str, SyntaxStyle::CStyle);
        let cond_fmt = format_cond(cond_tokens, state_names);
        let then_start = close + 1;
        let then_end = find_branch_end(tokens, then_start);
        let (then_expr, then_has, then_sum) =
            extract_sol_branch(tokens, then_start, then_end, state_names);
        has_any_guard |= then_has;
        branches.push((cond_expr, cond_fmt, then_expr, then_sum));
        cur = then_end;
        if cur < tokens.len() && tokens[cur].text == "else" {
            if cur + 2 < tokens.len() && tokens[cur + 1].text == "if" && tokens[cur + 2].text == "("
            {
                cur += 1;
                continue;
            }
            let else_start = cur + 1;
            let else_end = find_branch_end(tokens, else_start);
            let (else_expr, else_has, else_sum) =
                extract_sol_branch(tokens, else_start, else_end, state_names);
            has_any_guard |= else_has;
            let mut combined = else_expr;
            let mut summary_parts = Vec::new();
            for (c_expr, c_fmt, t_expr, t_sum) in branches.into_iter().rev() {
                combined = guard_eval::branch_combine(c_expr, t_expr, combined);
                summary_parts.push(if t_sum.is_empty() {
                    format!("if ({c_fmt})")
                } else {
                    format!("if ({c_fmt}) {{ {t_sum} }}")
                });
            }
            summary_parts.reverse();
            if !else_sum.is_empty() {
                summary_parts.push(format!("else {{ {else_sum} }}"));
            }
            return Some((combined, has_any_guard, summary_parts.join(" "), else_end));
        }
        break;
    }
    let mut combined = BoolExpr::True;
    let mut summary_parts = Vec::new();
    for (c_expr, c_fmt, t_expr, t_sum) in branches.into_iter().rev() {
        combined = guard_eval::branch_combine(c_expr, t_expr, combined);
        summary_parts.push(if t_sum.is_empty() {
            format!("if ({c_fmt})")
        } else {
            format!("if ({c_fmt}) {{ {t_sum} }}")
        });
    }
    summary_parts.reverse();
    Some((combined, has_any_guard, summary_parts.join(" "), cur))
}

fn find_branch_end(tokens: &[Tok], start: usize) -> usize {
    if start >= tokens.len() {
        return start;
    }
    if tokens[start].text == "{"
        && let Some(close) = find_matching(tokens, start, "{", "}")
    {
        return (close + 1).min(tokens.len());
    }
    (find_stmt_end(tokens, start) + 1).min(tokens.len())
}

fn branch_early_returns(tokens: &[Tok], start: usize, end: usize) -> bool {
    if start >= end || end > tokens.len() {
        return false;
    }
    tokens[start..end].iter().any(|t| t.text == "return")
        && !tokens[start..end].iter().any(|t| is_revert_token(&t.text))
}

fn branch_has_sink_tokens(tokens: &[Tok], start: usize, end: usize) -> bool {
    if start >= end || end > tokens.len() {
        return false;
    }
    tokens[start..end].iter().any(|t| {
        matches!(
            t.text.as_str(),
            "transfer" | "send" | "call" | "safeTransfer" | "safeTransferFrom" | "transferFrom"
        )
    })
}

fn has_call_value(tokens: &[Tok], start: usize) -> bool {
    if start < tokens.len()
        && tokens[start].text == "{"
        && let Some(close) = find_matching(tokens, start, "{", "}")
    {
        return tokens[start + 1..close].iter().any(|t| t.text == "value");
    }
    false
}

fn is_eth_transfer_receiver(tokens: &[Tok], dot_idx: usize) -> bool {
    if dot_idx == 0 {
        return false;
    }
    if tokens[dot_idx - 1].text == ")" {
        let start = dot_idx.saturating_sub(6);
        return tokens[start..dot_idx].iter().any(|t| t.text == "payable");
    }
    false
}

fn sink_target_arg(receiver: &str, param_names: &BTreeSet<String>) -> Vec<SinkArg> {
    if param_names.contains(receiver) {
        vec![SinkArg {
            role: "target".into(),
            account: receiver.to_string(),
        }]
    } else {
        Vec::new()
    }
}

fn inspect_state_access(tokens: &[Tok], idx: usize) -> (bool, bool) {
    let mut j = idx + 1;
    let mut indexes_msg_sender = false;
    while j < tokens.len() {
        if tokens[j].text == "["
            && let Some(close) = find_matching(tokens, j, "[", "]")
        {
            if has_msg_sender(&tokens[j + 1..close]) {
                indexes_msg_sender = true;
            }
            j = close + 1;
            continue;
        }
        if tokens[j].text == "." && j + 1 < tokens.len() {
            j += 2;
            continue;
        }
        break;
    }
    let is_write = j < tokens.len()
        && matches!(
            tokens[j].text.as_str(),
            "=" | "+=" | "-=" | "*=" | "/=" | "++" | "--"
        );
    (is_write, indexes_msg_sender)
}

fn has_msg_sender(tokens: &[Tok]) -> bool {
    for w in tokens.windows(3) {
        if w[0].text == "msg" && w[1].text == "." && w[2].text == "sender" {
            return true;
        }
    }
    tokens.iter().any(|t| t.text == "_msgSender")
}

fn has_msg_sender_or_alias(tokens: &[Tok], sender_aliases: &BTreeSet<String>) -> bool {
    has_msg_sender(tokens) || tokens.iter().any(|t| sender_aliases.contains(&t.text))
}

fn strip_outer_parens(mut cond: &[Tok]) -> &[Tok] {
    while cond.len() >= 2
        && cond[0].text == "("
        && find_matching(cond, 0, "(", ")") == Some(cond.len() - 1)
    {
        cond = &cond[1..cond.len() - 1];
    }
    cond
}

fn is_plain_sender_copy(rhs: &[Tok], sender_aliases: &BTreeSet<String>) -> bool {
    let toks = strip_outer_parens(rhs);
    if toks.len() == 3 && toks[0].text == "msg" && toks[1].text == "." && toks[2].text == "sender" {
        return true;
    }
    if toks.len() == 3 && toks[0].text == "_msgSender" && toks[1].text == "(" && toks[2].text == ")"
    {
        return true;
    }
    toks.len() == 1 && sender_aliases.contains(&toks[0].text)
}

fn plain_param_copy(
    rhs: &[Tok],
    param_names: &BTreeSet<String>,
    local_param_aliases: &BTreeMap<String, BTreeSet<String>>,
) -> Option<BTreeSet<String>> {
    let toks = strip_outer_parens(rhs);
    if toks.len() != 1 {
        return None;
    }
    let name = &toks[0].text;
    let mut out = BTreeSet::new();
    if param_names.contains(name) {
        out.insert(name.clone());
    }
    if let Some(ps) = local_param_aliases.get(name) {
        out.extend(ps.iter().cloned());
    }
    if out.is_empty() { None } else { Some(out) }
}

fn split_top_level_op<'a>(cond: &'a [Tok], op: &str) -> Vec<&'a [Tok]> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (idx, t) in cond.iter().enumerate() {
        match t.text.as_str() {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            s if depth == 0 && s == op => {
                parts.push(&cond[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    parts.push(&cond[start..]);
    parts
}

#[cfg(test)]
fn find_top_level_cmp(cond: &[Tok]) -> Option<(usize, &'static str)> {
    let mut depth = 0usize;
    for (idx, t) in cond.iter().enumerate() {
        match t.text.as_str() {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            "!=" if depth == 0 => return Some((idx, "==")),
            "==" if depth == 0 => return Some((idx, "!=")),
            "<" if depth == 0 => return Some((idx, ">=")),
            "<=" if depth == 0 => return Some((idx, ">")),
            ">" if depth == 0 => return Some((idx, "<=")),
            ">=" if depth == 0 => return Some((idx, "<")),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
fn is_sender_expr(tokens: &[Tok], sender_aliases: &BTreeSet<String>) -> bool {
    let t = strip_outer_parens(tokens);
    (t.len() == 3 && t[0].text == "msg" && t[1].text == "." && t[2].text == "sender")
        || (t.len() == 3 && t[0].text == "_msgSender" && t[1].text == "(" && t[2].text == ")")
        || (t.len() == 1 && (t[0].text == "_msgSender" || sender_aliases.contains(&t[0].text)))
}

#[cfg(test)]
fn direct_sender_state_field(
    cond: &[Tok],
    state_names: &BTreeSet<String>,
    sender_aliases: &BTreeSet<String>,
) -> Option<String> {
    if let Some((eq_idx, _)) = find_top_level_cmp(cond)
        && cond[eq_idx].text == "=="
    {
        let lhs = strip_outer_parens(&cond[..eq_idx]);
        let rhs = strip_outer_parens(&cond[eq_idx + 1..]);
        let other = if is_sender_expr(lhs, sender_aliases) {
            Some(rhs)
        } else if is_sender_expr(rhs, sender_aliases) {
            Some(lhs)
        } else {
            None
        };
        if let Some(target) = other
            && target.len() == 1
            && state_names.contains(&target[0].text)
        {
            return Some(target[0].text.clone());
        }
    }
    for (idx, tok) in cond.iter().enumerate() {
        if state_names.contains(&tok.text)
            && idx + 1 < cond.len()
            && cond[idx + 1].text == "["
            && let Some(close) = find_matching(cond, idx + 1, "[", "]")
            && has_msg_sender_or_alias(&cond[idx + 2..close], sender_aliases)
        {
            return Some(tok.text.clone());
        }
    }
    None
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn record_negated_guard_expr(
    cond: &[Tok],
    span: Span,
    state_names: &BTreeSet<String>,
    param_names: &BTreeSet<String>,
    local_param_aliases: &BTreeMap<String, BTreeSet<String>>,
    local_sender_aliases: &BTreeSet<String>,
    res: &mut BodyAnalysis,
) {
    let empty_vars = BTreeMap::new();
    record_guard_via_eval(
        cond,
        false,
        span,
        state_names,
        param_names,
        local_param_aliases,
        local_sender_aliases,
        &empty_vars,
        res,
    );
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn record_guard_expr(
    cond: &[Tok],
    span: Span,
    state_names: &BTreeSet<String>,
    param_names: &BTreeSet<String>,
    local_param_aliases: &BTreeMap<String, BTreeSet<String>>,
    local_sender_aliases: &BTreeSet<String>,
    res: &mut BodyAnalysis,
) {
    let empty_vars = BTreeMap::new();
    record_guard_via_eval(
        cond,
        true,
        span,
        state_names,
        param_names,
        local_param_aliases,
        local_sender_aliases,
        &empty_vars,
        res,
    );
}

fn tokens_to_expr_str(tokens: &[Tok]) -> String {
    let mut out = String::new();
    for (idx, tok) in tokens.iter().enumerate() {
        if idx > 0 {
            let prev = tokens[idx - 1].text.as_str();
            let cur = tok.text.as_str();
            let tight = matches!(prev, "." | "(" | "[" | "!")
                || matches!(cur, "." | "(" | ")" | "]" | "," | ";");
            if !tight {
                out.push(' ');
            }
        }
        out.push_str(&tok.text);
    }
    out
}

fn is_sol_exact_sender_str(expr: &str, sender_aliases: &BTreeSet<String>) -> bool {
    let compact: String = guard_eval::strip_outer_parens(expr)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    compact == "msg.sender"
        || compact == "_msgSender()"
        || compact == "_msgSender"
        || sender_aliases.contains(&compact)
}

fn sol_mentions_sender_str(expr: &str, sender_aliases: &BTreeSet<String>) -> bool {
    let compact: String = expr.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.contains("msg.sender") || compact.contains("_msgSender") {
        return true;
    }
    sender_aliases.iter().any(|a| contains_ident_word(expr, a))
}

fn contains_ident_word(haystack: &str, word: &str) -> bool {
    if word.is_empty() {
        return false;
    }
    let bytes = haystack.as_bytes();
    let needle = word.as_bytes();
    if needle.len() > bytes.len() {
        return false;
    }
    for i in 0..=(bytes.len() - needle.len()) {
        if &bytes[i..i + needle.len()] == needle {
            let left_ok = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            let right = i + needle.len();
            let right_ok = right == bytes.len()
                || !(bytes[right].is_ascii_alphanumeric() || bytes[right] == b'_');
            if left_ok && right_ok {
                return true;
            }
        }
    }
    false
}

fn sol_canon_term(
    expr: &str,
    sender_aliases: &BTreeSet<String>,
    var_aliases: &BTreeMap<String, String>,
) -> String {
    let s = guard_eval::strip_outer_parens(expr);
    let compact: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if is_sol_exact_sender_str(&compact, sender_aliases) {
        return "__sender__".to_string();
    }
    if let Some(target) = var_aliases.get(&compact) {
        return target.clone();
    }
    compact
}

fn format_sol_str(expr: &str, state_names: &BTreeSet<String>) -> String {
    let mut out = expr
        .replace("msg.sender", "msg_sender")
        .replace("_msgSender()", "msg_sender")
        .replace("_msgSender", "msg_sender");
    for sv in state_names {
        if contains_ident_word(&out, sv) && !out.contains(&format!("self.{sv}")) {
            out = replace_ident_word(&out, sv, &format!("self.{sv}"));
        }
    }
    out
}

fn replace_ident_word(haystack: &str, word: &str, replacement: &str) -> String {
    let bytes = haystack.as_bytes();
    let needle = word.as_bytes();
    if needle.is_empty() || needle.len() > bytes.len() {
        return haystack.to_string();
    }
    let mut out = String::with_capacity(haystack.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if i + needle.len() <= bytes.len() && &bytes[i..i + needle.len()] == needle {
            let left_ok = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            let right = i + needle.len();
            let right_ok = right == bytes.len()
                || !(bytes[right].is_ascii_alphanumeric() || bytes[right] == b'_');
            let dot_before = i > 0 && bytes[i - 1] == b'.';
            if left_ok && right_ok && !dot_before {
                out.push_str(replacement);
                i = right;
                continue;
            }
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn record_guard_via_eval(
    cond: &[Tok],
    want_true: bool,
    span: Span,
    state_names: &BTreeSet<String>,
    param_names: &BTreeSet<String>,
    local_param_aliases: &BTreeMap<String, BTreeSet<String>>,
    local_sender_aliases: &BTreeSet<String>,
    local_var_aliases: &BTreeMap<String, String>,
    res: &mut BodyAnalysis,
) {
    let cond = strip_outer_parens(cond);
    if cond.is_empty() {
        return;
    }
    let cond_str = tokens_to_expr_str(cond);
    let eval = guard_eval::evaluate_guard(
        &cond_str,
        SyntaxStyle::CStyle,
        want_true,
        &|s| is_sol_exact_sender_str(s, local_sender_aliases),
        &|s| sol_mentions_sender_str(s, local_sender_aliases),
        &|s| sol_canon_term(s, local_sender_aliases, local_var_aliases),
    );
    let fallback_guard = if want_true {
        format_cond(cond, state_names)
    } else {
        format!("!({})", format_cond(cond, state_names))
    };
    apply_sol_guard_eval(
        &eval,
        Some(&fallback_guard),
        None,
        span,
        state_names,
        param_names,
        local_param_aliases,
        local_sender_aliases,
        res,
    );
}

#[allow(clippy::too_many_arguments)]
fn apply_sol_guard_eval(
    eval: &GuardEvalResult,
    fallback_guard: Option<&str>,
    fallback_unknown: Option<&str>,
    span: Span,
    state_names: &BTreeSet<String>,
    param_names: &BTreeSet<String>,
    local_param_aliases: &BTreeMap<String, BTreeSet<String>>,
    local_sender_aliases: &BTreeSet<String>,
    res: &mut BodyAnalysis,
) {
    if eval.authorizes_caller {
        res.caller_authorized = true;
    }

    let mut emitted_any = false;
    for atom in &eval.required {
        match atom {
            RequiredAtom::Cmp { lhs, rhs, eq } => {
                for p in param_names {
                    if contains_ident_word(lhs, p) || contains_ident_word(rhs, p) {
                        res.checked_params.insert(p.clone());
                    }
                }
                for (var, aliased) in local_param_aliases {
                    if contains_ident_word(lhs, var) || contains_ident_word(rhs, var) {
                        res.checked_params.extend(aliased.iter().cloned());
                    }
                }
                let lhs_exact = is_sol_exact_sender_str(lhs, local_sender_aliases);
                let rhs_exact = is_sol_exact_sender_str(rhs, local_sender_aliases);
                let op = if *eq { "==" } else { "!=" };
                let detail = format!(
                    "{} {op} {}",
                    format_sol_str(lhs, state_names),
                    format_sol_str(rhs, state_names)
                );
                if *eq && (lhs_exact || rhs_exact) {
                    let other = if lhs_exact { rhs } else { lhs };
                    let other_clean = guard_eval::strip_outer_parens(other).trim();
                    if state_names.contains(other_clean) {
                        res.caller_auth_fields.insert(other_clean.to_string());
                    }
                    res.guards.push(Guard {
                        kind: GuardKind::Signer,
                        detail,
                        span: span.clone(),
                    });
                } else if !*eq
                    && !lhs_exact
                    && !rhs_exact
                    && (sol_mentions_sender_str(lhs, local_sender_aliases)
                        || sol_mentions_sender_str(rhs, local_sender_aliases))
                {
                    res.guards.push(Guard {
                        kind: GuardKind::Signer,
                        detail,
                        span: span.clone(),
                    });
                } else {
                    res.guards.push(Guard {
                        kind: if *eq {
                            GuardKind::KeyEq
                        } else {
                            GuardKind::KeyNeq
                        },
                        detail,
                        span: span.clone(),
                    });
                }
                emitted_any = true;
            }
            RequiredAtom::Atom(s) => {
                for p in param_names {
                    if contains_ident_word(s, p) {
                        res.checked_params.insert(p.clone());
                    }
                }
                for (var, aliased) in local_param_aliases {
                    if contains_ident_word(s, var) {
                        res.checked_params.extend(aliased.iter().cloned());
                    }
                }
                let detail = format_sol_str(s, state_names);
                if sol_mentions_sender_str(s, local_sender_aliases) {
                    res.guards.push(Guard {
                        kind: GuardKind::Signer,
                        detail,
                        span: span.clone(),
                    });
                } else {
                    res.guards.push(Guard {
                        kind: GuardKind::Require,
                        detail,
                        span: span.clone(),
                    });
                }
                emitted_any = true;
            }
            RequiredAtom::NotAtom(s) => {
                let detail = format!("!{}", format_sol_str(s, state_names));
                res.guards.push(Guard {
                    kind: GuardKind::Require,
                    detail,
                    span: span.clone(),
                });
                emitted_any = true;
            }
        }
    }

    if let Some(unknown_sum) = fallback_unknown {
        if !emitted_any {
            res.unknowns.push(Unknown::at(
                format!("conditional check: {unknown_sum}"),
                span,
            ));
        }
    } else if (eval.has_leftover || !emitted_any)
        && let Some(detail) = fallback_guard
    {
        res.guards.push(Guard {
            kind: GuardKind::Require,
            detail: detail.to_string(),
            span,
        });
    }
}

fn format_cond(cond: &[Tok], state_names: &BTreeSet<String>) -> String {
    let mut parts = Vec::new();
    let mut i = 0usize;
    while i < cond.len() {
        if i + 2 < cond.len()
            && cond[i].text == "msg"
            && cond[i + 1].text == "."
            && cond[i + 2].text == "sender"
        {
            parts.push("msg_sender".to_string());
            i += 3;
            continue;
        }
        if cond[i].text == "_msgSender" {
            parts.push("msg_sender".to_string());
            i += 1;
            if i + 1 < cond.len() && cond[i].text == "(" && cond[i + 1].text == ")" {
                i += 2;
            }
            continue;
        }
        let t = &cond[i].text;
        if state_names.contains(t) && (i == 0 || cond[i - 1].text != ".") {
            parts.push(format!("self.{t}"));
        } else {
            parts.push(t.clone());
        }
        i += 1;
    }
    parts.join(" ")
}

fn is_ident_word(s: &str) -> bool {
    s.bytes().next().is_some_and(is_ident_start)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VAULT_SOL: &str = r#"
// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

contract Vault {
    address public owner;
    mapping(address => uint256) public balances;

    modifier onlyOwner() {
        require(msg.sender == owner, "not owner");
        _;
    }

    function deposit() external payable {
        balances[msg.sender] += msg.value;
    }

    function withdraw(address payable to, uint256 amount) external onlyOwner {
        require(to != address(0), "zero");
        balances[to] -= amount;
        (bool ok, ) = to.call{value: amount}("");
        require(ok, "failed");
    }

    function sweep(address payable recipient) external {
        balances[recipient] = 0;
        (bool ok, ) = recipient.call{value: address(this).balance}("");
        require(ok, "failed");
    }
}
"#;

    #[test]
    fn parses_foundry_vault_guards_sinks_and_disagreement() {
        let p = parse_files(
            &[("src/Vault.sol".into(), VAULT_SOL.into())],
            Some("foundry".into()),
        );
        assert_eq!(p.framework, Framework::Solidity);
        assert_eq!(p.framework_variant.as_deref(), Some("foundry"));
        assert_eq!(p.state_types.len(), 1);
        assert_eq!(p.state_types[0].name, "Vault");
        assert_eq!(p.entry_points.len(), 3);

        let map = crate::map::build(&p);
        let withdraw = map
            .instructions
            .iter()
            .find(|i| i.name == "withdraw")
            .unwrap();
        assert!(withdraw.no_signer.is_none());
        assert!(withdraw.sinks.contains(&"call-value".to_string()));
        let to = withdraw.accounts.iter().find(|a| a.name == "to").unwrap();
        assert!(!to.unbound);

        let sweep = map.instructions.iter().find(|i| i.name == "sweep").unwrap();
        assert!(sweep.no_signer.is_some());
        let recipient = sweep
            .accounts
            .iter()
            .find(|a| a.name == "recipient")
            .unwrap();
        assert!(recipient.unbound);
        assert!(
            !map.minority_relations.is_empty(),
            "withdraw checks owner while sweep mutates Vault without owner check"
        );
    }

    #[test]
    fn handles_if_revert_delegatecall_and_inheritance() {
        let src = r#"
pragma solidity ^0.8.24;

abstract contract Ownable {
    address public owner;
    error Unauthorized();
    function _checkOwner() internal view {
        if (msg.sender != owner) revert Unauthorized();
    }
}

contract Proxy is Ownable {
    address public impl;
    function upgrade(address nextImpl) external {
        _checkOwner();
        impl = nextImpl;
    }
    function exec(address target, bytes calldata data) external {
        (bool ok, ) = target.delegatecall(data);
        require(ok);
    }
}
"#;
        let p = parse_files(&[("src/Proxy.sol".into(), src.into())], None);
        let map = crate::map::build(&p);
        let upgrade = map
            .instructions
            .iter()
            .find(|i| i.name.ends_with("upgrade"))
            .unwrap();
        assert!(
            upgrade
                .accounts
                .iter()
                .any(|a| a.name == "msg_sender" && a.signer)
        );

        let exec = map
            .instructions
            .iter()
            .find(|i| i.name.ends_with("exec"))
            .unwrap();
        assert!(exec.no_signer.is_some());
        assert!(exec.sinks.contains(&"other".to_string()));
    }

    #[test]
    fn malformed_solidity_never_panics() {
        for bad in [
            "",
            "contract {",
            "contract A { function f( external { require( }",
            "/* unterminated comment",
            "contract B { string x = \"unterminated",
        ] {
            let _ = parse_files(&[("bad.sol".into(), bad.into())], None);
        }
    }

    #[test]
    fn foundry_kills_tokenize_and_helper_mutants() {
        let src = concat!(
            "a / b // line comment\n",
            "/* block\n",
            "comment */\n",
            "\"dq \\\"esc\\\" \\\n",
            "next\"\n",
            "'sq\n",
            "ln'\n",
            "1_000 == 2 != 3 <= 4 >= 5 && 6 || 7 += 8\n",
            "// eof comment",
        );
        let toks = tokenize(src);
        let texts: Vec<&str> = toks.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts[0], "a");
        assert_eq!(texts[1], "/");
        assert_eq!(texts[2], "b");
        assert_eq!(toks[0].line, 1);
        assert_eq!(toks[3].line, 4);
        assert!(toks[3].text.starts_with('"') && toks[3].text.ends_with('"'));
        assert_eq!(toks[4].line, 6);
        assert!(toks[4].text.starts_with('\'') && toks[4].text.ends_with('\''));
        assert_eq!(toks[5].text, "1_000");
        assert_eq!(toks[5].line, 8);
        assert!(texts.contains(&"=="));
        assert!(texts.contains(&"!="));
        assert!(texts.contains(&"<="));
        assert!(texts.contains(&">="));
        assert!(texts.contains(&"&&"));
        assert!(texts.contains(&"||"));
        assert!(texts.contains(&"+="));
        assert!(!texts.contains(&"eof"));

        let unclosed_block = tokenize("x /* open");
        assert_eq!(unclosed_block.len(), 1);
        let unclosed_str = tokenize("x \"open");
        assert_eq!(unclosed_str.len(), 2);

        assert!(is_reentrancy_modifier("nonReentrant"));
        assert!(!is_reentrancy_modifier("onlyOwner"));
        assert!(is_address_like_type("address"));
        assert!(is_address_like_type("address payable"));
        assert!(is_address_like_type("IERC20"));
        assert!(!is_address_like_type("IERC20[]"));
        assert!(!is_address_like_type("uint256"));
        assert!(!is_address_like_type("int128"));
        assert!(!is_address_like_type("bytes32"));
        assert!(!is_address_like_type("bool"));
        assert!(!is_address_like_type("string"));

        assert_eq!(classify_param_kind("uint256"), ParamKind::Numeric);
        assert_eq!(classify_param_kind("int128"), ParamKind::Numeric);
        assert_eq!(classify_param_kind("address"), ParamKind::Identity);
        assert_eq!(classify_param_kind("address payable"), ParamKind::Identity);
        assert_eq!(classify_param_kind("bytes32"), ParamKind::Identity);
        assert_eq!(classify_param_kind("bool"), ParamKind::Other);

        let mt = tokenize("{ { } }");
        assert_eq!(find_matching(&mt, 0, "{", "}"), Some(3));
        assert_eq!(find_matching(&mt, 1, "(", ")"), None);
        assert_eq!(find_matching(&mt, 10, "{", "}"), None);

        assert!(has_msg_sender(&tokenize("msg.sender")));
        assert!(!has_msg_sender(&tokenize("msg.value")));
        assert!(!has_msg_sender(&tokenize("other.sender")));
        assert!(has_msg_sender(&tokenize("_msgSender()")));
        assert!(!has_msg_sender(&tokenize("foo")));

        let mut st = BTreeSet::new();
        st.insert("owner".to_string());
        assert_eq!(
            format_cond(&tokenize("msg.sender == owner"), &st),
            "msg_sender == self.owner"
        );
        assert_eq!(
            format_cond(&tokenize("_msgSender() == x.owner"), &st),
            "msg_sender == x . owner"
        );
        assert_eq!(format_cond(&tokenize("msg.val"), &st), "msg . val");

        assert!(parse_state_var(&tokenize("x")).is_none());
        assert!(parse_state_var(&tokenize("x = 1")).is_none());
        assert!(parse_state_var(&tokenize("uint256 public")).is_none());
        assert!(parse_state_var(&tokenize("public owner")).is_none());
        let sv = parse_state_var(&tokenize("address public immutable owner = address(0)")).unwrap();
        assert_eq!(sv.0, "owner");
        assert_eq!(sv.1, "address");
    }

    #[test]
    fn foundry_kills_parser_and_modifier_mutants() {
        let src = concat!(
            "pragma solidity ^0.8.24;\n",
            "interface IExt { function ext() external; }\n",
            "abstract contract Base {\n",
            "    address public owner;\n",
            "    uint256 public count;\n",
            "    modifier onlyRole(bytes32 role) virtual {\n",
            "        require(msg.sender == owner);\n",
            "        _;\n",
            "    }\n",
            "    modifier abstractMod(uint256 x);\n",
            "    function _unimpl() internal virtual;\n",
            "    function _step2() internal { count += 1; }\n",
            "    function _step1() internal { _step2(); }\n",
            "}\n",
            "contract Child is Base {\n",
            "    struct Info { uint256 a; }\n",
            "    event Ping(address who);\n",
            "    error Nope();\n",
            "    using SafeLib for uint256;\n",
            "    { uint256 stray; }\n",
            "    function act(uint256 x) external payable virtual override(Base) returns (uint256) onlyRole(bytes32(0)) {\n",
            "        _step1();\n",
            "        count += x;\n",
            "        return count;\n",
            "    }\n",
            "    function vfn() external view returns (uint256) { return count; }\n",
            "    function pfn() external pure returns (uint256) { return 1; }\n",
            "    function ifaceOnly() external;\n",
            "}\n",
        );
        let p = parse_files(
            &[("src/Child.sol".into(), src.into())],
            Some("foundry".into()),
        );
        assert_eq!(p.loc, src.lines().count());
        assert_eq!(p.entry_points.len(), 2);
        let ep = p
            .entry_points
            .iter()
            .find(|e| e.name == "Child::act")
            .unwrap();
        assert!(!ep.guards.is_empty());
        assert!(!ep.writes.is_empty());

        let m_bad = tokenize("modifier ;");
        assert!(parse_modifier("t.sol", &m_bad, 0).0.is_none());
        let m_semi = tokenize("modifier foo(uint256 a) virtual ;");
        let (pm_semi, next_i) = parse_modifier("t.sol", &m_semi, 0);
        assert!(pm_semi.is_none());
        assert_eq!(next_i, m_semi.len());
        let m_eof = tokenize("modifier foo");
        assert!(parse_modifier("t.sol", &m_eof, 0).0.is_none());
        let m_ok = tokenize("modifier bar(uint256 a) virtual { require(a > 0); _; }");
        let (pm_ok, _) = parse_modifier("t.sol", &m_ok, 0);
        let pm = pm_ok.unwrap();
        assert_eq!(pm.name, "bar");
        assert_eq!(pm.body_tokens[0].text, "require");

        let c_abs_only = tokenize("abstract foo {}");
        let (cs, _) = parse_contracts("t.sol", &c_abs_only);
        assert!(cs.is_empty());
        let c_trailing = tokenize("contract T { uint256 x }");
        let (cs2, _) = parse_contracts("t.sol", &c_trailing);
        assert_eq!(cs2.len(), 1);
    }

    #[test]
    fn foundry_kills_analyze_body_and_state_access_mutants() {
        let body = concat!(
            ".leading();\n",
            "target.staticcall(data);\n",
            "token.safeTransfer(to, 1);\n",
            "token.transfer(to, 1);\n",
            "payable(to).transfer(1);\n",
            "to.send(1);\n",
            "token.mint(to, 1);\n",
            "uint256 m = token.mint;\n",
            "uint256 tr = token.transfer;\n",
            "_mint(to, 1);\n",
            "uint256 um = _mint;\n",
            "myHelper(1);\n",
            "obj.memberHelper(1);\n",
            "balances[msg.sender].amount = 1;\n",
            "balances[user].amount += 1;\n",
            "uint256 r = balances[msg.sender].amount;\n",
            "other.balances = 2;\n",
            "uint256 q = a / b;\n",
            "uint256 end_div = a /",
        );
        let toks = tokenize(body);
        let mut states = BTreeSet::new();
        states.insert("balances".to_string());
        let mut params = BTreeSet::new();
        params.insert("to".to_string());
        params.insert("target".to_string());
        let res = analyze_body("t.sol", &toks, &states, &params);

        assert!(
            res.sinks
                .iter()
                .any(|s| s.target == "target.staticcall" && s.kind == SinkKind::Invoke)
        );
        assert!(
            res.sinks
                .iter()
                .any(|s| s.target == "token.safeTransfer" && s.kind == SinkKind::Erc20Transfer)
        );
        assert!(
            res.sinks
                .iter()
                .any(|s| s.target == "token.transfer" && s.kind == SinkKind::Erc20Transfer)
        );
        assert!(
            res.sinks
                .iter()
                .any(|s| s.target == ").transfer" && s.kind == SinkKind::CallValue)
        );
        assert!(
            res.sinks
                .iter()
                .any(|s| s.target == "to.send" && s.kind == SinkKind::CallValue)
        );
        assert_eq!(
            res.sinks
                .iter()
                .filter(|s| s.target == "token.mint")
                .count(),
            1
        );
        assert_eq!(res.sinks.iter().filter(|s| s.target == "_mint").count(), 1);
        assert!(res.called_helpers.contains("myHelper"));
        assert!(!res.called_helpers.contains("memberHelper"));
        assert!(!res.called_helpers.contains("require"));
        assert_eq!(res.writes.len(), 2);
        assert_eq!(res.reads.len(), 1);
        assert!(res.caller_authorized);
        assert_eq!(res.arith.len(), 1);
        assert_eq!(res.arith[0].expr, "a / b");

        let t_lead = tokenize("/ b");
        let r_lead = analyze_body("t.sol", &t_lead, &states, &params);
        assert!(r_lead.arith.is_empty());

        let t_end = tokenize("balances[msg.sender].amount");
        let (iw, ims) = inspect_state_access(&t_end, 0);
        assert!(!iw);
        assert!(ims);
    }

    fn texts(src: &str) -> Vec<String> {
        tokenize(src).into_iter().map(|t| t.text).collect()
    }

    fn contracts(src: &str) -> (Vec<ParsedContract>, Vec<Unknown>) {
        parse_contracts("t.sol", &tokenize(src))
    }

    fn body_of(src: &str) -> (Vec<StateVar>, Vec<ParsedModifier>, Vec<ParsedFunction>) {
        {
            let mut u = Vec::new();
            parse_contract_body("t.sol", &tokenize(src), true, &mut u)
        }
    }

    fn names(v: &[StateVar]) -> Vec<String> {
        v.iter().map(|(n, _, _)| n.clone()).collect()
    }

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn tokenizer_block_comments_and_escapes_keep_following_tokens_and_lines() {
        assert_eq!(
            texts("/* c */ contract A {}"),
            vec!["contract", "A", "{", "}"]
        );
        assert_eq!(texts("a /* unterminated *"), vec!["a"]);
        assert_eq!(texts("a /*"), vec!["a"]);
        assert_eq!(texts("/* x */b/* y\n */\nc"), vec!["b", "c"]);
        let toks = tokenize("/* x */\nb");
        assert_eq!(toks[0].line, 2);

        assert_eq!(texts(concat!(r#""abc\"""#, ";")), vec![r#""abc\"""#, ";"]);
        assert_eq!(texts(r#"'x\"#), vec![r#"'x\"#]);
        let toks = tokenize("\"a\\\nb\"\nc");
        assert_eq!(toks.len(), 2);
        assert_eq!(toks[1].text, "c");
        assert_eq!(toks[1].line, 3);
        let toks = tokenize("\"a\\\"b\" c");
        assert_eq!(toks.len(), 2);
        assert_eq!(toks[1].text, "c");
    }

    #[test]
    fn abstract_contracts_interfaces_and_libraries_keep_their_kind() {
        let (cs, _) = contracts("abstract contract Base { uint256 x; }");
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].kind, "abstract");
        assert_eq!(cs[0].name, "Base");

        let (cs, _) = contracts("abstract");
        assert!(cs.is_empty());
        let (cs, _) = contracts("contract A {} abstract");
        assert_eq!(cs.len(), 1);

        let (cs, _) = contracts("foo contract Bar { uint256 x; }");
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].kind, "contract");
        assert_eq!(cs[0].name, "Bar");

        let (cs, _) = contracts("abstract Foo { uint256 x; } contract Bar { uint256 y; }");
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].name, "Bar");

        let (cs, _) = contracts("contract");
        assert!(cs.is_empty());
        let (cs, _) = contracts("contract 123 { }");
        assert!(cs.is_empty());

        let p = parse_files(
            &[(
                "src/C.sol".into(),
                "interface I { function f() external; } contract C { uint256 x; function g() external {} }".into(),
            )],
            None,
        );
        let names: Vec<&str> = p.entry_points.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["g"]);

        let p = parse_files(
            &[(
                "src/C.sol".into(),
                "abstract contract A { uint256 x; function f() external {} } contract B { uint256 y; function g() external {} }".into(),
            )],
            None,
        );
        let mut names: Vec<&str> = p.entry_points.iter().map(|e| e.name.as_str()).collect();
        names.sort();
        assert_eq!(names, vec!["A::f", "B::g"]);
    }

    #[test]
    fn contract_headers_inheritance_and_unterminated_headers() {
        let (cs, _) = contracts("contract A");
        assert!(cs.is_empty());
        let (cs, u) = contracts("contract A is B");
        assert!(cs.is_empty());
        assert_eq!(u.len(), 1);
        assert!(u[0].reason.contains("unterminated contract header"));

        let (cs, _) = contracts("contract C is B(Owner, 1) Base {}");
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].bases, vec!["B", "Base"]);
        let (cs, _) = contracts("contract C is B(1), D {}");
        assert_eq!(cs[0].bases, vec!["B", "D"]);
        let (cs, _) = contracts("contract C is B");
        assert!(cs.is_empty());

        let (cs, u) = contracts("contract A is B;");
        assert!(cs.is_empty());
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].reason, "unterminated contract header for A");

        let (cs, _) =
            contracts("contract A { uint256 x; } contract B { uint256 y; } contract C {}");
        let got: Vec<&str> = cs.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(got, vec!["A", "B", "C"]);
        assert_eq!(names(&cs[0].state_vars), vec!["x"]);
        assert_eq!(names(&cs[1].state_vars), vec!["y"]);
        let (cs, _) = contracts("contract A {} contract B { function f() external {} }");
        assert_eq!(cs.len(), 2);
        assert_eq!(cs[1].functions.len(), 1);
    }

    #[test]
    fn contract_body_skips_structs_enums_events_and_keeps_state_vars() {
        let (sv, m, f) = body_of(
            "struct S { uint256 hidden; function fake() external {} } enum E { A, B } uint256 real; modifier onlyOwner() { _; } function g() external {}",
        );
        assert_eq!(names(&sv), vec!["real"]);
        assert_eq!(m.len(), 1);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].name, "g");

        let (sv, _, _) = body_of("struct S; uint256 real;");
        assert_eq!(names(&sv), vec!["real"]);
        let (sv, _, _) = body_of("struct S");
        assert!(sv.is_empty());
        let (sv, _, _) = body_of("enum E { A } uint256 real;");
        assert_eq!(names(&sv), vec!["real"]);

        let (sv, _, f) = body_of(
            "event E(uint256 amount); error Bad(uint256 code); using Lib for uint256; type T is uint256; uint256 real; function g() external {}",
        );
        assert_eq!(names(&sv), vec!["real"]);
        assert_eq!(f.len(), 1);
        let (sv, _, _) = body_of("event E(uint256 amount)");
        assert!(sv.is_empty());

        let (_, m, _) = body_of("modifier onlyOwner() { _; } uint256 x;");
        assert_eq!(m.len(), 1);
        let (_, _, f) = body_of("function");
        assert!(f.is_empty());
        let (_, _, f) = body_of("function a() external {} function b() external {}");
        assert_eq!(f.len(), 2);
    }

    #[test]
    fn state_vars_modifiers_and_function_headers_are_parsed_exactly() {
        assert!(parse_state_var(&tokenize("x")).is_none());
        assert!(parse_state_var(&tokenize("uint256")).is_none());
        assert!(parse_state_var(&tokenize("uint256 public")).is_none());
        let sv = parse_state_var(&tokenize("uint256 public count = 1")).unwrap();
        assert_eq!(sv.0, "count");
        assert_eq!(sv.1, "uint256");

        let (m, _) = parse_modifier("t.sol", &tokenize("modifier"), 0);
        assert!(m.is_none());
        let (m, next) = parse_modifier(
            "t.sol",
            &tokenize("modifier onlyOwner(address a) virtual { _; } x"),
            0,
        );
        assert_eq!(m.unwrap().name, "onlyOwner");
        assert_eq!(next, 11);

        let (f, _) = parse_function("t.sol", &tokenize("function"), 0);
        assert!(f.is_none());
        let (f, _) = parse_function("t.sol", &tokenize("function foo"), 0);
        assert!(f.is_none());
        let (f, _) = parse_function("t.sol", &tokenize("function foo() external"), 0);
        assert!(f.is_none());

        let src = "function foo(uint256 a) external virtual override returns (uint256) { a; } next";
        let (f, next) = parse_function("t.sol", &tokenize(src), 0);
        let f = f.unwrap();
        assert_eq!(f.name, "foo");
        assert_eq!(f.visibility, "external");
        assert!(f.modifiers.is_empty(), "{:?}", f.modifiers);
        assert_eq!(f.params.len(), 1);
        let toks = tokenize(src);
        assert_eq!(toks[next].text, "next");
        assert_eq!(f.body_tokens.first().map(|t| t.text.as_str()), Some("a"));

        let src = "function foo(uint256 a) public override(Base) returns (uint256 r, bool) onlyOwner(a) { a; }";
        let (f, _) = parse_function("t.sol", &tokenize(src), 0);
        let f = f.unwrap();
        let mods: Vec<&str> = f.modifiers.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(mods, vec!["onlyOwner"]);

        let src = "function foo() external onlyOwner(a, b) other { }";
        let (f, _) = parse_function("t.sol", &tokenize(src), 0);
        let mods: Vec<String> = f.unwrap().modifiers.into_iter().map(|(n, _)| n).collect();
        assert_eq!(mods, vec!["onlyOwner", "other"]);

        let src = "function foo() external; function bar() external {}";
        let (_, _, f) = body_of(src);
        let fnames: Vec<&str> = f.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(fnames, vec!["foo", "bar"]);
        assert!(!f[0].body_resolved);
        assert!(f[1].body_resolved);

        let (f, _) = parse_function(
            "t.sol",
            &tokenize("function foo() external { uint256 a = 1; }"),
            0,
        );
        let body: Vec<String> = f.unwrap().body_tokens.into_iter().map(|t| t.text).collect();
        assert_eq!(body, vec!["uint256", "a", "=", "1", ";"]);
    }

    #[test]
    fn param_lists_respect_nested_commas_and_unnamed_params() {
        let ps = parse_param_list(&tokenize("Foo(a, b) x, uint256 y"));
        let pn: Vec<&str> = ps.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(pn, vec!["x", "y"]);
        let ps = parse_param_list(&tokenize("uint256[2] a, bytes memory b"));
        let pn: Vec<&str> = ps.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(pn, vec!["a", "b"]);
        let ps = parse_param_list(&tokenize("bytes memory, uint256 y"));
        let pn: Vec<&str> = ps.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(pn, vec!["y"]);
        let ps = parse_param_list(&tokenize("address payable to, uint256"));
        let pn: Vec<&str> = ps.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(pn, vec!["to"]);
    }

    #[test]
    fn body_analysis_guards_deletes_sinks_and_lines() {
        let states = set(&["owner", "balances"]);
        let params = set(&["to", "target"]);
        let run = |src: &str| analyze_body("t.sol", &tokenize(src), &states, &params);

        let r = run("require");
        assert!(r.guards.is_empty());
        let r = run("if");
        assert!(r.guards.is_empty());
        let r = run("require(to != address(0), \"z\"); require(a == b);");
        assert_eq!(r.guards.len(), 2);
        let r = run("if (msg.sender != owner) revert();");
        assert_eq!(r.guards.len(), 1);
        let r = run("if (msg.sender != owner) { x = 1; }");
        assert!(r.guards.is_empty());
        let r = run("if (a) { revert(); }");
        assert_eq!(r.guards.len(), 1);
        let r = run("if (a) revert();");
        assert_eq!(r.guards.len(), 1);
        let r = run("if (a)");
        assert!(r.guards.is_empty());

        let r = run("delete balances;");
        assert_eq!(r.writes.len(), 1);
        let r = run("delete");
        assert!(r.writes.is_empty());
        let r = run("delete unknown;");
        assert!(r.writes.is_empty());

        let r = run("selfdestruct");
        assert!(r.sinks.is_empty());
        let r = run("selfdestruct(payable(to));");
        assert_eq!(r.sinks.len(), 1);

        let r = run(".");
        assert!(r.sinks.is_empty());
        let r = run("to.\ncall(x);");
        assert_eq!(r.sinks.len(), 1);
        assert_eq!(r.sinks[0].span.start, 2);
        assert_eq!(r.sinks[0].kind, SinkKind::Invoke);
        let r = run("to.call{value: 1}(x);");
        assert_eq!(r.sinks[0].kind, SinkKind::CallValue);
        let r = run("to.call{gas: 1}(x);");
        assert_eq!(r.sinks[0].kind, SinkKind::Invoke);

        let r = run("token.transfer");
        assert!(r.sinks.is_empty());
        let r = run("token.transfer(to, 1);");
        assert_eq!(r.sinks.len(), 1);
        assert_eq!(r.sinks[0].kind, SinkKind::Erc20Transfer);
        let r = run("payable(to).transfer(1);");
        assert_eq!(r.sinks[0].kind, SinkKind::CallValue);
        let r = run("token.transfer");
        assert!(r.sinks.is_empty());
        let r = run("token.mint");
        assert!(r.sinks.is_empty());
        let r = run("token.mint(to, 1);");
        assert_eq!(r.sinks.len(), 1);
        let r = run("_mint");
        assert!(r.sinks.is_empty());
        let r = run("_mint(to, 1);");
        assert_eq!(r.sinks.len(), 1);

        let r = run("to.call(x);");
        assert_eq!(r.sinks[0].args.len(), 1);
        assert_eq!(r.sinks[0].args[0].account, "to");
        let r = run("token.call(x);");
        assert!(r.sinks[0].args.is_empty());

        let r = run("balances[msg.sender]\n.amount = 1;");
        assert_eq!(r.writes.len(), 1);
        let (w, ms) = inspect_state_access(&tokenize("balances."), 0);
        assert!(!w);
        assert!(!ms);
        let (w, ms) = inspect_state_access(&tokenize("balances[msg.sender].x += 1"), 0);
        assert!(w);
        assert!(ms);
    }

    #[test]
    fn condition_formatting_and_identifier_words() {
        let states = set(&["owner"]);
        assert_eq!(format_cond(&tokenize("msg"), &states), "msg");
        assert_eq!(
            format_cond(&tokenize("msg.sender == owner"), &states),
            "msg_sender == self.owner"
        );
        assert_eq!(
            format_cond(&tokenize("_msgSender() == owner"), &states),
            "msg_sender == self.owner"
        );
        assert_eq!(format_cond(&tokenize("_msgSender"), &states), "msg_sender");
        assert_eq!(
            format_cond(&tokenize("_msgSender("), &states),
            "msg_sender ("
        );
        assert_eq!(
            format_cond(&tokenize("_msgSender()"), &states),
            "msg_sender"
        );
        assert_eq!(
            format_cond(&tokenize("a._msgSender"), &states),
            "a . msg_sender"
        );

        assert!(is_ident_word("abc"));
        assert!(is_ident_word("_a1"));
        assert!(!is_ident_word(""));
        assert!(!is_ident_word("1a"));
        assert!(!is_ident_word("{"));
    }

    #[test]
    fn inherited_internal_helpers_propagate_transitively_but_public_ones_do_not() {
        let src = r#"
contract Base {
    address public owner;
    function _deep() internal view {
        if (msg.sender != owner) revert();
    }
    function _mid() internal view {
        _deep();
    }
    function pubCheck() public view {
        if (msg.sender != owner) revert();
    }
}
contract Child is Base {
    uint256 public x;
    function a() external {
        _mid();
        x = 1;
    }
    function b() external {
        pubCheck();
        x = 2;
    }
}
"#;
        let p = parse_files(&[("src/C.sol".into(), src.into())], None);
        let map = crate::map::build(&p);
        let a = map
            .instructions
            .iter()
            .find(|i| i.name.ends_with("a") || i.name == "a")
            .unwrap();
        assert!(
            a.accounts
                .iter()
                .any(|acc| acc.name == "msg_sender" && acc.signer),
            "{:?}",
            a.accounts
        );
        let b = map
            .instructions
            .iter()
            .find(|i| i.name.ends_with("b") || i.name == "b")
            .unwrap();
        assert!(
            !b.accounts.iter().any(|acc| acc.name == "msg_sender"),
            "{:?}",
            b.accounts
        );
    }

    #[test]
    fn residual_foundry_parser_mutants_are_killed_by_edge_inputs() {
        assert_eq!(
            texts("/* a * b */ contract C { uint256 x; }"),
            vec!["contract", "C", "{", "uint256", "x", ";", "}"]
        );
        assert_eq!(
            texts("/* a / b */ contract C { uint256 x; }"),
            vec!["contract", "C", "{", "uint256", "x", ";", "}"]
        );

        let (cs, _) = contracts("contract C is B(1, Owner) Base { uint256 x; }");
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].bases, vec!["B", "Base"]);

        let (cs, _) =
            contracts("contract A { struct S { uint256 h; } function g() external {} uint256 z; }");
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].functions.len(), 1);
        assert_eq!(cs[0].functions[0].name, "g");
        assert_eq!(names(&cs[0].state_vars), vec!["z"]);

        let (cs, _) =
            contracts("contract A { struct S { uint256 h; } modifier m() { _; } uint256 z; }");
        assert_eq!(cs[0].modifiers.len(), 1);
        let (cs, _) = contracts("contract A { enum E { X } function g() external {} }");
        assert_eq!(cs[0].functions.len(), 1);
        let (cs, _) = contracts("contract A { struct S; function g() external {} }");
        assert_eq!(cs[0].functions.len(), 1);

        for src in [
            "contract A { function g() external override }",
            "contract A { function g() external returns }",
            "contract A { function g() external onlyRole }",
            "contract A { function g() external onlyRole( }",
            "contract A { function g() external override( }",
            "contract A { modifier m }",
            "contract A { struct S }",
        ] {
            let (cs, u) = contracts(src);
            assert_eq!(cs.len(), 1, "{src}");
            assert!(u.is_empty(), "{src}");
        }
    }

    #[test]
    fn residual_foundry_body_analysis_mutants_are_killed_by_edge_inputs() {
        let states = set(&["owner", "balances"]);
        let params = set(&["to", "target"]);
        let run = |src: &str| analyze_body("t.sol", &tokenize(src), &states, &params);

        let r = run("delete balances;");
        assert_eq!(r.writes.len(), 1);
        assert_eq!(r.writes[0].field, "balances");
        let r = run("delete\nbalances;");
        assert_eq!(r.writes.len(), 1);
        assert_eq!(r.writes[0].field, "balances");
        assert_eq!(r.writes[0].span.start, 1);
        assert_eq!(r.writes[0].span.end, 2);

        assert!(branch_reverts(&tokenize("{ revert(); }"), 0));
        assert!(branch_reverts(&tokenize("revert();"), 0));
        assert!(!branch_reverts(&tokenize("{ x; }"), 0));

        let r = run("to.call");
        assert_eq!(r.sinks.len(), 1);
        assert_eq!(r.sinks[0].kind, SinkKind::Invoke);
        assert!(has_call_value(&tokenize("{value: 1}"), 0));
        assert!(!has_call_value(&tokenize("{gas: 1}"), 0));
        assert!(!has_call_value(&tokenize("{}"), 0));

        let r = run("(to).transfer(1);");
        assert_eq!(r.sinks.len(), 1);
        assert_eq!(r.sinks[0].kind, SinkKind::Erc20Transfer);
        let r = run("payable(to).transfer(1);");
        assert_eq!(r.sinks.len(), 1);
        assert_eq!(r.sinks[0].kind, SinkKind::CallValue);

        assert_eq!(format_cond(&tokenize("msg"), &states), "msg");
        assert_eq!(format_cond(&tokenize("msg."), &states), "msg .");
        assert_eq!(format_cond(&tokenize("msg.sender"), &states), "msg_sender");

        let r = run("require(owner);");
        assert_eq!(r.guards.len(), 1);
        assert!(r.reads.is_empty(), "{:?}", r.reads);
        let r = run("require(balances == 1);");
        assert!(r.reads.is_empty(), "{:?}", r.reads);
    }

    #[test]
    fn r11_foundry_precision_fixes() {
        // Fix 13: _msgSender(), 2-hop modifier -> _check*(), cross-file inherited modifier, modifier arg _msgSender()
        let base_src = r#"
abstract contract Ownable {
    address private _owner;
    modifier onlyOwner() {
        _checkOwner();
        _;
    }
    function _checkOwner() internal view virtual {
        if (_owner != _msgSender()) revert();
    }
    modifier onlyOperator(address owner, address caller) {
        if (caller != owner) revert();
        _;
    }
}
"#;
        let child_src = r#"
contract Child is Ownable {
    uint256 public x;
    function setX(uint256 v, address payable to) external onlyOwner {
        x = v;
        to.transfer(1);
    }
    function deposit(address controller, address payable to) external onlyOperator(controller, _msgSender()) {
        x = 2;
        to.transfer(1);
    }
}
"#;
        let prog = parse_files(
            &[
                ("src/Ownable.sol".into(), base_src.into()),
                ("src/Child.sol".into(), child_src.into()),
            ],
            None,
        );
        let map = crate::map::build(&prog);
        let set_x = map
            .instructions
            .iter()
            .find(|i| i.name == "Child::setX")
            .unwrap();
        assert!(
            set_x.no_signer.is_none(),
            "2-hop inherited onlyOwner must authorize caller"
        );
        let self_a = set_x.accounts.iter().find(|a| a.name == "self").unwrap();
        assert!(
            self_a.bound_to.iter().any(|b| b.account == "msg_sender"),
            "self must be bound to msg_sender: {:?}",
            self_a.bound_to
        );
        let dep = map
            .instructions
            .iter()
            .find(|i| i.name == "Child::deposit")
            .unwrap();
        assert!(
            dep.no_signer.is_some(),
            "passing _msgSender() into a modifier that does not compare msg.sender must NOT invent auth"
        );

        // Fix 14 (local storage & value aliases), Fix 15 (.revertWith), Fix 16 (super.<fn>), Fix 17 (&& compound guard + duplicate contract names)
        let permit_src = r#"
contract Permit {
    mapping(address => mapping(address => uint256)) public allowance;
    address public deployer;
    uint256 public exclusiveDeployDeadline;

    function transferFrom(address from, address token, uint256 amount, address to) external {
        uint256 storage allowed = allowance[from][msg.sender];
        if (allowed < amount) NotAuthorized.selector.revertWith();
        allowed -= amount;
        IERC20(token).transferFrom(from, to, amount);
    }

    function checkAlias(address target, uint256 limit) external {
        address req = target;
        if (req == address(0)) InvalidTarget.selector.revertWith();
        deployer = target;
    }

    function deploy(address payable to) external {
        if (msg.sender != deployer && block.timestamp <= exclusiveDeployDeadline) revert();
        to.transfer(1);
    }
}
"#;
        let p2 = parse_files(&[("src/Permit.sol".into(), permit_src.into())], None);
        let m2 = crate::map::build(&p2);
        let tf = m2
            .instructions
            .iter()
            .find(|i| i.name == "transferFrom")
            .unwrap();
        assert!(
            tf.no_signer.is_none(),
            "storage alias + .revertWith() must authorize caller"
        );
        let ca = m2
            .instructions
            .iter()
            .find(|i| i.name == "checkAlias")
            .unwrap();
        assert!(
            !ca.unbound_accounts.contains(&"target".to_string()),
            "local value alias must bind target: {:?}",
            ca.unbound_accounts
        );
        let dep_ep = p2.entry_points.iter().find(|e| e.name == "deploy").unwrap();
        let self_ep = dep_ep.accounts.iter().find(|a| a.name == "self").unwrap();
        assert!(
            !self_ep
                .constraints
                .iter()
                .any(|c| matches!(c, Constraint::Constraint { expr } if expr.contains("deployer"))),
            "if (a && b) revert() enforces neither side alone so deployer must NOT be bound"
        );
        assert!(
            !self_ep.constraints.iter().any(|c| matches!(c, Constraint::Constraint { expr } if expr.contains("exclusiveDeployDeadline"))),
            "&& sibling clause must NOT bind exclusiveDeployDeadline: {:?}",
            self_ep.constraints
        );

        // Fix 16: super.transferFrom
        let super_src = r#"
contract BaseERC20 {
    mapping(address => mapping(address => uint256)) public allowance;
    function transferFrom(address src, address dst, uint256 wad) public virtual {
        allowance[src][msg.sender] -= wad;
    }
}
contract SubERC20 is BaseERC20 {
    function transferFrom(address src, address dst, uint256 wad) public override {
        super.transferFrom(src, dst, wad);
        IERC20(dst).transfer(src, wad);
    }
}
"#;
        let ps = parse_files(&[("src/Token.sol".into(), super_src.into())], None);
        let ms = crate::map::build(&ps);
        let sub_tf = ms
            .instructions
            .iter()
            .find(|i| i.name == "SubERC20::transferFrom")
            .unwrap();
        assert!(
            sub_tf.no_signer.is_none(),
            "super.transferFrom must propagate signer check"
        );

        // Fix 17b: duplicate contract names qualified by file path
        let dup_a =
            "contract ERC20 { uint256 public total; function mint() external { total += 1; } }";
        let dup_b =
            "contract ERC20 { uint256 public total; function mint() external { total += 1; } }";
        let pd = parse_files(
            &[
                ("src/ERC20.sol".into(), dup_a.into()),
                ("test/MockERC20.sol".into(), dup_b.into()),
            ],
            None,
        );
        let st_names: Vec<&str> = pd.state_types.iter().map(|s| s.name.as_str()).collect();
        assert!(st_names.contains(&"src/ERC20::ERC20"), "{st_names:?}");
        assert!(st_names.contains(&"test/MockERC20::ERC20"), "{st_names:?}");
    }

    #[test]
    fn foundry_r11_helper_mutants() {
        let toks = tokenize("foo(a; b[1]; {c;}); bar();");
        assert_eq!(find_stmt_end(&toks, 0), 14);
        let no_semi = tokenize("a + b");
        assert_eq!(find_stmt_end(&no_semi, 0), no_semi.len());

        assert!(branch_reverts(&tokenize("Err.revertWith();"), 0));
        assert!(branch_reverts(&tokenize("{ Err.revertWith(); }"), 0));
        assert!(branch_reverts(&tokenize("revert Custom();"), 0));
        assert!(!branch_reverts(&tokenize("x = 1;"), 0));
        assert!(!branch_reverts(&tokenize(""), 0));

        let aliases: BTreeSet<String> = ["caller".to_string()].into_iter().collect();
        assert!(is_plain_sender_copy(&tokenize("msg.sender"), &aliases));
        assert!(is_plain_sender_copy(&tokenize("(msg.sender)"), &aliases));
        assert!(is_plain_sender_copy(&tokenize("_msgSender()"), &aliases));
        assert!(is_plain_sender_copy(&tokenize("caller"), &aliases));
        assert!(!is_plain_sender_copy(
            &tokenize("hits[msg.sender]"),
            &aliases
        ));
        assert!(!is_plain_sender_copy(&tokenize("other"), &aliases));
        assert!(!is_plain_sender_copy(&tokenize("a + b"), &aliases));
        assert!(!is_plain_sender_copy(
            &tokenize("msg.sender.balance"),
            &aliases
        ));
        assert!(!is_plain_sender_copy(
            &tokenize("_msgSender().balance"),
            &aliases
        ));

        assert!(is_sender_expr(&tokenize("msg.sender"), &aliases));
        assert!(is_sender_expr(&tokenize("_msgSender()"), &aliases));
        assert!(is_sender_expr(&tokenize("_msgSender"), &aliases));
        assert!(is_sender_expr(&tokenize("caller"), &aliases));
        assert!(!is_sender_expr(&tokenize("other"), &aliases));

        let params: BTreeSet<String> = ["to".to_string()].into_iter().collect();
        let mut p_aliases: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        p_aliases.insert("dest".into(), ["to".to_string()].into_iter().collect());
        assert_eq!(
            plain_param_copy(&tokenize("to"), &params, &p_aliases),
            Some(["to".to_string()].into_iter().collect())
        );
        assert_eq!(
            plain_param_copy(&tokenize("(dest)"), &params, &p_aliases),
            Some(["to".to_string()].into_iter().collect())
        );
        assert!(plain_param_copy(&tokenize("to.code.length + 1"), &params, &p_aliases).is_none());
        assert!(plain_param_copy(&tokenize("other"), &params, &p_aliases).is_none());

        let states: BTreeSet<String> = ["owner".to_string(), "allow".to_string()]
            .into_iter()
            .collect();
        assert_eq!(
            direct_sender_state_field(&tokenize("caller == owner"), &states, &aliases),
            Some("owner".to_string())
        );
        assert_eq!(
            direct_sender_state_field(&tokenize("owner == caller"), &states, &aliases),
            Some("owner".to_string())
        );
        assert_eq!(
            direct_sender_state_field(&tokenize("allow[caller]"), &states, &aliases),
            Some("allow".to_string())
        );
        assert_eq!(
            direct_sender_state_field(&tokenize("caller != owner"), &states, &aliases),
            None
        );

        let mut counts = BTreeMap::new();
        counts.insert("ERC20".to_string(), 2usize);
        counts.insert("Vault".to_string(), 1usize);
        let c1 = ParsedContract {
            file: "src/tokens/ERC20.sol".into(),
            name: "ERC20".into(),
            bases: vec![],
            kind: "contract".into(),
            span: Span::new("src/tokens/ERC20.sol", 1, 1),
            state_vars: vec![],
            modifiers: vec![],
            functions: vec![],
        };
        let c2 = ParsedContract {
            file: "src/Vault.sol".into(),
            name: "Vault".into(),
            bases: vec![],
            kind: "contract".into(),
            span: Span::new("src/Vault.sol", 1, 1),
            state_vars: vec![],
            modifiers: vec![],
            functions: vec![],
        };
        assert_eq!(
            qualified_contract_name(&c1, &counts),
            "src/tokens/ERC20::ERC20"
        );
        assert_eq!(qualified_contract_name(&c2, &counts), "Vault");
    }

    #[test]
    fn pr39_mutant_coverage() {
        let empty_prog = parse_files(&[], None);
        assert!(empty_prog.entry_points.is_empty());
        assert!(empty_prog.unknowns.is_empty());

        let tok = |s: &str| tokenize(s);
        let txt = |ts: &[Tok]| {
            ts.iter()
                .map(|t| t.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };

        assert_eq!(txt(strip_outer_parens(&tok("(a)"))), "a");
        assert_eq!(txt(strip_outer_parens(&tok("((a))"))), "a");
        assert_eq!(
            txt(strip_outer_parens(&tok("(a) && (b)"))),
            "( a ) && ( b )"
        );
        assert_eq!(txt(strip_outer_parens(&tok("a"))), "a");
        assert_eq!(txt(strip_outer_parens(&tok("()"))), "");

        let t_op1 = tok("(a && b) || c");
        assert_eq!(split_top_level_op(&t_op1, "&&").len(), 1);
        let t_op2 = tok("a[b || c] || d");
        assert_eq!(split_top_level_op(&t_op2, "||").len(), 2);
        let t_op3 = tok("((a) && b) && c");
        assert_eq!(split_top_level_op(&t_op3, "&&").len(), 2);

        assert_eq!(
            find_top_level_cmp(&tok("(a == b) != c")).map(|(_, op)| op),
            Some("==")
        );
        assert_eq!(
            find_top_level_cmp(&tok("(a != b) == c")).map(|(_, op)| op),
            Some("!=")
        );
        assert_eq!(
            find_top_level_cmp(&tok("a < b")).map(|(_, op)| op),
            Some(">=")
        );
        assert_eq!(
            find_top_level_cmp(&tok("a <= b")).map(|(_, op)| op),
            Some(">")
        );
        assert_eq!(
            find_top_level_cmp(&tok("a > b")).map(|(_, op)| op),
            Some("<=")
        );
        assert_eq!(
            find_top_level_cmp(&tok("a >= b")).map(|(_, op)| op),
            Some("<")
        );
        assert_eq!(find_top_level_cmp(&tok("(a < b)")), None);
        assert_eq!(find_top_level_cmp(&tok("(a <= b)")), None);
        assert_eq!(find_top_level_cmp(&tok("(a > b)")), None);
        assert_eq!(find_top_level_cmp(&tok("(a >= b)")), None);
        assert_eq!(find_top_level_cmp(&tok("(a == b)")), None);
        assert_eq!(find_top_level_cmp(&tok("(a != b)")), None);

        let empty_sender = BTreeSet::new();
        let empty_param_aliases: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        assert!(is_sender_expr(&tok("msg.sender"), &empty_sender));
        assert!(is_sender_expr(&tok("(msg.sender)"), &empty_sender));
        assert!(is_sender_expr(&tok("_msgSender()"), &empty_sender));
        assert!(is_sender_expr(&tok("_msgSender"), &empty_sender));
        assert!(!is_sender_expr(&tok("msg.value"), &empty_sender));
        assert!(!is_sender_expr(&tok("other.sender"), &empty_sender));
        assert!(!is_sender_expr(&tok("msg,sender"), &empty_sender));
        assert!(!is_sender_expr(&tok("_msgSender(x)"), &empty_sender));
        assert!(!is_sender_expr(&tok("foo()"), &empty_sender));
        assert!(!is_sender_expr(&tok("owner"), &empty_sender));
        assert!(!is_sender_expr(&tok("a b c"), &empty_sender));

        let mut states = BTreeSet::new();
        states.insert("owner".to_string());
        states.insert("balances".to_string());
        assert_eq!(
            direct_sender_state_field(&tok("msg.sender == owner"), &states, &empty_sender)
                .as_deref(),
            Some("owner")
        );
        assert_eq!(
            direct_sender_state_field(&tok("owner == msg.sender"), &states, &empty_sender)
                .as_deref(),
            Some("owner")
        );
        assert_eq!(
            direct_sender_state_field(
                &tok("x && balances[msg.sender] > 0"),
                &states,
                &empty_sender
            )
            .as_deref(),
            Some("balances")
        );
        assert_eq!(
            direct_sender_state_field(&tok("owner"), &states, &empty_sender),
            None
        );

        let params = BTreeSet::new();
        let sp = Span::new("C.sol", 1, 1);

        let mut r1 = BodyAnalysis::default();
        record_negated_guard_expr(
            &tok("!(msg.sender == owner)"),
            sp.clone(),
            &states,
            &params,
            &empty_param_aliases,
            &empty_sender,
            &mut r1,
        );
        assert!(r1.caller_authorized);
        assert!(r1.caller_auth_fields.contains("owner"));

        let mut r2 = BodyAnalysis::default();
        record_negated_guard_expr(
            &tok("!"),
            sp.clone(),
            &states,
            &params,
            &empty_param_aliases,
            &empty_sender,
            &mut r2,
        );
        assert!(!r2.caller_authorized);

        let mut r3 = BodyAnalysis::default();
        record_negated_guard_expr(
            &tok("!(a) && b"),
            sp.clone(),
            &states,
            &params,
            &empty_param_aliases,
            &empty_sender,
            &mut r3,
        );
        assert!(!r3.caller_authorized);

        let mut r4 = BodyAnalysis::default();
        record_negated_guard_expr(
            &tok("!isOwner"),
            sp.clone(),
            &states,
            &params,
            &empty_param_aliases,
            &empty_sender,
            &mut r4,
        );
        assert_eq!(r4.guards.len(), 1);
        assert_eq!(r4.guards[0].detail, "isOwner");

        let mut r5 = BodyAnalysis::default();
        record_guard_expr(
            &tok("msg.sender == owner && amount > 0"),
            sp.clone(),
            &states,
            &params,
            &empty_param_aliases,
            &empty_sender,
            &mut r5,
        );
        assert!(r5.caller_authorized);
        assert_eq!(r5.guards.len(), 2);

        let mut r6 = BodyAnalysis::default();
        record_guard_expr(
            &tok("msg.sender == owner || isOpen"),
            sp,
            &states,
            &params,
            &empty_param_aliases,
            &empty_sender,
            &mut r6,
        );
        assert!(!r6.caller_authorized);
        assert!(r6.caller_auth_fields.is_empty());

        let dup_ext =
            "contract C { function f(address to) external { bank.pay(to); bank.pay(to); } }";
        let prog = parse_files(&[("C.sol".into(), dup_ext.into())], None);
        let ext_u: Vec<_> = prog.entry_points[0]
            .unknowns
            .iter()
            .filter(|u| u.reason.contains("bank.pay"))
            .collect();
        assert_eq!(ext_u.len(), 1, "{ext_u:?}");
    }

    #[test]
    fn r11_analyze_body_alias_super_and_storage_pointer_mutants() {
        let states = set(&["owner", "balances"]);
        let params = set(&["to", "target"]);
        let run = |src: &str| analyze_body("t.sol", &tokenize(src), &states, &params);
        let written =
            |r: &BodyAnalysis| r.writes.iter().map(|w| w.field.clone()).collect::<Vec<_>>();

        let r = run("obj.alias = to; require(alias == 1);");
        assert!(
            r.checked_params.is_empty(),
            "member assignment obj.alias = to must not create a param alias: {:?}",
            r.checked_params
        );
        let r = run("obj.s = msg.sender; require(s == owner);");
        assert!(
            !r.caller_authorized,
            "member assignment obj.s = msg.sender must not create a sender alias: {:?}",
            r.guards
        );

        let r = run("a; b; alias = to; require(alias == 1);");
        assert!(
            r.checked_params.contains("to"),
            "alias = to after earlier statements must still alias the param: {:?}",
            r.checked_params
        );
        let r = run("a; b; c; alias = to; require(alias == 1);");
        assert!(r.checked_params.contains("to"), "{:?}", r.checked_params);

        let r = run("alias = to; require(alias == 1);");
        assert!(r.checked_params.contains("to"), "{:?}", r.checked_params);
        let r = run("tmp = owner;");
        assert_eq!(
            r.reads.iter().map(|w| w.field.clone()).collect::<Vec<_>>(),
            vec!["owner".to_string()]
        );
        let r = run("uint256 tmp = owner; tmp += 1;");
        assert!(
            written(&r).is_empty(),
            "a plain value local is not a storage pointer: {:?}",
            written(&r)
        );

        let r = run("obj.foo();");
        assert!(
            r.called_super.is_empty(),
            "obj.foo() is not a super call: {:?}",
            r.called_super
        );
        let r = run("super");
        assert!(r.called_super.is_empty());
        let r = run("super.step2");
        assert!(r.called_super.is_empty());
        let r = run("a; super.step2(");
        assert!(
            r.called_super.contains("step2"),
            "super.step2( after a statement is a super call: {:?}",
            r.called_super
        );
        let r = run("(super.step2());");
        assert!(
            r.called_super.contains("step2"),
            "parenthesized super.step2() is a super call: {:?}",
            r.called_super
        );

        let r = run("uint256 storage p = balances; obj.p += 1;");
        assert!(
            written(&r).is_empty(),
            "member obj.p is not the local storage pointer p: {:?}",
            written(&r)
        );
        let r = run("uint256 storage p = balances; p += 1;");
        assert_eq!(written(&r), vec!["balances".to_string()]);
        let r = run("uint256 storage p = balances; p = 1;");
        assert!(
            written(&r).is_empty(),
            "rebinding the pointer p = 1 is not a write through p: {:?}",
            written(&r)
        );
        let r = run("uint256 storage p = balances; x = p;");
        assert!(written(&r).is_empty(), "{:?}", written(&r));
        let r = run("uint256 storage p = balances; p");
        assert!(written(&r).is_empty(), "{:?}", written(&r));
        assert_eq!(
            r.reads.iter().map(|w| w.field.clone()).collect::<Vec<_>>(),
            vec!["balances".to_string()]
        );
    }

    #[test]
    fn pr41_unquote_and_parse_imports_edge_cases() {
        assert_eq!(unquote_sol_string("\"a\\b.sol\""), Some("a/b.sol".into()));
        assert_eq!(unquote_sol_string("'a.sol'"), Some("a.sol".into()));
        assert_eq!(unquote_sol_string("\"a.sol'"), None);
        assert_eq!(unquote_sol_string("'a.sol\""), None);
        assert_eq!(unquote_sol_string("a.sol"), None);
        assert_eq!(unquote_sol_string("\""), None);

        let src = r#"
pragma solidity ^0.8.20;
import "plain.sol";
import "ns1.sol" as NS1;
import * as NS2 from "ns2.sol";
import {Alpha, Beta as B2, Gamma} from "syms.sol";
import {OnlyAlias as OA} from "oa.sol";
import {Bad} "missing_from.sol";
import
"#;
        let imps = parse_imports(&tokenize(src));
        assert_eq!(imps.len(), 5, "got: {imps:?}");
        assert_eq!(imps[0].path, "plain.sol");
        assert!(matches!(imps[0].kind, SolImportKind::All));
        assert_eq!(imps[1].path, "ns1.sol");
        assert!(matches!(&imps[1].kind, SolImportKind::Namespace(n) if n == "NS1"));
        assert_eq!(imps[2].path, "ns2.sol");
        assert!(matches!(&imps[2].kind, SolImportKind::Namespace(n) if n == "NS2"));
        assert_eq!(imps[3].path, "syms.sol");
        match &imps[3].kind {
            SolImportKind::Symbols(s) => {
                assert_eq!(
                    s,
                    &vec![
                        ("Alpha".into(), "Alpha".into()),
                        ("Beta".into(), "B2".into()),
                        ("Gamma".into(), "Gamma".into()),
                    ]
                );
            }
            other => panic!("expected Symbols, got {other:?}"),
        }
        assert_eq!(imps[4].path, "oa.sol");
    }

    #[test]
    fn pr41_resolve_sol_import_path_context_and_longest_prefix() {
        let mut known = BTreeSet::new();
        known.insert("lib/general/access/Ownable.sol".to_string());
        known.insert("lib/general/Ownable.sol".to_string());
        known.insert("lib/specific/Ownable.sol".to_string());
        known.insert("lib/ctx/Ownable.sol".to_string());

        // Test longest prefix wins regardless of remapping order
        let remaps_short_first = vec![
            (None, "@oz/".into(), "lib/general/".into()),
            (None, "@oz/access/".into(), "lib/specific/".into()),
        ];
        assert_eq!(
            resolve_sol_import_path(
                "src/V.sol",
                "@oz/access/Ownable.sol",
                &remaps_short_first,
                &known
            ),
            Some("lib/specific/Ownable.sol".into())
        );
        let remaps_long_first = vec![
            (None, "@oz/access/".into(), "lib/specific/".into()),
            (None, "@oz/".into(), "lib/general/".into()),
        ];
        assert_eq!(
            resolve_sol_import_path(
                "src/V.sol",
                "@oz/access/Ownable.sol",
                &remaps_long_first,
                &known
            ),
            Some("lib/specific/Ownable.sol".into())
        );

        // Context remapping only applies when from_file starts with ctx
        let remaps_ctx = vec![
            (Some("src/app/".into()), "@oz/".into(), "lib/ctx/".into()),
            (None, "@oz/".into(), "lib/general/".into()),
        ];
        assert_eq!(
            resolve_sol_import_path("src/app/V.sol", "@oz/Ownable.sol", &remaps_ctx, &known),
            Some("lib/ctx/Ownable.sol".into())
        );
        assert_eq!(
            resolve_sol_import_path("src/other/V.sol", "@oz/Ownable.sol", &remaps_ctx, &known),
            Some("lib/general/Ownable.sol".into())
        );
    }

    #[test]
    fn pr41_namespace_transitive_self_and_dotted_base_parsing() {
        // Namespace import resolving cleanly + transitive symbol re-export + cyclic imports + dotted base
        let files = vec![
            (
                "src/C.sol".into(),
                r#"
pragma solidity ^0.8.20;
import "./B.sol";
contract Base {
    address public owner;
    modifier onlyOwner() { require(msg.sender == owner); _; }
}
"#
                .into(),
            ),
            (
                "src/B.sol".into(),
                r#"
pragma solidity ^0.8.20;
import {Base as ReBase} from "./C.sol";
import "./A.sol";
"#
                .into(),
            ),
            (
                "src/A.sol".into(),
                r#"
pragma solidity ^0.8.20;
import * as NS from "./B.sol";
contract Vault is NS.ReBase {
    function drain(address payable to) external onlyOwner {
        to.transfer(address(this).balance);
    }
}
contract SelfRef is SelfRef {
    function ping() external {}
}
"#
                .into(),
            ),
        ];
        let prog = parse_files(&files, None);
        let vault_ep = prog
            .entry_points
            .iter()
            .find(|e| e.name == "Vault::drain")
            .unwrap();
        assert!(
            vault_ep.guards.iter().any(|g| g.detail.contains("owner")),
            "expected inherited owner guard via NS.ReBase -> B.sol -> C.sol, got: {:?}",
            vault_ep.guards
        );
        assert!(
            prog.unknowns.iter().any(|u| u.reason.contains("SelfRef")),
            "self-inheriting contract must not resolve to itself: {:?}",
            prog.unknowns
        );

        // Multi-segment dotted base & trailing dot at EOF in parse_contracts
        let (cs, _) = parse_contracts(
            "src/T.sol",
            &tokenize("contract X is A.B.C { function f() external {} } contract Y is Z."),
        );
        assert_eq!(cs[0].bases, vec!["A.B.C".to_string()]);
    }

    #[test]
    fn unit_foundry_mutant_kills_imports_resolve_base_and_dotted_eof() {
        // Kills parse_imports line 322 (+ -> -, < -> <=, + -> *): truncated `from;` with no path token
        let truncated = parse_imports(&tokenize("import { A } from;"));
        assert!(truncated.is_empty());

        // Kills parse_imports line 331 (j + 2 < close -> j * 2 < close): second symbol aliased at j = 3
        let multi_alias = parse_imports(&tokenize("import { A, B as C } from \"./X.sol\";"));
        assert_eq!(multi_alias.len(), 1);
        match &multi_alias[0].kind {
            SolImportKind::Symbols(syms) => assert_eq!(
                syms,
                &vec![
                    ("A".to_string(), "A".to_string()),
                    ("B".to_string(), "C".to_string()),
                ]
            ),
            _ => panic!("expected Symbols import"),
        }

        // Kills resolve_base line 635 (*idx != caller_idx && c.name == base -> ||): 3 contracts, global fallback
        let (cs_a, _) = parse_contracts(
            "src/A.sol",
            &tokenize("contract Caller is Base { function f() external {} }"),
        );
        let (cs_b, _) = parse_contracts("src/B.sol", &tokenize("contract Base { address owner; }"));
        let (cs_c, _) =
            parse_contracts("src/C.sol", &tokenize("contract Unrelated { uint256 x; }"));
        let all_cs = vec![cs_a[0].clone(), cs_b[0].clone(), cs_c[0].clone()];
        let empty_imps: BTreeMap<String, Vec<SolImport>> = BTreeMap::new();
        let known: BTreeSet<String> = ["src/A.sol", "src/B.sol", "src/C.sol"]
            .into_iter()
            .map(String::from)
            .collect();
        assert!(matches!(
            resolve_base(0, "Base", &all_cs, &empty_imps, &[], &known),
            BaseResolution::One(1)
        ));

        // Kills parse_contracts line 1184 (tokens[i + 1] -> tokens[i - 1]): trailing dot before `{`
        let (cs_dot, _) = parse_contracts("src/D.sol", &tokenize("contract Y is Z. {}"));
        assert_eq!(cs_dot[0].bases, vec!["Z".to_string()]);
    }
}
