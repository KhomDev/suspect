use std::collections::{BTreeMap, BTreeSet, VecDeque};

use super::rejection::{Demand, Needed, NodeId, Outcomes, Returns, drop_repeated, id as node_id};
use proc_macro2::Span as PmSpan;
use quote::ToTokens;
use syn::spanned::Spanned;
use syn::visit::Visit;
use syn::{Expr, Item, Pat, Type};

use crate::ir::*;
use crate::span::Span;

const MAX_CALLEES: usize = 64;
const MAX_WRAPPER_HOPS: usize = 4;
const MAX_CALLEE_DEPTH: usize = 5;
const MAX_DETAIL: usize = 140;

pub fn parse_files(
    files: &[(String, String)],
    framework: Framework,
    anchor_version: Option<String>,
) -> Program {
    let (files, too_deep): (Vec<_>, Vec<_>) = files
        .iter()
        .cloned()
        .partition(|(_, src)| !crate::frontend::parse::nesting_too_deep(src));

    let owned = files.clone();
    let mut program = crate::frontend::parse::on_big_stack(move || {
        parse_on_this_stack(&owned, framework, anchor_version)
    })
    .unwrap_or_else(|| {
        crate::frontend::parse::aborted_program(
            framework,
            &files,
            "parse aborted: the parse thread could not be started; no entry point was examined",
        )
    });
    program.sources = files.clone();
    for (path, _) in &too_deep {
        program.unknowns.push(Unknown::at(
            format!(
                "{path}: nesting exceeds {} levels; not parsed (reported, never guessed)",
                crate::frontend::parse::MAX_NESTING
            ),
            Span::new(path, 1, 1),
        ));
    }
    program
}

fn parse_on_this_stack(
    files: &[(String, String)],
    framework: Framework,
    anchor_version: Option<String>,
) -> Program {
    let mut model = Model::default();
    for (path, src) in files {
        match syn::parse_file(src) {
            Ok(ast) => {
                model.files.push(path.clone());
                // Two passes: `impl Pack for X` may sit in another file than
                // the struct it describes.
                collect_impl_traits(&ast.items, &mut model);
            }
            Err(e) => model.unknowns.push(Unknown::at(
                format!("{path}: parse error: {e}"),
                Span::new(path, 1, 1),
            )),
        }
    }
    for (path, src) in files {
        if let Ok(ast) = syn::parse_file(src) {
            let mut module = module_prefix(path);
            collect_items(path, &ast.items, &mut module, &mut model);
        }
    }
    model.files.sort();
    model.files.dedup();

    let mut program = Program::empty(framework);
    program.anchor_version = anchor_version;
    program.files = model.files.clone();
    program.sources = files.to_vec();
    program.loc = files.iter().map(|(_, src)| src.lines().count()).sum();
    program.unknowns = model.unknowns.clone();
    program.state_types = model.states.values().cloned().collect();

    let entry_indices = entry_point_fns(&model);
    if entry_indices.is_empty() {
        program.unknowns.push(Unknown::new(
            "no `entrypoint!`/`program_entrypoint!` macro and no \
             `process_instruction(program_id, accounts, data)` function was found; \
             this crate looks like a library (instruction/state types), so it has \
             no entry point to examine",
        ));
        return program;
    }

    let mut seen: BTreeSet<String> = BTreeSet::new();
    for idx in entry_indices {
        for ep in instructions_for(&model, idx) {
            // Two entry wrappers may reach the same dispatcher; keep one copy.
            let key = format!("{}@{}", ep.name, ep.span.display());
            if !seen.insert(key) {
                continue;
            }
            program.entry_points.push(ep);
        }
    }
    program.entry_points.sort_by(|a, b| {
        (&a.span.file, a.span.start, &a.name).cmp(&(&b.span.file, b.span.start, &b.name))
    });
    program
}

// ---------------------------------------------------------------------------
// Crate model
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Model {
    fns: Vec<FnDef>,
    states: BTreeMap<String, StateType>,
    impl_traits: BTreeMap<String, BTreeSet<String>>,
    entry_macros: Vec<String>,
    imports: Vec<Import>,
    files: Vec<String>,
    unknowns: Vec<Unknown>,
}

struct Import {
    file: String,
    module: Vec<String>,
    name: Option<String>,
}

fn collect_imports(file: &str, tree: &syn::UseTree, at: &mut Vec<String>, out: &mut Vec<Import>) {
    let mut import = |module: &[String], name: Option<String>| {
        out.push(Import {
            file: file.to_string(),
            module: module
                .iter()
                .filter(|s| !matches!(s.as_str(), "crate" | "self" | "super"))
                .cloned()
                .collect(),
            name,
        });
    };
    match tree {
        syn::UseTree::Path(p) => {
            at.push(p.ident.to_string());
            collect_imports(file, &p.tree, at, out);
            at.pop();
        }
        syn::UseTree::Name(n) => import(at, Some(n.ident.to_string())),
        syn::UseTree::Rename(_) => {}
        syn::UseTree::Glob(_) => import(at, None),
        syn::UseTree::Group(g) => {
            for t in &g.items {
                collect_imports(file, t, at, out);
            }
        }
    }
}

#[derive(Clone)]
struct FnDef {
    file: String,
    module: Vec<String>,
    name: String,
    impl_ty: Option<String>,
    params: Vec<(String, String)>,
    returns: Returns,
    block: syn::Block,
    span: Span,
}

impl FnDef {
    fn qualname(&self) -> String {
        let mut parts = self.module.clone();
        if let Some(t) = &self.impl_ty {
            parts.push(t.clone());
        }
        parts.push(self.name.clone());
        parts.join("::")
    }
}

fn module_prefix(path: &str) -> Vec<String> {
    let p = path.replace('\\', "/");
    let after_src = if let Some(i) = p.find("/src/") {
        &p[i + 5..]
    } else if let Some(rest) = p.strip_prefix("src/") {
        rest
    } else {
        p.as_str()
    };
    let mut parts: Vec<String> = after_src
        .split('/')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    let Some(last) = parts.pop() else {
        return Vec::new();
    };
    let stem = last.strip_suffix(".rs").unwrap_or(&last);
    if !matches!(stem, "lib" | "main" | "mod") {
        parts.push(stem.to_string());
    }
    parts
}

fn collect_impl_traits(items: &[Item], model: &mut Model) {
    for item in items {
        match item {
            Item::Mod(m) => {
                if let Some((_, inner)) = &m.content {
                    collect_impl_traits(inner, model);
                }
            }
            Item::Impl(im) => {
                if let Some((_, trait_path, _)) = &im.trait_ {
                    let name = trait_path
                        .segments
                        .last()
                        .map(|s| s.ident.to_string())
                        .unwrap_or_default();
                    if !name.is_empty() {
                        model
                            .impl_traits
                            .entry(type_text(&im.self_ty))
                            .or_default()
                            .insert(name);
                    }
                }
            }
            _ => {}
        }
    }
}

fn collect_items(path: &str, items: &[Item], module: &mut Vec<String>, model: &mut Model) {
    for item in items {
        match item {
            Item::Mod(m) => {
                if let Some((_, inner)) = &m.content {
                    module.push(m.ident.to_string());
                    collect_items(path, inner, module, model);
                    module.pop();
                }
            }
            Item::Use(u) => {
                collect_imports(path, &u.tree, &mut Vec::new(), &mut model.imports);
            }
            Item::Fn(f) => {
                model
                    .fns
                    .push(make_fn(path, &f.sig, None, &f.block, module));
            }
            Item::Impl(im) => {
                let ty = type_text(&im.self_ty);
                for it in &im.items {
                    if let syn::ImplItem::Fn(f) = it {
                        model
                            .fns
                            .push(make_fn(path, &f.sig, Some(ty.clone()), &f.block, module));
                    }
                }
            }
            Item::Struct(s) => {
                if let Some(st) = state_struct(path, s, model) {
                    model.states.entry(st.name.clone()).or_insert(st);
                }
            }
            Item::Macro(m) => {
                let last = m
                    .mac
                    .path
                    .segments
                    .last()
                    .map(|s| s.ident.to_string())
                    .unwrap_or_default();
                if matches!(
                    last.as_str(),
                    "entrypoint"
                        | "program_entrypoint"
                        | "entrypoint_with_r2"
                        | "program_entrypoint_with_r2"
                ) {
                    if let Ok(ident) = syn::parse2::<syn::Ident>(m.mac.tokens.clone()) {
                        model.entry_macros.push(ident.to_string());
                    } else {
                        model.unknowns.push(Unknown::at(
                            format!("{path}: `{last}!(..)` argument is not a single function name"),
                            span_lines(path, m.mac.span()),
                        ));
                    }
                }
            }
            _ => {}
        }
    }
}

fn takes_raw_input(sig: &syn::Signature) -> bool {
    sig.inputs.iter().any(|a| {
        matches!(a, syn::FnArg::Typed(t) if matches!(&*t.ty, syn::Type::Ptr(p)
            if type_text(&p.elem) == "u8"))
    })
}

fn make_fn(
    path: &str,
    sig: &syn::Signature,
    impl_ty: Option<String>,
    block: &syn::Block,
    module: &[String],
) -> FnDef {
    FnDef {
        file: path.to_string(),
        module: module.to_vec(),
        name: sig.ident.to_string(),
        impl_ty,
        params: sig
            .inputs
            .iter()
            .map(|a| match a {
                syn::FnArg::Typed(t) => (pat_name(&t.pat), type_text(&t.ty)),
                syn::FnArg::Receiver(_) => ("self".to_string(), "Self".to_string()),
            })
            .collect(),
        returns: match Returns::of(sig) {
            Returns::Value if takes_raw_input(sig) => Returns::ExitCode,
            other => other,
        },
        span: span_lines(path, block.span()),
        block: block.clone(),
    }
}

fn state_struct(path: &str, s: &syn::ItemStruct, model: &Model) -> Option<StateType> {
    let name = s.ident.to_string();
    let module = module_prefix(path);
    let derives = derives(&s.attrs);
    let impl_state = model
        .impl_traits
        .get(&name)
        .map(|t| {
            t.iter()
                .any(|n| matches!(n.as_str(), "Pack" | "BorshDeserialize" | "Zone"))
        })
        .unwrap_or(false);
    let is_state = module.iter().any(|m| m == "state")
        || derives.iter().any(|d| {
            matches!(
                d.as_str(),
                "Pack" | "BorshDeserialize" | "BorshSerialize" | "Pod" | "Zeroable"
            )
        })
        || has_repr_c(&s.attrs)
        || impl_state;
    if !is_state {
        return None;
    }
    let fields: Vec<StateField> = match &s.fields {
        syn::Fields::Named(n) => n
            .named
            .iter()
            .map(|f| StateField {
                name: f.ident.as_ref().map(|i| i.to_string()).unwrap_or_default(),
                ty: type_text(&f.ty),
            })
            .collect(),
        _ => return None,
    };
    if fields.is_empty() {
        return None;
    }
    Some(StateType {
        name,
        span: span_lines(path, s.span()),
        fields,
    })
}

fn derives(attrs: &[syn::Attribute]) -> Vec<String> {
    let mut out = Vec::new();
    for a in attrs {
        if !a.path().is_ident("derive") {
            continue;
        }
        let _ = a.parse_nested_meta(|m| {
            if let Some(i) = m.path.segments.last() {
                out.push(i.ident.to_string());
            }
            Ok(())
        });
    }
    out
}

fn has_repr_c(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("repr")
            && a.to_token_stream()
                .to_string()
                .replace(' ', "")
                .contains('C')
    })
}

// ---------------------------------------------------------------------------
// Entry points and dispatch
// ---------------------------------------------------------------------------

fn entry_point_fns(model: &Model) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    for name in &model.entry_macros {
        for (i, f) in model.fns.iter().enumerate() {
            if &f.name == name && is_entry_signature(f) {
                out.push(i);
            }
        }
    }
    if out.is_empty() {
        // Some programs drop the macro (it is `#[cfg]`-gated) but keep the
        // conventional entry function.
        for (i, f) in model.fns.iter().enumerate() {
            if f.name == "process_instruction" && is_entry_signature(f) {
                out.push(i);
            }
        }
    }
    if out.is_empty() {
        // A raw C entrypoint (SPL shared-memory): `unsafe extern "C" fn
        // entrypoint(input: *mut u8) -> u64`. It is an entry point; whether its
        // body can be read is reported per entry point.
        for (i, f) in model.fns.iter().enumerate() {
            if f.name == "entrypoint" && f.params.len() <= 1 {
                out.push(i);
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn is_raw_entry(f: &FnDef) -> bool {
    (f.name == "entrypoint" && f.params.len() <= 1)
        || f.params
            .iter()
            .any(|(_, t)| t.contains('*') && t.contains("u8"))
}

fn is_entry_signature(f: &FnDef) -> bool {
    if f.params.len() < 2 {
        return false;
    }
    let tys: Vec<&str> = f.params.iter().map(|(_, t)| t.as_str()).collect();
    tys.iter().any(|t| t.contains("u8") && t.contains('['))
        && tys.iter().any(|t| {
            t.contains("AccountInfo") || t.contains("AccountView") || t.contains("accounts")
        })
}

fn instructions_for(model: &Model, entry: usize) -> Vec<EntryPoint> {
    // A raw C entrypoint deserialises the input by hand; a `match` inside it is
    // a `Result` match, not an instruction dispatch.
    if is_raw_entry(&model.fns[entry]) {
        return vec![single_instruction(model, entry)];
    }
    let (dispatch, dispatcher, chain) = follow_wrappers(model, entry);
    let Some(m) = dispatch else {
        // No `match`: the entry function is the instruction.
        return vec![single_instruction(model, entry)];
    };

    let pre_guards = pre_dispatch_guards(model, &chain);
    let mut out = Vec::new();
    for arm in &m.arms {
        let calls = calls_in_expr(&arm.body, &dispatcher.file);
        let resolved = calls
            .iter()
            .find_map(|c| resolve_call_from(model, c, dispatcher).found());
        let arm_span = span_lines(&dispatcher.file, arm.span());
        let inline = arm_as_function(dispatcher, arm, &arm_span);
        let reads_accounts = !collect_accounts(&inline).listed.is_empty();
        let handlers: BTreeSet<usize> = calls
            .iter()
            .filter_map(|c| resolve_call_from(model, c, dispatcher).found())
            .filter(|i| takes_accounts(&model.fns[*i]))
            .collect();
        let does_work = reads_accounts || !handlers.is_empty();
        let single_handler = (handlers.len() == 1)
            .then(|| handlers.first().copied())
            .flatten();
        let resolved = single_handler.or(resolved);
        for pat in pat_labels(&arm.pat) {
            if pat.as_deref() == Some("_") && !does_work {
                continue; // the invalid-tag arm
            }
            let labelled = pat.as_ref().filter(|p| p.as_str() != "_" && !is_number(p));
            let name = match (labelled, &resolved) {
                (Some(p), _) => p.clone(),
                (None, Some(i)) => model.fns[*i].name.clone(),
                (None, None) => pat.clone().unwrap_or_else(|| "unknown_arm".to_string()),
            };
            out.extend(arm_instruction(
                model,
                arm,
                &calls,
                if reads_accounts || handlers.len() > 1 {
                    ArmBody::Inline(&inline)
                } else {
                    resolved.map_or(ArmBody::Unresolved, ArmBody::Handler)
                },
                name,
                &arm_span,
                &pre_guards,
                dispatcher,
            ));
        }
    }
    out
}

enum ArmBody<'a> {
    Handler(usize),
    Inline(&'a FnDef),
    Unresolved,
}

fn arm_as_function(dispatcher: &FnDef, arm: &syn::Arm, span: &Span) -> FnDef {
    let block = match &*arm.body {
        Expr::Block(b) => b.block.clone(),
        other => syn::Block {
            brace_token: Default::default(),
            stmts: vec![syn::Stmt::Expr(other.clone(), None)],
        },
    };
    FnDef {
        span: span.clone(),
        block,
        ..dispatcher.clone()
    }
}

fn takes_accounts(f: &FnDef) -> bool {
    f.params.iter().any(|(_, ty)| is_account_list(ty))
}

fn is_account_list(ty: &str) -> bool {
    (ty.contains("AccountInfo") || ty.contains("AccountView")) && ty.contains('[')
}

#[allow(clippy::too_many_arguments)]
fn arm_instruction(
    model: &Model,
    arm: &syn::Arm,
    calls: &[CallPath],
    body: ArmBody,
    name: String,
    arm_span: &Span,
    pre_guards: &[PreDispatchGuard],
    dispatcher: &FnDef,
) -> Option<EntryPoint> {
    let arm_span = arm_span.clone();
    let (start, demand) = match body {
        ArmBody::Handler(i) => {
            let outcomes = Outcomes::of_propagated(&arm.body);
            let passes_the_error_on = calls
                .iter()
                .filter(|c| resolve_call_from(model, c, dispatcher).found() == Some(i))
                .all(|c| outcomes.demand_on_node(c.node) == Demand::NoError);
            let demand = if passes_the_error_on {
                Demand::NoError
            } else {
                Demand::Nothing
            };
            (&model.fns[i], demand)
        }
        ArmBody::Inline(f) => (f, Demand::NoError),
        ArmBody::Unresolved => {
            if matches!(name.as_str(), "Err" | "None") && super::syntax::branch_rejects(&arm.body) {
                return None;
            }
            let detail = if calls.is_empty() {
                let body = arm.body.to_token_stream().to_string().replace(' ', "");
                if body.contains("unimplemented!") {
                    "is `unimplemented!()` in this crate".to_string()
                } else if body.contains("todo!") {
                    "is `todo!()` in this crate".to_string()
                } else {
                    "has an inline body with no call into a function in this tree".to_string()
                }
            } else if let Some(c) = calls
                .iter()
                .find(|c| matches!(resolve_call_from(model, c, dispatcher), Resolved::Ambiguous))
            {
                format!(
                    "calls `{}`, which has more than one definition in this tree",
                    c.segments.join("::")
                )
            } else {
                format!(
                    "calls `{}`, which is not defined in this tree",
                    calls
                        .last()
                        .map(|c| c.segments.join("::"))
                        .unwrap_or_default()
                )
            };
            return Some(EntryPoint {
                checks: None,
                name,
                handler: detail.clone(),
                body_resolved: false,
                span: arm_span.clone(),
                accounts_type: None,
                params: Vec::new(),
                accounts: Vec::new(),
                writes: Vec::new(),
                reads: Vec::new(),
                sinks: Vec::new(),
                arith: Vec::new(),
                guards: Vec::new(),
                uses_remaining_accounts: false,
                handler_spans: vec![arm_span.clone()],
                unknowns: vec![Unknown::at(
                    format!("instruction arm {detail}; its body was not examined"),
                    arm_span,
                )],
            });
        }
    };
    Some(entry_point_for(
        model, start, demand, name, arm_span, pre_guards,
    ))
}

fn single_instruction(model: &Model, entry: usize) -> EntryPoint {
    let f = &model.fns[entry];
    let mut ep = entry_point_for(
        model,
        f,
        Demand::NoError,
        f.name.clone(),
        f.span.clone(),
        &[],
    );
    if is_raw_entry(f) {
        ep.body_resolved = false;
        ep.unknowns.push(Unknown::at(
            "raw C entrypoint (`unsafe extern \"C\" fn entrypoint(*mut u8)`) deserialises the \
             runtime input by hand; the instruction dispatch and the account order are not \
             modelled, so every cell is reported as not examined",
            f.span.clone(),
        ));
    }
    ep
}

fn entry_point_for(
    model: &Model,
    start: &FnDef,
    demand: Demand,
    name: String,
    span: Span,
    pre_guards: &[PreDispatchGuard],
) -> EntryPoint {
    let (mut accounts, mut effects, spans) = effects_for(model, start, demand);
    if !pre_guards.is_empty() {
        for pre in pre_guards {
            let mut guard = pre.guard.clone();
            if takes_accounts(start) {
                guard.detail = rename_by_position(&guard.detail, &pre.accounts_in_order, &accounts);
            }
            if !effects.guards.contains(&guard) {
                effects.guards.push(guard);
            }
        }
        apply_constraints(&effects, &mut accounts);
    }
    let handler = start.qualname();
    let body_resolved = !effects.body_missing;
    let mut unknowns = effects.unknowns.clone();
    if accounts.is_empty()
        && effects.writes.is_empty()
        && effects.sinks.is_empty()
        && effects.guards.is_empty()
        && effects.arith.is_empty()
    {
        unknowns.push(Unknown::at(
            format!(
                "handler `{handler}` resolved but reads no accounts and produces no facts; the \
                 account layout is not expressed with next_account_info/split_first"
            ),
            span.clone(),
        ));
    }
    EntryPoint {
        checks: None,
        name,
        handler,
        body_resolved,
        span,
        accounts_type: None,
        params: params_of(start),
        accounts,
        writes: dedup_state(effects.writes),
        reads: dedup_state(effects.reads),
        sinks: dedup_sinks(effects.sinks),
        arith: effects.arith,
        guards: effects.guards,
        uses_remaining_accounts: effects.uses_remaining_accounts,
        handler_spans: dedup_spans(spans),
        unknowns,
    }
}

fn follow_wrappers(model: &Model, entry: usize) -> (Option<syn::ExprMatch>, &FnDef, Vec<usize>) {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut chain = Vec::new();
    let mut cur = entry;
    for _ in 0..=MAX_WRAPPER_HOPS {
        let f = &model.fns[cur];
        if !seen.insert(f.qualname()) {
            return (None, f, chain);
        }
        chain.push(cur);
        if let Some(m) = first_match(&f.block) {
            return (Some(m), f, chain);
        }
        let next = calls_in(&f.block, &f.file)
            .into_iter()
            .find_map(|c| resolve_call_from(model, &c, f).found());
        match next {
            Some(i) if i != cur => cur = i,
            _ => return (None, f, chain),
        }
    }
    (None, &model.fns[cur], chain)
}

fn stmt_has_match(stmt: &syn::Stmt) -> bool {
    let block = syn::Block {
        brace_token: Default::default(),
        stmts: vec![stmt.clone()],
    };
    first_match(&block).is_some()
}

struct PreDispatchGuard {
    guard: Guard,
    accounts_in_order: Vec<String>,
}

fn pre_dispatch_guards(model: &Model, chain: &[usize]) -> Vec<PreDispatchGuard> {
    let mut out: Vec<PreDispatchGuard> = Vec::new();
    for (pos, &idx) in chain.iter().enumerate() {
        let f = &model.fns[idx];
        let is_dispatcher = pos + 1 == chain.len();
        let mut pre_stmts = Vec::new();
        for stmt in &f.block.stmts {
            if is_dispatcher && stmt_has_match(stmt) {
                break;
            }
            pre_stmts.push(stmt.clone());
        }
        if pre_stmts.is_empty() {
            continue;
        }
        let pre_block = syn::Block {
            brace_token: Default::default(),
            stmts: pre_stmts,
        };
        let mut acc_col = AccCollector::default();
        acc_col.visit_block(&pre_block);
        let accounts_in_order: Vec<String> = acc_col.out.iter().map(|a| a.name.clone()).collect();
        let acct_map: BTreeMap<String, AccountParam> = acc_col
            .out
            .into_iter()
            .map(|a| (a.name.clone(), a))
            .collect();
        let aliases = collect_aliases(&pre_block, &acct_map);
        let pda_vars = collect_pda_vars(&pre_block);
        let mut scan = FxScan {
            accounts: &acct_map,
            aliases: &aliases,
            keys: &BTreeMap::new(),
            pda_vars: &pda_vars,
            conditions: &super::syntax::collect_conditions(&pre_block),
            outcomes: &Outcomes::of_function(&pre_block, f.returns, Demand::NoError),
            file: &f.file,
            out: Effects::default(),
        };
        scan.visit_block(&pre_block);
        for g in scan.out.guards {
            if matches!(
                g.kind,
                GuardKind::Signer | GuardKind::OwnerEq | GuardKind::KeyEq
            ) && !out.iter().any(|p| p.guard == g)
            {
                out.push(PreDispatchGuard {
                    guard: g,
                    accounts_in_order: accounts_in_order.clone(),
                });
            }
        }
    }
    out
}

fn params_of(f: &FnDef) -> Vec<Param> {
    f.params
        .iter()
        .filter(|(n, t)| {
            let base = n.trim_start_matches('_');
            !matches!(
                base,
                "program_id" | "accounts" | "input" | "data" | "instruction_data" | "account_view"
            ) && !t.contains("[u8]")
                && !t.contains("AccountInfo")
                && !t.contains("AccountView")
        })
        .map(|(n, t)| Param {
            name: n.clone(),
            ty: t.clone(),
            kind: param_kind(t),
        })
        .collect()
}

fn param_kind(ty: &str) -> ParamKind {
    let t = ty.trim_start_matches('&').trim();
    if matches!(
        t,
        "u8" | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "i128"
            | "f64"
            | "usize"
    ) {
        ParamKind::Numeric
    } else if t.contains("Pubkey") || t.contains("Address") || t.contains("Key") {
        ParamKind::Identity
    } else {
        ParamKind::Other
    }
}

fn is_number(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

fn pat_label(p: &Pat) -> Option<String> {
    match p {
        Pat::Path(pp) => pp.path.segments.last().map(|s| s.ident.to_string()),
        Pat::TupleStruct(t) => t.path.segments.last().map(|s| s.ident.to_string()),
        Pat::Struct(s) => s.path.segments.last().map(|s| s.ident.to_string()),
        Pat::Lit(l) => Some(l.lit.to_token_stream().to_string()),
        Pat::Wild(_) => Some("_".to_string()),
        Pat::Ident(i) => Some(i.ident.to_string()),
        _ => None,
    }
}

fn pat_labels(p: &Pat) -> Vec<Option<String>> {
    match p {
        Pat::Or(o) => o.cases.iter().flat_map(pat_labels).collect(),
        Pat::Paren(p) => pat_labels(&p.pat),
        other => vec![pat_label(other)],
    }
}

#[derive(Clone)]
struct CallPath {
    segments: Vec<String>,
    args: Vec<Expr>,
    node: NodeId,
}

fn calls_in(block: &syn::Block, file: &str) -> Vec<CallPath> {
    let mut c = CallCollector::default();
    let _ = file;
    c.visit_block(block);
    c.out
}

fn calls_in_expr(expr: &Expr, file: &str) -> Vec<CallPath> {
    let mut c = CallCollector::default();
    let _ = file;
    c.visit_expr(expr);
    c.out
}

#[derive(Default)]
struct CallCollector {
    out: Vec<CallPath>,
}

impl<'ast> Visit<'ast> for CallCollector {
    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if let Expr::Path(p) = &*node.func {
            let segments: Vec<String> = p
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            if !segments.is_empty() {
                let args = node.args.iter().cloned().collect();
                self.out.push(CallPath {
                    segments,
                    args,
                    node: node_id(node),
                });
            }
        }
        syn::visit::visit_expr_call(self, node);
    }
}

#[derive(Default)]
struct MatchCollector {
    found: Option<syn::ExprMatch>,
}

impl<'ast> Visit<'ast> for MatchCollector {
    fn visit_expr_match(&mut self, node: &'ast syn::ExprMatch) {
        if self.found.is_none() {
            self.found = Some(node.clone());
        }
    }
}

fn first_match(block: &syn::Block) -> Option<syn::ExprMatch> {
    let mut c = MatchCollector::default();
    c.visit_block(block);
    c.found
}

enum Resolved {
    One(usize),
    Ambiguous,
    Missing,
}

impl Resolved {
    fn found(self) -> Option<usize> {
        match self {
            Resolved::One(i) => Some(i),
            Resolved::Ambiguous | Resolved::Missing => None,
        }
    }
}

fn resolve_call_from(model: &Model, call: &CallPath, caller: &FnDef) -> Resolved {
    let named = call
        .segments
        .iter()
        .skip_while(|s| matches!(s.as_str(), "crate" | "self" | "super"))
        .cloned()
        .collect::<Vec<_>>();
    if let [name] = named.as_slice() {
        let candidates: Vec<usize> = model
            .fns
            .iter()
            .enumerate()
            .filter(|(_, f)| f.impl_ty.is_none() && &f.name == name)
            .map(|(i, _)| i)
            .collect();
        if candidates.len() > 1 {
            let only = |keep: &dyn Fn(&FnDef) -> bool| -> Option<usize> {
                let mut kept = candidates.iter().filter(|i| keep(&model.fns[**i]));
                match (kept.next(), kept.next()) {
                    (Some(i), None) => Some(*i),
                    _ => None,
                }
            };
            let imported = |glob: bool| {
                only(&|f| {
                    model.imports.iter().any(|i| {
                        i.file == caller.file
                            && i.name.is_none() == glob
                            && i.name.as_ref().is_none_or(|n| n == name)
                            && module_ends_with(&f.module, &i.module)
                    })
                })
            };
            return only(&|f| f.file == caller.file && f.module == caller.module)
                .or_else(|| imported(false))
                .or_else(|| imported(true))
                .map_or(Resolved::Ambiguous, Resolved::One);
        }
    }
    resolve_call(model, call, caller.impl_ty.as_deref()).map_or(Resolved::Missing, Resolved::One)
}

fn resolve_call(model: &Model, call: &CallPath, caller_impl: Option<&str>) -> Option<usize> {
    let last = call.segments.last()?;
    let head = call.segments.first()?;
    if head == "Self" && call.segments.len() >= 2 {
        if let Some(t) = caller_impl
            && let Some(i) = model
                .fns
                .iter()
                .position(|f| f.impl_ty.as_deref() == Some(t) && &f.name == last)
        {
            return Some(i);
        }
        return unique_method(model, last);
    }
    let is_method = call.segments.len() >= 2
        && model
            .fns
            .iter()
            .any(|f| f.impl_ty.as_deref() == Some(head.as_str()));
    if is_method && !matches!(head.as_str(), "crate" | "super" | "self") {
        return model
            .fns
            .iter()
            .position(|f| f.impl_ty.as_deref() == Some(head.as_str()) && &f.name == last);
    }
    let mods: Vec<String> = call.segments[..call.segments.len() - 1]
        .iter()
        .skip_while(|s| matches!(s.as_str(), "crate" | "self" | "super"))
        .cloned()
        .collect();
    let candidates: Vec<usize> = model
        .fns
        .iter()
        .enumerate()
        .filter(|(_, f)| f.impl_ty.is_none() && &f.name == last)
        .map(|(i, _)| i)
        .collect();
    if candidates.is_empty() {
        return None;
    }
    if mods.is_empty() || candidates.len() == 1 {
        return candidates.first().copied();
    }
    candidates
        .into_iter()
        .find(|i| module_ends_with(&model.fns[*i].module, &mods))
}

fn unique_method(model: &Model, name: &str) -> Option<usize> {
    let mut it = model
        .fns
        .iter()
        .enumerate()
        .filter(|(_, f)| f.impl_ty.is_some() && f.name == name)
        .map(|(i, _)| i);
    let first = it.next()?;
    match it.next() {
        Some(_) => None, // ambiguous `Self::m`: never guess
        None => Some(first),
    }
}

fn module_ends_with(module: &[String], suffix: &[String]) -> bool {
    module.len() >= suffix.len() && module[module.len() - suffix.len()..] == *suffix
}

// ---------------------------------------------------------------------------
// Facts for one instruction
// ---------------------------------------------------------------------------

#[derive(Clone, PartialEq, Eq)]
struct PdaCheck {
    account: String,
    seeds: Vec<String>,
    canonical: bool,
}

#[derive(Default, Clone)]
struct Effects {
    writes: Vec<StateRef>,
    reads: Vec<StateRef>,
    sinks: Vec<Sink>,
    arith: Vec<ArithSite>,
    guards: Vec<Guard>,
    pda_checks: Vec<PdaCheck>,
    writable: BTreeSet<String>,
    uses_remaining_accounts: bool,
    unknowns: Vec<Unknown>,
    body_missing: bool,
}

fn arg_account_name(
    arg: &Expr,
    accounts: &BTreeMap<String, AccountParam>,
    aliases: &BTreeMap<String, String>,
) -> Option<String> {
    let mut cur = strip_refs(arg);
    if let Expr::MethodCall(m) = cur
        && m.method == "clone"
        && m.args.is_empty()
    {
        cur = strip_refs(&m.receiver);
    }
    let Expr::Path(p) = cur else { return None };
    if p.path.segments.len() != 1 {
        return None;
    }
    let id = p.path.segments[0].ident.to_string();
    if accounts.contains_key(&id) {
        Some(id)
    } else {
        aliases.get(&id).cloned()
    }
}

#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
struct ParamBindings {
    accounts: BTreeMap<String, String>,
    keys: BTreeMap<String, String>,
}

fn key_owner(arg: &Expr, scan_accounts: &dyn Fn(&Expr) -> Option<String>) -> Option<String> {
    match compared_member(arg)? {
        (base, "key" | "address") => scan_accounts(base),
        _ => None,
    }
}

fn effects_for(
    model: &Model,
    start: &FnDef,
    demand: Demand,
) -> (Vec<AccountParam>, Effects, Vec<Span>) {
    let mut effects = Effects::default();
    let mut accounts: Vec<AccountParam> = Vec::new();
    let mut spans: Vec<Span> = Vec::new();
    let mut seen: BTreeSet<(usize, Demand, ParamBindings)> = BTreeSet::new();
    let mut queue: VecDeque<(&FnDef, Demand, usize, ParamBindings)> = VecDeque::new();
    queue.push_back((start, demand, 0, ParamBindings::default()));
    let mut examined: BTreeSet<(usize, ParamBindings)> = BTreeSet::new();
    let mut cut_short = false;
    while let Some((f, demand, depth, bindings)) = queue.pop_front() {
        if !seen.insert((std::ptr::from_ref(f) as usize, demand, bindings.clone())) {
            continue;
        }
        let seen_before = !examined.insert((std::ptr::from_ref(f) as usize, bindings.clone()));
        let known = effects.unknowns.len();
        spans.push(f.span.clone());
        // Accounts first: alias resolution needs the account names.
        let read = collect_accounts(f);
        effects.unknowns.extend(read.unlisted);
        for a in read.listed {
            if !accounts.iter().any(|x| x.name == a.name) {
                accounts.push(a);
            }
        }
        let map: BTreeMap<String, AccountParam> = accounts
            .iter()
            .map(|a| (a.name.clone(), a.clone()))
            .collect();
        let ParamBindings {
            accounts: mut aliases,
            keys,
        } = bindings;
        for (k, v) in collect_aliases(&f.block, &map) {
            aliases.entry(k).or_insert(v);
        }
        let pda_vars = collect_pda_vars(&f.block);
        let conditions = super::syntax::collect_conditions(&f.block);
        let outcomes = Outcomes::of_function(&f.block, f.returns, demand);
        let mut scan = FxScan {
            accounts: &map,
            aliases: &aliases,
            keys: &keys,
            pda_vars: &pda_vars,
            conditions: &conditions,
            outcomes: &outcomes,
            file: &f.file,
            out: Effects::default(),
        };
        scan.visit_block(&f.block);
        if f.returns == Returns::Bool
            && let Some(syn::Stmt::Expr(answer, None)) = f.block.stmts.last()
        {
            match outcomes.rejecting_answer() {
                Some(rejecting) => scan.record_condition(answer, !rejecting, answer.span()),
                None => scan.note_unproven(answer, answer.span()),
            }
        }
        let mut found = scan.out;
        if seen_before {
            found = Effects {
                guards: found
                    .guards
                    .into_iter()
                    .filter(|g| !effects.guards.contains(g))
                    .collect(),
                pda_checks: found.pda_checks,
                unknowns: found.unknowns,
                ..Effects::default()
            };
        }
        merge(&mut effects, found);
        if seen_before {
            drop_repeated(&mut effects.unknowns, known);
        }
        let calls = calls_in(&f.block, &f.file);
        if depth >= MAX_CALLEE_DEPTH || seen.len() >= MAX_CALLEES {
            cut_short |= calls
                .iter()
                .any(|c| resolve_call_from(model, c, f).found().is_some());
            continue;
        }
        let account_of = |e: &Expr| arg_account_name(e, &map, &aliases);
        for c in calls {
            let i = match resolve_call_from(model, &c, f) {
                Resolved::One(i) => i,
                Resolved::Missing => continue,
                Resolved::Ambiguous => {
                    let ambiguous = Unknown::at(
                        format!(
                            "ambiguous call `{}`; no unique definition, its body was not examined",
                            c.segments.join("::")
                        ),
                        f.span.clone(),
                    );
                    if !effects.unknowns.contains(&ambiguous) {
                        effects.unknowns.push(ambiguous);
                    }
                    continue;
                }
            };
            let callee = &model.fns[i];
            let mut child = ParamBindings::default();
            for (arg, (pname, _)) in c.args.iter().zip(callee.params.iter()) {
                if let Some(acct) = account_of(arg) {
                    child.accounts.insert(pname.clone(), acct);
                } else if let Some(acct) = key_owner(arg, &account_of)
                    .or_else(|| ident_of(arg).and_then(|id| keys.get(&id).cloned()))
                {
                    child.keys.insert(pname.clone(), acct);
                }
            }
            queue.push_back((callee, outcomes.demand_on_node(c.node), depth + 1, child));
        }
    }
    if cut_short {
        effects.unknowns.push(Unknown::at(
            format!(
                "the call graph passes {MAX_CALLEE_DEPTH} levels or {MAX_CALLEES} functions; \
                 the rest was not examined"
            ),
            start.span.clone(),
        ));
    }
    apply_constraints(&effects, &mut accounts);
    (accounts, effects, spans)
}

fn ident_of(e: &Expr) -> Option<String> {
    match strip_refs(e) {
        Expr::Path(p) => p.path.get_ident().map(|i| i.to_string()),
        _ => None,
    }
}

fn compared_member(e: &Expr) -> Option<(&Expr, &'static str)> {
    let known = |name: &str| {
        ["owner", "key", "address"]
            .into_iter()
            .find(|known| *known == name)
    };
    match strip_refs(e) {
        Expr::Field(f) => Some((&f.base, known(&member_name(&f.member))?)),
        Expr::MethodCall(m) if m.args.is_empty() => {
            Some((&m.receiver, known(&m.method.to_string())?))
        }
        _ => None,
    }
}

fn merge(dst: &mut Effects, src: Effects) {
    dst.writes.extend(src.writes);
    dst.reads.extend(src.reads);
    dst.sinks.extend(src.sinks);
    dst.arith.extend(src.arith);
    dst.guards.extend(src.guards);
    for p in src.pda_checks {
        if !dst.pda_checks.contains(&p) {
            dst.pda_checks.push(p);
        }
    }
    dst.writable.extend(src.writable);
    dst.uses_remaining_accounts |= src.uses_remaining_accounts;
    dst.unknowns.extend(src.unknowns);
    dst.body_missing |= src.body_missing;
}

fn apply_constraints(effects: &Effects, accounts: &mut [AccountParam]) {
    for g in &effects.guards {
        if g.kind == GuardKind::Other && g.detail.ends_with(".writable") {
            let acct = g.detail.trim_end_matches(".writable");
            if let Some(a) = accounts.iter_mut().find(|x| x.name == acct) {
                a.writable = true;
                if !a.has(|c| matches!(c, Constraint::Mut)) {
                    a.constraints.push(Constraint::Mut);
                }
            }
            continue;
        }
        let c = match g.kind {
            GuardKind::Signer => Constraint::Signer,
            GuardKind::OwnerEq => Constraint::Owner {
                expr: g.detail.clone(),
            },
            GuardKind::KeyEq => Constraint::Address {
                expr: g.detail.clone(),
            },
            _ => continue,
        };
        for a in accounts.iter_mut() {
            if guard_checks_account(g, &a.name) && !a.constraints.contains(&c) {
                a.constraints.push(c.clone());
            }
        }
    }
    for pda in &effects.pda_checks {
        if let Some(a) = accounts.iter_mut().find(|x| x.name == pda.account) {
            let c = Constraint::Seeds {
                seeds: pda.seeds.clone(),
                bump: if pda.canonical {
                    Bump::Canonical
                } else {
                    Bump::None
                },
                bump_expr: None,
            };
            if !a.constraints.contains(&c) {
                a.constraints.push(c);
            }
        }
    }
    for name in &effects.writable {
        if let Some(a) = accounts.iter_mut().find(|x| &x.name == name) {
            a.writable = true;
            if !a.has(|c| matches!(c, Constraint::Mut)) {
                a.constraints.push(Constraint::Mut);
            }
        }
    }
}

fn guard_checks_account(g: &Guard, account: &str) -> bool {
    let compact: String = g.detail.chars().filter(|c| !c.is_whitespace()).collect();
    let is_id = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    compact.match_indices(account).any(|(at, _)| {
        let before = at.checked_sub(1).map(|i| compact.as_bytes()[i]);
        let rest = &compact[at + account.len()..];
        if before.is_some_and(|b| is_id(b) || b == b'.') || rest.bytes().next().is_some_and(is_id) {
            return false;
        }
        let member = rest.trim_start_matches([')', '.']);
        match g.kind {
            GuardKind::OwnerEq => member.starts_with("owner"),
            GuardKind::KeyEq => member.starts_with("key") || member.starts_with("address"),
            _ => true,
        }
    })
}

#[derive(Default)]
struct AccountsRead {
    listed: Vec<AccountParam>,
    unlisted: Vec<Unknown>,
}

#[derive(Default)]
struct AccCollector {
    file: String,
    account_lists: BTreeSet<String>,
    account_iters: BTreeSet<String>,
    unnamed_reads: isize,
    unlisted: Vec<(String, PmSpan)>,
    out: Vec<AccountParam>,
}

impl AccCollector {
    fn list(&mut self, name: String, optional: bool, at: PmSpan) {
        self.out.push(AccountParam {
            name,
            kind: AccountKind::AccountInfo,
            writable: false,
            optional,
            constraints: Vec::new(),
            span: span_lines(&self.file, at),
        });
    }

    fn is_account_list(&self, e: &Expr) -> bool {
        ident_of(e).is_some_and(|id| self.account_lists.contains(&id))
    }
}

impl<'ast> Visit<'ast> for AccCollector {
    fn visit_local(&mut self, node: &'ast syn::Local) {
        if let Some(init) = &node.init {
            let text = init.expr.to_token_stream().to_string();
            let is_account = text.contains("next_account_info")
                || text.contains("split_first")
                || text.contains("accounts.next()");
            if let Pat::Slice(slice) = &node.pat
                && self.is_account_list(&init.expr)
            {
                let one_account = |p: &&Pat| !matches!(p, Pat::Ident(i) if i.subpat.is_some());
                for name in slice
                    .elems
                    .iter()
                    .filter(one_account)
                    .filter_map(binding_name)
                {
                    self.list(name, false, node.span());
                }
            } else if let (Pat::Tuple(names), Expr::Tuple(values)) =
                (&node.pat, strip_refs(&init.expr))
            {
                for (name, value) in names.elems.iter().zip(&values.elems) {
                    if let Some(name) = binding_name(name).filter(|_| reads_one_account(value)) {
                        self.list(name, false, node.span());
                        self.unnamed_reads -= 1;
                    }
                }
            } else if let Some(name) = binding_name(&node.pat) {
                let by_index = matches!(strip_refs(&init.expr), Expr::Index(i)
                    if self.is_account_list(&i.expr) && matches!(&*i.index, Expr::Lit(_)));
                let holds_several = matches!(
                    strip_try(&init.expr),
                    Expr::Struct(_) | Expr::Tuple(_) | Expr::Array(_) | Expr::Macro(_)
                );
                if (is_account && !holds_several) || by_index {
                    self.list(name.clone(), text.contains(".ok()"), node.span());
                    self.unnamed_reads -= isize::from(reads_one_account(&init.expr));
                }
                if let Expr::MethodCall(m) = strip_refs(&init.expr)
                    && (m.method == "iter" || m.method == "into_iter")
                    && self.is_account_list(&m.receiver)
                {
                    self.account_iters.insert(name);
                }
            }
        }
        syn::visit::visit_local(self, node);
    }

    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if is_next_account_info(node) {
            self.unnamed_reads += 1;
        } else if let Some(iter) = node
            .args
            .iter()
            .filter_map(ident_of)
            .find(|id| self.account_iters.contains(id))
        {
            let callee = node.func.to_token_stream().to_string().replace(' ', "");
            self.unlisted.push((
                format!("`{callee}` reads accounts from `{iter}`; what it reads is not listed"),
                node.span(),
            ));
        }
        syn::visit::visit_expr_call(self, node);
    }
}

fn strip_try(e: &Expr) -> &Expr {
    match strip_refs(e) {
        Expr::Try(t) => strip_try(&t.expr),
        other => other,
    }
}

fn is_next_account_info(node: &syn::ExprCall) -> bool {
    matches!(&*node.func, Expr::Path(p)
        if p.path.segments.last().is_some_and(|s| s.ident == "next_account_info"))
}

fn reads_one_account(e: &Expr) -> bool {
    struct Count(usize);
    impl<'ast> Visit<'ast> for Count {
        fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
            self.0 += usize::from(is_next_account_info(node));
            syn::visit::visit_expr_call(self, node);
        }
    }
    let mut c = Count(0);
    c.visit_expr(e);
    c.0 > 0
}

fn binding_name(p: &Pat) -> Option<String> {
    match p {
        Pat::Ident(i) => Some(i.ident.to_string()),
        Pat::Tuple(t) => t.elems.iter().find_map(binding_name),
        Pat::TupleStruct(t) => t.elems.iter().find_map(binding_name),
        Pat::Type(t) => binding_name(&t.pat),
        _ => None,
    }
}

fn collect_accounts(f: &FnDef) -> AccountsRead {
    let mut c = AccCollector {
        file: f.file.clone(),
        account_lists: f
            .params
            .iter()
            .filter(|(_, ty)| is_account_list(ty))
            .map(|(name, _)| name.clone())
            .collect(),
        ..AccCollector::default()
    };
    c.visit_block(&f.block);
    let mut unlisted: Vec<Unknown> = c
        .unlisted
        .iter()
        .map(|(reason, at)| Unknown::at(reason.clone(), span_lines(&f.file, *at)))
        .collect();
    if c.unnamed_reads > 0 {
        unlisted.push(Unknown::at(
            format!(
                "{} `next_account_info` call(s) do not give the account a name of its own; \
                 those accounts are not listed",
                c.unnamed_reads
            ),
            f.span.clone(),
        ));
    }
    AccountsRead {
        listed: c.out,
        unlisted,
    }
}

fn collect_aliases(
    block: &syn::Block,
    accounts: &BTreeMap<String, AccountParam>,
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut c = AliasCollector {
        accounts,
        out: &mut out,
    };
    c.visit_block(block);
    out
}

struct AliasCollector<'a> {
    accounts: &'a BTreeMap<String, AccountParam>,
    out: &'a mut BTreeMap<String, String>,
}

impl<'ast> Visit<'ast> for AliasCollector<'_> {
    fn visit_local(&mut self, node: &'ast syn::Local) {
        if let (Some(init), Some(name)) = (&node.init, binding_name(&node.pat)) {
            if self.accounts.contains_key(&name) {
                return; // the account binding itself
            }
            let mut hits: BTreeSet<String> = BTreeSet::new();
            collect_idents(&init.expr, &mut hits);
            let matched: Vec<String> = hits
                .into_iter()
                .filter(|i| self.accounts.contains_key(i))
                .collect();
            if matched.len() == 1 {
                self.out.insert(name, matched[0].clone());
            }
        }
        syn::visit::visit_local(self, node);
    }
}

fn collect_idents(e: &Expr, out: &mut BTreeSet<String>) {
    struct V<'a> {
        out: &'a mut BTreeSet<String>,
    }
    impl<'ast> Visit<'ast> for V<'_> {
        fn visit_expr_path(&mut self, node: &'ast syn::ExprPath) {
            if node.path.segments.len() == 1 {
                self.out.insert(node.path.segments[0].ident.to_string());
            }
            syn::visit::visit_expr_path(self, node);
        }
    }
    let mut v = V { out };
    v.visit_expr(e);
}

// ---------------------------------------------------------------------------
// Body scan
// ---------------------------------------------------------------------------

fn collect_pda_vars(block: &syn::Block) -> BTreeMap<String, (Vec<String>, bool)> {
    struct V {
        out: BTreeMap<String, (Vec<String>, bool)>,
    }
    impl<'ast> Visit<'ast> for V {
        fn visit_local(&mut self, node: &'ast syn::Local) {
            if let (Some(init), Some(name)) = (&node.init, binding_name(&node.pat))
                && let Some((seeds, canonical)) = pda_call_seeds(&init.expr)
            {
                self.out.insert(name, (seeds, canonical));
            }
            syn::visit::visit_local(self, node);
        }
    }
    let mut v = V {
        out: BTreeMap::new(),
    };
    v.visit_block(block);
    v.out
}

fn pda_call_seeds(mut e: &Expr) -> Option<(Vec<String>, bool)> {
    loop {
        match e {
            Expr::Try(t) => e = &t.expr,
            Expr::Paren(p) => e = &p.expr,
            Expr::Reference(r) => e = &r.expr,
            Expr::MethodCall(m)
                if matches!(
                    m.method.to_string().as_str(),
                    "unwrap" | "expect" | "ok_or" | "ok_or_else" | "map_err"
                ) =>
            {
                e = &m.receiver;
            }
            _ => break,
        }
    }
    let Expr::Call(call) = e else { return None };
    let Expr::Path(p) = &*call.func else {
        return None;
    };
    let last = p.path.segments.last()?.ident.to_string();
    let canonical = match last.as_str() {
        "find_program_address" | "try_find_program_address" => true,
        "create_program_address" => false,
        _ => return None,
    };
    let seeds = call.args.first().map(extract_seed_list).unwrap_or_default();
    Some((seeds, canonical))
}

fn extract_seed_list(e: &Expr) -> Vec<String> {
    let inner = strip_refs(e);
    if let Expr::Array(arr) = inner {
        arr.elems
            .iter()
            .map(|el| short(&el.to_token_stream().to_string()))
            .collect()
    } else {
        vec![short(&inner.to_token_stream().to_string())]
    }
}

fn pda_var_in_expr<'a>(
    e: &Expr,
    pda_vars: &'a BTreeMap<String, (Vec<String>, bool)>,
) -> Option<&'a (Vec<String>, bool)> {
    let cur = strip_refs(e);
    match cur {
        Expr::Path(p) if p.path.segments.len() == 1 => {
            pda_vars.get(&p.path.segments[0].ident.to_string())
        }
        Expr::Field(f) if member_name(&f.member) == "0" => pda_var_in_expr(&f.base, pda_vars),
        _ => None,
    }
}

fn rename_by_position(text: &str, from: &[String], to: &[AccountParam]) -> String {
    let is_id = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let word_end = rest.find(|c| !is_id(c)).unwrap_or(rest.len());
        let (word, tail) = rest.split_at(word_end.max(first.len_utf8()));
        let renamed = from
            .iter()
            .position(|name| name == word)
            .filter(|_| !out.trim_end().ends_with('.'))
            .and_then(|i| to.get(i));
        out.push_str(renamed.map_or(word, |a| a.name.as_str()));
        rest = tail;
    }
    out
}

fn replace_ident(text: &str, from: &str, to: &str) -> String {
    if from.is_empty() {
        return text.to_string();
    }
    let bytes = text.as_bytes();
    let is_id = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for (idx, _) in text.match_indices(from) {
        let end = idx + from.len();
        let before_ok = idx == 0 || !is_id(bytes[idx - 1]);
        let after_ok = end == bytes.len() || !is_id(bytes[end]);
        if before_ok && after_ok {
            out.push_str(&text[last..idx]);
            out.push_str(to);
            last = end;
        }
    }
    out.push_str(&text[last..]);
    out
}

struct FxScan<'a> {
    accounts: &'a BTreeMap<String, AccountParam>,
    aliases: &'a BTreeMap<String, String>,
    keys: &'a BTreeMap<String, String>,
    pda_vars: &'a BTreeMap<String, (Vec<String>, bool)>,
    conditions: &'a super::syntax::LocalConditions<'a>,
    outcomes: &'a Outcomes,
    file: &'a str,
    out: Effects,
}

fn lamports_field_receiver(node: &syn::ExprMethodCall) -> Option<&Expr> {
    if let Expr::Field(f) = strip_refs(&node.receiver)
        && member_name(&f.member) == "lamports"
    {
        Some(&f.base)
    } else {
        None
    }
}

fn data_field_owner(receiver: &Expr) -> &Expr {
    match strip_refs(receiver) {
        Expr::Field(f) if member_name(&f.member) == "data" => strip_refs(&f.base),
        _ => receiver,
    }
}

fn macro_requires_signer(node: &syn::Macro) -> bool {
    let Some(cond) = super::syntax::macro_condition(node.tokens.clone()) else {
        return true;
    };
    !super::syntax::signers_required_when(&cond, true).is_empty()
}

fn strip_refs(mut e: &Expr) -> &Expr {
    loop {
        e = match e {
            Expr::Reference(r) => &r.expr,
            Expr::Paren(p) => &p.expr,
            Expr::Unary(u) if matches!(u.op, syn::UnOp::Deref(_)) => &u.expr,
            _ => return e,
        };
    }
}

impl<'a> FxScan<'a> {
    fn span(&self, s: PmSpan) -> Span {
        span_lines(self.file, s)
    }

    fn account_of(&self, e: &Expr) -> Option<String> {
        let Expr::Path(p) = e else { return None };
        if p.path.segments.len() != 1 {
            return None;
        }
        let id = p.path.segments[0].ident.to_string();
        if self.accounts.contains_key(&id) {
            return Some(id);
        }
        self.aliases.get(&id).cloned()
    }

    fn field_chain(e: &Expr) -> Option<(String, Vec<String>)> {
        let mut fields = Vec::new();
        let mut cur = e;
        loop {
            match cur {
                Expr::Field(f) => {
                    fields.push(member_name(&f.member));
                    cur = &f.base;
                }
                Expr::Paren(p) => cur = &p.expr,
                Expr::Unary(u) if matches!(u.op, syn::UnOp::Deref(_)) => cur = &u.expr,
                Expr::Reference(r) => cur = &r.expr,
                Expr::Path(p) if p.path.segments.len() == 1 => {
                    fields.reverse();
                    return Some((p.path.segments[0].ident.to_string(), fields));
                }
                _ => return None,
            }
        }
    }

    fn record_write(&mut self, left: &Expr, span: PmSpan) {
        let text = short(&left.to_token_stream().to_string());
        if text.contains("try_borrow_mut_lamports") || text.contains("borrow_mut_lamports") {
            if let Some(acct) = account_in_text(&text, self.accounts) {
                let sp = self.span(span);
                self.out.writes.push(StateRef {
                    account: acct.clone(),
                    field: "lamports".into(),
                    span: sp.clone(),
                });
                self.out.writable.insert(acct.clone());
                self.out.sinks.push(Sink {
                    kind: SinkKind::SystemTransfer,
                    target: acct,
                    authority_signer: None,
                    uses_signer_seeds: false,
                    span: sp,
                    args: Vec::new(),
                });
            }
            return;
        }
        if let Some((base, fields)) = Self::field_chain(left) {
            let acct = if self.accounts.contains_key(&base) {
                Some(base.clone())
            } else {
                self.aliases.get(&base).cloned()
            };
            if let Some(acct) = acct
                && let Some(field) = fields.first()
                && field != "data"
                && field != "lamports"
            {
                self.out.writes.push(StateRef {
                    account: acct,
                    field: field.clone(),
                    span: self.span(span),
                });
            }
        }
    }

    fn resolved_side(&self, side: &Expr) -> (Option<(String, &'static str)>, String) {
        let text = side.to_token_stream().to_string();
        if let Some((base, member)) = compared_member(side)
            && let Some(account) = self.account_of(strip_refs(base))
        {
            let named =
                ident_of(base).map_or(text.clone(), |id| replace_ident(&text, &id, &account));
            return (Some((account, member)), named);
        }
        if let Some(id) = ident_of(side)
            && let Some(account) = self.keys.get(&id)
        {
            let named = replace_ident(&text, &id, &format!("{account} . key"));
            return (Some((account.clone(), "key")), named);
        }
        (None, text)
    }

    fn record_comparison(&mut self, c: &super::syntax::Comparison, at: PmSpan) {
        let (left, left_text) = self.resolved_side(c.left);
        let (right, right_text) = self.resolved_side(c.right);
        let sides = [(&left, c.right), (&right, c.left)];
        if left.is_none() && right.is_none() {
            return;
        }
        for (side, other) in sides {
            if let Some((account, member)) = side
                && *member != "owner"
                && c.required_equal
                && let Some((seeds, canonical)) = pda_var_in_expr(other, self.pda_vars)
            {
                self.out.pda_checks.push(PdaCheck {
                    account: account.clone(),
                    seeds: seeds.clone(),
                    canonical: *canonical,
                });
            }
        }
        let reads_owner = [&left, &right]
            .into_iter()
            .flatten()
            .any(|(_, member)| *member == "owner");
        let kind = match (c.required_equal, reads_owner) {
            (true, true) => GuardKind::OwnerEq,
            (true, false) => GuardKind::KeyEq,
            (false, true) => GuardKind::Require,
            (false, false) => GuardKind::KeyNeq,
        };
        let op = if c.required_equal { "==" } else { "!=" };
        self.push_guard(kind, &format!("{left_text} {op} {right_text}"), at);
    }

    fn push_guard(&mut self, kind: GuardKind, detail: &str, at: PmSpan) {
        let guard = Guard {
            kind,
            detail: short(detail),
            span: self.span(at),
        };
        if !self.out.guards.contains(&guard) {
            self.out.guards.push(guard);
        }
    }

    fn record_condition(&mut self, cond: &Expr, want: bool, at: PmSpan) {
        for recv in super::syntax::signers_required_when(cond, want) {
            if let Some(a) = self.account_of(strip_refs(recv)) {
                self.push_guard(GuardKind::Signer, &format!("{a}.is_signer"), at);
            }
        }
        let conditions = self.conditions;
        let required = super::syntax::comparisons_required_when(cond, want, conditions);
        for c in &required {
            self.record_comparison(c, at);
        }
        if required.len() < super::syntax::count_comparisons(cond) {
            let text = cond.to_token_stream().to_string();
            let names_a_check = self.accounts.keys().any(|a| {
                [GuardKind::OwnerEq, GuardKind::KeyEq]
                    .into_iter()
                    .any(|kind| {
                        guard_checks_account(
                            &Guard {
                                kind,
                                detail: text.clone(),
                                span: self.span(at),
                            },
                            a,
                        )
                    })
            });
            if names_a_check {
                let detail = if want { text } else { format!("! ({text})") };
                self.push_guard(GuardKind::Require, &detail, at);
            }
        }
    }

    fn push_unproven(&mut self, check: &str, at: PmSpan) {
        self.out.unknowns.push(Unknown::at(
            super::rejection::unproven_reason(&short(check)),
            self.span(at),
        ));
    }

    fn note_unproven(&mut self, cond: &Expr, at: PmSpan) {
        let (guards, pda_checks) = (self.out.guards.len(), self.out.pda_checks.len());
        self.record_condition(cond, true, at);
        self.record_condition(cond, false, at);
        if self.out.guards.len() > guards {
            self.push_unproven(&cond.to_token_stream().to_string(), at);
        }
        self.out.guards.truncate(guards);
        self.out.pda_checks.truncate(pda_checks);
    }

    fn mark_writable(&mut self, acct: &str, at: PmSpan) {
        if self.accounts.contains_key(acct) {
            self.out.writable.insert(acct.to_string());
        }
        self.out.guards.push(Guard {
            kind: GuardKind::Other,
            detail: format!("{acct}.writable"),
            span: self.span(at),
        });
    }
}

impl<'ast> Visit<'ast> for FxScan<'_> {
    fn visit_expr_unary(&mut self, node: &'ast syn::ExprUnary) {
        if matches!(node.op, syn::UnOp::Not(_))
            && let Expr::Field(f) = &*node.expr
        {
            let member = member_name(&f.member);
            if member == "is_writable"
                && let Some(a) = self.account_of(&f.base)
            {
                self.mark_writable(&a, node.span());
            }
        }
        syn::visit::visit_expr_unary(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        let name = node.method.to_string();
        // SX07, chain form: `x.checked_div(d)?.checked_mul(m)?`.
        if super::syntax::is_mul_method(&name) && super::syntax::is_quotient(&node.receiver) {
            let args: Vec<String> = node
                .args
                .iter()
                .map(|a| a.to_token_stream().to_string())
                .collect();
            self.out.arith.push(ArithSite {
                kind: ArithKind::DivMul,
                expr: short(&node.to_token_stream().to_string()),
                lhs: None,
                operands: vec![
                    short(&node.receiver.to_token_stream().to_string()),
                    short(&args.join(", ")),
                ],
                span: self.span(node.span()),
            });
        }
        match name.as_str() {
            "is_signer" | "is_writable" => {
                if name == "is_writable"
                    && let Some(a) = self.account_of(&node.receiver)
                {
                    self.mark_writable(&a, node.span());
                }
            }
            "borrow_mut" if lamports_field_receiver(node).is_some() => {
                let base = match &*node.receiver {
                    Expr::Field(f) => &*f.base,
                    other => other,
                };
                if let Some(a) = self.account_of(strip_refs(base)) {
                    let sp = self.span(node.span());
                    self.mark_writable(&a, node.span());
                    self.out.writes.push(StateRef {
                        account: a.clone(),
                        field: "lamports".into(),
                        span: sp.clone(),
                    });
                    self.out.sinks.push(Sink {
                        kind: SinkKind::SystemTransfer,
                        target: a,
                        authority_signer: None,
                        uses_signer_seeds: false,
                        span: sp,
                        args: Vec::new(),
                    });
                }
            }
            "try_borrow_mut_data"
            | "borrow_mut"
            | "try_borrow_mut"
            | "resize"
            | "realloc"
            | "assign" => {
                if let Some(a) = self.account_of(data_field_owner(&node.receiver)) {
                    self.mark_writable(&a, node.span());
                }
            }
            "try_borrow_mut_lamports" | "borrow_mut_lamports" => {
                if let Some(a) = self.account_of(&node.receiver) {
                    let sp = self.span(node.span());
                    self.mark_writable(&a, node.span());
                    self.out.writes.push(StateRef {
                        account: a.clone(),
                        field: "lamports".into(),
                        span: sp.clone(),
                    });
                    self.out.sinks.push(Sink {
                        kind: SinkKind::SystemTransfer,
                        target: a,
                        authority_signer: None,
                        uses_signer_seeds: false,
                        span: sp,
                        args: Vec::new(),
                    });
                }
            }
            _ => {}
        }
        syn::visit::visit_expr_method_call(self, node);
    }

    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if let Expr::Path(p) = &*node.func {
            let segs: Vec<String> = p
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            let last = segs.last().map(String::as_str).unwrap_or("");
            match last {
                "invoke" | "invoke_signed" | "invoke_with_seeds" => {
                    let kind = if last == "invoke" {
                        SinkKind::Invoke
                    } else {
                        SinkKind::InvokeSigned
                    };
                    let target = node
                        .args
                        .first()
                        .map(|a| short(&a.to_token_stream().to_string()))
                        .unwrap_or_default();
                    let authority = node.args.iter().skip(1).find_map(|a| {
                        account_in_text(&a.to_token_stream().to_string(), self.accounts)
                    });
                    self.out.sinks.push(Sink {
                        kind,
                        target,
                        authority_signer: authority,
                        uses_signer_seeds: last != "invoke",
                        span: self.span(node.span()),
                        args: Vec::new(),
                    });
                }
                "pack" | "pack_into_slice" | "serialize" | "try_serialize" => {
                    // `X::pack(state, &mut acct.data.borrow_mut())`: a whole-
                    // account write, recorded as field `*`.
                    for a in &node.args {
                        let text = a.to_token_stream().to_string().replace(' ', "");
                        if text.contains(".data")
                            && let Some(acct) = account_in_text(&text, self.accounts)
                        {
                            let sp = self.span(node.span());
                            self.out.writable.insert(acct.clone());
                            self.out.writes.push(StateRef {
                                account: acct,
                                field: "*".into(),
                                span: sp,
                            });
                        }
                    }
                }
                _ => {}
            }
        }
        syn::visit::visit_expr_call(self, node);
    }

    fn visit_expr_assign(&mut self, node: &'ast syn::ExprAssign) {
        self.record_write(&node.left, node.span());
        syn::visit::visit_expr_assign(self, node);
    }

    fn visit_expr_binary(&mut self, node: &'ast syn::ExprBinary) {
        use syn::BinOp::*;
        match &node.op {
            AddAssign(_) | SubAssign(_) | MulAssign(_) | DivAssign(_) | RemAssign(_)
            | BitXorAssign(_) | BitAndAssign(_) | BitOrAssign(_) | ShlAssign(_) | ShrAssign(_) => {
                self.record_write(&node.left, node.span());
            }
            Div(_) => {
                let kind = if contains_mul(&node.left) || contains_mul(&node.right) {
                    ArithKind::MulDiv
                } else {
                    ArithKind::Div
                };
                let lhs = match &*node.left {
                    Expr::Field(f) => Some(member_name(&f.member)),
                    _ => None,
                };
                self.out.arith.push(ArithSite {
                    kind,
                    expr: short(&node.to_token_stream().to_string()),
                    lhs,
                    operands: vec![
                        short(&node.left.to_token_stream().to_string()),
                        short(&node.right.to_token_stream().to_string()),
                    ],
                    span: self.span(node.span()),
                });
            }
            // SX07: a division whose truncated quotient is multiplied, the
            // mirror of the `MulDiv` arm above (`(a / b) * c`). The quotient
            // must be a factor, not a division inside an added term.
            Mul(_)
                if super::syntax::is_quotient(&node.left)
                    || super::syntax::is_quotient(&node.right) =>
            {
                self.out.arith.push(ArithSite {
                    kind: ArithKind::DivMul,
                    expr: short(&node.to_token_stream().to_string()),
                    lhs: None,
                    operands: vec![
                        short(&node.left.to_token_stream().to_string()),
                        short(&node.right.to_token_stream().to_string()),
                    ],
                    span: self.span(node.span()),
                });
            }
            _ => {}
        }
        syn::visit::visit_expr_binary(self, node);
    }

    fn visit_expr_cast(&mut self, node: &'ast syn::ExprCast) {
        self.out.arith.push(ArithSite {
            kind: ArithKind::Cast,
            expr: short(&node.to_token_stream().to_string()),
            lhs: None,
            operands: vec![short(&node.expr.to_token_stream().to_string())],
            span: self.span(node.span()),
        });
        syn::visit::visit_expr_cast(self, node);
    }

    fn visit_expr_field(&mut self, node: &'ast syn::ExprField) {
        // A plain read of `state.field` on an aliased state local.
        let member = member_name(&node.member);
        if member != "data"
            && member != "lamports"
            && member != "is_signer"
            && member != "is_writable"
            && let Some((base, fields)) = Self::field_chain(&Expr::Field(node.clone()))
            && let Some(acct) = self.aliases.get(&base).cloned()
            && let Some(field) = fields.first()
        {
            self.out.reads.push(StateRef {
                account: acct,
                field: field.clone(),
                span: self.span(node.span()),
            });
        }
        syn::visit::visit_expr_field(self, node);
    }

    fn visit_expr_if(&mut self, node: &'ast syn::ExprIf) {
        match self.outcomes.needed(node) {
            Needed::Condition(want) => self.record_condition(&node.cond, want, node.span()),
            Needed::Unproven => self.note_unproven(&node.cond, node.span()),
            Needed::Nothing => {}
        }
        syn::visit::visit_expr_if(self, node);
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        let name = node
            .path
            .segments
            .last()
            .map(|s| s.ident.to_string())
            .unwrap_or_default();
        if matches!(
            name.as_str(),
            "require" | "assert" | "require_eq" | "require_keys_eq" | "require_gt" | "require_gte"
        ) {
            if !self.outcomes.macro_rejects(node) {
                self.push_unproven(&format!("{name}!({})", node.tokens), node.span());
                syn::visit::visit_macro(self, node);
                return;
            }
            let recorded = self.out.guards.len();
            if matches!(name.as_str(), "require" | "assert") {
                if let Some(cond) = super::syntax::macro_condition(node.tokens.clone()) {
                    self.record_condition(&cond, true, node.span());
                }
            } else if matches!(name.as_str(), "require_eq" | "require_keys_eq")
                && let Some((left, right)) = super::syntax::macro_pair(node.tokens.clone())
            {
                let pair = super::syntax::Comparison {
                    left: &left,
                    right: &right,
                    required_equal: true,
                    written_equal: true,
                };
                self.record_comparison(&pair, node.span());
            }
            if self.out.guards.len() > recorded {
                syn::visit::visit_macro(self, node);
                return;
            }
            let text = node.tokens.to_string().replace(' ', "");
            let reads_signer = text.contains(".is_signer");
            let requires_signer = reads_signer && macro_requires_signer(node);
            let kind = if requires_signer {
                GuardKind::Signer
            } else if reads_signer {
                GuardKind::Require
            } else if text.contains(".owner") {
                GuardKind::OwnerEq
            } else if text.contains("key") || text.contains("address") {
                GuardKind::KeyEq
            } else {
                GuardKind::Require
            };
            let reads_an_address = text.contains("key") || text.contains("owner");
            if !reads_signer || requires_signer || reads_an_address {
                self.out.guards.push(Guard {
                    kind,
                    detail: short(&text),
                    span: self.span(node.span()),
                });
            }
        }
        syn::visit::visit_macro(self, node);
    }

    fn visit_path(&mut self, node: &'ast syn::Path) {
        if node
            .segments
            .last()
            .map(|s| s.ident == "remaining_accounts")
            .unwrap_or(false)
        {
            self.out.uses_remaining_accounts = true;
        }
        syn::visit::visit_path(self, node);
    }
}

fn contains_mul(e: &Expr) -> bool {
    match e {
        Expr::Binary(b) => {
            matches!(b.op, syn::BinOp::Mul(_)) || contains_mul(&b.left) || contains_mul(&b.right)
        }
        Expr::Paren(p) => contains_mul(&p.expr),
        _ => false,
    }
}

fn account_in_text(text: &str, accounts: &BTreeMap<String, AccountParam>) -> Option<String> {
    accounts
        .keys()
        .filter(|n| text.contains(n.as_str()))
        .max_by_key(|n| n.len())
        .cloned()
}

fn short(s: &str) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > MAX_DETAIL {
        let cut: String = one.chars().take(MAX_DETAIL).collect();
        format!("{cut}…")
    } else {
        one
    }
}

// ---------------------------------------------------------------------------
// Building blocks
// ---------------------------------------------------------------------------

fn span_lines(file: &str, s: PmSpan) -> Span {
    let start = s.start().line.max(1) as u32;
    let end = s.end().line.max(1) as u32;
    Span::new(file, start, end.max(start))
}

fn type_text(ty: &Type) -> String {
    ty.to_token_stream().to_string().replace(' ', "")
}

fn pat_name(p: &Pat) -> String {
    match p {
        Pat::Ident(i) => i.ident.to_string(),
        Pat::Type(t) => pat_name(&t.pat),
        Pat::Wild(_) => "_".to_string(),
        other => other.to_token_stream().to_string(),
    }
}

fn member_name(m: &syn::Member) -> String {
    match m {
        syn::Member::Named(i) => i.to_string(),
        syn::Member::Unnamed(i) => i.index.to_string(),
    }
}

fn dedup_state(v: Vec<StateRef>) -> Vec<StateRef> {
    let mut out: Vec<StateRef> = Vec::new();
    for s in v {
        if !out
            .iter()
            .any(|x| x.account == s.account && x.field == s.field)
        {
            out.push(s);
        }
    }
    out.sort_by(|a, b| (&a.account, &a.field).cmp(&(&b.account, &b.field)));
    out
}

fn dedup_sinks(v: Vec<Sink>) -> Vec<Sink> {
    let mut out: Vec<Sink> = Vec::new();
    for s in v {
        if !out.iter().any(|x| x.kind == s.kind && x.target == s.target) {
            out.push(s);
        }
    }
    out
}

fn dedup_spans(v: Vec<Span>) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    for s in v {
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(src: &str) -> Program {
        parse_files(
            &[("programs/demo/src/lib.rs".to_string(), src.to_string())],
            Framework::Native,
            None,
        )
    }

    const SPL_LIKE: &str = r#"
use solana_program::{account_info::{next_account_info, AccountInfo}, entrypoint::ProgramResult, pubkey::Pubkey};

solana_program::entrypoint!(process_instruction);

pub fn process_instruction(program_id: &Pubkey, accounts: &[AccountInfo], input: &[u8]) -> ProgramResult {
    let instruction = DemoInstruction::unpack(input)?;
    match instruction {
        DemoInstruction::Deposit { amount } => {
            process_deposit(program_id, amount, accounts)
        }
        DemoInstruction::Withdraw => {
            process_withdraw(program_id, accounts)
        }
        DemoInstruction::Bad => Err(ProgramError::InvalidInstructionData),
    }
}

fn process_deposit(program_id: &Pubkey, amount: u64, accounts: &[AccountInfo]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    let authority_info = next_account_info(iter)?;
    if !authority_info.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if vault_info.owner != program_id {
        return Err(ProgramError::InvalidAccountOwner);
    }
    let mut vault = Vault::unpack(&vault_info.data.borrow())?;
    vault.total += amount;
    Vault::pack(vault, &mut vault_info.data.borrow_mut())?;
    invoke_signed(&ix, &[vault_info.clone()], &[&[b"vault"]])?;
    Ok(())
}

fn process_withdraw(_program_id: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    let destination = next_account_info(iter)?;
    let fee = 3 * 100 / 100;
    **vault_info.try_borrow_mut_lamports()? -= fee;
    **destination.try_borrow_mut_lamports()? += fee;
    Ok(())
}
"#;

    #[test]
    fn dispatch_enum_yields_one_entry_point_per_arm() {
        let p = parse(SPL_LIKE);
        assert_eq!(p.framework, Framework::Native);
        let names: Vec<&str> = p.entry_points.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["Deposit", "Withdraw", "Bad"]);
        assert!(p.entry_points[0].body_resolved);
        assert_eq!(p.entry_points[0].handler, "process_deposit");
        assert_eq!(
            p.entry_points[0]
                .accounts
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>(),
            vec!["vault_info", "authority_info"]
        );
    }

    #[test]
    fn signer_and_owner_checks_become_constraints() {
        let p = parse(SPL_LIKE);
        let ep = &p.entry_points[0];
        let authority = ep
            .accounts
            .iter()
            .find(|a| a.name == "authority_info")
            .unwrap();
        assert!(authority.is_signer(), "!is_signer must bind the account");
        let vault = ep.accounts.iter().find(|a| a.name == "vault_info").unwrap();
        assert!(
            vault.has(|c| matches!(c, Constraint::Owner { .. })),
            "owner != program_id must bind the owner"
        );
    }

    #[test]
    fn state_write_and_whole_account_pack_are_recorded() {
        let p = parse(SPL_LIKE);
        let ep = &p.entry_points[0];
        assert!(
            ep.writes
                .iter()
                .any(|w| w.account == "vault_info" && w.field == "total"),
            "alias write must land on the account: {:?}",
            ep.writes
        );
        assert!(
            ep.writes
                .iter()
                .any(|w| w.account == "vault_info" && w.field == "*"),
            "X::pack(state, &mut acct.data) is a whole-account write"
        );
        assert!(
            ep.sinks
                .iter()
                .any(|s| matches!(s.kind, SinkKind::InvokeSigned)),
            "invoke_signed must be a sink"
        );
    }

    #[test]
    fn lamport_moves_are_value_sinks() {
        let p = parse(SPL_LIKE);
        let ep = &p.entry_points[1];
        assert_eq!(ep.accounts.len(), 2);
        assert!(
            ep.sinks
                .iter()
                .filter(|s| matches!(s.kind, SinkKind::SystemTransfer))
                .count()
                >= 2,
            "both lamport moves are sinks: {:?}",
            ep.sinks
        );
        assert!(ep.writes.iter().any(|w| w.field == "lamports"));
    }

    #[test]
    fn an_arm_without_a_local_handler_is_unresolved_with_a_reason() {
        let p = parse(SPL_LIKE);
        let bad = &p.entry_points[2];
        assert_eq!(bad.name, "Bad");
        assert!(!bad.body_resolved);
        assert!(
            bad.unknowns
                .iter()
                .any(|u| u.reason.contains("not defined in this tree"))
        );
    }

    #[test]
    fn numeric_tag_dispatch_takes_the_handler_name() {
        let src = r#"
use solana_program::{account_info::{next_account_info, AccountInfo}, entrypoint::ProgramResult};
entrypoint!(process_instruction);
pub fn process_instruction(program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    match data[0] {
        0 => initialize_stream(program_id, accounts, data),
        1 => withdraw_unlocked(program_id, accounts, data),
        _ => Err(ProgramError::InvalidArgument),
    }
}
pub fn initialize_stream(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let payer = next_account_info(iter)?;
    if !payer.is_signer { return Err(ProgramError::MissingRequiredSignature); }
    Ok(())
}
pub fn withdraw_unlocked(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let bob = next_account_info(iter)?;
    let pda = next_account_info(iter)?;
    let rent = next_account_info(iter)?;
    if !bob.is_signer || !bob.is_writable || !pda.is_writable {
        return Err(ProgramError::MissingRequiredSignature);
    }
    let mut sf = unpack_account_data(&pda.data.borrow());
    sf.withdrawn += 1;
    **pda.try_borrow_mut_lamports()? -= 1;
    **bob.try_borrow_mut_lamports()? += 1;
    let _ = rent;
    Ok(())
}
"#;
        let p = parse(src);
        let names: Vec<&str> = p.entry_points.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["initialize_stream", "withdraw_unlocked"]);
        let w = &p.entry_points[1];
        assert_eq!(
            w.accounts
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>(),
            vec!["bob", "pda", "rent"]
        );
        assert!(
            w.sinks
                .iter()
                .any(|s| matches!(s.kind, SinkKind::SystemTransfer))
        );
        assert!(
            w.accounts
                .iter()
                .find(|a| a.name == "bob")
                .unwrap()
                .is_signer()
        );
    }

    #[test]
    fn wrapper_calls_are_followed_to_the_dispatcher() {
        let src = r#"
use solana_program::{account_info::AccountInfo, entrypoint::ProgramResult};
solana_program::entrypoint!(process_instruction);
fn process_instruction(program_id: &Pubkey, accounts: &[AccountInfo], input: &[u8]) -> ProgramResult {
    Processor::process(program_id, accounts, input)
}
pub struct Processor;
impl Processor {
    pub fn process(program_id: &Pubkey, accounts: &[AccountInfo], input: &[u8]) -> ProgramResult {
        Self::process_with_constraints(program_id, accounts, input)
    }
    pub fn process_with_constraints(program_id: &Pubkey, accounts: &[AccountInfo], input: &[u8]) -> ProgramResult {
        match Tag::unpack(input)? {
            Tag::Init => Self::do_init(program_id, accounts),
            Tag::Swap => Self::do_swap(program_id, accounts),
        }
    }
    fn do_init(_p: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {
        let iter = &mut accounts.iter();
        let pool = next_account_info(iter)?;
        if !pool.is_signer { return Err(ProgramError::MissingRequiredSignature); }
        Ok(())
    }
    fn do_swap(_p: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {
        let iter = &mut accounts.iter();
        let pool = next_account_info(iter)?;
        if !pool.is_writable { return Err(ProgramError::InvalidAccountData); }
        Ok(())
    }
}
"#;
        let p = parse(src);
        let names: Vec<&str> = p.entry_points.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["Init", "Swap"]);
        assert!(p.entry_points.iter().all(|e| e.body_resolved));
        assert!(p.entry_points[0].handler.contains("do_init"));
        assert!(p.entry_points[1].accounts[0].writable);
    }

    #[test]
    fn pinocchio_split_first_and_account_view_resolve() {
        let src = r#"
use pinocchio::{account_info::AccountView, program_entrypoint, ProgramResult};
program_entrypoint!(process_instruction);

pub fn process_instruction(_program_id: &Address, accounts: &mut [AccountView], data: &[u8]) -> ProgramResult {
    let (instruction, rest) = data.split_at(1);
    match instruction[0] {
        0 => initialize(accounts, rest),
        1 => transfer(accounts, rest),
        _ => Err(ProgramError::InvalidInstructionData),
    }
}

fn initialize(accounts: &mut [AccountView], _data: &[u8]) -> ProgramResult {
    let (mint, rest) = accounts.split_first().ok_or(ProgramError::NotEnoughAccountKeys)?;
    let (authority, _rest) = rest.split_first().ok_or(ProgramError::NotEnoughAccountKeys)?;
    if !authority.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    if !mint.is_writable() {
        return Err(ProgramError::InvalidAccountData);
    }
    Ok(())
}

fn transfer(accounts: &mut [AccountView], _data: &[u8]) -> ProgramResult {
    let (source, rest) = accounts.split_first().ok_or(ProgramError::NotEnoughAccountKeys)?;
    let (destination, _rest) = rest.split_first().ok_or(ProgramError::NotEnoughAccountKeys)?;
    if !source.is_signer() {
        return Err(ProgramError::MissingRequiredSignature);
    }
    let _ = destination;
    Ok(())
}
"#;
        let p = parse_files(
            &[("programs/token/src/lib.rs".to_string(), src.to_string())],
            Framework::Pinocchio,
            None,
        );
        assert_eq!(p.framework, Framework::Pinocchio);
        let names: Vec<&str> = p.entry_points.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["initialize", "transfer"]);
        let init = &p.entry_points[0];
        assert_eq!(
            init.accounts
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>(),
            vec!["mint", "authority"]
        );
        let authority = init
            .accounts
            .iter()
            .find(|a| a.name == "authority")
            .unwrap();
        assert!(authority.is_signer());
        assert!(
            init.accounts
                .iter()
                .find(|a| a.name == "mint")
                .unwrap()
                .writable
        );
    }

    #[test]
    fn a_library_crate_reports_no_entry_point_and_says_why() {
        let src = r#"
pub struct Transfer<'a> { pub source: &'a AccountView }
impl<'a> Transfer<'a> {
    pub fn transfer(&self, amount: u64) -> ProgramResult { Ok(()) }
}
"#;
        let p = parse_files(
            &[(
                "programs/token/src/instructions/transfer.rs".to_string(),
                src.to_string(),
            )],
            Framework::Pinocchio,
            None,
        );
        assert!(p.entry_points.is_empty());
        assert!(
            p.unknowns
                .iter()
                .any(|u| u.reason.contains("no entry point to examine")),
            "{:?}",
            p.unknowns
        );
    }

    #[test]
    fn pack_state_structs_are_collected() {
        let src = r#"
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Reserve { pub liquidity: Liquidity, pub collateral: Collateral }
#[derive(BorshDeserialize, BorshSerialize)]
pub struct Config { pub admin: Pubkey, pub fee: u64 }
pub struct NotState { pub x: u64 }
pub fn process_instruction(_p: &Pubkey, _a: &[AccountInfo], _d: &[u8]) -> ProgramResult { Ok(()) }
"#;
        let p = parse(src);
        let names: Vec<&str> = p.state_types.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"Reserve"));
        assert!(names.contains(&"Config"));
        assert!(!names.contains(&"NotState"));
    }

    #[test]
    fn a_wildcard_invalid_tag_arm_is_not_an_instruction() {
        let src = r#"
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {
    match data[0] {
        0 => go(accounts),
        _ => Err(ProgramError::InvalidArgument),
    }
}
fn go(accounts: &[AccountInfo]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let a = next_account_info(iter)?;
    if !a.is_signer { return Err(ProgramError::MissingRequiredSignature); }
    Ok(())
}
"#;
        let p = parse(src);
        assert_eq!(p.entry_points.len(), 1);
        assert_eq!(p.entry_points[0].name, "go");
    }

    #[test]
    fn require_macros_become_guards() {
        let src = r#"
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let owner = next_account_info(iter)?;
    require!(owner.is_signer, ErrorCode::Unauthorized);
    Ok(())
}
"#;
        let p = parse(src);
        let ep = &p.entry_points[0];
        assert!(ep.guards.iter().any(|g| g.kind == GuardKind::Signer));
        assert!(ep.accounts[0].is_signer());
    }

    #[test]
    fn a_raw_c_entrypoint_is_reported_not_guessed() {
        let src = r#"
#[no_mangle]
pub unsafe extern "C" fn entrypoint(input: *mut u8) -> u64 {
    let (program_id, accounts, instruction_data) = deserialize(input);
    unsafe { handle(program_id, accounts, instruction_data) }
}
unsafe fn handle(_p: &Pubkey, _a: &[AccountInfo], _d: &[u8]) -> u64 { 0 }
"#;
        let p = parse(src);
        assert_eq!(p.entry_points.len(), 1);
        let ep = &p.entry_points[0];
        assert_eq!(ep.name, "entrypoint");
        assert!(
            !ep.body_resolved,
            "a hand-deserialised entrypoint is not resolved"
        );
        assert!(
            ep.unknowns
                .iter()
                .any(|u| u.reason.contains("raw C entrypoint")),
            "{:?}",
            ep.unknowns
        );
    }

    #[test]
    fn an_unimplemented_arm_says_so() {
        let src = r#"
pub fn process_instruction(_p: &Pubkey, _a: &[AccountInfo], input: &[u8]) -> ProgramResult {
    match Tag::unpack(input)? {
        Tag::Done => unimplemented!(),
        Tag::Other => Ok(()),
    }
}
"#;
        let p = parse(src);
        assert_eq!(p.entry_points.len(), 2);
        assert!(
            p.entry_points[0]
                .unknowns
                .iter()
                .any(|u| u.reason.contains("unimplemented!()")),
            "{:?}",
            p.entry_points[0].unknowns
        );
        assert!(!p.entry_points[0].body_resolved);
    }

    #[test]
    fn determinism_and_round_trip() {
        let a = parse(SPL_LIKE);
        let b = parse(SPL_LIKE);
        let ja = serde_json::to_string(&a).unwrap();
        let jb = serde_json::to_string(&b).unwrap();
        assert_eq!(ja, jb, "two runs must be byte-identical");
        let back: Program = serde_json::from_str(&ja).unwrap();
        // `sources` is `#[serde(skip)]` on purpose (`--dump-ir` is the IR, not a
        // copy of the target's source), so compare everything else.
        assert_eq!(a.entry_points, back.entry_points);
        assert_eq!(a.state_types, back.state_types);
        assert_eq!(a.files, back.files);
        assert_eq!(a.loc, back.loc);
    }

    // ------------------------------------------------------------------
    // R3 B6: the survivors of run `46886848519` (shard 3, this file)
    // ------------------------------------------------------------------

    fn nfn(name: &str, impl_ty: Option<&str>, module: &[&str], params: &[(&str, &str)]) -> FnDef {
        FnDef {
            file: "src/lib.rs".into(),
            module: module.iter().map(|s| s.to_string()).collect(),
            name: name.into(),
            impl_ty: impl_ty.map(str::to_string),
            params: params
                .iter()
                .map(|(n, t)| (n.to_string(), t.to_string()))
                .collect(),
            returns: Returns::Nothing,
            block: syn::parse_quote!({}),
            span: Span::new("src/lib.rs", 1, 1),
        }
    }

    fn model_of(fns: Vec<FnDef>) -> Model {
        Model {
            fns,
            ..Model::default()
        }
    }

    fn call_to(segs: &[&str]) -> CallPath {
        CallPath {
            node: 0,
            segments: segs.iter().map(|s| s.to_string()).collect(),
            args: Vec::new(),
        }
    }

    fn acct(name: &str) -> AccountParam {
        AccountParam {
            name: name.into(),
            kind: AccountKind::AccountInfo,
            writable: false,
            optional: false,
            constraints: Vec::new(),
            span: Span::new("src/lib.rs", 1, 1),
        }
    }

    fn guard(kind: GuardKind, detail: &str) -> Guard {
        Guard {
            kind,
            detail: detail.into(),
            span: Span::new("src/lib.rs", 1, 1),
        }
    }

    fn pat(s: &str) -> Pat {
        let e: syn::Expr = syn::parse_str(&format!("match 0 {{ {s} => {{}} }}")).unwrap();
        let Expr::Match(m) = e else {
            panic!("not a match");
        };
        m.arms.into_iter().next().unwrap().pat
    }

    #[test]
    fn module_prefix_reads_the_module_path_out_of_a_file_path() {
        assert_eq!(
            module_prefix("programs/x/src/instructions/transfer.rs"),
            vec!["instructions".to_string(), "transfer".to_string()]
        );
        assert_eq!(module_prefix("src/state/mod.rs"), vec!["state".to_string()]);
        assert!(module_prefix("src/lib.rs").is_empty());
        assert_eq!(
            module_prefix("src//transfer.rs"),
            vec!["transfer".to_string()]
        );
        assert!(module_prefix("programs\\x\\src\\lib.rs").is_empty());
    }

    #[test]
    fn module_ends_with_matches_only_a_real_suffix() {
        let m = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<String>>();
        assert!(module_ends_with(&m(&["a", "b"]), &m(&["b"])));
        assert!(module_ends_with(&m(&["a", "b"]), &m(&["a", "b"])));
        assert!(!module_ends_with(&m(&["a"]), &m(&["b"])));
        assert!(!module_ends_with(&m(&["a"]), &m(&["a", "b"])));
        assert!(!module_ends_with(&m(&["a", "b"]), &m(&["a"])));
    }

    #[test]
    fn has_repr_c_needs_a_repr_attribute_mentioning_c() {
        let repr_c: Vec<syn::Attribute> = vec![syn::parse_quote!(#[repr(C)])];
        assert!(has_repr_c(&repr_c));
        let copy: Vec<syn::Attribute> = vec![syn::parse_quote!(#[derive(Copy)])];
        assert!(!has_repr_c(&copy), "a derive is not a repr");
        let repr_u8: Vec<syn::Attribute> = vec![syn::parse_quote!(#[repr(u8)])];
        assert!(!has_repr_c(&repr_u8));
    }

    #[test]
    fn pat_label_reads_every_arm_shape() {
        assert_eq!(pat_label(&pat("Tag::Init")), Some("Init".to_string()));
        assert_eq!(
            pat_label(&pat("Tag::Init(x)")),
            Some("Init".to_string()),
            "a tuple-struct arm is labelled by its variant"
        );
        assert_eq!(pat_label(&pat("0")), Some("0".to_string()));
        assert_eq!(
            pat_labels(&pat("(Tag::A | Tag::B)")),
            [Some("A".to_string()), Some("B".to_string())]
        );
        assert_eq!(pat_label(&pat("other")), Some("other".to_string()));
        assert_eq!(pat_label(&pat("_")), Some("_".to_string()));
    }

    #[test]
    fn pat_name_reads_the_binding() {
        assert_eq!(pat_name(&pat("x")), "x");
        assert_eq!(pat_name(&pat("_")), "_");
    }

    #[test]
    fn binding_name_looks_through_a_tuple_struct_pattern() {
        assert_eq!(binding_name(&pat("Some(x)")), Some("x".to_string()));
        assert_eq!(binding_name(&pat("(a, b)")), Some("a".to_string()));
        assert_eq!(binding_name(&pat("a")), Some("a".to_string()));
        assert_eq!(binding_name(&pat("_")), None);
    }

    #[test]
    fn param_kind_reads_each_identity_spelling() {
        assert_eq!(param_kind("u64"), ParamKind::Numeric);
        assert_eq!(param_kind("&u128"), ParamKind::Numeric);
        assert_eq!(param_kind("Pubkey"), ParamKind::Identity);
        assert_eq!(param_kind("Address"), ParamKind::Identity);
        assert_eq!(param_kind("&Key"), ParamKind::Identity);
        assert_eq!(param_kind("Vec<u8>"), ParamKind::Other);
    }

    #[test]
    fn short_truncates_only_past_the_detail_limit() {
        assert_eq!(short("a"), "a");
        assert_eq!(short("  a   b "), "a b");
        let at_limit = "a".repeat(MAX_DETAIL);
        assert_eq!(short(&at_limit), at_limit, "the limit itself is not cut");
        let over = "a".repeat(MAX_DETAIL + 1);
        let cut = short(&over);
        assert!(cut.ends_with('…'), "{cut}");
        assert_eq!(cut.chars().count(), MAX_DETAIL + 1);
    }

    #[test]
    fn contains_mul_walks_both_sides_of_a_binary_expression() {
        let e = |s: &str| -> Expr { syn::parse_str(s).unwrap() };
        assert!(contains_mul(&e("a * b")));
        assert!(contains_mul(&e("(a * b)")));
        assert!(contains_mul(&e("x * y / z")));
        assert!(contains_mul(&e("x / (y * z)")));
        assert!(!contains_mul(&e("a / b")));
        assert!(!contains_mul(&e("a")));
    }

    #[test]
    fn dedup_state_keeps_one_entry_per_account_and_field() {
        let s = |account: &str, field: &str| StateRef {
            account: account.into(),
            field: field.into(),
            span: Span::new("src/lib.rs", 1, 1),
        };
        let out = dedup_state(vec![
            s("vault", "total"),
            s("vault", "total"),
            s("vault", "fee"),
        ]);
        assert_eq!(out.len(), 2, "{out:?}");
    }

    #[test]
    fn dedup_sinks_keeps_one_entry_per_kind_and_target() {
        let s = |target: &str| Sink {
            kind: SinkKind::Invoke,
            target: target.into(),
            authority_signer: None,
            uses_signer_seeds: false,
            span: Span::new("src/lib.rs", 1, 1),
            args: Vec::new(),
        };
        let out = dedup_sinks(vec![s("a"), s("a"), s("b")]);
        assert_eq!(out.len(), 2, "{out:?}");
        assert_eq!(out[0].target, "a");
    }

    #[test]
    fn dedup_spans_keeps_each_span_once() {
        let a = Span::new("src/lib.rs", 3, 3);
        let b = Span::new("src/lib.rs", 4, 4);
        let out = dedup_spans(vec![a.clone(), a.clone(), b.clone()]);
        assert_eq!(out, vec![a, b]);
    }

    #[test]
    fn collect_impl_traits_sees_through_modules() {
        let ast = syn::parse_file(
            "mod inner { impl Pack for Reserve {} }\nimpl Zone for Config {}\nimpl Other {}\n",
        )
        .unwrap();
        let mut model = Model::default();
        collect_impl_traits(&ast.items, &mut model);
        assert!(
            model.impl_traits["Reserve"].contains("Pack"),
            "a nested module is walked: {:?}",
            model.impl_traits
        );
        assert!(model.impl_traits["Config"].contains("Zone"));
        assert!(
            !model.impl_traits.contains_key("Other"),
            "an inherent impl is not a trait impl"
        );
    }

    #[test]
    fn collect_items_sees_a_program_inside_modules() {
        let src = r#"
mod program {
    use super::*;
    pub fn run(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
        let iter = &mut accounts.iter();
        let vault = next_account_info(iter)?;
        **vault.try_borrow_mut_lamports()? -= 1;
        Ok(())
    }
}
mod ebpf {
    use super::*;
    entrypoint!(run);
}
"#;
        let p = parse(src);
        assert_eq!(p.entry_points.len(), 1, "{:?}", p.unknowns);
        assert_eq!(p.entry_points[0].name, "run");
    }

    #[test]
    fn a_state_module_makes_its_structs_state() {
        let p = parse_files(
            &[(
                "src/state/mod.rs".to_string(),
                "pub struct Reserve { pub liquidity: u64 }".to_string(),
            )],
            Framework::Native,
            None,
        );
        assert!(
            p.state_types.iter().any(|s| s.name == "Reserve"),
            "a struct in a `state` module is program state: {:?}",
            p.state_types
        );
    }

    #[test]
    fn an_impl_pack_alone_makes_a_struct_state() {
        let src = r#"
pub struct Reserve { pub liquidity: u64 }
impl Pack for Reserve {}
"#;
        let p = parse(src);
        assert!(
            p.state_types.iter().any(|s| s.name == "Reserve"),
            "`impl Pack` is state: {:?}",
            p.state_types
        );
    }

    #[test]
    fn only_the_named_entry_function_is_an_entry_point() {
        let src = r#"
entrypoint!(run);
pub fn run(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault = next_account_info(iter)?;
    **vault.try_borrow_mut_lamports()? -= 1;
    Ok(())
}
pub fn helper(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult { Ok(()) }
"#;
        let p = parse(src);
        let names: Vec<&str> = p.entry_points.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["run"],
            "only the macro target is the entry point"
        );
    }

    #[test]
    fn a_crate_without_an_entrypoint_has_none() {
        let p = parse("pub fn helper(x: u64) -> u64 { x }");
        assert!(
            p.entry_points.is_empty(),
            "a one-parameter helper is not an entry point: {:?}",
            p.entry_points
        );
    }

    #[test]
    fn is_raw_entry_needs_the_runtime_signature() {
        assert!(is_raw_entry(&nfn(
            "entrypoint",
            None,
            &[],
            &[("input", "*mut u8")]
        )));
        assert!(!is_raw_entry(&nfn(
            "entrypoint",
            None,
            &[],
            &[("program_id", "&Pubkey"), ("accounts", "&[AccountInfo]"),]
        )));
        assert!(!is_raw_entry(&nfn("other", None, &[], &[("input", "u64")])));
        assert!(is_raw_entry(&nfn(
            "handle",
            None,
            &[],
            &[("input", "*mut u8")]
        )));
        assert!(
            is_raw_entry(&nfn("entrypoint", None, &[], &[])),
            "a parameterless `entrypoint` reads the raw input buffer"
        );
    }

    #[test]
    fn is_entry_signature_needs_two_arguments_and_both_shapes() {
        let ok = nfn(
            "f",
            None,
            &[],
            &[("accounts", "&[AccountInfo]"), ("data", "&[u8]")],
        );
        assert!(is_entry_signature(&ok));
        assert!(!is_entry_signature(&nfn(
            "f",
            None,
            &[],
            &[("data", "&[u8]")]
        )));
        assert!(!is_entry_signature(&nfn("f", None, &[], &[])));
        let no_bytes = nfn(
            "f",
            None,
            &[],
            &[("accounts", "&[AccountInfo]"), ("data", "u64")],
        );
        assert!(!is_entry_signature(&no_bytes));
        let no_accounts = nfn("f", None, &[], &[("data", "&[u8]"), ("x", "u64")]);
        assert!(!is_entry_signature(&no_accounts));
        let view = nfn(
            "f",
            None,
            &[],
            &[("accounts", "&mut [AccountView]"), ("data", "&[u8]")],
        );
        assert!(is_entry_signature(&view));
    }

    #[test]
    fn params_of_drops_the_runtime_arguments() {
        let f = nfn(
            "f",
            None,
            &[],
            &[
                ("program_id", "&Pubkey"),
                ("accounts", "&[AccountInfo]"),
                ("data", "&[u8]"),
                ("_input", "&[u8]"),
                ("blob", "&[u8]"),
                ("acct", "&AccountInfo"),
                ("view", "&AccountView"),
                ("amount", "u64"),
            ],
        );
        let params = params_of(&f);
        let names: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["amount"]);
    }

    #[test]
    fn a_typed_account_binding_is_still_an_account() {
        let src = r#"
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info: &AccountInfo = next_account_info(iter)?;
    **vault_info.try_borrow_mut_lamports()? -= 1;
    Ok(())
}
"#;
        let p = parse(src);
        assert_eq!(
            p.entry_points[0]
                .accounts
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>(),
            vec!["vault_info"],
            "a `let x: T` binding is an account binding"
        );
    }

    #[test]
    fn resolve_call_prefers_the_named_impl_and_the_module_suffix() {
        let m = model_of(vec![
            nfn("update", Some("A"), &[], &[("amount", "u64")]),
            nfn("update", Some("B"), &[], &[("amount", "u64")]),
            nfn("run", None, &["utils"], &[]),
            nfn("run", None, &["other"], &[]),
            nfn("only", None, &["utils"], &[]),
        ]);
        assert_eq!(
            resolve_call(&m, &call_to(&["Self", "update"]), Some("A")),
            Some(0),
            "Self::update is the caller's impl"
        );
        assert_eq!(
            resolve_call(&m, &call_to(&["B", "update"]), Some("A")),
            Some(1),
            "Ty::update is that type's method, not the caller's"
        );
        assert_eq!(
            resolve_call(&m, &call_to(&["utils", "run"]), None),
            Some(2),
            "a module path resolves by its suffix"
        );
        assert_eq!(
            resolve_call(&m, &call_to(&["bogus", "only"]), None),
            Some(4),
            "a unique free function resolves even from a wrong module prefix"
        );
    }

    #[test]
    fn unique_method_refuses_to_guess() {
        let m = model_of(vec![
            nfn("other", Some("A"), &[], &[]),
            nfn("m", None, &[], &[]),
            nfn("m", Some("C"), &[], &[]),
        ]);
        assert_eq!(
            unique_method(&m, "m"),
            Some(2),
            "a free function of that name is not a method"
        );
        assert_eq!(unique_method(&m, "absent"), None);
        let two = model_of(vec![
            nfn("m", Some("A"), &[], &[]),
            nfn("m", Some("B"), &[], &[]),
        ]);
        assert_eq!(unique_method(&two, "m"), None, "two methods stay ambiguous");
    }

    #[test]
    fn merge_keeps_the_sticky_flags() {
        let mut dst = Effects::default();
        let src = Effects {
            uses_remaining_accounts: true,
            body_missing: true,
            ..Effects::default()
        };
        merge(&mut dst, src);
        assert!(dst.uses_remaining_accounts);
        assert!(dst.body_missing);
    }

    #[test]
    fn apply_constraints_turns_guards_into_constraints() {
        let mut accounts = vec![acct("vault"), acct("other"), acct("third")];
        let mut writable = BTreeSet::new();
        writable.insert("other".to_string());
        let effects = Effects {
            guards: vec![
                guard(GuardKind::Other, "vault.writable"),
                guard(GuardKind::Signer, "vault.is_signer()"),
                guard(GuardKind::KeyEq, "vault.key == expected"),
                guard(GuardKind::Signer, "third.writable"),
            ],
            writable,
            ..Effects::default()
        };
        apply_constraints(&effects, &mut accounts);
        assert!(
            accounts[0].writable,
            "a `.writable` guard marks the account"
        );
        assert_eq!(
            accounts[0]
                .constraints
                .iter()
                .filter(|c| matches!(c, Constraint::Mut))
                .count(),
            1,
            "`mut` is not added twice: {:?}",
            accounts[0].constraints
        );
        assert!(accounts[0].is_signer());
        assert!(
            accounts[0].has(|c| matches!(c, Constraint::Address { .. })),
            "{:?}",
            accounts[0].constraints
        );
        assert!(
            accounts[1].writable,
            "the writable set marks its own account"
        );
        assert!(
            accounts[2].is_signer() && !accounts[2].writable,
            "only an `Other` guard with a `.writable` detail marks the account: {:?}",
            accounts[2]
        );
    }

    fn accounts_and_write_src() -> &'static str {
        r#"
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    let mut vault = Vault::unpack(&vault_info.data.borrow())?;
    vault.total = 1;
    Vault::pack(vault, &mut vault_info.data.borrow_mut())?;
    Ok(())
}
#[repr(C)]
pub struct Vault { pub total: u64 }
"#
    }

    #[test]
    fn a_handler_with_accounts_and_writes_is_not_reported_as_factless() {
        let p = parse(accounts_and_write_src());
        let ep = &p.entry_points[0];
        assert!(
            !ep.unknowns
                .iter()
                .any(|u| u.reason.contains("produces no facts")),
            "{:?}",
            ep.unknowns
        );
    }

    #[test]
    fn an_entry_point_that_reads_accounts_and_does_nothing_is_not_factless() {
        let src = r#"
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let _vault = next_account_info(iter)?;
    Ok(())
}
"#;
        let p = parse(src);
        let ep = &p.entry_points[0];
        assert_eq!(ep.accounts.len(), 1);
        assert!(
            !ep.unknowns
                .iter()
                .any(|u| u.reason.contains("produces no facts")),
            "the account list alone is a fact: {:?}",
            ep.unknowns
        );
    }

    #[test]
    fn a_lamport_move_through_a_call_is_a_write() {
        let src = r#"
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    **lamports_of(vault_info).borrow_mut_lamports() -= 1;
    Ok(())
}
fn lamports_of<'a>(a: &'a AccountInfo) -> &'a AccountInfo { a }
"#;
        let p = parse(src);
        assert!(
            p.entry_points[0]
                .writes
                .iter()
                .any(|w| w.account == "vault_info" && w.field == "lamports"),
            "the left-hand text carries the account: {:?}",
            p.entry_points[0].writes
        );
    }

    fn deep_chain(levels: usize) -> String {
        let mut s = String::from(
            r#"
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    a1(accounts)
}
"#,
        );
        for i in 1..=levels {
            let body = if i == 2 {
                "let iter = &mut accounts.iter(); let v = next_account_info(iter)?; let mut st = Vault::unpack(&v.data.borrow())?; st.near = 1; a3(accounts)".to_string()
            } else if i == levels {
                "let iter = &mut accounts.iter(); let v = next_account_info(iter)?; let mut st = Vault::unpack(&v.data.borrow())?; st.deep = 1; Ok(())".to_string()
            } else {
                format!("a{}(accounts)", i + 1)
            };
            s.push_str(&format!(
                "fn a{i}(accounts: &[AccountInfo]) -> ProgramResult {{ {body} }}\n"
            ));
        }
        s.push_str("#[repr(C)]\npub struct Vault { pub near: u64, pub deep: u64 }\n");
        s
    }

    #[test]
    fn callee_depth_stops_the_walk_at_the_limit() {
        let p = parse(&deep_chain(6));
        let ep = &p.entry_points[0];
        assert!(
            ep.writes.iter().any(|w| w.field == "near"),
            "a write two frames down is found: {:?}",
            ep.writes
        );
        assert!(
            !ep.writes.iter().any(|w| w.field == "deep"),
            "the sixth frame is past the callee depth: {:?}",
            ep.writes
        );
    }

    #[test]
    fn field_chain_unwraps_the_parenthesised_forms() {
        let src = r#"
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault = next_account_info(iter)?;
    (*vault).total_deref = 1;
    (&vault).total_ref = 1;
    ((vault)).total_paren = 1;
    (-vault).total_neg = 1;
    Ok(())
}
"#;
        let p = parse(src);
        let ep = &p.entry_points[0];
        let fields: Vec<&str> = ep.writes.iter().map(|w| w.field.as_str()).collect();
        assert!(fields.contains(&"total_deref"), "{fields:?}");
        assert!(fields.contains(&"total_ref"), "{fields:?}");
        assert!(fields.contains(&"total_paren"), "{fields:?}");
        assert!(!fields.contains(&"total_neg"), "a negation is not a deref");
    }

    #[test]
    fn a_plain_assignment_is_a_write() {
        let src = r#"
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    let mut vault = Vault::unpack(&vault_info.data.borrow())?;
    vault.total = 1;
    Ok(())
}
#[repr(C)]
pub struct Vault { pub total: u64 }
"#;
        let p = parse(src);
        assert!(
            p.entry_points[0]
                .writes
                .iter()
                .any(|w| w.account == "vault_info" && w.field == "total"),
            "{:?}",
            p.entry_points[0].writes
        );
    }

    #[test]
    fn borrow_mut_lamports_without_try_is_still_a_lamport_move() {
        let src = r#"
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    **vault_info.borrow_mut_lamports() -= 1;
    Ok(())
}
"#;
        let p = parse(src);
        assert!(
            p.entry_points[0]
                .writes
                .iter()
                .any(|w| w.field == "lamports"),
            "{:?}",
            p.entry_points[0].writes
        );
    }

    #[test]
    fn a_borrow_mut_data_call_marks_the_account_writable() {
        let src = r#"
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    let data = vault_info.try_borrow_mut_data()?;
    let _ = data;
    Ok(())
}
"#;
        let p = parse(src);
        assert!(
            p.entry_points[0].accounts[0].writable,
            "a mutable borrow of the data needs a writable account"
        );
    }

    #[test]
    fn a_lamports_method_call_is_a_sink_on_its_own() {
        let src = r#"
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    vault_info.try_borrow_mut_lamports()?;
    Ok(())
}
"#;
        let p = parse(src);
        let ep = &p.entry_points[0];
        assert!(
            ep.writes.iter().any(|w| w.field == "lamports"),
            "{:?}",
            ep.writes
        );
        assert!(
            ep.sinks
                .iter()
                .any(|s| matches!(s.kind, SinkKind::SystemTransfer)),
            "{:?}",
            ep.sinks
        );
    }

    #[test]
    fn invoke_signed_is_signed_and_invoke_is_not() {
        let src = r#"
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    invoke_signed(&ix, accounts, &[])?;
    invoke(&ix2, accounts)?;
    Ok(())
}
"#;
        let p = parse(src);
        let ep = &p.entry_points[0];
        let signed = ep
            .sinks
            .iter()
            .find(|s| s.kind == SinkKind::InvokeSigned)
            .expect("invoke_signed sink");
        assert!(signed.uses_signer_seeds);
        let plain = ep
            .sinks
            .iter()
            .find(|s| s.kind == SinkKind::Invoke)
            .expect("invoke sink");
        assert!(!plain.uses_signer_seeds);
    }

    fn native_arith(body: &str) -> Vec<ArithSite> {
        let src = format!(
            r#"
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {{
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    let mut vault = Vault::unpack(&vault_info.data.borrow())?;
    {body}
    Ok(())
}}
#[repr(C)]
pub struct Vault {{ pub total: u64 }}
"#
        );
        parse(&src).entry_points[0].arith.clone()
    }

    fn div_mul(a: &[ArithSite]) -> usize {
        a.iter().filter(|x| x.kind == ArithKind::DivMul).count()
    }

    #[test]
    fn a_quotient_that_is_multiplied_is_a_div_mul_in_every_written_form() {
        // Operator form, quotient on the left and on the right.
        assert_eq!(
            div_mul(&native_arith("let x = (vault.total / 3) * 2; let _ = x;")),
            1
        );
        assert_eq!(
            div_mul(&native_arith("let x = 2 * (vault.total / 3); let _ = x;")),
            1
        );
        // Method-chain form.
        assert_eq!(
            div_mul(&native_arith(
                "let x = vault.total.checked_div(3).unwrap().checked_mul(2); let _ = x;"
            )),
            1
        );
        // Negatives: a multiplication with no quotient, a quotient that is not
        // multiplied, and a non-multiplying method on a quotient.
        assert_eq!(
            div_mul(&native_arith("let x = vault.total * 2; let _ = x;")),
            0
        );
        assert_eq!(
            div_mul(&native_arith(
                "let x = vault.total.checked_mul(2); let _ = x;"
            )),
            0
        );
        assert_eq!(
            div_mul(&native_arith("let x = (vault.total / 3) + 2; let _ = x;")),
            0
        );
        assert_eq!(
            div_mul(&native_arith(
                "let x = vault.total.checked_div(3).unwrap().min(2); let _ = x;"
            )),
            0
        );
    }

    #[test]
    fn a_written_account_gets_exactly_one_mut_constraint() {
        let p = parse(SPL_LIKE);
        let mut writable = 0;
        for ep in &p.entry_points {
            for a in &ep.accounts {
                let muts = a
                    .constraints
                    .iter()
                    .filter(|c| matches!(c, Constraint::Mut))
                    .count();
                if a.writable {
                    writable += 1;
                    assert_eq!(muts, 1, "{} in {}", a.name, ep.name);
                } else {
                    assert_eq!(muts, 0, "{} in {}", a.name, ep.name);
                }
            }
        }
        assert!(writable > 0, "the fixture writes an account");
    }

    #[test]
    fn dedup_keeps_distinct_targets_and_drops_exact_repeats() {
        let sink = |kind: SinkKind, target: &str, line: u32| Sink {
            kind,
            target: target.into(),
            authority_signer: None,
            uses_signer_seeds: false,
            span: crate::span::Span::new("a.rs", line, line),
            args: Vec::new(),
        };
        let out = dedup_sinks(vec![
            sink(SinkKind::Invoke, "a", 1),
            sink(SinkKind::Invoke, "a", 2),
            sink(SinkKind::Invoke, "b", 3),
            sink(SinkKind::InvokeSigned, "a", 4),
        ]);
        let got: Vec<(SinkKind, &str)> = out
            .iter()
            .map(|s| (s.kind.clone(), s.target.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                (SinkKind::Invoke, "a"),
                (SinkKind::Invoke, "b"),
                (SinkKind::InvokeSigned, "a")
            ]
        );
    }

    #[test]
    fn division_and_multiplication_sites_are_classified() {
        let src = r#"
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    let mut vault = Vault::unpack(&vault_info.data.borrow())?;
    let rate = vault.total / 2;
    let scaled = vault.total * 2 / 3;
    let _ = (rate, scaled);
    Ok(())
}
#[repr(C)]
pub struct Vault { pub total: u64 }
"#;
        let p = parse(src);
        let arith = &p.entry_points[0].arith;
        let plain = arith
            .iter()
            .find(|a| a.kind == ArithKind::Div)
            .expect("a plain division site");
        assert_eq!(
            plain.lhs,
            Some("total".to_string()),
            "the left field of the division is recorded"
        );
        assert!(
            arith.iter().any(|a| a.kind == ArithKind::MulDiv),
            "a multiplication inside a division is a mul-div: {arith:?}"
        );
    }

    #[test]
    fn a_cast_is_an_arith_site() {
        let src = r#"
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    let mut vault = Vault::unpack(&vault_info.data.borrow())?;
    let widened = vault.total as u128;
    let _ = widened;
    Ok(())
}
#[repr(C)]
pub struct Vault { pub total: u64 }
"#;
        let p = parse(src);
        assert!(
            p.entry_points[0]
                .arith
                .iter()
                .any(|a| a.kind == ArithKind::Cast),
            "{:?}",
            p.entry_points[0].arith
        );
    }

    #[test]
    fn key_and_owner_comparisons_become_guards_on_either_side() {
        let src = r#"
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    let expected = Pubkey::default();
    if vault_info.key != expected {
        return Err(ProgramError::InvalidArgument);
    }
    if vault_info.owner != program_id {
        return Err(ProgramError::InvalidAccountOwner);
    }
    if vault_info.total != 0 {
        return Err(ProgramError::InvalidArgument);
    }
    Ok(())
}
"#;
        let p = parse(src);
        let guards = &p.entry_points[0].guards;
        assert!(
            guards
                .iter()
                .any(|g| g.kind == GuardKind::KeyEq && g.detail.contains("key")),
            "a key comparison is a key guard: {guards:?}"
        );
        assert!(
            guards
                .iter()
                .any(|g| g.kind == GuardKind::OwnerEq && g.detail.contains("owner")),
            "an owner comparison is an owner guard: {guards:?}"
        );
        assert!(
            !guards.iter().any(|g| g.detail.contains("total")),
            "a comparison on an ordinary field is not a guard: {guards:?}"
        );
    }

    #[test]
    fn a_require_on_a_key_is_a_key_guard() {
        let src = r#"
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    require!(vault_info.key == expected, ErrorCode::Bad);
    Ok(())
}
"#;
        let p = parse(src);
        assert!(
            p.entry_points[0]
                .guards
                .iter()
                .any(|g| g.kind == GuardKind::KeyEq && g.detail.contains("key")),
            "{:?}",
            p.entry_points[0].guards
        );
    }

    #[test]
    fn a_field_read_through_an_alias_is_a_read() {
        let src = r#"
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    let state = &vault_info;
    let total = state.total;
    let _ = total;
    Ok(())
}
"#;
        let p = parse(src);
        assert!(
            p.entry_points[0]
                .reads
                .iter()
                .any(|r| r.account == "vault_info" && r.field == "total"),
            "{:?}",
            p.entry_points[0].reads
        );
    }

    #[test]
    fn remaining_accounts_is_only_flagged_when_it_is_used() {
        let used = r#"
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let extra = remaining_accounts;
    let _ = extra;
    Ok(())
}
"#;
        assert!(parse(used).entry_points[0].uses_remaining_accounts);
        let plain = parse(SPL_LIKE);
        assert!(
            !plain.entry_points[0].uses_remaining_accounts,
            "an ordinary path is not `remaining_accounts`"
        );
    }

    fn ex(src: &str) -> Expr {
        syn::parse_str(src).unwrap()
    }

    fn method(src: &str) -> syn::ExprMethodCall {
        match ex(src) {
            Expr::MethodCall(m) => m,
            other => panic!("not a method call: {other:?}"),
        }
    }

    fn mac(src: &str) -> syn::Macro {
        match ex(src) {
            Expr::Macro(m) => m.mac,
            other => panic!("not a macro: {other:?}"),
        }
    }

    fn text(e: &Expr) -> String {
        e.to_token_stream().to_string().replace(' ', "")
    }

    #[test]
    fn lamports_field_receiver_sees_only_a_lamports_field() {
        let m = method("vault.lamports.borrow_mut()");
        assert_eq!(
            lamports_field_receiver(&m).map(text).as_deref(),
            Some("vault")
        );
        let m = method("(&vault.lamports).borrow_mut()");
        assert_eq!(
            lamports_field_receiver(&m).map(text).as_deref(),
            Some("vault")
        );
        let m = method("vault.data.borrow_mut()");
        assert!(lamports_field_receiver(&m).is_none());
        let m = method("vault.borrow_mut()");
        assert!(lamports_field_receiver(&m).is_none());
    }

    #[test]
    fn strip_refs_peels_references_parentheses_and_dereferences_only() {
        assert_eq!(text(strip_refs(&ex("&vault"))), "vault");
        assert_eq!(text(strip_refs(&ex("(vault)"))), "vault");
        assert_eq!(text(strip_refs(&ex("*vault"))), "vault");
        assert_eq!(text(strip_refs(&ex("&*(vault)"))), "vault");
        assert_eq!(text(strip_refs(&ex("-vault"))), "-vault");
        assert_eq!(text(strip_refs(&ex("!vault"))), "!vault");
    }

    #[test]
    fn macro_requires_signer_only_when_the_condition_demands_one() {
        assert!(macro_requires_signer(&mac("require!(authority.is_signer)")));
        assert!(!macro_requires_signer(&mac(
            "require!(!authority.is_signer, ProgramError::MissingRequiredSignature)"
        )));
        assert!(!macro_requires_signer(&mac(
            "require!(authority.is_signer == false)"
        )));
        assert!(macro_requires_signer(&mac("require!()")));
    }

    #[test]
    fn field_chain_rejects_multi_segment_paths() {
        assert_eq!(
            FxScan::field_chain(&ex("vault.owner")),
            Some(("vault".to_string(), vec!["owner".to_string()]))
        );
        assert_eq!(
            FxScan::field_chain(&ex("vault")),
            Some(("vault".to_string(), vec![]))
        );
        assert_eq!(FxScan::field_chain(&ex("crate::vault.owner")), None);
        assert_eq!(FxScan::field_chain(&ex("a::vault")), None);
    }

    #[test]
    fn stmt_has_match_detects_a_match_statement() {
        let block: syn::Block = syn::parse_str("{ match x { 0 => a(), _ => b() } }").unwrap();
        assert!(stmt_has_match(&block.stmts[0]));
        let block: syn::Block = syn::parse_str("{ let y = 1; }").unwrap();
        assert!(!stmt_has_match(&block.stmts[0]));
    }

    const WRAPPER_DISPATCH: &str = r#"
use solana_program::{account_info::{next_account_info, AccountInfo}, entrypoint::ProgramResult, pubkey::Pubkey};
solana_program::entrypoint!(process_instruction);
pub fn process_instruction(program_id: &Pubkey, accounts: &[AccountInfo], input: &[u8]) -> ProgramResult {
    check(program_id, accounts)
}
fn check(program_id: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    let authority_info = next_account_info(iter)?;
    if !authority_info.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    dispatch(program_id, accounts, 0)
}
fn dispatch(program_id: &Pubkey, accounts: &[AccountInfo], tag: u8) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    let authority_info = next_account_info(iter)?;
    if vault_info.owner != program_id {
        return Err(ProgramError::InvalidAccountOwner);
    }
    match tag {
        0 => deposit(program_id, accounts),
        1 => withdraw(program_id, accounts),
        _ => Err(ProgramError::InvalidInstructionData),
    };
    if !authority_info.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    Ok(())
}
fn deposit(_p: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    let authority_info = next_account_info(iter)?;
    let mut data = vault_info.data.borrow_mut();
    data[0] = 1;
    Ok(())
}
fn withdraw(_p: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    let authority_info = next_account_info(iter)?;
    **vault_info.lamports.borrow_mut() -= 1;
    Ok(())
}
"#;

    fn guard_lines(ep: &EntryPoint) -> Vec<(GuardKind, String, u32)> {
        ep.guards
            .iter()
            .map(|g| (g.kind, g.detail.clone(), g.span.start))
            .collect()
    }

    #[test]
    fn guards_before_the_dispatch_match_reach_every_arm_and_later_ones_do_not() {
        let p = parse(WRAPPER_DISPATCH);
        assert_eq!(
            p.entry_points.len(),
            2,
            "{:?}",
            p.entry_points.iter().map(|e| &e.name).collect::<Vec<_>>()
        );
        for ep in &p.entry_points {
            let guards = guard_lines(ep);
            assert!(
                guards
                    .iter()
                    .any(|(_, d, line)| d == "authority_info.is_signer" && *line == 11),
                "{}: the wrapper's signer check before the call is kept: {guards:?}",
                ep.name
            );
            assert!(
                guards
                    .iter()
                    .any(|(_, d, line)| d == "vault_info . owner == program_id" && *line == 20),
                "{}: the dispatcher's owner check before the match is kept: {guards:?}",
                ep.name
            );
            assert!(
                !guards
                    .iter()
                    .any(|(_, d, line)| d == "authority_info.is_signer" && *line == 28),
                "{}: a signer check after the dispatch match is not a pre-dispatch guard: {guards:?}",
                ep.name
            );
        }
    }

    const LAMPORTS_BORROW: &str = r#"
use solana_program::{account_info::{next_account_info, AccountInfo}, entrypoint::ProgramResult, pubkey::Pubkey};
solana_program::entrypoint!(process_instruction);
pub fn process_instruction(_p: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    let buffer_info = next_account_info(iter)?;
    **vault_info.lamports.borrow_mut() -= 1;
    let mut data = buffer_info.data.borrow_mut();
    data[0] = 1;
    Ok(())
}
"#;

    #[test]
    fn only_a_borrow_mut_of_the_lamports_field_is_a_lamport_write() {
        let p = parse(LAMPORTS_BORROW);
        let ep = &p.entry_points[0];
        let writes: Vec<(&str, &str)> = ep
            .writes
            .iter()
            .map(|w| (w.account.as_str(), w.field.as_str()))
            .collect();
        assert!(
            writes.contains(&("vault_info", "lamports")),
            "vault_info.lamports.borrow_mut() writes lamports: {writes:?}"
        );
        assert!(
            !writes
                .iter()
                .any(|(a, f)| *a == "buffer_info" && *f == "lamports"),
            "buffer_info.data.borrow_mut() is not a lamports write: {writes:?}"
        );
        let lamport_sinks = ep
            .sinks
            .iter()
            .filter(|s| matches!(&s.kind, SinkKind::SystemTransfer))
            .count();
        assert_eq!(lamport_sinks, 1, "{:?}", ep.sinks);
    }

    fn guards_of(body: &str) -> Vec<(GuardKind, String)> {
        let src = format!(
            "use solana_program::{{account_info::{{next_account_info, AccountInfo}}, entrypoint::ProgramResult, pubkey::Pubkey}};
solana_program::entrypoint!(process_instruction);
pub fn process_instruction(program_id: &Pubkey, accounts: &[AccountInfo], _d: &[u8]) -> ProgramResult {{
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    let authority_info = next_account_info(iter)?;
    {body}
    Ok(())
}}"
        );
        let p = parse(&src);
        p.entry_points[0]
            .guards
            .iter()
            .map(|g| (g.kind, g.detail.clone()))
            .collect()
    }

    #[test]
    fn a_bare_signer_read_that_does_not_demand_a_signer_is_not_a_guard() {
        let demanded = guards_of("require!(authority_info.is_signer);");
        assert!(
            demanded.iter().any(|(k, _)| *k == GuardKind::Signer),
            "require!(a.is_signer) demands a signer: {demanded:?}"
        );
        let negated = guards_of("require!(!authority_info.is_signer);");
        assert!(
            !negated.iter().any(|(k, _)| *k == GuardKind::Signer),
            "require!(!a.is_signer) demands the opposite of a signer: {negated:?}"
        );
        let with_key = guards_of(
            "require!(!authority_info.is_signer && vault_info.key == authority_info.key);",
        );
        assert!(
            with_key.iter().map(|(k, _)| *k).eq([GuardKind::KeyEq]),
            "a rejected signer beside a key comparison demands the key, not a signer: {with_key:?}"
        );
        let with_owner =
            guards_of("require!(!authority_info.is_signer && vault_info.owner == program_id);");
        assert!(
            with_owner.iter().map(|(k, _)| *k).eq([GuardKind::OwnerEq]),
            "a rejected signer beside an owner comparison demands the owner: {with_owner:?}"
        );
    }

    #[test]
    fn only_signer_owner_and_key_guards_before_the_dispatch_are_carried() {
        let src = r#"
use solana_program::{account_info::{next_account_info, AccountInfo}, entrypoint::ProgramResult, pubkey::Pubkey};
solana_program::entrypoint!(process_instruction);
pub fn process_instruction(program_id: &Pubkey, accounts: &[AccountInfo], input: &[u8]) -> ProgramResult {
    dispatch(program_id, accounts, 0)
}
fn dispatch(program_id: &Pubkey, accounts: &[AccountInfo], tag: u8) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    let authority_info = next_account_info(iter)?;
    require!(vault_info.lamports() > 0, ProgramError::InsufficientFunds);
    if !authority_info.is_signer {
        return Err(ProgramError::MissingRequiredSignature);
    }
    match tag {
        0 => deposit(program_id, accounts),
        1 => withdraw(program_id, accounts),
        _ => Err(ProgramError::InvalidInstructionData),
    }
}
fn deposit(_p: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    let authority_info = next_account_info(iter)?;
    let _ = (vault_info, authority_info);
    Ok(())
}
fn withdraw(_p: &Pubkey, accounts: &[AccountInfo]) -> ProgramResult {
    let iter = &mut accounts.iter();
    let vault_info = next_account_info(iter)?;
    let authority_info = next_account_info(iter)?;
    let _ = (vault_info, authority_info);
    Ok(())
}
"#;
        let p = parse(src);
        assert_eq!(p.entry_points.len(), 2);
        for ep in &p.entry_points {
            let guards = guard_lines(ep);
            assert!(
                guards.iter().any(|(k, _, _)| *k == GuardKind::Signer),
                "{}: {guards:?}",
                ep.name
            );
            assert!(
                !guards.iter().any(|(_, d, _)| d.contains("lamports")),
                "{}: a generic require before the dispatch is not carried: {guards:?}",
                ep.name
            );
        }
    }

    #[test]
    fn native_pda_helper_binds_multiple_accounts_across_hops() {
        let src = r#"
use solana_program::{
    account_info::{next_account_info, AccountInfo},
    entrypoint::ProgramResult,
    program_error::ProgramError,
    pubkey::Pubkey,
};

pub fn process_instruction(
    program_id: &Pubkey,
    accounts: &[AccountInfo],
    data: &[u8],
) -> ProgramResult {
    let iter = &mut accounts.iter();
    let signer = next_account_info(iter)?;
    let main_pda = next_account_info(iter)?;
    let second_pda = next_account_info(iter)?;
    let third_pda = next_account_info(iter)?;
    create_and_check_pda(program_id, signer, main_pda, data, b"main")?;
    nested_check_pda(program_id, second_pda.clone(), data)?;
    create_non_canonical_pda(program_id, third_pda, data)?;
    Ok(())
}

fn nested_check_pda(
    program_id: &Pubkey,
    pda_acct: AccountInfo,
    seed: &[u8],
) -> ProgramResult {
    create_and_check_pda(program_id, &pda_acct, &pda_acct, seed, b"nested")
}

fn create_and_check_pda(
    program_id: &Pubkey,
    _signer: &AccountInfo,
    passed_in_pda: &AccountInfo,
    seed: &[u8],
    domain: &[u8],
) -> ProgramResult {
    let derived = Pubkey::find_program_address(&[seed, domain], program_id);
    if derived.0 != *passed_in_pda.key {
        return Err(ProgramError::InvalidInstructionData);
    }
    Ok(())
}

fn create_non_canonical_pda(
    program_id: &Pubkey,
    target: &AccountInfo,
    seed: &[u8],
) -> ProgramResult {
    let derived = Pubkey::create_program_address(&[seed], program_id)?;
    if *target.key != derived {
        return Err(ProgramError::InvalidInstructionData);
    }
    Ok(())
}
"#;
        let p = parse(src);
        let ep = &p.entry_points[0];
        let main_pda = ep.accounts.iter().find(|a| a.name == "main_pda").unwrap();
        let second_pda = ep.accounts.iter().find(|a| a.name == "second_pda").unwrap();
        let third_pda = ep.accounts.iter().find(|a| a.name == "third_pda").unwrap();
        assert!(
            main_pda.has(|c| matches!(
                c,
                Constraint::Seeds {
                    bump: Bump::Canonical,
                    ..
                }
            )),
            "main_pda should have canonical seeds: {:?}",
            main_pda.constraints
        );
        assert!(
            main_pda
                .has(|c| matches!(c, Constraint::Address { expr } if expr.contains("main_pda"))),
            "main_pda should have rewritten address constraint: {:?}",
            main_pda.constraints
        );
        assert!(
            second_pda.has(|c| matches!(
                c,
                Constraint::Seeds {
                    bump: Bump::Canonical,
                    ..
                }
            )),
            "second_pda should have canonical seeds via 2-hop helper: {:?}",
            second_pda.constraints
        );
        assert!(
            third_pda.has(|c| matches!(
                c,
                Constraint::Seeds {
                    bump: Bump::None,
                    ..
                }
            )),
            "third_pda should have non-canonical seeds from create_program_address: {:?}",
            third_pda.constraints
        );
    }

    #[test]
    fn replace_ident_respects_word_boundaries() {
        assert_eq!(
            replace_ident("pda.key != pda_extra.key && x_pda == pda", "pda", "vault"),
            "vault.key != pda_extra.key && x_pda == vault"
        );
        assert_eq!(replace_ident("abc", "abc", "abc"), "abc");
        assert_eq!(replace_ident("abc", "", "xyz"), "abc");
    }

    #[test]
    fn pda_helpers_cover_unwrap_and_non_array_seeds() {
        let block: syn::Block = syn::parse_str(
            r#"{
                let a = Pubkey::find_program_address(seeds_slice, program_id);
                let b = Pubkey::create_program_address(&[b"x"], program_id).unwrap();
                let c = other_fn(&[b"y"], program_id);
            }"#,
        )
        .unwrap();
        let vars = collect_pda_vars(&block);
        assert_eq!(
            vars.get("a"),
            Some(&(vec!["seeds_slice".to_string()], true))
        );
        assert_eq!(vars.get("b"), Some(&(vec![r#"b"x""#.to_string()], false)));
        assert!(!vars.contains_key("c"));

        let paren_e: Expr =
            syn::parse_str(r#"(Pubkey::find_program_address(&[b"p"], pid))"#).unwrap();
        assert!(pda_call_seeds(&paren_e).is_some());
        let ref_e: Expr = syn::parse_str(r#"&Pubkey::find_program_address(&[b"r"], pid)"#).unwrap();
        assert!(pda_call_seeds(&ref_e).is_some());
        let other_method: Expr =
            syn::parse_str(r#"Pubkey::find_program_address(&[b"o"], pid).to_bytes()"#).unwrap();
        assert!(pda_call_seeds(&other_method).is_none());

        let qualified: Expr = syn::parse_str("a::foo").unwrap();
        assert!(pda_var_in_expr(&qualified, &vars).is_none());
        let bump_field: Expr = syn::parse_str("a.1").unwrap();
        assert!(pda_var_in_expr(&bump_field, &vars).is_none());
        let key_field: Expr = syn::parse_str("a.0").unwrap();
        assert!(pda_var_in_expr(&key_field, &vars).is_some());
    }

    #[test]
    fn a_guard_checks_an_account_only_through_its_own_name_and_member() {
        for (kind, detail, checks) in [
            (GuardKind::KeyEq, "vault . key == x", true),
            (GuardKind::KeyEq, "vault.address() == x", true),
            (GuardKind::KeyEq, "vault.owner == x", false),
            (GuardKind::OwnerEq, "vault.owner == x", true),
            (GuardKind::OwnerEq, "vault.key == x", false),
            (GuardKind::KeyEq, "my_vault.key == x", false),
            (GuardKind::KeyEq, "myvault.key == x", false),
            (GuardKind::KeyEq, "state.vault.key == x", false),
            (GuardKind::Signer, "vault.is_signer", true),
            (GuardKind::Signer, "vault_b.is_signer", false),
            (GuardKind::Signer, "vault2.is_signer", false),
        ] {
            let guard = Guard {
                kind,
                detail: detail.to_string(),
                span: Span::new("src/lib.rs", 1, 1),
            };
            assert_eq!(guard_checks_account(&guard, "vault"), checks, "{detail}");
        }
    }
}
