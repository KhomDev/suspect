use std::collections::{BTreeMap, BTreeSet};

use quote::ToTokens;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{
    Attribute, Expr, ExprCall, ExprIf, ExprMacro, ExprMatch, ExprMethodCall, ExprPath, File, FnArg,
    GenericArgument, Item, ItemConst, ItemFn, ItemMod, ItemStruct, Pat, PathArguments, Stmt, Type,
};

use super::guard_eval::{self, BoolExpr, GuardEvalResult, RequiredAtom, SyntaxStyle};
use crate::frontend::parse;
use crate::ir::{
    AccountKind, AccountParam, ArithKind, ArithSite, Constraint, EntryPoint, Framework, Guard,
    GuardKind, Param, ParamKind, Program, Sink, SinkArg, SinkKind, StateField, StateRef, StateType,
    Unknown,
};
use crate::span::Span;

#[derive(Debug, Clone)]
struct CwStorageItem {
    const_name: String,
    value_ty: String,
}

#[derive(Debug, Clone)]
struct CwFnDef {
    name: String,
    file: String,
    span: Span,
    item: ItemFn,
    cw_std_imports: BTreeSet<String>,
}

#[derive(Debug, Clone, Default)]
struct CwAnalysis {
    guards: Vec<Guard>,
    writes: Vec<StateRef>,
    reads: Vec<StateRef>,
    sinks: Vec<Sink>,
    arith: Vec<ArithSite>,
    caller_authorized: bool,
    caller_auth_fields: BTreeMap<String, BTreeSet<String>>,
    checked_params: BTreeSet<String>,
    written_items: BTreeMap<String, Span>,
    read_items: BTreeMap<String, Span>,
    called_helpers: BTreeSet<String>,
    unknowns: Vec<Unknown>,
}

pub fn parse_files(files: &[(String, String)], variant: Option<String>) -> Program {
    let normalized: Vec<(String, String)> = files
        .iter()
        .map(|(p, s)| (p.replace('\\', "/"), s.clone()))
        .collect();
    let owned = normalized.clone();
    parse::on_big_stack(move || parse_on_this_stack(&owned, variant)).unwrap_or_else(|| {
        parse::aborted_program(
            Framework::Cosmwasm,
            &normalized,
            "parse aborted: the parse thread could not be started; no entry point was examined",
        )
    })
}

fn parse_on_this_stack(files: &[(String, String)], variant: Option<String>) -> Program {
    let mut program = Program::empty(Framework::Cosmwasm);
    program.framework_variant = variant;

    let mut parsed_files: Vec<(String, File)> = Vec::new();
    for (path, src) in files {
        program.files.push(path.clone());
        program.loc += src.lines().count();
        program.sources.push((path.clone(), src.clone()));
        if parse::nesting_too_deep(src) {
            program.unknowns.push(Unknown::new(format!(
                "{path}: nesting depth exceeds cap; skipped"
            )));
            continue;
        }
        match syn::parse_file(src) {
            Ok(ast) => parsed_files.push((path.clone(), ast)),
            Err(e) => {
                program
                    .unknowns
                    .push(Unknown::new(format!("{path}: syn parse error: {e}")));
            }
        }
    }

    let mut storage_items: BTreeMap<String, CwStorageItem> = BTreeMap::new();
    let mut fn_index: BTreeMap<String, CwFnDef> = BTreeMap::new();
    let mut entry_fns: Vec<CwFnDef> = Vec::new();
    let mut seen_state_types = BTreeSet::new();

    for (path, ast) in &parsed_files {
        let cw_std_imports = collect_cosmwasm_std_imports(&ast.items);
        collect_items(
            path,
            &ast.items,
            &cw_std_imports,
            &mut storage_items,
            &mut fn_index,
            &mut entry_fns,
            &mut program.state_types,
            &mut seen_state_types,
        );
    }

    let multi_entry_files = entry_fns
        .iter()
        .map(|f| f.file.as_str())
        .collect::<BTreeSet<_>>()
        .len()
        > 1;

    for ef in &entry_fns {
        if ef.name == "query" || is_query_signature(&ef.item) {
            continue;
        }
        let prefix = if multi_entry_files {
            format!("{}::", contract_prefix_from_path(&ef.file))
        } else {
            String::new()
        };

        let chain_invoked = is_chain_invoked_entry_point(&ef.name);
        if let Some(arms) = find_dispatch_match(&ef.item) {
            for arm in arms {
                let ep =
                    build_dispatch_arm_entry_point(&prefix, ef, &arm, &storage_items, &fn_index);
                if chain_invoked {
                    program.chain_invoked.push(ep.name.clone());
                }
                program.entry_points.push(ep);
            }
        } else {
            let ep = build_direct_entry_point(&prefix, ef, &storage_items, &fn_index);
            if chain_invoked {
                program.chain_invoked.push(ep.name.clone());
            }
            program.entry_points.push(ep);
        }
    }

    if program.entry_points.is_empty() && !files.is_empty() && program.unknowns.is_empty() {
        program.unknowns.push(Unknown::new(
            "no CosmWasm entry points found in scanned source files",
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

fn contract_prefix_from_path(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() >= 2 {
        let parent = parts[parts.len() - 2];
        if parent != "src" {
            return parent.to_string();
        }
        if parts.len() >= 3 {
            return parts[parts.len() - 3].to_string();
        }
    }
    let fname = parts.last().copied().unwrap_or("contract");
    fname.strip_suffix(".rs").unwrap_or(fname).to_string()
}

fn span_of(file: &str, s: proc_macro2::Span) -> Span {
    let start = s.start().line.max(1) as u32;
    let end = s.end().line.max(start as usize) as u32;
    Span::new(file, start, end)
}

fn has_cfg_test(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| {
        if a.path().is_ident("test") {
            return true;
        }
        if a.path().is_ident("cfg") {
            let s = a.to_token_stream().to_string();
            let compact: String = s.chars().filter(|c| !c.is_whitespace()).collect();
            return compact.contains("cfg(test)") || compact.contains("test");
        }
        false
    })
}

fn is_entry_point_path(path: &syn::Path) -> bool {
    path.segments
        .last()
        .is_some_and(|seg| seg.ident == "entry_point")
}

fn has_entry_point_attr(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| {
        if is_entry_point_path(a.path()) {
            return true;
        }
        if a.path().is_ident("cfg_attr")
            && let Ok(metas) = a.parse_args_with(
                syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
            )
        {
            return metas.iter().skip(1).any(|m| is_entry_point_path(m.path()));
        }
        false
    })
}

fn is_chain_invoked_entry_point(name: &str) -> bool {
    matches!(name, "reply" | "sudo")
}

const KNOWN_COSMWASM_STD_FNS: &[&str] = &[
    "from_json",
    "to_json_binary",
    "to_json_vec",
    "to_json_string",
    "from_binary",
    "to_binary",
    "instantiate2_address",
    "instantiate2_address_raw",
    "wasm_execute",
    "wasm_instantiate",
    "keccak256",
    "secp256k1_verify",
    "ed25519_verify",
];

fn collect_cosmwasm_std_imports(items: &[Item]) -> BTreeSet<String> {
    fn walk_tree(tree: &syn::UseTree, in_cw_std: bool, out: &mut BTreeSet<String>) {
        match tree {
            syn::UseTree::Path(p) => {
                let next_in = in_cw_std || p.ident == "cosmwasm_std";
                walk_tree(&p.tree, next_in, out);
            }
            syn::UseTree::Name(n) => {
                if in_cw_std {
                    out.insert(n.ident.to_string());
                }
            }
            syn::UseTree::Rename(r) => {
                if in_cw_std {
                    out.insert(r.rename.to_string());
                }
            }
            syn::UseTree::Glob(_) => {
                if in_cw_std {
                    out.insert("*".to_string());
                }
            }
            syn::UseTree::Group(g) => {
                for sub in &g.items {
                    walk_tree(sub, in_cw_std, out);
                }
            }
        }
    }
    let mut out = BTreeSet::new();
    for item in items {
        if let Item::Use(u) = item {
            walk_tree(&u.tree, false, &mut out);
        }
    }
    out
}

fn is_known_cw_std_call(compact: &str, last: &str, cw_std_imports: &BTreeSet<String>) -> bool {
    if compact.starts_with("cosmwasm_std::") && KNOWN_COSMWASM_STD_FNS.contains(&last) {
        return true;
    }
    if cw_std_imports.contains(last) {
        return true;
    }
    cw_std_imports.contains("*") && KNOWN_COSMWASM_STD_FNS.contains(&last)
}

fn is_query_signature(f: &ItemFn) -> bool {
    let has_deps_mut = f.sig.inputs.iter().any(|arg| {
        if let FnArg::Typed(pt) = arg {
            pt.ty.to_token_stream().to_string().contains("DepsMut")
        } else {
            false
        }
    });
    let has_deps_ro = f.sig.inputs.iter().any(|arg| {
        if let FnArg::Typed(pt) = arg {
            let s = pt.ty.to_token_stream().to_string();
            s.contains("Deps") && !s.contains("DepsMut")
        } else {
            false
        }
    });
    has_deps_ro && !has_deps_mut
}

#[allow(clippy::too_many_arguments)]
fn collect_items(
    file: &str,
    items: &[Item],
    cw_std_imports: &BTreeSet<String>,
    storage_items: &mut BTreeMap<String, CwStorageItem>,
    fn_index: &mut BTreeMap<String, CwFnDef>,
    entry_fns: &mut Vec<CwFnDef>,
    state_types: &mut Vec<StateType>,
    seen_state_types: &mut BTreeSet<String>,
) {
    for item in items {
        match item {
            Item::Const(c) => {
                if !has_cfg_test(&c.attrs)
                    && let Some(st) = parse_storage_const(file, c)
                {
                    storage_items.insert(st.const_name.clone(), st);
                }
            }
            Item::Struct(s) if !has_cfg_test(&s.attrs) => {
                collect_struct_state_type(file, s, state_types, seen_state_types);
            }
            Item::Fn(f) => {
                if has_cfg_test(&f.attrs) {
                    continue;
                }
                let def = CwFnDef {
                    name: f.sig.ident.to_string(),
                    file: file.to_string(),
                    span: span_of(file, f.span()),
                    item: f.clone(),
                    cw_std_imports: cw_std_imports.clone(),
                };
                if has_entry_point_attr(&f.attrs) {
                    entry_fns.push(def.clone());
                }
                fn_index.entry(def.name.clone()).or_insert(def);
            }
            Item::Mod(ItemMod {
                attrs,
                content: Some((_, inner)),
                ..
            }) if !has_cfg_test(attrs) => {
                let mut inner_imports = cw_std_imports.clone();
                inner_imports.extend(collect_cosmwasm_std_imports(inner));
                collect_items(
                    file,
                    inner,
                    &inner_imports,
                    storage_items,
                    fn_index,
                    entry_fns,
                    state_types,
                    seen_state_types,
                );
            }
            _ => {}
        }
    }
}

fn parse_storage_const(file: &str, c: &ItemConst) -> Option<CwStorageItem> {
    let Type::Path(tp) = c.ty.as_ref() else {
        return None;
    };
    let last = tp.path.segments.last()?;
    let ident = last.ident.to_string();
    let is_map = matches!(ident.as_str(), "Map" | "IndexedMap" | "Bucket");
    let is_item = matches!(ident.as_str(), "Item" | "Singleton" | "Admin");
    if !is_map && !is_item {
        return None;
    }
    let value_ty = if ident == "Admin" {
        "Admin".to_string()
    } else if let PathArguments::AngleBracketed(ab) = &last.arguments {
        let type_args: Vec<&Type> = ab
            .args
            .iter()
            .filter_map(|a| {
                if let GenericArgument::Type(t) = a {
                    Some(t)
                } else {
                    None
                }
            })
            .collect();
        let target = if is_map {
            type_args.get(1).or_else(|| type_args.first())
        } else {
            type_args.first()
        };
        target
            .map(|t| short_type_name(&t.to_token_stream().to_string()))
            .unwrap_or_else(|| c.ident.to_string())
    } else {
        c.ident.to_string()
    };

    let _ = file;
    Some(CwStorageItem {
        const_name: c.ident.to_string(),
        value_ty,
    })
}

fn collect_struct_state_type(
    file: &str,
    s: &ItemStruct,
    state_types: &mut Vec<StateType>,
    seen: &mut BTreeSet<String>,
) {
    let name = s.ident.to_string();
    if name.ends_with("Msg") || name.ends_with("Response") || !seen.insert(name.clone()) {
        return;
    }
    let mut fields = Vec::new();
    for f in &s.fields {
        if let Some(ident) = &f.ident {
            fields.push(StateField {
                name: ident.to_string(),
                ty: f.ty.to_token_stream().to_string(),
            });
        }
    }
    if !fields.is_empty() {
        state_types.push(StateType {
            name,
            span: span_of(file, s.span()),
            fields,
        });
    }
}

#[derive(Debug, Clone)]
struct DispatchArm {
    variant_name: String,
    bound_vars: Vec<String>,
    callee: Option<String>,
    body: Expr,
    span: Span,
}

fn find_dispatch_match(f: &ItemFn) -> Option<Vec<DispatchArm>> {
    let mut msg_param: Option<String> = None;
    for arg in &f.sig.inputs {
        if let FnArg::Typed(pt) = arg {
            let ty_str = pt.ty.to_token_stream().to_string();
            if ty_str.contains("Msg")
                && let Pat::Ident(pi) = pt.pat.as_ref()
            {
                msg_param = Some(pi.ident.to_string());
            }
        }
    }
    let msg_name = msg_param?;

    for stmt in &f.block.stmts {
        let expr = match stmt {
            Stmt::Expr(e, _) => e,
            Stmt::Local(l) => match &l.init {
                Some(init) => init.expr.as_ref(),
                None => continue,
            },
            _ => continue,
        };
        if let Some(m) = unwrap_match(expr, &msg_name) {
            let mut arms = Vec::new();
            for arm in &m.arms {
                let Some((variant_name, bound_vars)) = parse_arm_pat(&arm.pat) else {
                    continue;
                };
                let callee = extract_arm_callee(arm.body.as_ref());
                arms.push(DispatchArm {
                    variant_name,
                    bound_vars,
                    callee,
                    body: (*arm.body).clone(),
                    span: span_of("", arm.span()),
                });
            }
            if !arms.is_empty() {
                return Some(arms);
            }
        }
    }
    None
}

fn unwrap_match<'a>(expr: &'a Expr, msg_name: &str) -> Option<&'a ExprMatch> {
    match expr {
        Expr::Match(m) => {
            let scrut = m.expr.to_token_stream().to_string();
            let compact: String = scrut.chars().filter(|c| !c.is_whitespace()).collect();
            if compact == msg_name || compact.ends_with(&format!(".{msg_name}")) {
                Some(m)
            } else {
                None
            }
        }
        Expr::Return(r) => r.expr.as_deref().and_then(|e| unwrap_match(e, msg_name)),
        Expr::Block(b) => b.block.stmts.last().and_then(|s| match s {
            Stmt::Expr(e, _) => unwrap_match(e, msg_name),
            _ => None,
        }),
        _ => None,
    }
}

fn parse_arm_pat(pat: &Pat) -> Option<(String, Vec<String>)> {
    match pat {
        Pat::Struct(ps) => {
            let v = ps.path.segments.last()?.ident.to_string();
            let mut vars = Vec::new();
            for f in &ps.fields {
                if let Pat::Ident(pi) = f.pat.as_ref() {
                    vars.push(pi.ident.to_string());
                } else if let syn::Member::Named(id) = &f.member {
                    vars.push(id.to_string());
                }
            }
            Some((v, vars))
        }
        Pat::TupleStruct(pts) => {
            let v = pts.path.segments.last()?.ident.to_string();
            let mut vars = Vec::new();
            for elem in &pts.elems {
                if let Pat::Ident(pi) = elem {
                    vars.push(pi.ident.to_string());
                }
            }
            Some((v, vars))
        }
        Pat::Path(pp) => {
            let v = pp.path.segments.last()?.ident.to_string();
            Some((v, Vec::new()))
        }
        Pat::Ident(pi) => {
            let v = pi.ident.to_string();
            if v.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                Some((v, Vec::new()))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn extract_arm_callee(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Call(c) => path_last_ident(c.func.as_ref()),
        Expr::Try(t) => extract_arm_callee(t.expr.as_ref()),
        Expr::Block(b) if b.block.stmts.len() == 1 => match &b.block.stmts[0] {
            Stmt::Expr(e, _) => extract_arm_callee(e),
            _ => None,
        },
        _ => None,
    }
}

fn path_last_ident(expr: &Expr) -> Option<String> {
    if let Expr::Path(ExprPath { path, .. }) = expr {
        path.segments.last().map(|s| s.ident.to_string())
    } else {
        None
    }
}

fn short_type_name(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_start_matches('&')
        .trim_start_matches("mut ")
        .trim();
    let no_gen = trimmed.split('<').next().unwrap_or(trimmed).trim();
    no_gen
        .rsplit("::")
        .next()
        .unwrap_or(no_gen)
        .trim()
        .to_string()
}

fn info_param_name(f: &ItemFn) -> Option<String> {
    for arg in &f.sig.inputs {
        if let FnArg::Typed(pt) = arg {
            let ty = pt.ty.to_token_stream().to_string();
            if ty.contains("MessageInfo")
                && let Pat::Ident(pi) = pt.pat.as_ref()
            {
                return Some(pi.ident.to_string());
            }
        }
    }
    None
}

fn is_address_like_param(name: &str, ty: &str) -> bool {
    let short_ty = short_type_name(ty);
    if short_ty == "Addr" || short_ty == "CanonicalAddr" {
        return true;
    }
    if short_ty == "String" || short_ty == "str" || short_ty == "Option" {
        let lower = name.to_ascii_lowercase();
        return lower.contains("addr")
            || lower.contains("recipient")
            || lower.contains("admin")
            || lower.contains("owner")
            || lower.contains("treasury")
            || lower.contains("beneficiary")
            || lower.contains("receiver")
            || lower.contains("operator")
            || lower.contains("contract")
            || lower.contains("spender")
            || lower.contains("validator")
            || lower == "to"
            || lower == "from"
            || lower == "target"
            || lower == "user";
    }
    false
}

fn classify_cw_param_kind(ty: &str) -> ParamKind {
    let short = short_type_name(ty);
    if matches!(
        short.as_str(),
        "u8" | "u16" | "u32" | "u64" | "u128" | "Uint64" | "Uint128" | "Uint256" | "Decimal"
    ) {
        ParamKind::Numeric
    } else if short == "Addr" || short == "CanonicalAddr" {
        ParamKind::Identity
    } else {
        ParamKind::Other
    }
}

fn to_snake_case(s: &str) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

fn build_dispatch_arm_entry_point(
    prefix: &str,
    entry_fn: &CwFnDef,
    arm: &DispatchArm,
    storage_items: &BTreeMap<String, CwStorageItem>,
    fn_index: &BTreeMap<String, CwFnDef>,
) -> EntryPoint {
    let ep_name = format!(
        "{prefix}{}::{}",
        entry_fn.name,
        to_snake_case(&arm.variant_name)
    );
    let arm_span = Span::new(&entry_fn.file, arm.span.start, arm.span.end);

    if let Some(callee_name) = &arm.callee {
        if let Some(handler_fn) = fn_index.get(callee_name) {
            let mut ep = analyze_fn_as_entry_point(
                &ep_name,
                handler_fn,
                storage_items,
                fn_index,
                &arm.bound_vars,
            );
            ep.handler = format!("{}::{}", entry_fn.name, handler_fn.name);
            return ep;
        }
        let mut ep = EntryPoint {
            name: ep_name,
            handler: format!("{}::{callee_name}", entry_fn.name),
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
            handler_spans: Vec::new(),
            unknowns: vec![Unknown {
                reason: format!("unresolved CosmWasm handler '{callee_name}'"),
                span: Some(arm_span),
            }],
        };
        for v in &arm.bound_vars {
            if is_address_like_param(v, "String") {
                ep.accounts.push(AccountParam {
                    name: v.clone(),
                    kind: AccountKind::UncheckedAccount,
                    writable: false,
                    optional: false,
                    constraints: Vec::new(),
                    span: ep.span.clone(),
                });
            }
        }
        return ep;
    }

    let info_name = info_param_name(&entry_fn.item).unwrap_or_else(|| "info".to_string());
    let param_set: BTreeSet<String> = arm.bound_vars.iter().cloned().collect();
    let mut visitor = CwBodyVisitor::new(
        &entry_fn.file,
        &info_name,
        storage_items,
        &param_set,
        fn_index,
    )
    .with_cw_std_imports(&entry_fn.cw_std_imports);
    visitor.visit_expr(&arm.body);
    let mut analysis = visitor.finish();
    let mut handler_spans = Vec::new();
    resolve_helpers(&mut analysis, &mut handler_spans, storage_items, fn_index);

    finalize_entry_point(
        &ep_name,
        &format!("{}::{}", entry_fn.name, arm.variant_name),
        arm_span,
        &[],
        &arm.bound_vars,
        analysis,
        handler_spans,
        storage_items,
    )
}

fn build_direct_entry_point(
    prefix: &str,
    entry_fn: &CwFnDef,
    storage_items: &BTreeMap<String, CwStorageItem>,
    fn_index: &BTreeMap<String, CwFnDef>,
) -> EntryPoint {
    let ep_name = format!("{prefix}{}", entry_fn.name);
    analyze_fn_as_entry_point(&ep_name, entry_fn, storage_items, fn_index, &[])
}

fn analyze_fn_as_entry_point(
    ep_name: &str,
    target_fn: &CwFnDef,
    storage_items: &BTreeMap<String, CwStorageItem>,
    fn_index: &BTreeMap<String, CwFnDef>,
    extra_bound_vars: &[String],
) -> EntryPoint {
    let info_name = info_param_name(&target_fn.item).unwrap_or_else(|| "info".to_string());
    let mut fn_params: Vec<(String, String, Span)> = Vec::new();
    let mut param_set = BTreeSet::new();

    for arg in &target_fn.item.sig.inputs {
        if let FnArg::Typed(pt) = arg
            && let Pat::Ident(pi) = pt.pat.as_ref()
        {
            let pname = pi.ident.to_string();
            let ty_str = pt.ty.to_token_stream().to_string();
            let short = short_type_name(&ty_str);
            if matches!(
                short.as_str(),
                "DepsMut" | "Deps" | "Env" | "MessageInfo" | "Reply"
            ) {
                continue;
            }
            param_set.insert(pname.clone());
            fn_params.push((pname, ty_str, span_of(&target_fn.file, pt.span())));
        }
    }
    for v in extra_bound_vars {
        param_set.insert(v.clone());
    }

    let mut visitor = CwBodyVisitor::new(
        &target_fn.file,
        &info_name,
        storage_items,
        &param_set,
        fn_index,
    )
    .with_cw_std_imports(&target_fn.cw_std_imports);
    visitor.visit_block(&target_fn.item.block);
    let mut analysis = visitor.finish();
    let mut handler_spans = Vec::new();
    resolve_helpers(&mut analysis, &mut handler_spans, storage_items, fn_index);

    finalize_entry_point(
        ep_name,
        &target_fn.name,
        target_fn.span.clone(),
        &fn_params,
        extra_bound_vars,
        analysis,
        handler_spans,
        storage_items,
    )
}

fn resolve_helpers(
    analysis: &mut CwAnalysis,
    handler_spans: &mut Vec<Span>,
    storage_items: &BTreeMap<String, CwStorageItem>,
    fn_index: &BTreeMap<String, CwFnDef>,
) {
    let mut visited = BTreeSet::new();
    let mut queue: Vec<String> = analysis.called_helpers.iter().cloned().collect();
    for _step in 0..64 {
        let Some(hname) = queue.pop() else {
            break;
        };
        if !visited.insert(hname.clone()) {
            continue;
        }
        if let Some(hf) = fn_index.get(&hname) {
            handler_spans.push(hf.span.clone());
            let info_name = info_param_name(&hf.item).unwrap_or_else(|| "info".to_string());
            let mut pset = BTreeSet::new();
            for arg in &hf.item.sig.inputs {
                if let FnArg::Typed(pt) = arg
                    && let Pat::Ident(pi) = pt.pat.as_ref()
                {
                    pset.insert(pi.ident.to_string());
                }
            }
            let mut visitor =
                CwBodyVisitor::new(&hf.file, &info_name, storage_items, &pset, fn_index)
                    .with_cw_std_imports(&hf.cw_std_imports);
            visitor.visit_block(&hf.item.block);
            let h_res = visitor.finish();
            for next in &h_res.called_helpers {
                if !visited.contains(next) {
                    queue.push(next.clone());
                }
            }
            merge_cw_analysis(analysis, h_res);
        } else {
            let reason = format!("unresolved helper call `{hname}`");
            if !analysis.unknowns.iter().any(|u| u.reason == reason) {
                analysis.unknowns.push(Unknown::new(reason));
            }
        }
    }
}

fn merge_cw_analysis(dst: &mut CwAnalysis, src: CwAnalysis) {
    dst.unknowns.extend(src.unknowns);
    dst.guards.extend(src.guards);
    dst.writes.extend(src.writes);
    dst.reads.extend(src.reads);
    dst.sinks.extend(src.sinks);
    dst.arith.extend(src.arith);
    dst.caller_authorized |= src.caller_authorized;
    for (k, v) in src.caller_auth_fields {
        dst.caller_auth_fields.entry(k).or_default().extend(v);
    }
    dst.checked_params.extend(src.checked_params);
    for (k, v) in src.written_items {
        dst.written_items.entry(k).or_insert(v);
    }
    for (k, v) in src.read_items {
        dst.read_items.entry(k).or_insert(v);
    }
}

#[allow(clippy::too_many_arguments)]
fn finalize_entry_point(
    ep_name: &str,
    handler: &str,
    span: Span,
    fn_params: &[(String, String, Span)],
    extra_bound_vars: &[String],
    analysis: CwAnalysis,
    handler_spans: Vec<Span>,
    storage_items: &BTreeMap<String, CwStorageItem>,
) -> EntryPoint {
    let mut accounts = Vec::new();
    let mut params = Vec::new();
    let mut primary_state_type: Option<String> = None;

    let mut touched_storage: BTreeMap<String, (Span, bool)> = BTreeMap::new();
    for (k, item_span) in &analysis.read_items {
        touched_storage.insert(k.clone(), (item_span.clone(), false));
    }
    for (k, item_span) in &analysis.written_items {
        touched_storage.insert(k.clone(), (item_span.clone(), true));
    }
    for k in analysis.caller_auth_fields.keys() {
        touched_storage
            .entry(k.clone())
            .or_insert((span.clone(), false));
    }

    if touched_storage.is_empty() && !analysis.writes.is_empty() {
        touched_storage.insert("state".to_string(), (span.clone(), true));
    }

    for (item_key, (item_span, writable)) in touched_storage {
        let state_ty = storage_items
            .get(&item_key)
            .map(|s| s.value_ty.clone())
            .unwrap_or_else(|| {
                if item_key == "state" {
                    "ContractState".to_string()
                } else {
                    item_key.clone()
                }
            });
        let acct_name = item_key.to_ascii_lowercase();
        if primary_state_type.is_none() {
            primary_state_type = Some(state_ty.clone());
        }
        let mut constraints = Vec::new();
        if writable {
            constraints.push(Constraint::Mut);
        }
        let format_auth_expr = |acct: &str, field: &str| {
            if field.is_empty() {
                format!("{acct} == info_sender.key()")
            } else {
                format!("{acct}.{field} == info_sender.key()")
            }
        };
        if let Some(fields) = analysis.caller_auth_fields.get(&item_key) {
            for field in fields {
                constraints.push(Constraint::Constraint {
                    expr: format_auth_expr(&acct_name, field),
                });
            }
        }
        if let Some(fields) = analysis.caller_auth_fields.get(&acct_name) {
            for field in fields {
                let expr = format_auth_expr(&acct_name, field);
                if !constraints
                    .iter()
                    .any(|c| matches!(c, Constraint::Constraint { expr: e } if e == &expr))
                {
                    constraints.push(Constraint::Constraint { expr });
                }
            }
        }
        accounts.push(AccountParam {
            name: acct_name,
            kind: AccountKind::Typed { ty: state_ty },
            writable,
            optional: false,
            constraints,
            span: item_span,
        });
    }

    if analysis.caller_authorized {
        accounts.push(AccountParam {
            name: "info_sender".into(),
            kind: AccountKind::Signer,
            writable: false,
            optional: false,
            constraints: vec![Constraint::Signer],
            span: span.clone(),
        });
    }

    let mut added_names: BTreeSet<String> = accounts.iter().map(|a| a.name.clone()).collect();
    for (pname, ty_str, pspan) in fn_params {
        if is_address_like_param(pname, ty_str) {
            if added_names.insert(pname.clone()) {
                let mut constraints = Vec::new();
                if analysis.checked_params.contains(pname) {
                    constraints.push(Constraint::Constraint {
                        expr: format!("checked({pname})"),
                    });
                }
                accounts.push(AccountParam {
                    name: pname.clone(),
                    kind: AccountKind::UncheckedAccount,
                    writable: false,
                    optional: false,
                    constraints,
                    span: pspan.clone(),
                });
            }
        } else {
            params.push(Param {
                name: pname.clone(),
                ty: ty_str.clone(),
                kind: classify_cw_param_kind(ty_str),
            });
        }
    }

    for v in extra_bound_vars {
        if !added_names.contains(v) && is_address_like_param(v, "String") {
            added_names.insert(v.clone());
            let mut constraints = Vec::new();
            if analysis.checked_params.contains(v) {
                constraints.push(Constraint::Constraint {
                    expr: format!("checked({v})"),
                });
            }
            accounts.push(AccountParam {
                name: v.clone(),
                kind: AccountKind::UncheckedAccount,
                writable: false,
                optional: false,
                constraints,
                span: span.clone(),
            });
        }
    }

    EntryPoint {
        name: ep_name.to_string(),
        handler: handler.to_string(),
        body_resolved: true,
        span,
        accounts_type: primary_state_type,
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

struct CwBodyVisitor<'a> {
    file: &'a str,
    info_name: String,
    storage_items: &'a BTreeMap<String, CwStorageItem>,
    param_names: &'a BTreeSet<String>,
    fn_index: &'a BTreeMap<String, CwFnDef>,
    cw_std_imports: BTreeSet<String>,
    sender_aliases: BTreeSet<String>,
    loaded_vars: BTreeMap<String, (String, Option<String>)>,
    sink_lines: BTreeSet<u32>,
    conditional_depth: usize,
    suppress_guard_depth: usize,
    propagated_call_depth: usize,
    seen_early_return: bool,
    out: CwAnalysis,
}

impl<'a> CwBodyVisitor<'a> {
    fn new(
        file: &'a str,
        info_name: &str,
        storage_items: &'a BTreeMap<String, CwStorageItem>,
        param_names: &'a BTreeSet<String>,
        fn_index: &'a BTreeMap<String, CwFnDef>,
    ) -> Self {
        Self {
            file,
            info_name: info_name.to_string(),
            storage_items,
            param_names,
            fn_index,
            cw_std_imports: BTreeSet::new(),
            sender_aliases: BTreeSet::new(),
            loaded_vars: BTreeMap::new(),
            sink_lines: BTreeSet::new(),
            conditional_depth: 0,
            suppress_guard_depth: 0,
            propagated_call_depth: 0,
            seen_early_return: false,
            out: CwAnalysis::default(),
        }
    }

    fn in_conditional(&self) -> bool {
        self.conditional_depth > 0 || self.seen_early_return
    }

    fn with_cw_std_imports(mut self, imports: &BTreeSet<String>) -> Self {
        self.cw_std_imports = imports.clone();
        self
    }

    fn finish(self) -> CwAnalysis {
        self.out
    }

    fn is_sender_expr(&self, text: &str) -> bool {
        let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let stripped = compact.trim_start_matches('&');
        if stripped == format!("{}.sender", self.info_name)
            || stripped == "info.sender"
            || stripped == format!("{}.sender.as_str()", self.info_name)
            || stripped == "info.sender.as_str()"
        {
            return true;
        }
        self.sender_aliases.contains(stripped)
    }

    fn find_storage_item_by_var(&self, var: &str) -> Option<String> {
        if self.storage_items.contains_key(var) {
            return Some(var.to_string());
        }
        self.storage_items
            .keys()
            .find(|k| k.eq_ignore_ascii_case(var))
            .cloned()
    }

    fn is_direct_addr_item(&self, item_key: &str) -> bool {
        self.storage_items.get(item_key).is_some_and(|item| {
            let compact: String = item
                .value_ty
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect();
            let last = compact.rsplit("::").next().unwrap_or(&compact);
            matches!(last, "Addr" | "String" | "CanonicalAddr")
        })
    }

    fn push_unknown(&mut self, reason: String, span: Span) {
        if !self.out.unknowns.iter().any(|u| u.reason == reason) {
            self.out.unknowns.push(Unknown::at(reason, span));
        }
    }

    fn resolve_loaded_source(&self, expr: &Expr) -> Option<(String, Option<String>)> {
        match expr {
            Expr::Paren(p) => self.resolve_loaded_source(&p.expr),
            Expr::Reference(r) => self.resolve_loaded_source(&r.expr),
            Expr::Try(t) => self.resolve_loaded_source(&t.expr),
            Expr::MethodCall(mc) => {
                let rhs_str = expr.to_token_stream().to_string();
                if let Some(item_name) = extract_storage_load_item(&rhs_str, self.storage_items) {
                    return Some((item_name, None));
                }
                let method = mc.method.to_string();
                if matches!(
                    method.as_str(),
                    "clone"
                        | "as_ref"
                        | "as_str"
                        | "to_owned"
                        | "to_string"
                        | "into"
                        | "unwrap"
                        | "expect"
                        | "unwrap_or_default"
                        | "ok_or"
                        | "ok_or_else"
                ) {
                    return self.resolve_loaded_source(&mc.receiver);
                }
                None
            }
            Expr::Path(ep) => {
                if ep.qself.is_none()
                    && let Some(ident) = ep.path.get_ident()
                {
                    return self.loaded_vars.get(&ident.to_string()).cloned();
                }
                None
            }
            Expr::Field(ef) => {
                let (item_key, base_field) = self.resolve_loaded_source(&ef.base)?;
                let member = match &ef.member {
                    syn::Member::Named(id) => id.to_string(),
                    syn::Member::Unnamed(idx) => idx.index.to_string(),
                };
                let joined = match base_field {
                    Some(b) => format!("{b}.{member}"),
                    None => member,
                };
                Some((item_key, Some(joined)))
            }
            _ => {
                let rhs_str = expr.to_token_stream().to_string();
                extract_storage_load_item(&rhs_str, self.storage_items).map(|k| (k, None))
            }
        }
    }

    fn bind_pat_from_loaded(&mut self, pat: &Pat, item_key: &str, prefix: Option<&str>) {
        match pat {
            Pat::Ident(pi) => {
                let var = pi.ident.to_string();
                self.loaded_vars
                    .insert(var, (item_key.to_string(), prefix.map(str::to_string)));
                if let Some((_, sub)) = &pi.subpat {
                    self.bind_pat_from_loaded(sub, item_key, prefix);
                }
            }
            Pat::Reference(pr) => self.bind_pat_from_loaded(&pr.pat, item_key, prefix),
            Pat::Type(pt) => self.bind_pat_from_loaded(&pt.pat, item_key, prefix),
            Pat::Struct(ps) => {
                for fp in &ps.fields {
                    let field_name = match &fp.member {
                        syn::Member::Named(id) => id.to_string(),
                        syn::Member::Unnamed(idx) => idx.index.to_string(),
                    };
                    let next_prefix = match prefix {
                        Some(p) => format!("{p}.{field_name}"),
                        None => field_name,
                    };
                    self.bind_pat_from_loaded(&fp.pat, item_key, Some(&next_prefix));
                }
            }
            _ => {}
        }
    }

    fn record_comparison_guard(&mut self, lhs: &str, rhs: &str, is_eq: bool, span: Span) {
        if self.suppress_guard_depth > 0 {
            return;
        }
        if self.in_conditional() {
            let op = if is_eq { "==" } else { "!=" };
            self.out.unknowns.push(Unknown::at(
                format!("conditional check: {lhs} {op} {rhs}"),
                span,
            ));
            return;
        }
        let lhs_sender = self.is_sender_expr(lhs);
        let rhs_sender = self.is_sender_expr(rhs);
        if self.canon_term(lhs) == self.canon_term(rhs) {
            return;
        }
        let mut detail = if is_eq {
            format!("{lhs} == {rhs}")
        } else {
            format!("{lhs} != {rhs}")
        };
        let mut guard_kind = if is_eq {
            GuardKind::KeyEq
        } else {
            GuardKind::KeyNeq
        };

        if is_eq && (lhs_sender || rhs_sender) {
            self.out.caller_authorized = true;
            let other = if lhs_sender { rhs } else { lhs };
            let clean_other = other.trim().trim_start_matches('&').trim();
            let lookup_ident = strip_simple_method_suffix(clean_other);
            let as_written = || {
                let l = if lhs_sender {
                    "info_sender".to_string()
                } else {
                    format_expr_text(lhs)
                };
                let r = if rhs_sender {
                    "info_sender".to_string()
                } else {
                    format_expr_text(rhs)
                };
                format!("{l} == {r}")
            };

            if let Some((var, field)) = split_rust_field(clean_other) {
                if let Some((item_key, base_field)) = self.loaded_vars.get(&var).cloned() {
                    let full_field = match base_field {
                        Some(base) => format!("{base}.{field}"),
                        None => field,
                    };
                    self.out
                        .caller_auth_fields
                        .entry(item_key.clone())
                        .or_default()
                        .insert(full_field.clone());
                    detail = format!(
                        "{}.{full_field} == info_sender.key()",
                        item_key.to_ascii_lowercase()
                    );
                } else if let Some(item_key) = self.find_storage_item_by_var(&var) {
                    self.out
                        .caller_auth_fields
                        .entry(item_key.clone())
                        .or_default()
                        .insert(field.clone());
                    detail = format!(
                        "{}.{field} == info_sender.key()",
                        item_key.to_ascii_lowercase()
                    );
                } else {
                    detail = as_written();
                    guard_kind = GuardKind::Require;
                    self.push_unknown(
                        format!("unresolved sender comparison `{detail}`"),
                        span.clone(),
                    );
                }
            } else if let Some((item_key, field_opt)) = self.loaded_vars.get(lookup_ident).cloned()
            {
                if let Some(field) = field_opt {
                    self.out
                        .caller_auth_fields
                        .entry(item_key.clone())
                        .or_default()
                        .insert(field.clone());
                    detail = format!(
                        "{}.{field} == info_sender.key()",
                        item_key.to_ascii_lowercase()
                    );
                } else if self.is_direct_addr_item(&item_key) {
                    self.out
                        .caller_auth_fields
                        .entry(item_key.clone())
                        .or_default()
                        .insert(String::new());
                    detail = format!("{} == info_sender.key()", item_key.to_ascii_lowercase());
                } else {
                    detail = as_written();
                    guard_kind = GuardKind::Require;
                    self.push_unknown(
                        format!("unresolved sender comparison `{detail}`"),
                        span.clone(),
                    );
                }
            } else if self.param_names.contains(lookup_ident) {
                self.out.checked_params.insert(lookup_ident.to_string());
                detail = format!("{lookup_ident} == info_sender.key()");
            } else {
                detail = as_written();
                guard_kind = GuardKind::Require;
                self.push_unknown(
                    format!("unresolved sender comparison `{detail}`"),
                    span.clone(),
                );
            }
        } else {
            for p in self.param_names {
                if contains_word(lhs, p) || contains_word(rhs, p) {
                    self.out.checked_params.insert(p.clone());
                }
            }
        }

        self.out.guards.push(Guard {
            kind: guard_kind,
            detail,
            span,
        });
    }

    fn str_mentions_sender(&self, s: &str) -> bool {
        let compact: String = s.chars().filter(|c| !c.is_whitespace()).collect();
        if compact.contains(&format!("{}.sender", self.info_name))
            || compact.contains("info.sender")
        {
            return true;
        }
        self.sender_aliases.iter().any(|a| contains_word(s, a))
    }

    fn canon_term(&self, s: &str) -> String {
        let stripped = guard_eval::strip_outer_parens(s);
        let compact: String = stripped.chars().filter(|c| !c.is_whitespace()).collect();
        let no_ref = compact.trim_start_matches('&');
        if self.is_sender_expr(no_ref) {
            "__sender__".to_string()
        } else {
            no_ref.to_string()
        }
    }

    fn str_mentions_sender_for_guard(&self, s: &str) -> bool {
        match check_cw_bool_sender_helper(s, &self.info_name, &self.sender_aliases, self.fn_index) {
            BoolHelperCheck::ChecksSender | BoolHelperCheck::Unreadable(_) => true,
            BoolHelperCheck::IgnoresSender => false,
            BoolHelperCheck::NotACall => self.str_mentions_sender(s),
        }
    }

    fn apply_cw_guard_eval(
        &mut self,
        eval: &GuardEvalResult,
        fallback_guard: Option<&str>,
        fallback_unknown: Option<&str>,
        sp: Span,
    ) {
        if eval.authorizes_caller {
            self.out.caller_authorized = true;
        }
        let mut emitted_any = false;
        for atom in &eval.required {
            match atom {
                RequiredAtom::Cmp { lhs, rhs, eq } => {
                    self.record_comparison_guard(lhs.trim(), rhs.trim(), *eq, sp.clone());
                    emitted_any = true;
                }
                RequiredAtom::Atom(s) => {
                    for p in self.param_names {
                        if contains_word(s, p) {
                            self.out.checked_params.insert(p.clone());
                        }
                    }
                    match check_cw_bool_sender_helper(
                        s,
                        &self.info_name,
                        &self.sender_aliases,
                        self.fn_index,
                    ) {
                        BoolHelperCheck::ChecksSender => {
                            self.out.caller_authorized = true;
                        }
                        BoolHelperCheck::Unreadable(callee) => {
                            self.out.caller_authorized = true;
                            self.push_unknown(
                                format!("unresolved sender helper `{callee}`"),
                                sp.clone(),
                            );
                        }
                        BoolHelperCheck::IgnoresSender => {}
                        BoolHelperCheck::NotACall => {
                            if s.contains("is_admin") || s.contains("is_owner") {
                                self.out.caller_authorized = true;
                            }
                        }
                    }
                    self.out.guards.push(Guard {
                        kind: GuardKind::Require,
                        detail: s.clone(),
                        span: sp.clone(),
                    });
                    emitted_any = true;
                }
                RequiredAtom::NotAtom(s) => {
                    if self.is_sender_expr(s) || s.contains("is_admin") || s.contains("is_owner") {
                        self.out.caller_authorized = true;
                    }
                    self.out.guards.push(Guard {
                        kind: GuardKind::Require,
                        detail: format!("!({s})"),
                        span: sp.clone(),
                    });
                    emitted_any = true;
                }
            }
        }
        if let Some(unknown_sum) = fallback_unknown {
            if !emitted_any {
                self.out
                    .unknowns
                    .push(Unknown::at(format!("conditional check: {unknown_sum}"), sp));
            }
        } else if (eval.has_leftover || !emitted_any)
            && let Some(detail) = fallback_guard
        {
            self.out.guards.push(Guard {
                kind: GuardKind::Require,
                detail: detail.to_string(),
                span: sp,
            });
        }
    }

    fn record_expr_guard(&mut self, expr: &Expr, inverted: bool, sp: Span) {
        if self.suppress_guard_depth > 0 {
            return;
        }
        let cond_str = expr.to_token_stream().to_string();
        if self.in_conditional() || guard_eval::has_conditional_expr(&cond_str, SyntaxStyle::CStyle)
        {
            self.out
                .unknowns
                .push(Unknown::at(format!("conditional check: {cond_str}"), sp));
            return;
        }
        let eval = guard_eval::evaluate_guard(
            &cond_str,
            SyntaxStyle::CStyle,
            !inverted,
            &|s| self.is_sender_expr(s),
            &|s| self.str_mentions_sender_for_guard(s),
            &|s| self.canon_term(s),
        );
        let fallback_guard = if inverted {
            format!("!({cond_str})")
        } else {
            cond_str
        };
        self.apply_cw_guard_eval(&eval, Some(&fallback_guard), None, sp);
    }

    fn handle_macro(&mut self, mac: &syn::Macro, sp: Span) {
        if self.suppress_guard_depth > 0 {
            return;
        }
        let mac_name = mac
            .path
            .segments
            .last()
            .map(|s| s.ident.to_string())
            .unwrap_or_default();
        let tokens = mac.tokens.to_string();

        match mac_name.as_str() {
            "ensure" | "assert" => {
                let first_arg = split_macro_args(&tokens)
                    .into_iter()
                    .next()
                    .unwrap_or_default();
                if !first_arg.is_empty() {
                    if let Ok(expr) = syn::parse_str::<Expr>(&first_arg) {
                        self.record_expr_guard(&expr, false, sp);
                    } else {
                        self.out.guards.push(Guard {
                            kind: GuardKind::Require,
                            detail: first_arg,
                            span: sp,
                        });
                    }
                }
            }
            "ensure_eq" | "assert_eq" => {
                let args = split_macro_args(&tokens);
                if args.len() >= 2 {
                    self.record_comparison_guard(args[0].trim(), args[1].trim(), true, sp);
                }
            }
            "ensure_ne" | "assert_ne" => {
                let args = split_macro_args(&tokens);
                if args.len() >= 2 {
                    self.record_comparison_guard(args[0].trim(), args[1].trim(), false, sp);
                }
            }
            _ => {}
        }
    }

    fn record_sink(&mut self, kind: SinkKind, target: &str, span: Span, text: &str) {
        if self.sink_lines.contains(&span.start)
            && matches!(kind, SinkKind::Invoke)
            && (target.contains("add_message") || target.contains("add_submessage"))
        {
            return;
        }
        self.sink_lines.insert(span.start);
        let args: Vec<SinkArg> = self
            .param_names
            .iter()
            .filter(|p| contains_word(text, p))
            .map(|p| SinkArg {
                role: "arg".into(),
                account: p.clone(),
            })
            .collect();
        self.out.sinks.push(Sink {
            kind,
            target: target.to_string(),
            authority_signer: None,
            uses_signer_seeds: false,
            span,
            args,
        });
    }
}

impl<'ast> Visit<'ast> for CwBodyVisitor<'_> {
    fn visit_local(&mut self, node: &'ast syn::Local) {
        if let Some(init) = &node.init {
            if let Pat::Ident(pi) = &node.pat {
                let rhs_str = init.expr.to_token_stream().to_string();
                if self.is_sender_expr(&rhs_str) {
                    self.sender_aliases.insert(pi.ident.to_string());
                }
            }
            if let Some((item_key, field_prefix)) = self.resolve_loaded_source(&init.expr) {
                self.bind_pat_from_loaded(&node.pat, &item_key, field_prefix.as_deref());
            }
        }
        visit::visit_local(self, node);
    }

    fn visit_stmt_macro(&mut self, node: &'ast syn::StmtMacro) {
        self.handle_macro(&node.mac, span_of(self.file, node.span()));
        visit::visit_stmt_macro(self, node);
    }

    fn visit_expr_macro(&mut self, node: &'ast ExprMacro) {
        self.handle_macro(&node.mac, span_of(self.file, node.span()));
        visit::visit_expr_macro(self, node);
    }

    fn visit_stmt(&mut self, node: &'ast syn::Stmt) {
        let has_cfg = stmt_has_cfg_attr(node);
        if has_cfg {
            self.conditional_depth += 1;
        }
        visit::visit_stmt(self, node);
        if has_cfg {
            self.conditional_depth -= 1;
        }
    }

    fn visit_block(&mut self, node: &'ast syn::Block) {
        let len = node.stmts.len();
        for (idx, stmt) in node.stmts.iter().enumerate() {
            let is_tail = idx + 1 == len && matches!(stmt, syn::Stmt::Expr(_, None));
            if is_tail {
                self.propagated_call_depth += 1;
                self.visit_stmt(stmt);
                self.propagated_call_depth -= 1;
            } else {
                self.visit_stmt(stmt);
            }
        }
    }

    fn visit_expr_try(&mut self, node: &'ast syn::ExprTry) {
        self.propagated_call_depth += 1;
        self.visit_expr(&node.expr);
        self.propagated_call_depth -= 1;
    }

    fn visit_expr_return(&mut self, node: &'ast syn::ExprReturn) {
        if let Some(expr) = &node.expr {
            self.propagated_call_depth += 1;
            self.visit_expr(expr);
            self.propagated_call_depth -= 1;
        }
    }

    fn visit_expr_if(&mut self, node: &'ast ExprIf) {
        let then_rejects = cw_block_unconditionally_rejects(&node.then_branch);
        if !self.in_conditional()
            && self.suppress_guard_depth == 0
            && let Some((combined, has_guard, summary)) = extract_cw_if_expr(node)
            && has_guard
        {
            let sp = span_of(self.file, node.span());
            let eval = guard_eval::evaluate_bool_expr(
                &combined,
                true,
                &|s| self.is_sender_expr(s),
                &|s| self.str_mentions_sender_for_guard(s),
                &|s| self.canon_term(s),
            );
            self.apply_cw_guard_eval(&eval, None, Some(&summary), sp);
            self.suppress_guard_depth += 1;
            self.visit_expr(&node.cond);
            self.conditional_depth += 1;
            self.visit_block(&node.then_branch);
            if let Some((_, else_branch)) = &node.else_branch {
                self.visit_expr(else_branch);
            }
            self.conditional_depth -= 1;
            self.suppress_guard_depth -= 1;
            if !then_rejects && block_has_early_ok_return(&node.then_branch) {
                self.seen_early_return = true;
            }
            return;
        }
        if then_rejects {
            let sp = span_of(self.file, node.span());
            self.record_expr_guard(&node.cond, true, sp);
        }
        self.visit_expr(&node.cond);
        self.conditional_depth += 1;
        self.visit_block(&node.then_branch);
        if let Some((_, else_branch)) = &node.else_branch {
            self.visit_expr(else_branch);
        }
        self.conditional_depth -= 1;
        if !then_rejects && block_has_early_ok_return(&node.then_branch) {
            self.seen_early_return = true;
        }
    }

    fn visit_expr_match(&mut self, node: &'ast syn::ExprMatch) {
        self.visit_expr(&node.expr);
        self.conditional_depth += 1;
        for arm in &node.arms {
            self.visit_arm(arm);
        }
        self.conditional_depth -= 1;
    }

    fn visit_expr_for_loop(&mut self, node: &'ast syn::ExprForLoop) {
        self.visit_expr(&node.expr);
        self.conditional_depth += 1;
        self.visit_block(&node.body);
        self.conditional_depth -= 1;
    }

    fn visit_expr_while(&mut self, node: &'ast syn::ExprWhile) {
        self.visit_expr(&node.cond);
        self.conditional_depth += 1;
        self.visit_block(&node.body);
        self.conditional_depth -= 1;
    }

    fn visit_expr_loop(&mut self, node: &'ast syn::ExprLoop) {
        self.conditional_depth += 1;
        self.visit_block(&node.body);
        self.conditional_depth -= 1;
    }

    fn visit_expr_method_call(&mut self, node: &'ast ExprMethodCall) {
        let method = node.method.to_string();
        let recv = node.receiver.to_token_stream().to_string();
        let full = node.to_token_stream().to_string();
        let sp = span_of(self.file, node.span());

        let recv_ident = recv.trim().rsplit("::").next().unwrap_or("").trim();
        let is_known_storage = self.storage_items.contains_key(recv_ident)
            || (!recv_ident.is_empty()
                && recv_ident.chars().any(|c| c.is_ascii_uppercase())
                && recv_ident
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c == '_' || c.is_ascii_digit()));

        match method.as_str() {
            "save" | "update" | "remove" if is_known_storage => {
                self.out
                    .written_items
                    .entry(recv_ident.to_string())
                    .or_insert(Span::new(&sp.file, sp.start, sp.start));
                self.out.writes.push(StateRef {
                    account: recv_ident.to_ascii_lowercase(),
                    field: method.clone(),
                    span: sp.clone(),
                });
            }
            "load" | "may_load" | "has" if is_known_storage => {
                self.out
                    .read_items
                    .entry(recv_ident.to_string())
                    .or_insert(Span::new(&sp.file, sp.start, sp.start));
                self.out.reads.push(StateRef {
                    account: recv_ident.to_ascii_lowercase(),
                    field: method.clone(),
                    span: sp.clone(),
                });
            }
            "set" | "remove" if recv.contains("storage") => {
                self.out
                    .written_items
                    .entry("state".to_string())
                    .or_insert(Span::new(&sp.file, sp.start, sp.start));
                self.out.writes.push(StateRef {
                    account: "state".into(),
                    field: method.clone(),
                    span: sp.clone(),
                });
            }
            "assert_admin" => {
                if self.in_conditional() {
                    self.out.unknowns.push(Unknown::at(
                        "conditional check: assert_admin".to_string(),
                        sp,
                    ));
                    visit::visit_expr_method_call(self, node);
                    return;
                }
                self.out.caller_authorized = true;
                let key = if is_known_storage {
                    recv_ident.to_string()
                } else {
                    "state".to_string()
                };
                self.out
                    .caller_auth_fields
                    .entry(key.clone())
                    .or_default()
                    .insert("admin".to_string());
                self.out.guards.push(Guard {
                    kind: GuardKind::KeyEq,
                    detail: format!("{}.admin == info_sender.key()", key.to_ascii_lowercase()),
                    span: sp.clone(),
                });
            }
            "add_message" | "add_messages" | "add_submessage" | "add_submessages" => {
                self.record_sink(SinkKind::Invoke, &format!("Response::{method}"), sp, &full);
            }
            "unwrap" | "expect" => {
                self.propagated_call_depth += 1;
                self.visit_expr(&node.receiver);
                self.propagated_call_depth -= 1;
                for arg in &node.args {
                    self.visit_expr(arg);
                }
                return;
            }
            _ => {}
        }

        visit::visit_expr_method_call(self, node);
    }

    fn visit_expr_call(&mut self, node: &'ast ExprCall) {
        let func_str = node.func.to_token_stream().to_string();
        let compact: String = func_str.chars().filter(|c| !c.is_whitespace()).collect();
        let full = node.to_token_stream().to_string();
        let sp = span_of(self.file, node.span());

        if compact.ends_with("assert_owner") || compact.ends_with("assert_admin") {
            if self.in_conditional() {
                self.out
                    .unknowns
                    .push(Unknown::at(format!("conditional check: {compact}"), sp));
                visit::visit_expr_call(self, node);
                return;
            }
            self.out.caller_authorized = true;
            self.out
                .caller_auth_fields
                .entry("state".to_string())
                .or_default()
                .insert("owner".to_string());
            self.out.guards.push(Guard {
                kind: GuardKind::KeyEq,
                detail: "state.owner == info_sender.key()".into(),
                span: sp.clone(),
            });
        } else if compact.contains("CosmosMsg::Bank") {
            self.record_sink(SinkKind::TokenTransfer, "CosmosMsg::Bank", sp, &full);
        } else if compact.contains("CosmosMsg::Wasm")
            || compact.contains("CosmosMsg::Staking")
            || compact.contains("CosmosMsg::Ibc")
            || compact.contains("CosmosMsg::Custom")
            || compact.contains("SubMsg::new")
            || compact.contains("SubMsg::reply_")
        {
            self.record_sink(SinkKind::Invoke, &compact, sp.clone(), &full);
            if compact.contains("CosmosMsg::Wasm") || compact.contains("SubMsg::") {
                let reason = format!("dynamic CosmWasm message `{compact}` effects not resolved");
                if !self.out.unknowns.iter().any(|u| u.reason == reason) {
                    self.out.unknowns.push(Unknown::at(reason, sp));
                }
            }
        } else if let Some(last) = path_last_ident(node.func.as_ref())
            && !matches!(
                last.as_str(),
                "Ok" | "Err" | "Some" | "None" | "vec" | "to_json_binary"
            )
            && !is_known_cw_std_call(&compact, &last, &self.cw_std_imports)
            && !last.chars().next().is_some_and(|c| c.is_ascii_uppercase())
            && !compact
                .rsplit("::")
                .nth(1)
                .is_some_and(|seg| seg.chars().next().is_some_and(|c| c.is_ascii_uppercase()))
        {
            let should_credit = match self.fn_index.get(&last) {
                Some(hf) if fn_returns_result(&hf.item) => {
                    self.propagated_call_depth > 0 && !self.in_conditional()
                }
                Some(hf) if fn_returns_bool(&hf.item) => false,
                _ => !self.in_conditional(),
            };
            if should_credit {
                self.out.called_helpers.insert(last);
            }
        }

        visit::visit_expr_call(self, node);
    }

    fn visit_expr_struct(&mut self, node: &'ast syn::ExprStruct) {
        let path_str = node.path.to_token_stream().to_string();
        let compact: String = path_str.chars().filter(|c| !c.is_whitespace()).collect();
        let full = node.to_token_stream().to_string();
        let sp = span_of(self.file, node.span());

        if compact.ends_with("BankMsg::Send")
            || compact.ends_with("BankMsg::Burn")
            || compact.ends_with("Cw20ExecuteMsg::Transfer")
            || compact.ends_with("Cw20ExecuteMsg::TransferFrom")
            || compact.ends_with("Cw20ExecuteMsg::Send")
            || compact.ends_with("Cw20ExecuteMsg::Mint")
            || compact.ends_with("Cw20ExecuteMsg::Burn")
        {
            self.record_sink(SinkKind::TokenTransfer, &compact, sp, &full);
        } else if compact.ends_with("WasmMsg::Execute")
            || compact.ends_with("WasmMsg::Instantiate")
            || compact.ends_with("WasmMsg::Migrate")
            || compact.ends_with("WasmMsg::UpdateAdmin")
            || compact.ends_with("WasmMsg::ClearAdmin")
        {
            self.record_sink(SinkKind::Invoke, &compact, sp, &full);
        }

        visit::visit_expr_struct(self, node);
    }

    fn visit_expr_binary(&mut self, node: &'ast syn::ExprBinary) {
        if matches!(node.op, syn::BinOp::Div(_)) {
            self.out.arith.push(ArithSite {
                kind: ArithKind::Div,
                expr: node.to_token_stream().to_string(),
                lhs: None,
                operands: Vec::new(),
                span: span_of(self.file, node.span()),
            });
        }
        visit::visit_expr_binary(self, node);
    }
}

fn extract_storage_load_item(
    rhs: &str,
    storage_items: &BTreeMap<String, CwStorageItem>,
) -> Option<String> {
    let compact: String = rhs.chars().filter(|c| !c.is_whitespace()).collect();
    for key in storage_items.keys() {
        if compact.contains(&format!("{key}.load("))
            || compact.contains(&format!("{key}.may_load("))
        {
            return Some(key.clone());
        }
    }
    if let Some(idx) = compact.find(".load(") {
        let before = &compact[..idx];
        let cand = before
            .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .next()
            .unwrap_or("");
        if !cand.is_empty()
            && cand
                .chars()
                .all(|c| c.is_ascii_uppercase() || c == '_' || c.is_ascii_digit())
        {
            return Some(cand.to_string());
        }
    }
    None
}

fn format_expr_text(expr: &str) -> String {
    crate::pretty::rust_spacing(expr.trim())
        .replace(" (& ", "(&")
        .replace(" (&", "(&")
}

fn strip_simple_method_suffix(expr: &str) -> &str {
    let s = expr.trim().trim_start_matches('&').trim();
    for suffix in [
        ".as_str()",
        ".as_ref()",
        ".clone()",
        ".to_string()",
        ".to_owned()",
    ] {
        if let Some(base) = s.strip_suffix(suffix) {
            return base.trim();
        }
    }
    s
}

fn split_rust_field(expr: &str) -> Option<(String, String)> {
    let compact: String = expr.chars().filter(|c| !c.is_whitespace()).collect();
    let clean = compact.trim_start_matches('&');
    let mut parts = clean.split('.');
    let obj = parts.next()?;
    if obj.is_empty() || !obj.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let mut fields = Vec::new();
    for part in parts {
        if part.contains('(') {
            break;
        }
        if part.is_empty() || !part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return None;
        }
        fields.push(part);
    }
    if fields.is_empty() {
        return None;
    }
    Some((obj.to_string(), fields.join(".")))
}

fn attrs_have_cfg(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| a.path().is_ident("cfg"))
}

fn stmt_has_cfg_attr(stmt: &syn::Stmt) -> bool {
    match stmt {
        syn::Stmt::Local(l) => attrs_have_cfg(&l.attrs),
        syn::Stmt::Macro(m) => attrs_have_cfg(&m.attrs),
        syn::Stmt::Expr(e, _) => expr_has_cfg_attr(e),
        syn::Stmt::Item(_) => false,
    }
}

fn expr_has_cfg_attr(expr: &Expr) -> bool {
    match expr {
        Expr::Macro(m) => attrs_have_cfg(&m.attrs),
        Expr::If(i) => attrs_have_cfg(&i.attrs),
        Expr::Call(c) => attrs_have_cfg(&c.attrs),
        Expr::MethodCall(m) => attrs_have_cfg(&m.attrs),
        Expr::Block(b) => attrs_have_cfg(&b.attrs),
        Expr::Match(m) => attrs_have_cfg(&m.attrs),
        _ => false,
    }
}

fn block_has_early_ok_return(block: &syn::Block) -> bool {
    let s = block.to_token_stream().to_string();
    s.contains("return Ok") && !s.contains("return Err")
}

fn split_macro_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut brace = 0usize;
    for ch in s.chars() {
        match ch {
            '(' => {
                paren += 1;
                cur.push(ch);
            }
            ')' => {
                paren = paren.saturating_sub(1);
                cur.push(ch);
            }
            '[' => {
                bracket += 1;
                cur.push(ch);
            }
            ']' => {
                bracket = bracket.saturating_sub(1);
                cur.push(ch);
            }
            '{' => {
                brace += 1;
                cur.push(ch);
            }
            '}' => {
                brace = brace.saturating_sub(1);
                cur.push(ch);
            }
            ',' if paren == 0 && bracket == 0 && brace == 0 => {
                out.push(std::mem::take(&mut cur));
            }
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}

fn contains_word(haystack: &str, word: &str) -> bool {
    if word.is_empty() {
        return false;
    }
    let bytes = haystack.as_bytes();
    let needle = word.as_bytes();
    let nlen = needle.len();
    if nlen > bytes.len() {
        return false;
    }
    for i in 0..=(bytes.len() - nlen) {
        if &bytes[i..i + nlen] == needle {
            let before_ok =
                i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            let after_ok = i + nlen == bytes.len()
                || !(bytes[i + nlen].is_ascii_alphanumeric() || bytes[i + nlen] == b'_');
            if before_ok && after_ok {
                return true;
            }
        }
    }
    false
}

fn fn_returns_result(item: &ItemFn) -> bool {
    match &item.sig.output {
        syn::ReturnType::Type(_, ty) => {
            let s = ty.to_token_stream().to_string();
            s.contains("Result") || s.contains("StdResult")
        }
        syn::ReturnType::Default => false,
    }
}

fn fn_returns_bool(item: &ItemFn) -> bool {
    match &item.sig.output {
        syn::ReturnType::Type(_, ty) => ty.to_token_stream().to_string().trim() == "bool",
        syn::ReturnType::Default => false,
    }
}

#[derive(Debug, PartialEq, Eq)]
enum BoolHelperCheck {
    NotACall,
    ChecksSender,
    IgnoresSender,
    Unreadable(String),
}

fn expr_mentions_sender_str(s: &str, info_name: &str, sender_aliases: &BTreeSet<String>) -> bool {
    let compact: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.contains(&format!("{info_name}.sender")) || compact.contains("info.sender") {
        return true;
    }
    sender_aliases.iter().any(|a| contains_word(s, a))
}

fn check_cw_bool_sender_helper(
    expr_str: &str,
    info_name: &str,
    sender_aliases: &BTreeSet<String>,
    fn_index: &BTreeMap<String, CwFnDef>,
) -> BoolHelperCheck {
    let Ok(expr) = syn::parse_str::<Expr>(expr_str.trim()) else {
        return BoolHelperCheck::NotACall;
    };
    match expr {
        Expr::Call(call) => {
            let sender_arg_indices: Vec<usize> = call
                .args
                .iter()
                .enumerate()
                .filter_map(|(idx, arg)| {
                    let arg_s = arg.to_token_stream().to_string();
                    expr_mentions_sender_str(&arg_s, info_name, sender_aliases).then_some(idx)
                })
                .collect();
            if sender_arg_indices.is_empty() {
                return BoolHelperCheck::NotACall;
            }
            let func_str = call.func.to_token_stream().to_string();
            let compact: String = func_str.chars().filter(|c| !c.is_whitespace()).collect();
            let Some(last) = path_last_ident(call.func.as_ref()) else {
                return BoolHelperCheck::Unreadable(compact);
            };
            if let Some(hf) = fn_index.get(&last) {
                let param_names: Vec<String> = hf
                    .item
                    .sig
                    .inputs
                    .iter()
                    .filter_map(|arg| match arg {
                        FnArg::Typed(pt) => match pt.pat.as_ref() {
                            Pat::Ident(pi) => Some(pi.ident.to_string()),
                            _ => Some(String::new()),
                        },
                        FnArg::Receiver(_) => None,
                    })
                    .collect();
                let body_str = hf.item.block.to_token_stream().to_string();
                let uses_sender = sender_arg_indices.iter().any(|&idx| {
                    param_names.get(idx).is_some_and(|p| {
                        !p.is_empty() && !p.starts_with('_') && contains_word(&body_str, p)
                    })
                });
                if uses_sender {
                    BoolHelperCheck::ChecksSender
                } else {
                    BoolHelperCheck::IgnoresSender
                }
            } else {
                BoolHelperCheck::Unreadable(compact)
            }
        }
        Expr::MethodCall(mc) => {
            let sender_in_args = mc.args.iter().any(|arg| {
                let arg_s = arg.to_token_stream().to_string();
                expr_mentions_sender_str(&arg_s, info_name, sender_aliases)
            });
            if !sender_in_args {
                return BoolHelperCheck::NotACall;
            }
            let method = mc.method.to_string();
            if matches!(
                method.as_str(),
                "is_admin" | "is_owner" | "has" | "contains" | "any"
            ) {
                BoolHelperCheck::ChecksSender
            } else if let Some(hf) = fn_index.get(&method) {
                let body_str = hf.item.block.to_token_stream().to_string();
                let uses_any_param = hf.item.sig.inputs.iter().any(|arg| match arg {
                    FnArg::Typed(pt) => match pt.pat.as_ref() {
                        Pat::Ident(pi) => {
                            let p = pi.ident.to_string();
                            !p.starts_with('_') && contains_word(&body_str, &p)
                        }
                        _ => false,
                    },
                    FnArg::Receiver(_) => false,
                });
                if uses_any_param {
                    BoolHelperCheck::ChecksSender
                } else {
                    BoolHelperCheck::IgnoresSender
                }
            } else {
                BoolHelperCheck::Unreadable(method)
            }
        }
        _ => BoolHelperCheck::NotACall,
    }
}

fn cw_expr_is_err_return(expr: &Expr) -> bool {
    match expr {
        Expr::Return(ret) => ret.expr.as_ref().is_some_and(|e| {
            let s = e.to_token_stream().to_string();
            s.starts_with("Err") || s.contains("Err(") || s.contains("Err (")
        }),
        Expr::Macro(em) => em
            .mac
            .path
            .segments
            .last()
            .is_some_and(|seg| seg.ident == "bail"),
        Expr::Call(call) => call.func.to_token_stream().to_string().trim() == "Err",
        _ => false,
    }
}

fn cw_block_unconditionally_rejects(block: &syn::Block) -> bool {
    for stmt in &block.stmts {
        match stmt {
            syn::Stmt::Expr(expr, _) if cw_expr_is_err_return(expr) => return true,
            syn::Stmt::Macro(sm)
                if sm
                    .mac
                    .path
                    .segments
                    .last()
                    .is_some_and(|seg| seg.ident == "bail") =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}

fn extract_cw_macro_expr(mac: &syn::Macro) -> Option<(BoolExpr, String)> {
    let mac_name = mac
        .path
        .segments
        .last()
        .map(|s| s.ident.to_string())
        .unwrap_or_default();
    let tokens = mac.tokens.to_string();
    match mac_name.as_str() {
        "ensure" | "assert" => {
            let first = split_macro_args(&tokens).into_iter().next()?;
            if first.is_empty() || guard_eval::has_conditional_expr(&first, SyntaxStyle::CStyle) {
                return None;
            }
            Some((
                guard_eval::parse_bool_expr(&first, SyntaxStyle::CStyle),
                first,
            ))
        }
        "ensure_eq" | "assert_eq" => {
            let args = split_macro_args(&tokens);
            if args.len() < 2 {
                return None;
            }
            let lhs = args[0].trim().to_string();
            let rhs = args[1].trim().to_string();
            let sum = format!("{lhs} == {rhs}");
            Some((BoolExpr::Cmp { lhs, rhs, eq: true }, sum))
        }
        "ensure_ne" | "assert_ne" => {
            let args = split_macro_args(&tokens);
            if args.len() < 2 {
                return None;
            }
            let lhs = args[0].trim().to_string();
            let rhs = args[1].trim().to_string();
            let sum = format!("{lhs} != {rhs}");
            Some((
                BoolExpr::Cmp {
                    lhs,
                    rhs,
                    eq: false,
                },
                sum,
            ))
        }
        _ => None,
    }
}

fn extract_cw_block_expr(block: &syn::Block) -> (BoolExpr, bool, String) {
    if cw_block_unconditionally_rejects(block) {
        return (BoolExpr::False, true, "Err".to_string());
    }
    let mut exprs = Vec::new();
    let mut parts = Vec::new();
    let mut has_guard = false;
    for stmt in &block.stmts {
        match stmt {
            syn::Stmt::Macro(sm) => {
                if let Some((e, sum)) = extract_cw_macro_expr(&sm.mac) {
                    exprs.push(e);
                    parts.push(sum);
                    has_guard = true;
                }
            }
            syn::Stmt::Expr(Expr::Macro(em), _) => {
                if let Some((e, sum)) = extract_cw_macro_expr(&em.mac) {
                    exprs.push(e);
                    parts.push(sum);
                    has_guard = true;
                }
            }
            syn::Stmt::Expr(Expr::If(nested), _) => {
                if let Some((ne, nh, ns)) = extract_cw_if_expr(nested)
                    && nh
                {
                    exprs.push(ne);
                    parts.push(ns);
                    has_guard = true;
                }
            }
            _ => {}
        }
    }
    (
        guard_eval::combine_and(exprs),
        has_guard,
        parts.join(" && "),
    )
}

fn extract_cw_if_expr(node: &ExprIf) -> Option<(BoolExpr, bool, String)> {
    if matches!(node.cond.as_ref(), Expr::Let(_)) {
        return None;
    }
    let cond_str = node.cond.to_token_stream().to_string();
    if cond_str.is_empty() || guard_eval::has_conditional_expr(&cond_str, SyntaxStyle::CStyle) {
        return None;
    }
    let cond_expr = guard_eval::parse_bool_expr(&cond_str, SyntaxStyle::CStyle);
    let (then_expr, then_has, then_sum) = extract_cw_block_expr(&node.then_branch);
    let (else_expr, else_has, else_sum) = match &node.else_branch {
        Some((_, else_e)) => match else_e.as_ref() {
            Expr::If(elif) => extract_cw_if_expr(elif)?,
            Expr::Block(eb) => extract_cw_block_expr(&eb.block),
            _ => (BoolExpr::True, false, String::new()),
        },
        None => (BoolExpr::True, false, String::new()),
    };
    let has_any = then_has || else_has;
    let combined = guard_eval::branch_combine(cond_expr, then_expr, else_expr);
    let summary = if else_sum.is_empty() {
        if then_sum.is_empty() {
            format!("if ({cond_str})")
        } else {
            format!("if ({cond_str}) {{ {then_sum} }}")
        }
    } else {
        format!("if ({cond_str}) {{ {then_sum} }} else {{ {else_sum} }}")
    };
    Some((combined, has_any, summary))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map;

    const CW_STATE: &str = r#"
use cosmwasm_schema::cw_serde;
use cosmwasm_std::Addr;
use cw_storage_plus::{Item, Map};

#[cw_serde]
pub struct Config {
    pub admin: Addr,
    pub paused: bool,
}

pub const CONFIG: Item<Config> = Item::new("config");
pub const BALANCES: Map<&Addr, u128> = Map::new("balances");
"#;

    const CW_CONTRACT: &str = r#"
use cosmwasm_std::{
    entry_point, ensure, BankMsg, Coin, Deps, DepsMut, Env, MessageInfo, Response, StdResult,
};

#[entry_point]
pub fn execute(
    deps: DepsMut,
    env: Env,
    info: MessageInfo,
    msg: ExecuteMsg,
) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::UpdateAdmin { new_admin } => execute_update_admin(deps, info, new_admin),
        ExecuteMsg::Withdraw { recipient, amount } => execute_withdraw(deps, env, info, recipient, amount),
    }
}

#[entry_point]
pub fn query(_deps: Deps, _env: Env, _msg: QueryMsg) -> StdResult<Binary> {
    unimplemented!()
}

pub fn execute_update_admin(
    deps: DepsMut,
    info: MessageInfo,
    new_admin: String,
) -> Result<Response, ContractError> {
    let mut config = CONFIG.load(deps.storage)?;
    ensure!(info.sender == config.admin, ContractError::Unauthorized {});
    config.admin = deps.api.addr_validate(&new_admin)?;
    CONFIG.save(deps.storage, &config)?;
    Ok(Response::new())
}

pub fn execute_withdraw(
    deps: DepsMut,
    _env: Env,
    _info: MessageInfo,
    recipient: String,
    amount: Vec<Coin>,
) -> Result<Response, ContractError> {
    let mut config = CONFIG.load(deps.storage)?;
    config.paused = true;
    CONFIG.save(deps.storage, &config)?;
    let msg = BankMsg::Send {
        to_address: recipient,
        amount,
    };
    Ok(Response::new().add_message(msg))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ignored_test_fn() {
        let _ = 1 + 1;
    }
}
"#;

    #[test]
    fn resolves_execute_match_arms_across_files_and_flags_no_signer_and_disagreement() {
        let files = vec![
            ("src\\state.rs".to_string(), CW_STATE.to_string()),
            ("src/contract.rs".to_string(), CW_CONTRACT.to_string()),
        ];
        let program = parse_files(&files, None);
        assert_eq!(program.framework, Framework::Cosmwasm);
        assert_eq!(program.files, vec!["src/state.rs", "src/contract.rs"]);
        assert_eq!(program.entry_points.len(), 2);

        let m = map::build(&program);
        assert_eq!(m.framework, "cosmwasm");

        let upd = m
            .instructions
            .iter()
            .find(|i| i.name == "execute::update_admin")
            .unwrap();
        assert!(upd.body_resolved);
        assert!(upd.no_signer.is_none());
        let cfg = upd.accounts.iter().find(|a| a.name == "config").unwrap();
        assert!(cfg.writable);
        assert!(
            cfg.bound_to.iter().any(|b| b.account == "info_sender"),
            "expected config bound to info_sender, got {:?}",
            cfg.bound_to
        );

        let wd = m
            .instructions
            .iter()
            .find(|i| i.name == "execute::withdraw")
            .unwrap();
        assert!(wd.body_resolved);
        assert!(wd.no_signer.is_some());
        assert!(wd.unbound_accounts.contains(&"recipient".to_string()));
        assert!(
            !m.disagreements.is_empty(),
            "expected disagreement between update_admin and withdraw on Config"
        );
    }

    #[test]
    fn recognizes_if_err_ensure_eq_and_cw_ownable_guards() {
        let src = r#"
use cosmwasm_std::{entry_point, ensure_eq, DepsMut, Env, MessageInfo, Response, WasmMsg};

#[entry_point]
pub fn execute(deps: DepsMut, env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, Error> {
    match msg {
        ExecuteMsg::IfGuard {} => handle_if(deps, info),
        ExecuteMsg::EnsureEqGuard {} => handle_ensure_eq(deps, info),
        ExecuteMsg::OwnableGuard {} => handle_ownable(deps, env, info),
    }
}

fn handle_if(deps: DepsMut, info: MessageInfo) -> Result<Response, Error> {
    let config = CONFIG.load(deps.storage)?;
    if info.sender != config.admin {
        return Err(Error::Unauthorized);
    }
    CONFIG.save(deps.storage, &config)?;
    Ok(Response::new())
}

fn handle_ensure_eq(deps: DepsMut, info: MessageInfo) -> Result<Response, Error> {
    let config = CONFIG.load(deps.storage)?;
    ensure_eq!(info.sender, config.admin, Error::Unauthorized);
    CONFIG.save(deps.storage, &config)?;
    Ok(Response::new())
}

fn handle_ownable(deps: DepsMut, _env: Env, info: MessageInfo) -> Result<Response, Error> {
    cw_ownable::assert_owner(deps.storage, &info.sender)?;
    let msg = WasmMsg::Execute {
        contract_addr: "x".into(),
        msg: Default::default(),
        funds: vec![],
    };
    Ok(Response::new().add_message(msg))
}
"#;
        let program = parse_files(&[("src/contract.rs".into(), src.into())], None);
        let m = map::build(&program);
        assert_eq!(m.instructions.len(), 3);
        for ins in &m.instructions {
            assert!(ins.no_signer.is_none(), "expected signer in {}", ins.name);
        }
    }

    #[test]
    fn handles_unresolved_callee_and_deep_nesting_safely() {
        let src = r#"
#[cosmwasm_std::entry_point]
pub fn execute(deps: DepsMut, env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, Error> {
    match msg {
        ExecuteMsg::Missing { recipient } => missing_handler(deps, info, recipient),
    }
}
"#;
        let program = parse_files(&[("src/lib.rs".into(), src.into())], None);
        assert_eq!(program.entry_points.len(), 1);
        assert!(!program.entry_points[0].body_resolved);
        assert_eq!(program.entry_points[0].unknowns.len(), 1);

        let deep = format!(
            "fn f() {{ {} {} }}",
            "(".repeat(parse::MAX_NESTING + 10),
            ")".repeat(parse::MAX_NESTING + 10)
        );
        let deep_p = parse_files(&[("src/deep.rs".into(), deep)], None);
        assert!(deep_p.entry_points.is_empty());
        assert_eq!(deep_p.unknowns.len(), 1);
    }
    #[test]
    fn resolves_helpers_aliases_inline_arms_direct_entries_and_sarif_paths() {
        let helper_src = r#"
use cosmwasm_std::{DepsMut, MessageInfo};
pub fn assert_is_admin(deps: &DepsMut, info: &MessageInfo) -> Result<(), Error> {
    let sender = info.sender;
    let config = CONFIG.load(deps.storage)?;
    ensure!(sender == config.admin, Error::Unauthorized);
    Ok(())
}
"#;
        let main_src = r#"
use cosmwasm_std::{entry_point, CosmosMsg, DepsMut, Env, MessageInfo, Response, SubMsg};
use cw_controllers::Admin;

pub const ADMIN: Admin = Admin::new("admin");

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, Error> {
    match msg {
        ExecuteMsg::Inline { recipient } => {
            ADMIN.assert_admin(deps.as_ref(), &info.sender)?;
            deps.storage.set(b"k", b"v");
            let sub = SubMsg::new(CosmosMsg::Bank(BankMsg::Send { to_address: recipient, amount: vec![] }));
            Ok(Response::new().add_submessage(sub))
        }
        ExecuteMsg::ViaHelper {} => handle_via_helper(deps, info),
    }
}

fn handle_via_helper(deps: DepsMut, info: MessageInfo) -> Result<Response, Error> {
    assert_is_admin(&deps, &info)?;
    BALANCES.update(deps.storage, &info.sender, |b| Ok(b.unwrap_or(0) + 1))?;
    Ok(Response::new())
}

#[entry_point]
pub fn migrate(deps: DepsMut, _env: Env, _msg: MigrateMsg) -> Result<Response, Error> {
    deps.storage.set(b"v", b"2");
    Ok(Response::new())
}
"#;
        let program = parse_files(
            &[
                ("src\\helpers.rs".into(), helper_src.into()),
                ("src\\contract.rs".into(), main_src.into()),
            ],
            Some("cosmwasm".into()),
        );
        let names: Vec<&str> = program
            .entry_points
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(
            names,
            vec!["execute::inline", "execute::via_helper", "migrate"]
        );

        let via_helper = program
            .entry_points
            .iter()
            .find(|e| e.name == "execute::via_helper")
            .unwrap();
        assert_eq!(via_helper.handler_spans.len(), 1);

        let m = map::build(&program);
        let inline = m
            .instructions
            .iter()
            .find(|i| i.name == "execute::inline")
            .unwrap();
        assert!(inline.no_signer.is_none());
        assert!(!inline.sinks.is_empty());

        let sarif_str = crate::render::sarif::map_sarif(&m).unwrap();
        assert!(
            !sarif_str.contains("\\"),
            "SARIF must normalize backslashes: {sarif_str}"
        );
    }

    #[test]
    fn contains_word_and_split_helpers_cover_boundaries() {
        assert!(!contains_word("a b", ""));
        assert!(!contains_word("ab", "abc"));
        assert!(contains_word("abc", "abc"));
        assert!(contains_word("foo + bar", "foo"));
        assert!(contains_word("bar + foo", "foo"));
        assert!(contains_word("a + foo + b", "foo"));
        assert!(!contains_word("xfoo", "foo"));
        assert!(!contains_word("_foo", "foo"));
        assert!(!contains_word("foox", "foo"));
        assert!(!contains_word("foo_", "foo"));
        assert!(!contains_word("hello world", "xyz"));

        assert_eq!(
            split_rust_field("cfg.owner"),
            Some(("cfg".to_string(), "owner".to_string()))
        );
        assert_eq!(
            split_rust_field("&cfg.owner.as_str()"),
            Some(("cfg".to_string(), "owner".to_string()))
        );
        assert_eq!(split_rust_field(".owner"), None);
        assert_eq!(split_rust_field("cfg."), None);
        assert_eq!(split_rust_field("cfg-1.owner"), None);
        assert_eq!(split_rust_field("cfg.own-er"), None);

        let args = split_macro_args("f(a, b), [c, d], {e, f}, g, ");
        assert_eq!(args.len(), 4);
        assert_eq!(args[0].trim(), "f(a, b)");
        assert_eq!(args[1].trim(), "[c, d]");
        assert_eq!(args[2].trim(), "{e, f}");
        assert_eq!(args[3].trim(), "g");

        let nested = split_macro_args("((a, b)), [[c, d]], {{e, f}}");
        assert_eq!(nested.len(), 3);
    }

    #[test]
    fn contract_prefix_address_param_and_param_kind_helpers() {
        assert_eq!(
            contract_prefix_from_path("contracts/vault/src/contract.rs"),
            "vault"
        );
        assert_eq!(contract_prefix_from_path("src/contract.rs"), "contract");
        assert_eq!(contract_prefix_from_path("vault/contract.rs"), "vault");
        assert_eq!(contract_prefix_from_path("contract.rs"), "contract");

        assert!(is_address_like_param("x", "Addr"));
        assert!(is_address_like_param("x", "CanonicalAddr"));
        assert!(is_address_like_param("addr_x", "String"));
        assert!(is_address_like_param("addr_x", "&str"));
        assert!(is_address_like_param("addr_x", "Option<String>"));
        assert!(!is_address_like_param("amount", "String"));
        assert!(!is_address_like_param("admin", "u64"));
        for name in [
            "my_addr",
            "recipient_id",
            "admin_key",
            "owner_key",
            "treasury_wallet",
            "beneficiary_id",
            "receiver_id",
            "operator_id",
            "contract_id",
            "spender_id",
            "validator_id",
            "to",
            "from",
            "target",
            "user",
        ] {
            assert!(
                is_address_like_param(name, "String"),
                "expected true for {name}"
            );
        }

        assert_eq!(classify_cw_param_kind("Uint128"), ParamKind::Numeric);
        assert_eq!(classify_cw_param_kind("Addr"), ParamKind::Identity);
        assert_eq!(classify_cw_param_kind("CanonicalAddr"), ParamKind::Identity);
        assert_eq!(classify_cw_param_kind("String"), ParamKind::Other);
    }

    #[test]
    fn extract_storage_load_item_and_sender_expr_and_attrs() {
        let mut items = BTreeMap::new();
        items.insert(
            "CONFIG".to_string(),
            CwStorageItem {
                const_name: "CONFIG".to_string(),
                value_ty: "Config".to_string(),
            },
        );
        assert_eq!(
            extract_storage_load_item("CONFIG.load(deps.storage)?", &items).as_deref(),
            Some("CONFIG")
        );
        assert_eq!(
            extract_storage_load_item("CONFIG.may_load(deps.storage)?", &items).as_deref(),
            Some("CONFIG")
        );
        assert_eq!(
            extract_storage_load_item("OTHER_STATE_2.load(deps.storage)?", &BTreeMap::new())
                .as_deref(),
            Some("OTHER_STATE_2")
        );
        assert_eq!(
            extract_storage_load_item("lower_var.load(deps.storage)?", &BTreeMap::new()),
            None
        );

        let pset = BTreeSet::new();
        let empty_fns = BTreeMap::new();
        let visitor = CwBodyVisitor::new("c.rs", "msg_info", &items, &pset, &empty_fns);
        assert!(visitor.is_sender_expr("msg_info.sender"));
        assert!(visitor.is_sender_expr("info.sender"));
        assert!(visitor.is_sender_expr("msg_info.sender.as_str()"));
        assert!(visitor.is_sender_expr("info.sender.as_str()"));
        assert!(!visitor.is_sender_expr("other.sender"));

        let f_test: syn::ItemFn = syn::parse_str("#[test] fn t() {}").unwrap();
        assert!(has_cfg_test(&f_test.attrs));
        let f_cfg: syn::ItemFn = syn::parse_str("#[cfg(test)] fn t() {}").unwrap();
        assert!(has_cfg_test(&f_cfg.attrs));
        let f_cfg_all: syn::ItemFn =
            syn::parse_str("#[cfg(all(test, feature = \"x\"))] fn t() {}").unwrap();
        assert!(has_cfg_test(&f_cfg_all.attrs));
        let f_plain: syn::ItemFn = syn::parse_str("#[inline] fn t() {}").unwrap();
        assert!(!has_cfg_test(&f_plain.attrs));

        let f_query: syn::ItemFn =
            syn::parse_str("pub fn my_q(deps: Deps, _env: Env) -> StdResult<()> { Ok(()) }")
                .unwrap();
        assert!(is_query_signature(&f_query));
        let f_mut: syn::ItemFn =
            syn::parse_str("pub fn my_e(deps: DepsMut, _ro: Deps) -> StdResult<()> { Ok(()) }")
                .unwrap();
        assert!(!is_query_signature(&f_mut));
        let f_no_deps: syn::ItemFn = syn::parse_str("pub fn helper(x: u64) -> u64 { x }").unwrap();
        assert!(!is_query_signature(&f_no_deps));

        let f_info: syn::ItemFn =
            syn::parse_str("pub fn exec(deps: DepsMut, msg_info: MessageInfo) {}").unwrap();
        assert_eq!(info_param_name(&f_info).as_deref(), Some("msg_info"));
        assert_eq!(info_param_name(&f_no_deps), None);
    }

    #[test]
    fn dispatch_patterns_sinks_guards_and_multi_contract_prefixing() {
        let contract_a = r#"
use cosmwasm_std::{
    entry_point, BankMsg, CosmosMsg, Deps, DepsMut, Env, MessageInfo, Response, StdResult,
    SubMsg, WasmMsg,
};

#[cfg(test)]
pub struct TestOnlyState {
    pub x: u64,
}

#[cfg(test)]
mod tests_ignored {
    pub struct HiddenState {
        pub y: u64,
    }
}

pub mod inner_mod {
    pub struct InnerState {
        pub owner: String,
    }
    pub struct ExecuteMsg {
        pub a: u64,
    }
    pub struct ConfigResponse {
        pub a: u64,
    }
    pub struct EmptyStruct;
}

#[entry_point]
pub fn custom_query(deps: Deps, _env: Env) -> StdResult<()> {
    Ok(())
}

#[entry_point]
pub fn execute(
    deps: DepsMut,
    env: Env,
    msg_info: MessageInfo,
    msg: CustomMsg,
) -> Result<Response, ContractError> {
    let res = {
        match msg {
            CustomMsg::TupleCase(recipient) => {
                let _ = handle_sinks(deps, env, msg_info, recipient)?;
                Ok(Response::new())
            }
            CustomMsg::UnitPath => handle_unit(deps, msg_info),
            BareUnit => {
                ensure_ne!(msg_info.sender, "zero", ContractError::Unauthorized {});
                let _ = ensure!(true, ContractError::Unauthorized {});
                if msg_info.sender != "admin" {
                    return Err(ContractError::Unauthorized {});
                }
                if is_admin(msg_info.sender) {
                    return Err(ContractError::Unauthorized {});
                }
                if is_owner(msg_info.sender) {
                    return Err(ContractError::Unauthorized {});
                }
                deps.storage.set(b"k", b"v");
                Ok(Response::new())
            }
        }
    };
    res
}

fn handle_unit(deps: DepsMut, msg_info: MessageInfo) -> Result<Response, ContractError> {
    if msg_info.sender != "admin" {
        return Err(ContractError::Unauthorized {});
    }
    let _ = helper_leaf();
    let _ = helper_leaf();
    Ok(Response::new())
}

fn helper_leaf() -> u64 {
    1
}

fn handle_sinks(
    deps: DepsMut,
    _env: Env,
    msg_info: MessageInfo,
    recipient: String,
) -> Result<Response, ContractError> {
    ensure!(recipient != "bad", ContractError::Unauthorized {});
    let _ = MY_STORAGE.load(deps.storage)?;
    MY_STORAGE.save(deps.storage, &1)?;
    let _ = other_obj.load(deps.storage)?;
    other_obj.save(deps.storage, &1)?;
    other_obj.set(b"k", b"v");
    let _ = CosmosMsg::Wasm(WasmMsg::Execute { contract_addr: recipient.clone(), msg: vec![], funds: vec![] });
    let _ = CosmosMsg::Staking(x);
    let _ = CosmosMsg::Ibc(x);
    let _ = CosmosMsg::Custom(x);
    let _ = SubMsg::new(x);
    let _ = SubMsg::reply_on_error(x, 1);
    let _ = BankMsg::Burn { amount: vec![] };
    let _ = Cw20ExecuteMsg::Transfer { recipient: recipient.clone(), amount: 1 };
    let _ = Cw20ExecuteMsg::TransferFrom { owner: recipient.clone(), recipient: recipient.clone(), amount: 1 };
    let _ = Cw20ExecuteMsg::Send { contract: recipient.clone(), amount: 1, msg: vec![] };
    let _ = Cw20ExecuteMsg::Mint { recipient: recipient.clone(), amount: 1 };
    let _ = Cw20ExecuteMsg::Burn { amount: 1 };
    let _ = WasmMsg::Instantiate { admin: None, code_id: 1, msg: vec![], funds: vec![], label: String::new() };
    let _ = WasmMsg::Migrate { contract_addr: recipient.clone(), new_code_id: 2, msg: vec![] };
    let _ = WasmMsg::UpdateAdmin { contract_addr: recipient.clone(), admin: recipient.clone() };
    let _ = WasmMsg::ClearAdmin { contract_addr: recipient.clone() };
    Ok(Response::new().add_message(x).add_submessage(y))
}
"#;

        let contract_b = r#"
use cosmwasm_std::{entry_point, DepsMut, Env, MessageInfo, Response};

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, Error> {
    return match msg {
        ExecuteMsg::Ping {} => {
            if info.sender != "admin" {
                return Err(Error::Unauthorized);
            }
            Ok(Response::new().add_message(m))
        }
    };
}
"#;

        let prog = parse_files(
            &[
                ("contracts/alpha/src/contract.rs".into(), contract_a.into()),
                ("contracts/beta/src/contract.rs".into(), contract_b.into()),
            ],
            Some("cosmwasm".into()),
        );

        // State types: InnerState included; TestOnlyState, HiddenState, ExecuteMsg, ConfigResponse, EmptyStruct excluded
        let st_names: Vec<&str> = prog.state_types.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(st_names, vec!["InnerState"]);

        // custom_query skipped by is_query_signature
        assert!(
            !prog
                .entry_points
                .iter()
                .any(|e| e.name.contains("custom_query"))
        );

        // Multi-file prefixing applied
        let names: Vec<&str> = prog.entry_points.iter().map(|e| e.name.as_str()).collect();
        assert!(
            names.contains(&"alpha::execute::tuple_case"),
            "names={names:?}"
        );
        assert!(
            names.contains(&"alpha::execute::unit_path"),
            "names={names:?}"
        );
        assert!(
            names.contains(&"alpha::execute::bare_unit"),
            "names={names:?}"
        );
        assert!(names.contains(&"beta::execute::ping"), "names={names:?}");

        let bare = prog
            .entry_points
            .iter()
            .find(|e| e.name == "alpha::execute::bare_unit")
            .unwrap();
        assert!(bare.guards.len() >= 4, "guards={:?}", bare.guards);
        assert!(
            bare.accounts
                .iter()
                .any(|a| a.name == "state" && a.writable)
        );

        let unit = prog
            .entry_points
            .iter()
            .find(|e| e.name == "alpha::execute::unit_path")
            .unwrap();
        assert!(!unit.accounts.iter().any(|a| a.name == "state"));
        assert!(!unit.unknowns.is_empty());
        assert!(
            unit.accounts
                .iter()
                .any(|a| a.name == "info_sender" && a.is_signer())
        );

        let tuple_ep = prog
            .entry_points
            .iter()
            .find(|e| e.name == "alpha::execute::tuple_case")
            .unwrap();
        // Verify storage writes/reads only for MY_STORAGE, not other_obj
        assert!(tuple_ep.writes.iter().any(|w| w.account == "my_storage"));
        assert!(!tuple_ep.writes.iter().any(|w| w.account == "other_obj"));
        assert!(tuple_ep.reads.iter().any(|r| r.account == "my_storage"));
        assert!(!tuple_ep.reads.iter().any(|r| r.account == "other_obj"));
        // Verify all sink targets recorded (deduplicated add_message/add_submessage on same line)
        let sink_targets: BTreeSet<&str> =
            tuple_ep.sinks.iter().map(|s| s.target.as_str()).collect();
        for expected in [
            "CosmosMsg::Wasm",
            "CosmosMsg::Staking",
            "CosmosMsg::Ibc",
            "CosmosMsg::Custom",
            "SubMsg::new",
            "SubMsg::reply_on_error",
            "BankMsg::Burn",
            "Cw20ExecuteMsg::Transfer",
            "Cw20ExecuteMsg::TransferFrom",
            "Cw20ExecuteMsg::Send",
            "Cw20ExecuteMsg::Mint",
            "Cw20ExecuteMsg::Burn",
            "WasmMsg::Execute",
            "WasmMsg::Instantiate",
            "WasmMsg::Migrate",
            "WasmMsg::UpdateAdmin",
            "WasmMsg::ClearAdmin",
            "Response::add_submessage",
        ] {
            assert!(
                sink_targets.contains(expected),
                "missing sink {expected} in {sink_targets:?}"
            );
        }
        assert!(
            !sink_targets.contains("Response::add_message"),
            "same-line add_message should be deduplicated"
        );
    }

    #[test]
    fn residual_cosmwasm_mutant_kills() {
        // contract_prefix_from_path with 3 parts kills len - 3 vs len / 3
        assert_eq!(contract_prefix_from_path("vault/src/contract.rs"), "vault");

        // extract_arm_callee on Expr::Try and multi-stmt Block
        let try_expr: Expr = syn::parse_str("handle_foo(deps, info)?").unwrap();
        assert_eq!(extract_arm_callee(&try_expr).as_deref(), Some("handle_foo"));
        let two_stmt_block: Expr = syn::parse_str("{ helper_a(); helper_b() }").unwrap();
        assert_eq!(extract_arm_callee(&two_stmt_block), None);

        // record_comparison_guard: is_eq == false with sender must NOT authorize caller,
        // and param only on lhs must be recorded in checked_params
        let items = BTreeMap::new();
        let mut pset = BTreeSet::new();
        pset.insert("recipient".to_string());
        let empty_fns = BTreeMap::new();
        let mut v = CwBodyVisitor::new("c.rs", "info", &items, &pset, &empty_fns);
        v.record_comparison_guard("info.sender", "bad", false, Span::new("c.rs", 1, 1));
        assert!(!v.out.caller_authorized);
        v.record_comparison_guard("recipient", "other", false, Span::new("c.rs", 2, 2));
        assert!(v.out.checked_params.contains("recipient"));

        // handle_macro: ensure!(cond) non-empty vs empty, ensure_ne! with 2 args vs 1 arg
        let m_req: syn::ExprMacro = syn::parse_str("ensure!(is_valid, Err)").unwrap();
        let m_empty: syn::ExprMacro = syn::parse_str("ensure!()").unwrap();
        let m_ne: syn::ExprMacro = syn::parse_str("ensure_ne!(a, b, Err)").unwrap();
        let m_ne_one: syn::ExprMacro = syn::parse_str("ensure_ne!(a)").unwrap();
        let mut v2 = CwBodyVisitor::new("c.rs", "info", &items, &pset, &empty_fns);
        v2.visit_expr_macro(&m_req);
        v2.visit_expr_macro(&m_empty);
        v2.visit_expr_macro(&m_ne);
        v2.visit_expr_macro(&m_ne_one);
        assert!(
            v2.out
                .guards
                .iter()
                .any(|g| g.kind == GuardKind::Require && g.detail.trim() == "is_valid")
        );
        assert!(!v2.out.guards.iter().any(|g| g.detail.is_empty()));
        assert!(
            v2.out
                .guards
                .iter()
                .any(|g| g.kind == GuardKind::KeyNeq && g.detail == "a != b")
        );
        assert_eq!(v2.out.guards.len(), 2);

        // visit_expr_if: each caller auth branch individually + non-auth branch
        for (cond, expect_auth) in [
            ("info.sender", true),
            ("is_admin(x)", true),
            ("is_owner(x)", true),
            ("other_flag", false),
        ] {
            let expr_if: syn::ExprIf =
                syn::parse_str(&format!("if {cond} {{ return Err(e); }}")).unwrap();
            let mut vi = CwBodyVisitor::new("c.rs", "info", &items, &pset, &empty_fns);
            vi.visit_expr_if(&expr_if);
            assert_eq!(vi.out.caller_authorized, expect_auth, "cond={cond}");
        }

        // visit_expr_method_call: CamelCase is not storage; non-storage .set() is not a write
        let mc_camel: syn::ExprMethodCall =
            syn::parse_str("CamelCase.save(deps.storage, &1)").unwrap();
        let mc_set: syn::ExprMethodCall = syn::parse_str("other_obj.set(b\"k\", b\"v\")").unwrap();
        let mut vm = CwBodyVisitor::new("c.rs", "info", &items, &pset, &empty_fns);
        vm.visit_expr_method_call(&mc_camel);
        vm.visit_expr_method_call(&mc_set);
        assert!(vm.out.writes.is_empty());

        // finalize_entry_point: fallback state creation + constraint deduplication
        let mut a_writes_only = CwAnalysis::default();
        a_writes_only.writes.push(StateRef {
            account: "state".into(),
            field: "x".into(),
            span: Span::new("c.rs", 5, 5),
        });
        let ep_w = finalize_entry_point(
            "w",
            "w",
            Span::new("c.rs", 1, 10),
            &[],
            &[],
            a_writes_only,
            vec![],
            &items,
        );
        let st_w = ep_w.accounts.iter().find(|a| a.name == "state").unwrap();
        assert!(st_w.writable);
        assert!(matches!(&st_w.kind, AccountKind::Typed { ty } if ty == "ContractState"));

        let a_auth_only = CwAnalysis {
            caller_authorized: true,
            ..Default::default()
        };
        let ep_a = finalize_entry_point(
            "a",
            "a",
            Span::new("c.rs", 1, 10),
            &[],
            &[],
            a_auth_only,
            vec![],
            &items,
        );
        assert!(!ep_a.accounts.iter().any(|a| a.name == "state"));

        let ep_empty = finalize_entry_point(
            "e",
            "e",
            Span::new("c.rs", 1, 10),
            &[],
            &[],
            CwAnalysis::default(),
            vec![],
            &items,
        );
        assert!(!ep_empty.accounts.iter().any(|a| a.name == "state"));

        let mut a_dup = CwAnalysis::default();
        a_dup
            .read_items
            .insert("CONFIG".into(), Span::new("src/contract.rs", 2, 2));
        a_dup
            .caller_auth_fields
            .entry("CONFIG".into())
            .or_default()
            .insert("admin".into());
        a_dup
            .caller_auth_fields
            .entry("config".into())
            .or_default()
            .insert("admin".into());
        let ep_dup = finalize_entry_point(
            "d",
            "d",
            Span::new("c.rs", 1, 10),
            &[],
            &[],
            a_dup,
            vec![],
            &items,
        );
        let cfg_acct = ep_dup.accounts.iter().find(|a| a.name == "config").unwrap();
        let c_count = cfg_acct
            .constraints
            .iter()
            .filter(|c| matches!(c, Constraint::Constraint { expr } if expr == "config.admin == info_sender.key()"))
            .count();
        assert_eq!(c_count, 1);

        // resolve_helpers: 2-hop transitive helper chain
        let chain_src = r#"
use cosmwasm_std::{entry_point, DepsMut, Env, MessageInfo, Response};
#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, _info: MessageInfo, _msg: ExecuteMsg) -> Result<Response, Error> {
    hop_one(deps)
}
fn hop_one(deps: DepsMut) -> Result<Response, Error> {
    hop_two(deps)
}
fn hop_two(deps: DepsMut) -> Result<Response, Error> {
    VAULT.save(deps.storage, &1)?;
    Ok(Response::new())
}
"#;
        let prog = parse_files(&[("src/contract.rs".into(), chain_src.into())], None);
        assert!(
            prog.entry_points[0]
                .writes
                .iter()
                .any(|w| w.account == "vault")
        );
    }

    #[test]
    fn r11_cfg_attr_entry_point_helper_file_and_vm_callbacks() {
        let lib_src = r#"
use cosmwasm_std::{entry_point, DepsMut, Env, MessageInfo, Reply, Response, StdResult, BankMsg, Coin};
#[cfg_attr(not(feature = "library"), entry_point)]
pub fn instantiate(deps: DepsMut, env: Env, info: MessageInfo, msg: InstantiateMsg) -> StdResult<Response> {
    _instantiate(deps, env, info, msg)
}
#[cfg_attr(not(feature = "library"), cosmwasm_std::entry_point)]
pub fn reply(_deps: DepsMut, _env: Env, _msg: Reply) -> StdResult<Response> {
    Ok(Response::new().add_message(BankMsg::Send { to_address: "a".into(), amount: vec![Coin::new(1u128, "uatom")] }))
}
#[cfg_attr(not(feature = "library"), entry_point)]
pub fn sudo(_deps: DepsMut, _env: Env, msg: SudoMsg) -> StdResult<Response> {
    match msg {
        SudoMsg::Drain {} => Ok(Response::new().add_message(BankMsg::Send { to_address: "a".into(), amount: vec![] })),
    }
}
#[cfg_attr(not(feature = "library"), entry_point)]
pub fn ibc_destination_callback(_deps: DepsMut, _env: Env, _msg: IbcMsg) -> StdResult<Response> {
    Ok(Response::new().add_message(BankMsg::Send { to_address: "a".into(), amount: vec![] }))
}
#[cfg_attr(not(feature = "library"), allow(dead_code))]
pub fn not_an_entry_point(_deps: DepsMut) {}
"#;
        let contract_src = r#"
use cosmwasm_std::{DepsMut, Env, MessageInfo, Response, StdResult};
use cw_storage_plus::Item;
pub const CONFIG: Item<Config> = Item::new("config");
pub fn _instantiate(deps: DepsMut, _env: Env, _info: MessageInfo, _msg: InstantiateMsg) -> StdResult<Response> {
    CONFIG.save(deps.storage, &Config {})?;
    Ok(Response::new())
}
"#;
        let prog = parse_files(
            &[
                ("src/lib.rs".into(), lib_src.into()),
                ("src/contract.rs".into(), contract_src.into()),
            ],
            None,
        );
        let map = crate::map::build(&prog);
        let names: Vec<&str> = map.instructions.iter().map(|i| i.name.as_str()).collect();
        assert!(
            names.contains(&"instantiate"),
            "missing instantiate: {names:?}"
        );
        assert!(names.contains(&"reply"), "missing reply: {names:?}");
        assert!(
            names.contains(&"sudo::drain"),
            "missing sudo::drain: {names:?}"
        );
        assert!(
            names.contains(&"ibc_destination_callback"),
            "missing ibc_destination_callback: {names:?}"
        );
        assert!(!names.contains(&"not_an_entry_point"));

        let inst = map
            .instructions
            .iter()
            .find(|i| i.name == "instantiate")
            .unwrap();
        let cfg = inst.accounts.iter().find(|a| a.name == "config").unwrap();
        assert_eq!(cfg.span.file, "src/contract.rs");

        for cb in ["reply", "sudo::drain"] {
            let ins = map.instructions.iter().find(|i| i.name == cb).unwrap();
            assert!(ins.called_by_chain, "{cb} should be marked called_by_chain");
            assert!(
                ins.no_signer.is_none(),
                "{cb} should not be flagged no_signer"
            );
        }
        let ibc = map
            .instructions
            .iter()
            .find(|i| i.name == "ibc_destination_callback")
            .unwrap();
        assert!(!ibc.called_by_chain);
        assert!(ibc.no_signer.is_some());

        assert!(is_chain_invoked_entry_point("reply"));
        assert!(is_chain_invoked_entry_point("sudo"));
        for name in [
            "ibc_packet_receive",
            "ibc_packet_ack",
            "ibc_packet_timeout",
            "ibc_source_callback",
            "ibc_destination_callback",
            "ibc_channel_open",
            "ibc_channel_connect",
            "ibc_channel_close",
            "execute",
            "instantiate",
        ] {
            assert!(!is_chain_invoked_entry_point(name));
        }
    }

    #[test]
    fn pr39_mutant_coverage() {
        let non_ep: syn::Path = syn::parse_str("allow").unwrap();
        assert!(!is_entry_point_path(&non_ep));
        let ep_path: syn::Path = syn::parse_str("cosmwasm_std::entry_point").unwrap();
        assert!(is_entry_point_path(&ep_path));

        let empty = BTreeSet::new();
        assert!(is_known_cw_std_call(
            "cosmwasm_std::from_json",
            "from_json",
            &empty
        ));
        assert!(!is_known_cw_std_call(
            "cosmwasm_std::not_a_std_fn",
            "not_a_std_fn",
            &empty
        ));
        assert!(!is_known_cw_std_call(
            "other_crate::from_json",
            "from_json",
            &empty
        ));

        let mut glob_imp = BTreeSet::new();
        glob_imp.insert("*".to_string());
        assert!(is_known_cw_std_call("from_json", "from_json", &glob_imp));
        assert!(!is_known_cw_std_call(
            "mystery_helper",
            "mystery_helper",
            &glob_imp
        ));

        let dup_wasm_src = r#"
use cosmwasm_std::{entry_point, CosmosMsg, DepsMut, Env, MessageInfo, Response};
#[allow(dead_code)]
fn helper_not_entry() {}
#[entry_point]
pub fn execute(_deps: DepsMut, _env: Env, _info: MessageInfo, _msg: ExecuteMsg) -> Result<Response, Error> {
    let a = CosmosMsg::Wasm(x);
    let b = CosmosMsg::Wasm(x);
    Ok(Response::new().add_message(a).add_message(b))
}
"#;
        let prog = parse_files(&[("src/contract.rs".into(), dup_wasm_src.into())], None);
        assert_eq!(prog.entry_points.len(), 1);
        let dyn_unknowns: Vec<_> = prog.entry_points[0]
            .unknowns
            .iter()
            .filter(|u| u.reason.contains("dynamic CosmWasm message"))
            .collect();
        assert_eq!(dyn_unknowns.len(), 1, "{dyn_unknowns:?}");
    }
}
