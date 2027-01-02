mod checks;
mod not_read;
mod value;

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use super::rejection::{Demand, Needed, Outcomes, Returns};
use proc_macro2::Span as PmSpan;
use quote::ToTokens;
use syn::spanned::Spanned;
use syn::visit::Visit;
use syn::{Expr, Field, FnArg, GenericArgument, Item, Meta, Pat, PathArguments, Type};

use crate::ir::*;
use crate::span::Span;

const MAX_DEPTH: usize = 8;
const MAX_EXPANSIONS: usize = 512;
const MAX_COMPOSITE_DEPTH: usize = 4;

pub fn parse_files(files: &[(String, String)], anchor_version: Option<String>) -> Program {
    let (files, too_deep): (Vec<_>, Vec<_>) = files
        .iter()
        .cloned()
        .partition(|(_, src)| !crate::frontend::parse::nesting_too_deep(src));

    let owned = files.clone();
    let mut program = crate::frontend::parse::on_big_stack(move || {
        parse_on_this_stack(&owned, anchor_version)
    })
    .unwrap_or_else(|| {
        crate::frontend::parse::aborted_program(
            Framework::Anchor,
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

fn parse_on_this_stack(files: &[(String, String)], anchor_version: Option<String>) -> Program {
    let mut model = Model::default();
    let read = not_read::Files::new(files);
    for (path, src) in files {
        match syn::parse_file(src) {
            Ok(ast) => {
                model.unknowns.extend(read.not_read_from(path, &ast.items));
                model.files.push(path.clone());
                let mut module = module_prefix(path);
                collect_items(path, &ast.items, &mut module, false, &mut model);
                NamesOfBodies(&mut model.bodies).visit_file(&ast);
            }
            Err(e) => model.unknowns.push(Unknown::at(
                format!("{path}: parse error: {e}"),
                Span::new(path, 1, 1),
            )),
        }
    }
    model.files.sort();

    let mut program = Program::empty(Framework::Anchor);
    program.anchor_version = anchor_version;
    program.files = model.files.clone();
    program.sources = files.to_vec();
    program.loc = files.iter().map(|(_, src)| src.lines().count()).sum();
    program.unknowns = model.unknowns.clone();

    let mut instructions: Vec<&FnDef> = model.free.iter().filter(|f| f.is_instruction).collect();
    instructions.sort_by(|a, b| (&a.span.file, a.span.start).cmp(&(&b.span.file, b.span.start)));

    let expander = Expander::new(&model);
    let resolver = checks::Resolver::new(&model);
    for f in instructions {
        let accounts_type = f.ctx_type.clone();
        let mut accounts: Vec<AccountParam> = Vec::new();
        let mut flatten_seen: BTreeSet<String> = BTreeSet::new();
        if let Some(t) = &accounts_type {
            if model.accounts.contains_key(t) {
                program.unknowns.extend(flatten_accounts(
                    &model,
                    t,
                    &f.file,
                    "",
                    0,
                    &mut accounts,
                    &mut flatten_seen,
                ));
            } else {
                program.unknowns.push(Unknown::at(
                    format!(
                        "instruction {} references unknown Accounts struct {t}",
                        f.name
                    ),
                    f.span.clone(),
                ));
            }
        } else {
            program.unknowns.push(Unknown::at(
                format!(
                    "instruction {} does not take a `Context<..>` this frontend can read; its \
                     accounts are not listed",
                    f.name
                ),
                f.span.clone(),
            ));
        }
        let map: BTreeMap<String, AccountParam> = accounts
            .iter()
            .map(|a| (a.name.clone(), a.clone()))
            .collect();

        let expanded = expander.expand(f, &map, accounts_type.as_deref());

        // A close constraint is a lamport sink on the closing account.
        let mut sinks = expanded.effects.sinks;
        attach_cpi_args(&mut sinks, &expanded.effects.cpi_structs);
        for a in &accounts {
            if a.has(|c| matches!(c, Constraint::Close)) {
                sinks.push(Sink {
                    kind: SinkKind::Other {
                        name: "close-lamports".into(),
                    },
                    target: a.name.clone(),
                    authority_signer: None,
                    uses_signer_seeds: false,
                    span: a.span.clone(),
                    args: Vec::new(),
                });
            }
        }

        let body_resolved = expanded.body_resolved;
        let body_complete = expanded.body_complete;
        let no_facts = expanded.effects.writes.is_empty()
            && expanded.effects.reads.is_empty()
            && expanded.effects.arith.is_empty()
            && expanded.effects.guards.is_empty()
            && !expanded.effects.uses_remaining_accounts
            && sinks.is_empty();
        let handler = expanded.primary_handler.unwrap_or_else(|| f.qualname());
        let mut unknowns = expanded.effects.unknowns;
        if !body_resolved {
            unknowns.push(Unknown::at(
                "instruction body was not resolved; cells are reported as not examined",
                f.span.clone(),
            ));
        } else if !body_complete && unknowns.is_empty() {
            unknowns.push(Unknown::at(
                "instruction body has an effect-affecting gap; a write or a check may be missing",
                f.span.clone(),
            ));
        } else if unknowns.is_empty() && no_facts {
            // Never silently empty (R1-1): if the body produced no facts and
            // no Unknown, say so.
            unknowns.push(Unknown::at(
                "instruction body produced no resolvable facts; it may be empty or generated by a macro",
                f.span.clone(),
            ));
        }

        let checked = checks::report(&resolver, f, &accounts);
        program.entry_points.push(EntryPoint {
            checks: Some(checked),
            name: f.name.clone(),
            handler,
            body_resolved,
            span: f.span.clone(),
            accounts_type,
            params: f
                .params
                .iter()
                .map(|(name, ty)| Param {
                    name: name.clone(),
                    ty: ty.clone(),
                    kind: param_kind(ty),
                })
                .collect(),
            accounts,
            writes: dedup_state(expanded.effects.writes),
            reads: dedup_state(expanded.effects.reads),
            sinks: dedup_sinks(sinks),
            arith: expanded.effects.arith,
            guards: expanded.effects.guards,
            uses_remaining_accounts: expanded.effects.uses_remaining_accounts,
            handler_spans: dedup_spans(expanded.handler_spans),
            unknowns,
        });
    }

    // A struct may have been parsed after an `impl` in another file.
    let accounts_names: BTreeSet<String> = model.accounts.keys().cloned().collect();
    for m in &mut model.methods {
        if let Some(t) = &m.impl_ty
            && accounts_names.contains(t)
        {
            m.impl_is_accounts = true;
        }
    }

    program.accounts_structs = model
        .accounts
        .values()
        .flatten()
        .map(|a| AccountsStruct {
            name: a.name.clone(),
            span: a.span.clone(),
            fields: a.fields.clone(),
        })
        .collect();
    program.state_types = model.states.values().cloned().collect();
    program
}

// ---------------------------------------------------------------------------
// Crate model
// ---------------------------------------------------------------------------

type PlainStruct = (String, BTreeMap<String, String>);

#[derive(Default)]
struct Model {
    free: Vec<FnDef>,
    methods: Vec<FnDef>,
    accounts: BTreeMap<String, Vec<RawAccounts>>,
    states: BTreeMap<String, StateType>,
    files: Vec<String>,
    unknowns: Vec<Unknown>,
    imports: Vec<Import>,
    type_aliases: BTreeMap<String, Type>,
    structs: BTreeMap<String, Vec<PlainStruct>>,
    bodies: BTreeMap<String, usize>,
    shadowed_macros: BTreeSet<String>,
}

#[derive(Clone)]
struct Import {
    module: Vec<String>,
    target: Vec<String>,
    glob: bool,
    public: bool,
    name: Option<String>,
    alias: Option<String>,
}

#[derive(Clone)]
struct FnDef {
    file: String,
    module: Vec<String>,
    name: String,
    impl_ty: Option<String>,
    impl_is_accounts: bool,
    is_instruction: bool,
    ctx_type: Option<String>,
    params: Vec<(String, String)>,
    inputs: Vec<String>,
    input_types: Vec<Option<String>>,
    output: Option<String>,
    attrs: Vec<syn::Attribute>,
    span: Span,
    returns: Returns,
    block: syn::Block,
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

impl Model {
    fn account_for(&self, name: &str, caller_file: &str) -> Option<&RawAccounts> {
        let list = self.accounts.get(name)?;
        let prefix = crate_prefix(caller_file);
        if !prefix.is_empty()
            && let Some(found) = list.iter().find(|a| crate_prefix(&a.span.file) == prefix)
        {
            return Some(found);
        }
        list.last()
    }
}

#[derive(Clone)]
struct RawAccounts {
    name: String,
    span: Span,
    module: Vec<String>,
    params: Vec<AccountParam>,
    attributes: Vec<Vec<AttributeItem>>,
    fields: Vec<String>,
}

#[derive(Clone)]
struct AttributeItem {
    key: String,
    may_exist_already: bool,
    target: Option<String>,
    value: Option<Expr>,
    text: String,
    span: Span,
    cfg: Option<String>,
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

fn collect_use(module: &[String], item: &syn::ItemUse, out: &mut Vec<Import>) {
    fn walk(
        module: &[String],
        tree: &syn::UseTree,
        prefix: &mut Vec<String>,
        out: &mut Vec<Import>,
    ) {
        match tree {
            syn::UseTree::Path(p) => {
                prefix.push(p.ident.to_string());
                walk(module, &p.tree, prefix, out);
                prefix.pop();
            }
            syn::UseTree::Glob(_) => out.push(Import {
                module: module.to_vec(),
                target: prefix.clone(),
                glob: true,
                public: false,
                name: None,
                alias: None,
            }),
            syn::UseTree::Name(n) => out.push(Import {
                module: module.to_vec(),
                target: prefix.clone(),
                glob: false,
                public: false,
                name: Some(n.ident.to_string()),
                alias: None,
            }),
            syn::UseTree::Rename(r) => out.push(Import {
                module: module.to_vec(),
                target: prefix.clone(),
                glob: false,
                public: false,
                name: Some(r.ident.to_string()),
                alias: Some(r.rename.to_string()),
            }),
            syn::UseTree::Group(g) => {
                for t in &g.items {
                    walk(module, t, prefix, out);
                }
            }
        }
    }
    let known = out.len();
    walk(module, &item.tree, &mut Vec::new(), out);
    let public = !matches!(item.vis, syn::Visibility::Inherited);
    for import in &mut out[known..] {
        import.public = public;
    }
}

fn resolve_use_target(from: &[String], target: &[String]) -> Option<Vec<String>> {
    let mut rest = target;
    let mut base: Vec<String>;
    match rest.first().map(String::as_str) {
        Some("crate") => {
            base = Vec::new();
            rest = &rest[1..];
        }
        Some("self") => {
            base = from.to_vec();
            rest = &rest[1..];
        }
        Some("super") => {
            base = from.to_vec();
            while rest.first().map(String::as_str) == Some("super") {
                base.pop()?;
                rest = &rest[1..];
            }
        }
        _ => {
            base = from.to_vec();
        }
    }
    base.extend(rest.iter().cloned());
    Some(base)
}

struct NamesOfBodies<'a>(&'a mut BTreeMap<String, usize>);

impl NamesOfBodies<'_> {
    fn add(&mut self, name: String) {
        *self.0.entry(name).or_default() += 1;
    }

    fn add_from_macro(&mut self, tokens: proc_macro2::TokenStream) {
        let mut after_fn = false;
        for token in tokens {
            match token {
                proc_macro2::TokenTree::Group(group) => {
                    self.add_from_macro(group.stream());
                    after_fn = false;
                }
                proc_macro2::TokenTree::Ident(ident) => {
                    if after_fn {
                        self.add(ident.to_string());
                    }
                    after_fn = ident == "fn";
                }
                _ => after_fn = false,
            }
        }
    }
}

impl<'ast> Visit<'ast> for NamesOfBodies<'_> {
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.add(node.sig.ident.to_string());
        syn::visit::visit_item_fn(self, node);
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        self.add(node.sig.ident.to_string());
        syn::visit::visit_impl_item_fn(self, node);
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        if node.default.is_some() {
            self.add(node.sig.ident.to_string());
        }
        syn::visit::visit_trait_item_fn(self, node);
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        self.add_from_macro(node.tokens.clone());
    }
}

fn collect_items(
    path: &str,
    items: &[Item],
    module: &mut Vec<String>,
    in_program: bool,
    model: &mut Model,
) {
    for item in items {
        if let Item::Struct(s) = item {
            let fields = s
                .fields
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    let name = f
                        .ident
                        .as_ref()
                        .map_or_else(|| i.to_string(), |n| n.to_string());
                    (name, type_to_string(&f.ty))
                })
                .collect();
            model
                .structs
                .entry(s.ident.to_string())
                .or_default()
                .push((path.to_string(), fields));
        }
        match item {
            Item::Type(t) => {
                model
                    .type_aliases
                    .entry(t.ident.to_string())
                    .or_insert_with(|| (*t.ty).clone());
            }
            Item::Use(u) => {
                let before = model.imports.len();
                collect_use(module, u, &mut model.imports);
                for imp in &model.imports[before..] {
                    if imp.glob {
                        continue;
                    }
                    let root = imp.target.first().map(String::as_str).unwrap_or("");
                    if matches!(root, "anchor_lang" | "std" | "core" | "anyhow") {
                        continue;
                    }
                    if let Some(name) = imp.alias.as_deref().or(imp.name.as_deref())
                        && is_check_macro_name(name)
                    {
                        model.shadowed_macros.insert(name.to_string());
                    }
                }
            }
            Item::Macro(m) => {
                if m.mac.path.is_ident("macro_rules")
                    && let Some(ident) = &m.ident
                {
                    model.shadowed_macros.insert(ident.to_string());
                }
            }
            Item::Mod(m) => {
                if let Some((_, sub)) = &m.content {
                    let program_mod = in_program || has_attr_path(&m.attrs, "program");
                    module.push(m.ident.to_string());
                    collect_items(path, sub, module, program_mod, model);
                    module.pop();
                }
            }
            Item::Fn(f) => {
                collect_block_macros(&f.block, &mut model.shadowed_macros);
                let is_instruction = in_program;
                let def = make_fn(path, module, f, None, false, is_instruction);
                model.free.push(def);
            }
            Item::Impl(im) => {
                let ty = type_name(&im.self_ty);
                let is_accounts = model.accounts.contains_key(&ty);
                for it in &im.items {
                    if let syn::ImplItem::Fn(m) = it {
                        let f = syn::ItemFn {
                            attrs: m.attrs.clone(),
                            vis: m.vis.clone(),
                            sig: m.sig.clone(),
                            block: Box::new(m.block.clone()),
                        };
                        let def = make_fn(path, module, &f, Some(ty.clone()), is_accounts, false);
                        model.methods.push(def);
                    }
                }
            }
            Item::Struct(s) if has_derive(&s.attrs, "Accounts") => {
                let name = s.ident.to_string();
                let span = struct_span(path, s);
                let mut params = Vec::new();
                let mut attributes = Vec::new();
                let mut fields = Vec::new();
                if let syn::Fields::Named(named) = &s.fields {
                    for f in &named.named {
                        attributes.push(attribute_items(path, f));
                        fields.push(f.ident.as_ref().map(|i| i.to_string()).unwrap_or_default());
                        params.push(parse_account_param(path, f, &model.type_aliases));
                    }
                } else {
                    model.unknowns.push(Unknown::at(
                        format!("Accounts struct {name} has unnamed fields"),
                        span.clone(),
                    ));
                }
                model
                    .accounts
                    .entry(name.clone())
                    .or_default()
                    .push(RawAccounts {
                        name,
                        span,
                        module: module.clone(),
                        params,
                        attributes,
                        fields,
                    });
            }
            Item::Struct(s) if has_attr_path(&s.attrs, "account") => {
                let name = s.ident.to_string();
                let span = struct_span(path, s);
                let mut fields = Vec::new();
                if let syn::Fields::Named(named) = &s.fields {
                    for f in &named.named {
                        fields.push(StateField {
                            name: f.ident.as_ref().map(|i| i.to_string()).unwrap_or_default(),
                            ty: type_to_string(&f.ty),
                        });
                    }
                }
                model
                    .states
                    .insert(name.clone(), StateType { name, span, fields });
            }
            _ => {}
        }
    }
    // Methods on Accounts structs declared after the struct in the file still
    // need `impl_is_accounts`; fix up now that the pass has seen the struct.
    let accounts_names: BTreeSet<String> = model.accounts.keys().cloned().collect();
    for m in &mut model.methods {
        if let Some(t) = &m.impl_ty
            && accounts_names.contains(t)
        {
            m.impl_is_accounts = true;
        }
    }
}

fn make_fn(
    path: &str,
    module: &[String],
    f: &syn::ItemFn,
    impl_ty: Option<String>,
    impl_is_accounts: bool,
    is_instruction: bool,
) -> FnDef {
    let mut ctx_type = None;
    let mut params = Vec::new();
    for (i, input) in f.sig.inputs.iter().enumerate() {
        if let FnArg::Typed(pt) = input {
            let pname = pat_ident(&pt.pat);
            // Anchor v2 ("anchor-next") writes the context as a reference and
            // may name the parameter anything: detect it by type, through
            // `&`, `&mut`, parens and `Box`, and keep the name check for the
            // older style.
            let by_type = context_generic(&pt.ty);
            if i == 0 && (pname == "ctx" || by_type.is_some()) {
                ctx_type = by_type;
            } else if pname != "self" {
                params.push((pname, type_to_string(&pt.ty)));
            }
        }
    }
    let mut inputs = Vec::new();
    let mut input_types = Vec::new();
    for input in &f.sig.inputs {
        match input {
            FnArg::Receiver(_) => {
                inputs.push("self".to_string());
                input_types.push(impl_ty.clone());
            }
            FnArg::Typed(pt) => {
                inputs.push(pat_ident(&pt.pat));
                input_types.push(Some(type_to_string(&pt.ty)));
            }
        }
    }
    let output = match &f.sig.output {
        syn::ReturnType::Default => None,
        syn::ReturnType::Type(_, ty) => {
            let generics: BTreeSet<String> = f
                .sig
                .generics
                .type_params()
                .map(|p| p.ident.to_string())
                .collect();
            let text = type_to_string(ty);
            let is_generic = text
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .any(|word| generics.contains(word));
            (!is_generic).then_some(text)
        }
    };
    let span = span_of(path, f.sig.ident.span(), f.block.brace_token.span.close());
    FnDef {
        inputs,
        input_types,
        output,
        file: path.to_string(),
        module: module.to_vec(),
        name: f.sig.ident.to_string(),
        impl_ty,
        impl_is_accounts,
        is_instruction,
        ctx_type,
        params,
        attrs: f.attrs.clone(),
        span,
        returns: Returns::of(&f.sig),
        block: (*f.block).clone(),
    }
}

// ---------------------------------------------------------------------------
// Expansion: entry point -> call graph
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct CpiStruct {
    name: String,
    line: u32,
    args: Vec<SinkArg>,
}

const CPI_STRUCTS: [&str; 9] = [
    "Transfer",
    "TransferChecked",
    "MintTo",
    "MintToChecked",
    "Burn",
    "CloseAccount",
    "SetAuthority",
    "Approve",
    "Revoke",
];

#[derive(Default)]
struct Effects {
    cpi_structs: Vec<CpiStruct>,
    writes: Vec<StateRef>,
    reads: Vec<StateRef>,
    sinks: Vec<Sink>,
    arith: Vec<ArithSite>,
    guards: Vec<Guard>,
    uses_remaining_accounts: bool,
    unknowns: Vec<Unknown>,
}

struct Expanded {
    effects: Effects,
    body_resolved: bool,
    body_complete: bool,
    handler_spans: Vec<Span>,
    primary_handler: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Ctx {
    Top,
    Free,
    StateAccount(String),
    AccountsMethod,
}

struct Pending<'a> {
    def: &'a FnDef,
    ctx: Ctx,
    demand: Demand,
    depth: usize,
    param_accounts: BTreeMap<String, String>,
}

fn effective_accounts_type(def: &FnDef, top: Option<&str>) -> Option<String> {
    match def.ctx_type.as_deref() {
        Some("Self") => def.impl_ty.clone(),
        Some(t) => Some(t.to_string()),
        None => top.map(str::to_string),
    }
}

struct Expander<'a> {
    model: &'a Model,
    modules: std::cell::OnceCell<BTreeSet<Vec<String>>>,
}

impl<'a> Expander<'a> {
    fn new(model: &'a Model) -> Self {
        Expander {
            model,
            modules: std::cell::OnceCell::new(),
        }
    }

    fn expand(
        &self,
        f: &'a FnDef,
        top_accounts: &BTreeMap<String, AccountParam>,
        top_accounts_type: Option<&str>,
    ) -> Expanded {
        let mut out = Effects::default();
        let mut handler_spans = Vec::new();
        let mut primary_handler = None;
        let mut complete = true;
        let mut resolved = true;
        let mut unresolved_handler = false;
        let mut unresolved_delegate = false;
        let mut visited: BTreeSet<(usize, Ctx, Demand, BTreeMap<String, String>)> = BTreeSet::new();
        let mut queue: VecDeque<Pending<'a>> = VecDeque::new();
        let mut examined: BTreeSet<(usize, Ctx, BTreeMap<String, String>)> = BTreeSet::new();
        queue.push_back(Pending {
            def: f,
            ctx: Ctx::Top,
            demand: Demand::NoError,
            depth: 0,
            param_accounts: BTreeMap::new(),
        });

        while let Some(Pending {
            def,
            ctx,
            demand,
            depth,
            param_accounts,
        }) = queue.pop_front()
        {
            if !visited.insert((fn_key(def), ctx.clone(), demand, param_accounts.clone())) {
                continue;
            }
            if visited.len() > MAX_EXPANSIONS {
                out.unknowns.push(Unknown::at(
                    format!("more than {MAX_EXPANSIONS} helper calls; the rest were not examined"),
                    def.span.clone(),
                ));
                complete = false;
                break;
            }
            if depth > MAX_DEPTH {
                out.unknowns.push(Unknown::at(
                    format!("call depth limit reached at `{}`", def.qualname()),
                    def.span.clone(),
                ));
                complete = false;
                continue;
            }
            handler_spans.push(def.span.clone());
            let seen_before = !examined.insert((fn_key(def), ctx.clone(), param_accounts.clone()));
            let known = out.unknowns.len();
            if primary_handler.is_none() && !def.is_instruction {
                primary_handler = Some(def.qualname());
            }

            let accounts = self.accounts_for(def, top_accounts);
            let acct_type = effective_accounts_type(def, top_accounts_type);
            let scan = scan_fn(
                def,
                demand,
                &accounts,
                acct_type.as_deref(),
                &param_accounts,
                &self.model.shadowed_macros,
            );
            let mut eff = scan;
            if !param_accounts.is_empty() {
                rewrite_guard_params(&mut eff.base.guards, &param_accounts);
            }
            if !eff.calls.is_empty() && depth == MAX_DEPTH {
                complete = false;
            }

            // self writes resolve at the call site, not in the callee.
            match &ctx {
                Ctx::StateAccount(account) => {
                    for (field, span) in eff.self_writes.drain(..) {
                        eff.base.writes.push(StateRef {
                            account: account.clone(),
                            field,
                            span,
                        });
                    }
                }
                Ctx::Top | Ctx::Free => {
                    for (field, span) in eff.self_writes.drain(..) {
                        eff.base.writes.push(StateRef {
                            account: "<self>".into(),
                            field,
                            span,
                        });
                        complete = false;
                    }
                }
                Ctx::AccountsMethod => {
                    for (account, field, span) in eff.self_account_writes.drain(..) {
                        eff.base.writes.push(StateRef {
                            account,
                            field,
                            span,
                        });
                    }
                }
            }
            match &ctx {
                Ctx::StateAccount(account) => {
                    for (field, span) in eff.self_reads.drain(..) {
                        eff.base.reads.push(StateRef {
                            account: account.clone(),
                            field,
                            span,
                        });
                    }
                }
                _ => {
                    eff.self_reads.clear();
                }
            }

            if seen_before {
                eff.base = Effects {
                    guards: eff
                        .base
                        .guards
                        .into_iter()
                        .filter(|g| !out.guards.contains(g))
                        .collect(),
                    unknowns: eff.base.unknowns,
                    ..Effects::default()
                };
            }
            merge(&mut out, eff.base);
            if eff.effect_unknown {
                complete = false;
            }
            if !eff.body_found {
                resolved = false;
            }

            for call in eff.calls {
                match call {
                    CallSite::Free {
                        path,
                        span,
                        arg_accounts,
                        arg_fields,
                        passes_context,
                        demand,
                    } => {
                        // `AccountsStruct::instruction(ctx, ..)` is an
                        // associated function on the accounts type, not an
                        // external call (the Squads v4 pattern).
                        if path.len() == 2
                            && let Resolve::One(idx) =
                                self.resolve_method(&path[0], &path[1], &span.file)
                        {
                            let m = &self.model.methods[idx];
                            let ctx = if m.impl_is_accounts {
                                Ctx::AccountsMethod
                            } else {
                                Ctx::Top
                            };
                            let bindings = bind_params(m, &arg_accounts, &arg_fields);
                            queue.push_back(Pending {
                                def: m,
                                ctx,
                                demand,
                                depth: depth + 1,
                                param_accounts: bindings,
                            });
                            continue;
                        }
                        if is_external_path(&path) {
                            continue;
                        }
                        match self.resolve_free(
                            &path,
                            acct_type.as_deref(),
                            &def.module,
                            fn_key(def),
                        ) {
                            Resolve::One(idx) => {
                                let callee = &self.model.free[idx];
                                let pmap = bind_params(callee, &arg_accounts, &arg_fields);
                                queue.push_back(Pending {
                                    def: callee,
                                    ctx: Ctx::Free,
                                    demand,
                                    depth: depth + 1,
                                    param_accounts: pmap,
                                });
                            }
                            Resolve::Ambiguous => {
                                out.unknowns.push(Unknown::at(
                                    format!(
                                        "ambiguous crate call `{}`; no unique definition",
                                        path.join("::")
                                    ),
                                    span,
                                ));
                                complete = false;
                            }
                            Resolve::None => {
                                let last = path.last().map(String::as_str).unwrap_or("");
                                if matches!(last, "handler" | "process" | "process_instruction") {
                                    unresolved_handler = true;
                                }
                                unresolved_delegate |= passes_context;
                                out.unknowns.push(Unknown::at(
                                    format!(
                                        "unresolved crate call `{}`; a write or sink may be hidden there",
                                        path.join("::")
                                    ),
                                    span,
                                ));
                                complete = false;
                            }
                        }
                    }
                    CallSite::Method {
                        recv,
                        name,
                        span,
                        criteria,
                        demand,
                    } => {
                        self.expand_method(
                            &mut queue,
                            &mut out,
                            &mut complete,
                            &ctx,
                            &recv,
                            &name,
                            &span,
                            &criteria,
                            demand,
                            depth,
                            &accounts,
                            acct_type.as_deref(),
                        );
                    }
                }
            }
            if seen_before {
                super::rejection::drop_repeated(&mut out.unknowns, known);
            }
        }

        let only_delegates = out.guards.is_empty() && out.writes.is_empty() && out.sinks.is_empty();
        let unresolved_handler = unresolved_handler || (unresolved_delegate && only_delegates);
        Expanded {
            effects: out,
            body_resolved: resolved && !unresolved_handler,
            body_complete: complete,
            handler_spans,
            primary_handler,
        }
    }

    fn accounts_for(
        &self,
        def: &FnDef,
        top_accounts: &BTreeMap<String, AccountParam>,
    ) -> BTreeMap<String, AccountParam> {
        if let Some(t) = &effective_accounts_type(def, None)
            && self.model.accounts.contains_key(t)
        {
            let mut v = Vec::new();
            let mut seen = BTreeSet::new();
            flatten_accounts(self.model, t, &def.file, "", 0, &mut v, &mut seen);
            return v.into_iter().map(|a| (a.name.clone(), a)).collect();
        }
        if def.impl_is_accounts
            && let Some(t) = &def.impl_ty
            && self.model.accounts.contains_key(t)
        {
            let mut v = Vec::new();
            let mut seen = BTreeSet::new();
            flatten_accounts(self.model, t, &def.file, "", 0, &mut v, &mut seen);
            return v.into_iter().map(|a| (a.name.clone(), a)).collect();
        }
        top_accounts.clone()
    }

    #[allow(clippy::too_many_arguments)]
    fn expand_method(
        &self,
        queue: &mut VecDeque<Pending<'a>>,
        out: &mut Effects,
        complete: &mut bool,
        current_ctx: &Ctx,
        recv: &RecvInfo,
        name: &str,
        span: &Span,
        criteria: &[String],
        demand: Demand,
        depth: usize,
        accounts: &BTreeMap<String, AccountParam>,
        accounts_type: Option<&str>,
    ) {
        // Token-transfer style methods on token/foreign receivers are sinks,
        // not program state methods; do not try to resolve them.
        if matches!(recv, RecvInfo::Stdlib) {
            return;
        }
        if is_sink_method(name) {
            let foreign_or_token = match recv {
                RecvInfo::Account(a) => accounts.get(a).map(|p| p.kind.is_token()).unwrap_or(false),
                RecvInfo::Accounts | RecvInfo::SelfTy(_) | RecvInfo::Typed(_) => false,
                RecvInfo::Local(_) | RecvInfo::Stdlib | RecvInfo::Other => true,
            };
            if foreign_or_token {
                return;
            }
        }
        let composite_ty = match recv {
            RecvInfo::Account(a) if !accounts.contains_key(a) => {
                self.composite_field_type(accounts_type, a, &span.file)
            }
            _ => None,
        };
        let target_ty = match recv {
            RecvInfo::Account(a) => accounts
                .get(a)
                .and_then(|p| p.state_type())
                .map(str::to_string)
                .or_else(|| composite_ty.clone()),
            RecvInfo::Accounts => accounts_type.map(str::to_string),
            RecvInfo::SelfTy(t) => Some(t.clone()),
            RecvInfo::Typed(t) => Some(t.clone()),
            RecvInfo::Local(None) => None,
            RecvInfo::Local(Some(t)) => Some(resolve_ty_string(t)),
            RecvInfo::Stdlib | RecvInfo::Other => None,
        };
        let Some(ty) = target_ty else {
            if method_is_safe(name) {
                return;
            }
            if self.resolve_method_any(name).is_some() {
                out.unknowns.push(Unknown::at(
                    format!("method `{name}` on an unresolved receiver; a crate method of that name exists"),
                    span.clone(),
                ));
                *complete = false;
            } else {
                out.unknowns.push(Unknown::at(
                    format!("external method `{name}` on an unresolved receiver; not examined"),
                    span.clone(),
                ));
            }
            return;
        };
        match self.resolve_method(&ty, name, &span.file) {
            Resolve::One(idx) => {
                let m = &self.model.methods[idx];
                let mut pmap = BTreeMap::new();
                let ctx = match recv {
                    RecvInfo::Account(a) if composite_ty.is_some() && m.impl_is_accounts => {
                        let mut sub = Vec::new();
                        let mut seen = BTreeSet::new();
                        flatten_accounts(self.model, &ty, &span.file, "", 0, &mut sub, &mut seen);
                        for p in sub {
                            pmap.insert(format!("self.{}", p.name), format!("{a}.{}", p.name));
                        }
                        Ctx::AccountsMethod
                    }
                    RecvInfo::Account(a) => Ctx::StateAccount(a.clone()),
                    RecvInfo::Accounts => Ctx::AccountsMethod,
                    // A `self.method()` inside a state-account method keeps
                    // writing to the same account; losing this made helper
                    // writes invisible to SX06.
                    RecvInfo::SelfTy(_) => match current_ctx {
                        Ctx::StateAccount(a) => Ctx::StateAccount(a.clone()),
                        Ctx::AccountsMethod => Ctx::AccountsMethod,
                        _ => Ctx::Top,
                    },
                    _ => {
                        // A method on a local/parameter whose type is a state
                        // type (`pool_state: &mut RefMut<PoolState>`) writes
                        // that state. Attribute its `self.*` writes to the one
                        // account of that type in this instruction; with zero
                        // or several candidates, stay conservative (review E4,
                        // `update_fee` behind `swap_internal`).
                        let state_acct = match &ty {
                            t if accounts
                                .values()
                                .filter(|p| p.state_type() == Some(t.as_str()))
                                .count()
                                == 1 =>
                            {
                                accounts
                                    .values()
                                    .find(|p| p.state_type() == Some(t.as_str()))
                                    .map(|p| p.name.clone())
                            }
                            _ => None,
                        };
                        if let Some(a) = state_acct {
                            Ctx::StateAccount(a)
                        } else if m.impl_is_accounts {
                            Ctx::AccountsMethod
                        } else {
                            Ctx::Top
                        }
                    }
                };
                // Carry the caller's type criteria (the Accounts type) so a
                // `handler` disambiguation can use it.
                let _ = criteria;
                queue.push_back(Pending {
                    def: m,
                    ctx,
                    demand,
                    depth: depth + 1,
                    param_accounts: pmap,
                });
            }
            Resolve::Ambiguous => {
                out.unknowns.push(Unknown::at(
                    format!("ambiguous method `{ty}::{name}`"),
                    span.clone(),
                ));
                *complete = false;
            }
            Resolve::None => {
                if method_is_safe(name) {
                    return;
                }
                out.unknowns.push(Unknown::at(
                    format!(
                        "unresolved method `{ty}::{name}`; a write or sink may be hidden there"
                    ),
                    span.clone(),
                ));
                *complete = false;
            }
        }
    }

    fn composite_field_type(
        &self,
        accounts_type: Option<&str>,
        field_path: &str,
        caller_file: &str,
    ) -> Option<String> {
        let mut cur = accounts_type?;
        let mut cur_file = caller_file;
        for seg in field_path.split('.') {
            let raw = self.model.account_for(cur, cur_file)?;
            let param = raw.params.iter().find(|p| p.name == seg)?;
            let AccountKind::Other { ty } = &param.kind else {
                return None;
            };
            if !self.model.accounts.contains_key(ty) {
                return None;
            }
            cur = ty.as_str();
            cur_file = &raw.span.file;
        }
        Some(cur.to_string())
    }

    fn resolve_free(
        &self,
        path: &[String],
        ctx_type: Option<&str>,
        caller_module: &[String],
        caller_key: usize,
    ) -> Resolve {
        let Some(name) = path.last() else {
            return Resolve::None;
        };
        let mods = &path[..path.len() - 1];
        let mut cands: Vec<usize> = Vec::new();
        for (i, f) in self.model.free.iter().enumerate() {
            if &f.name != name || f.is_instruction {
                continue;
            }
            if mods.is_empty() || module_ends_with(&f.module, mods) {
                cands.push(i);
            }
        }
        if cands.is_empty()
            && let Some(scope) = self.scope_of_path(mods, caller_module)
        {
            let through = self.visible_fns(&scope, name, &mut BTreeSet::new());
            if through.len() == 1 {
                return Resolve::One(through[0]);
            }
            if through.len() > 1 {
                if let Some(ct) = ctx_type {
                    let by_ctx: Vec<usize> = through
                        .iter()
                        .copied()
                        .filter(|i| self.model.free[*i].ctx_type.as_deref() == Some(ct))
                        .collect();
                    if by_ctx.len() == 1 {
                        return Resolve::One(by_ctx[0]);
                    }
                }
                return Resolve::Ambiguous;
            }
        }
        if cands.is_empty() {
            // Re-exports (`pub use admin::*;`) are not modelled. If exactly
            // one free function in the crate has this name, Rust would find it
            // through the glob; accept the unique match rather than call it
            // unresolved. Two or more same-named functions stay ambiguous.
            let all: Vec<usize> = self
                .model
                .free
                .iter()
                .enumerate()
                .filter(|(_, f)| &f.name == name && !f.is_instruction)
                .map(|(i, _)| i)
                .collect();
            if all.is_empty() {
                let ix_cands: Vec<usize> = self
                    .model
                    .free
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| {
                        &f.name == name
                            && f.is_instruction
                            && fn_key(f) != caller_key
                            && (mods.is_empty() || module_ends_with(&f.module, mods))
                    })
                    .map(|(i, _)| i)
                    .collect();
                if ix_cands.len() == 1 {
                    return Resolve::One(ix_cands[0]);
                }
            }
            return match all.len() {
                0 => Resolve::None,
                1 => Resolve::One(all[0]),
                _ => {
                    if let Some(ct) = ctx_type {
                        let by_ctx: Vec<usize> = all
                            .iter()
                            .copied()
                            .filter(|i| self.model.free[*i].ctx_type.as_deref() == Some(ct))
                            .collect();
                        if by_ctx.len() == 1 {
                            return Resolve::One(by_ctx[0]);
                        }
                    }
                    Resolve::Ambiguous
                }
            };
        }
        if cands.len() == 1 {
            return Resolve::One(cands[0]);
        }
        // Rust prefers a name in the caller's own module over a sibling.
        let same_module: Vec<usize> = cands
            .iter()
            .copied()
            .filter(|i| self.model.free[*i].module == caller_module)
            .collect();
        if same_module.len() == 1 {
            return Resolve::One(same_module[0]);
        }
        // Disambiguate `handler` by the Context<T> type the caller holds.
        if let Some(ct) = ctx_type {
            let by_ctx: Vec<usize> = cands
                .iter()
                .copied()
                .filter(|i| self.model.free[*i].ctx_type.as_deref() == Some(ct))
                .collect();
            if by_ctx.len() == 1 {
                return Resolve::One(by_ctx[0]);
            }
        }
        if mods.is_empty() {
            let through: Vec<usize> = self
                .visible_fns(caller_module, name, &mut BTreeSet::new())
                .into_iter()
                .filter(|i| cands.contains(i))
                .collect();
            if through.len() == 1 {
                return Resolve::One(through[0]);
            }
        }
        Resolve::Ambiguous
    }

    fn known_modules(&self) -> &BTreeSet<Vec<String>> {
        self.modules.get_or_init(|| self.modules_with_items())
    }

    fn modules_with_items(&self) -> BTreeSet<Vec<String>> {
        let mut out = BTreeSet::new();
        for f in self.model.free.iter().chain(self.model.methods.iter()) {
            for k in 0..=f.module.len() {
                out.insert(f.module[..k].to_vec());
            }
        }
        for i in &self.model.imports {
            for k in 0..=i.module.len() {
                out.insert(i.module[..k].to_vec());
            }
        }
        out
    }

    fn scope_of_path(&self, mods: &[String], caller_module: &[String]) -> Option<Vec<String>> {
        if mods.is_empty() {
            return Some(caller_module.to_vec());
        }
        let known = self.known_modules();
        let direct = resolve_use_target(caller_module, mods)?;
        if known.contains(&direct) {
            return Some(direct);
        }
        let mut rooted = mods.to_vec();
        if rooted.first().map(String::as_str) == Some("crate") {
            rooted.remove(0);
        }
        if known.contains(&rooted) {
            return Some(rooted);
        }
        let suffix: Vec<Vec<String>> = known
            .iter()
            .filter(|m| module_ends_with(m, &rooted) && !rooted.is_empty())
            .cloned()
            .collect();
        if suffix.len() == 1 {
            return Some(suffix[0].clone());
        }
        if mods.len() == 1 {
            let reexported = self.module_reexport(caller_module, &mods[0], &mut BTreeSet::new());
            if let Some(m) = reexported {
                return Some(m);
            }
        }
        None
    }

    fn module_reexport(
        &self,
        scope: &[String],
        name: &str,
        seen: &mut BTreeSet<Vec<String>>,
    ) -> Option<Vec<String>> {
        if !seen.insert(scope.to_vec()) {
            return None;
        }
        let mut found: BTreeSet<Vec<String>> = BTreeSet::new();
        for i in &self.model.imports {
            if i.module != scope || i.glob {
                continue;
            }
            let visible = i.alias.as_deref().or(i.name.as_deref());
            if visible != Some(name) {
                continue;
            }
            let mut path = i.target.clone();
            if let Some(n) = &i.name {
                path.push(n.clone());
            }
            if let Some(m) = resolve_use_target(scope, &path)
                && self.known_modules().contains(&m)
            {
                found.insert(m);
            }
        }
        if found.len() == 1 {
            return found.into_iter().next();
        }
        None
    }

    fn visible_fns(
        &self,
        scope: &[String],
        name: &str,
        seen: &mut BTreeSet<Vec<String>>,
    ) -> Vec<usize> {
        if !seen.insert(scope.to_vec()) {
            return Vec::new();
        }
        let mut out: BTreeSet<usize> = BTreeSet::new();
        for (i, f) in self.model.free.iter().enumerate() {
            if f.module == scope && f.name == name && !f.is_instruction {
                out.insert(i);
            }
        }
        if !out.is_empty() {
            return out.into_iter().collect();
        }
        for i in &self.model.imports {
            if i.module != scope {
                continue;
            }
            if i.glob {
                if let Some(target) = resolve_use_target(scope, &i.target) {
                    out.extend(self.visible_fns(&target, name, seen));
                }
                continue;
            }
            let visible = i.alias.as_deref().or(i.name.as_deref());
            if visible != Some(name) {
                continue;
            }
            let Some(item) = i.name.as_deref() else {
                continue;
            };
            if let Some(target) = resolve_use_target(scope, &i.target) {
                out.extend(self.visible_fns(&target, item, seen));
            }
        }
        out.into_iter().collect()
    }

    fn resolve_method(&self, ty: &str, name: &str, caller_file: &str) -> Resolve {
        let cands: Vec<usize> = self
            .model
            .methods
            .iter()
            .enumerate()
            .filter(|(_, m)| m.impl_ty.as_deref() == Some(ty) && m.name == name)
            .map(|(i, _)| i)
            .collect();
        match cands.len() {
            0 => Resolve::None,
            1 => Resolve::One(cands[0]),
            _ => {
                let prefix = crate_prefix(caller_file);
                if !prefix.is_empty() {
                    let same_crate: Vec<usize> = cands
                        .iter()
                        .copied()
                        .filter(|i| crate_prefix(&self.model.methods[*i].span.file) == prefix)
                        .collect();
                    if same_crate.len() == 1 {
                        return Resolve::One(same_crate[0]);
                    }
                }
                Resolve::Ambiguous
            }
        }
    }

    fn resolve_method_any(&self, name: &str) -> Option<usize> {
        self.model.methods.iter().position(|m| m.name == name)
    }
}

enum Resolve {
    One(usize),
    Ambiguous,
    None,
}

fn crate_prefix(file: &str) -> &str {
    file.find("/src/").map(|i| &file[..i + 5]).unwrap_or("")
}

fn bind_params(
    callee: &FnDef,
    arg_accounts: &[Option<String>],
    arg_fields: &[Vec<(String, String)>],
) -> BTreeMap<String, String> {
    let leading_context = usize::from(callee.ctx_type.is_some());
    let mut out = BTreeMap::new();
    if callee.params.len() + leading_context != arg_accounts.len() {
        return out;
    }
    for (i, (name, _)) in callee.params.iter().enumerate() {
        let at = i + leading_context;
        if let Some(Some(account)) = arg_accounts.get(at) {
            out.insert(name.clone(), account.clone());
        }
        for (field, account) in arg_fields.get(at).into_iter().flatten() {
            out.insert(format!("{name}.{field}"), account.clone());
        }
    }
    out
}

fn rewrite_guard_params(guards: &mut [Guard], param_accounts: &BTreeMap<String, String>) {
    for g in guards {
        g.detail = substitute_params(&crate::pretty::rust_spacing(&g.detail), param_accounts);
    }
}

fn substitute_params(text: &str, param_accounts: &BTreeMap<String, String>) -> String {
    let is_id = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        let starts_a_path = at == 0 || !(is_id(bytes[at - 1]) || bytes[at - 1] == b'.');
        let longest = param_accounts
            .iter()
            .filter(|(param, _)| {
                starts_a_path
                    && text[at..].starts_with(param.as_str())
                    && bytes.get(at + param.len()).is_none_or(|b| !is_id(*b))
            })
            .max_by_key(|(param, _)| param.len());
        if let Some((param, account)) = longest.filter(|(param, _)| !param.is_empty()) {
            out.push_str(account);
            at += param.len();
        } else {
            let c = text[at..].chars().next().unwrap_or_default();
            out.push(c);
            at += c.len_utf8();
        }
    }
    out
}

fn fn_key(f: &FnDef) -> usize {
    f as *const FnDef as usize
}

fn module_ends_with(module: &[String], suffix: &[String]) -> bool {
    module.len() >= suffix.len() && module[module.len() - suffix.len()..] == *suffix
}

fn merge(dst: &mut Effects, src: Effects) {
    dst.writes.extend(src.writes);
    dst.reads.extend(src.reads);
    dst.sinks.extend(src.sinks);
    dst.cpi_structs.extend(src.cpi_structs);
    dst.arith.extend(src.arith);
    dst.guards.extend(src.guards);
    dst.uses_remaining_accounts |= src.uses_remaining_accounts;
    dst.unknowns.extend(src.unknowns);
}

// ---------------------------------------------------------------------------
// Function body scan
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Alias {
    Account(String),
    Accounts,
    Typed(String),
}

#[derive(Clone, Debug)]
enum RecvInfo {
    Account(String),
    Accounts,
    SelfTy(String),
    Typed(String),
    Local(Option<String>),
    Stdlib,
    Other,
}

#[derive(Clone, Debug)]
enum CallSite {
    Free {
        path: Vec<String>,
        span: Span,
        arg_accounts: Vec<Option<String>>,
        arg_fields: Vec<Vec<(String, String)>>,
        passes_context: bool,
        demand: Demand,
    },
    Method {
        recv: RecvInfo,
        name: String,
        span: Span,
        criteria: Vec<String>,
        demand: Demand,
    },
}

struct ScanOut {
    base: Effects,
    self_writes: Vec<(String, Span)>,
    self_reads: Vec<(String, Span)>,
    self_account_writes: Vec<(String, String, Span)>,
    calls: Vec<CallSite>,
    effect_unknown: bool,
    body_found: bool,
}

struct Scan<'a> {
    def: &'a FnDef,
    aliases: BTreeMap<String, Alias>,
    accounts: &'a BTreeMap<String, AccountParam>,
    accounts_type: Option<&'a str>,
    param_accounts: &'a BTreeMap<String, String>,
    shadowed_macros: &'a BTreeSet<String>,
    conditions: super::syntax::LocalConditions<'a>,
    outcomes: Outcomes,
    conditional_depth: usize,
    seen_early_return: bool,
    out: ScanOut,
}

fn scan_fn<'a>(
    def: &'a FnDef,
    demand: Demand,
    accounts: &'a BTreeMap<String, AccountParam>,
    accounts_type: Option<&'a str>,
    param_accounts: &'a BTreeMap<String, String>,
    shadowed_macros: &'a BTreeSet<String>,
) -> ScanOut {
    let mut scan = Scan {
        def,
        aliases: BTreeMap::new(),
        accounts,
        accounts_type,
        param_accounts,
        shadowed_macros,
        conditions: super::syntax::collect_conditions(&def.block),
        outcomes: Outcomes::of_function(&def.block, def.returns, demand),
        conditional_depth: 0,
        seen_early_return: false,
        out: ScanOut {
            base: Effects::default(),
            self_writes: Vec::new(),
            self_reads: Vec::new(),
            self_account_writes: Vec::new(),
            calls: Vec::new(),
            effect_unknown: false,
            body_found: true,
        },
    };
    collect_aliases(&def.block, &mut scan.aliases, accounts, param_accounts);
    let access_functions = collect_access_control(
        def,
        accounts,
        &mut scan.out.calls,
        &mut scan.out.base.unknowns,
    );
    for f in &access_functions {
        scan.outcomes.include(Outcomes::of_propagated(f));
        scan.visit_expr(f);
    }
    scan.visit_block(&def.block);
    if def.returns == Returns::Bool
        && let Some(syn::Stmt::Expr(answer, None)) = def.block.stmts.last()
    {
        match scan.outcomes.rejecting_answer() {
            Some(rejecting) => scan.record_condition(answer, !rejecting, answer.span()),
            None => scan.note_unproven(answer, answer.span()),
        }
    }
    scan.out
}

fn collect_access_control(
    def: &FnDef,
    accounts: &BTreeMap<String, AccountParam>,
    calls: &mut Vec<CallSite>,
    unreadable: &mut Vec<Unknown>,
) -> Vec<Expr> {
    let mut functions = Vec::new();
    for attr in &def.attrs {
        if !attr.path().is_ident("access_control") {
            continue;
        }
        let syn::Meta::List(list) = &attr.meta else {
            continue;
        };
        for seg in split_top_commas(list.tokens.clone()) {
            let Ok(expr) = syn::parse2::<Expr>(seg) else {
                unreadable.push(Unknown::at(
                    "an `#[access_control(..)]` argument is not an expression; it was not examined",
                    Span::new(def.file.clone(), line(attr.span()), line(attr.span())),
                ));
                continue;
            };
            if let Expr::MethodCall(m) = unwrap_expr(&expr) {
                let recv = if is_accounts_expr(&m.receiver)
                    || field_chain(&m.receiver)
                        .map(|c| c.len() >= 2 && c[0] == "ctx" && c[1] == "accounts")
                        .unwrap_or(false)
                {
                    RecvInfo::Accounts
                } else {
                    RecvInfo::Other
                };
                let _ = accounts;
                calls.push(CallSite::Method {
                    recv,
                    name: m.method.to_string(),
                    span: Span::new(def.file.clone(), line(attr.span()), line(attr.span())),
                    criteria: def.ctx_type.iter().cloned().collect(),
                    demand: Demand::NoError,
                });
            } else {
                functions.push(expr);
            }
        }
    }
    functions
}

fn collect_aliases(
    block: &syn::Block,
    aliases: &mut BTreeMap<String, Alias>,
    accounts: &BTreeMap<String, AccountParam>,
    param_accounts: &BTreeMap<String, String>,
) {
    fn walk_stmt(
        stmt: &syn::Stmt,
        aliases: &mut BTreeMap<String, Alias>,
        accounts: &BTreeMap<String, AccountParam>,
        param_accounts: &BTreeMap<String, String>,
    ) {
        match stmt {
            syn::Stmt::Local(local) => {
                let (name, annotation) = match &local.pat {
                    Pat::Ident(pi) => (pi.ident.to_string(), None),
                    Pat::Type(pt) => (pat_ident(&pt.pat), Some(type_name(&pt.ty))),
                    _ => return,
                };
                if name.is_empty() {
                    return;
                }
                if let Some(init) = &local.init {
                    let expr = unwrap_expr(&init.expr);
                    if let Some(acc) = explicit_account_path(expr, accounts) {
                        aliases.insert(name, Alias::Account(acc));
                        return;
                    }
                    if is_accounts_expr(expr) {
                        aliases.insert(name, Alias::Accounts);
                        return;
                    }
                    if let Some(a) = alias_of_path(expr, aliases) {
                        aliases.insert(name, a);
                        return;
                    }
                    if let Some(chain) = field_chain(expr) {
                        for k in (1..=chain.len()).rev() {
                            if let Some(acc) = param_accounts.get(&chain[..k].join(".")) {
                                aliases.insert(name, Alias::Account(acc.clone()));
                                return;
                            }
                        }
                    }
                    if let Some(t) = annotation {
                        aliases.insert(name, Alias::Typed(t));
                    }
                } else if let Some(t) = annotation {
                    aliases.insert(name, Alias::Typed(t));
                }
            }
            syn::Stmt::Expr(e, _) => walk_expr_blocks(e, aliases, accounts, param_accounts),
            syn::Stmt::Item(Item::Fn(f)) => {
                collect_aliases(&f.block, aliases, accounts, param_accounts)
            }
            syn::Stmt::Item(Item::Mod(m)) => {
                if let Some((_, items)) = &m.content {
                    for it in items {
                        if let Item::Fn(f) = it {
                            collect_aliases(&f.block, aliases, accounts, param_accounts);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    fn walk_expr_blocks(
        e: &Expr,
        aliases: &mut BTreeMap<String, Alias>,
        accounts: &BTreeMap<String, AccountParam>,
        param_accounts: &BTreeMap<String, String>,
    ) {
        match e {
            Expr::Block(b) => {
                for s in &b.block.stmts {
                    walk_stmt(s, aliases, accounts, param_accounts);
                }
            }
            Expr::If(i) => {
                for s in &i.then_branch.stmts {
                    walk_stmt(s, aliases, accounts, param_accounts);
                }
                if let Some((_, else_branch)) = &i.else_branch {
                    walk_expr_blocks(else_branch, aliases, accounts, param_accounts);
                }
            }
            Expr::Match(m) => {
                for arm in &m.arms {
                    walk_expr_blocks(&arm.body, aliases, accounts, param_accounts);
                }
            }
            Expr::ForLoop(l) => {
                for s in &l.body.stmts {
                    walk_stmt(s, aliases, accounts, param_accounts);
                }
            }
            Expr::While(w) => {
                for s in &w.body.stmts {
                    walk_stmt(s, aliases, accounts, param_accounts);
                }
            }
            Expr::Unsafe(u) => {
                for s in &u.block.stmts {
                    walk_stmt(s, aliases, accounts, param_accounts);
                }
            }
            _ => {}
        }
    }
    for s in &block.stmts {
        walk_stmt(s, aliases, accounts, param_accounts);
    }
}

fn unwrap_expr(mut e: &Expr) -> &Expr {
    loop {
        match e {
            Expr::Paren(p) => e = &p.expr,
            Expr::Reference(r) => e = &r.expr,
            Expr::Unary(u) if matches!(u.op, syn::UnOp::Deref(_)) => e = &u.expr,
            Expr::Try(t) => e = &t.expr,
            _ => return e,
        }
    }
}

fn alias_of_path(e: &Expr, aliases: &BTreeMap<String, Alias>) -> Option<Alias> {
    let Expr::Path(p) = e else { return None };
    let id = p.path.segments.last()?.ident.to_string();
    aliases.get(&id).cloned()
}

fn is_accounts_expr(e: &Expr) -> bool {
    let chain = field_chain(e);
    chain
        .map(|c| c.len() == 2 && c[0] == "ctx" && c[1] == "accounts")
        .unwrap_or(false)
}

fn explicit_account_path(e: &Expr, accounts: &BTreeMap<String, AccountParam>) -> Option<String> {
    let chain = field_chain(e)?;
    if chain.len() >= 3 && chain[0] == "ctx" && chain[1] == "accounts" {
        return Some(longest_account_prefix(&chain[2..], accounts));
    }
    None
}

fn longest_account_prefix(names: &[String], accounts: &BTreeMap<String, AccountParam>) -> String {
    let mut best = String::new();
    let mut cur = String::new();
    for n in names {
        if !cur.is_empty() {
            cur.push('.');
        }
        cur.push_str(n);
        if accounts.contains_key(&cur) {
            best = cur.clone();
        }
    }
    if best.is_empty() {
        names.first().cloned().unwrap_or_default()
    } else {
        best
    }
}

fn field_chain(e: &Expr) -> Option<Vec<String>> {
    match e {
        Expr::Path(p) => Some(
            p.path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect(),
        ),
        Expr::Field(f) => {
            let mut v = field_chain(&f.base)?;
            v.push(member_name(&f.member));
            Some(v)
        }
        Expr::Index(i) => field_chain(&i.expr),
        Expr::Paren(p) => field_chain(&p.expr),
        Expr::Reference(r) => field_chain(&r.expr),
        Expr::Unary(u) if matches!(u.op, syn::UnOp::Deref(_)) => field_chain(&u.expr),
        Expr::Try(t) => field_chain(&t.expr),
        Expr::MethodCall(m) => field_chain(&m.receiver),
        _ => None,
    }
}

fn account_and_fields(
    e: &Expr,
    aliases: &BTreeMap<String, Alias>,
    accounts: &BTreeMap<String, AccountParam>,
    impl_is_accounts: bool,
    param_accounts: &BTreeMap<String, String>,
) -> Option<(String, Vec<String>)> {
    let chain = field_chain(e)?;
    if chain.is_empty() {
        return None;
    }
    if chain.len() >= 3 && chain[0] == "ctx" && chain[1] == "accounts" {
        let rest = &chain[2..];
        let account = longest_account_prefix(rest, accounts);
        let used = account.split('.').count();
        return Some((account, rest.iter().skip(used).cloned().collect()));
    }
    // A struct-literal parameter maps fields (`ctx.input_vault`) to accounts.
    for k in (1..=chain.len()).rev() {
        let key = chain[..k].join(".");
        if let Some(acc) = param_accounts.get(&key) {
            return Some((acc.clone(), chain[k..].to_vec()));
        }
    }
    if impl_is_accounts && chain[0] == "self" {
        let rest = &chain[1..];
        let account = longest_account_prefix(rest, accounts);
        let used = account.split('.').count();
        return Some((account, rest.iter().skip(used).cloned().collect()));
    }
    if chain.len() == 1
        && let Some(Alias::Account(a)) = aliases.get(&chain[0])
    {
        return Some((a.clone(), Vec::new()));
    }
    if let Some(Alias::Account(a)) = aliases.get(&chain[0]) {
        return Some((a.clone(), chain[1..].to_vec()));
    }
    None
}

impl<'ast> Visit<'ast> for Scan<'_> {
    fn visit_expr_assign(&mut self, node: &'ast syn::ExprAssign) {
        self.record_write(&node.left);
        // `record.liquidation_receiver = liquidation_receiver.key()` establishes
        // the relation at this call path; record it as a binding guard so SX01
        // does not report a relation the body just set.
        if let Some((account, fields)) = account_and_fields(
            &node.left,
            &self.aliases,
            self.accounts,
            self.def.impl_is_accounts,
            self.param_accounts,
        ) && let Some(field) = fields.first()
            && let Some(target) = self.key_expr_account(&node.right)
        {
            self.out.base.guards.push(Guard {
                kind: GuardKind::AssignBinding,
                detail: format!("{account}.{field} , {target}.key()"),
                span: Span::new(self.def.file.clone(), line(node.span()), line(node.span())),
            });
        }
        syn::visit::visit_expr_assign(self, node);
    }

    fn visit_expr_binary(&mut self, node: &'ast syn::ExprBinary) {
        let is_assign = matches!(
            node.op,
            syn::BinOp::AddAssign(_)
                | syn::BinOp::SubAssign(_)
                | syn::BinOp::MulAssign(_)
                | syn::BinOp::DivAssign(_)
                | syn::BinOp::RemAssign(_)
                | syn::BinOp::BitAndAssign(_)
                | syn::BinOp::BitOrAssign(_)
                | syn::BinOp::BitXorAssign(_)
        );
        if is_assign {
            self.record_write(&node.left);
        }
        if matches!(node.op, syn::BinOp::Div(_) | syn::BinOp::Rem(_)) {
            self.out.base.arith.push(ArithSite {
                kind: ArithKind::Div,
                expr: node.to_token_stream().to_string(),
                lhs: None,
                operands: vec![
                    node.left.to_token_stream().to_string(),
                    node.right.to_token_stream().to_string(),
                ],
                span: Span::new(self.def.file.clone(), line(node.span()), line(node.span())),
            });
        }
        // SX07: a division whose truncated quotient is then multiplied
        // (`(a / b) * c`). The mirror of `MulDiv`, and the order that loses
        // value; `DivMul` is what the rounding generator reads. The quotient
        // must be a *factor*: `price * (1 + bps / 10_000)` has a division in an
        // added term and scales a sum, not a rounded number.
        if matches!(node.op, syn::BinOp::Mul(_))
            && (super::syntax::is_quotient(&node.left) || super::syntax::is_quotient(&node.right))
        {
            self.out.base.arith.push(ArithSite {
                kind: ArithKind::DivMul,
                expr: node.to_token_stream().to_string(),
                lhs: None,
                operands: vec![
                    node.left.to_token_stream().to_string(),
                    node.right.to_token_stream().to_string(),
                ],
                span: Span::new(self.def.file.clone(), line(node.span()), line(node.span())),
            });
        }
        syn::visit::visit_expr_binary(self, node);
    }

    fn visit_expr_cast(&mut self, node: &'ast syn::ExprCast) {
        self.out.base.arith.push(ArithSite {
            kind: ArithKind::Cast,
            expr: node.to_token_stream().to_string(),
            lhs: None,
            operands: vec![
                node.expr.to_token_stream().to_string(),
                node.ty.to_token_stream().to_string(),
            ],
            span: Span::new(self.def.file.clone(), line(node.span()), line(node.span())),
        });
        syn::visit::visit_expr_cast(self, node);
    }

    fn visit_expr_field(&mut self, node: &'ast syn::ExprField) {
        let member = member_name(&node.member);
        if member == "remaining_accounts" {
            self.out.base.uses_remaining_accounts = true;
        }
        let span = Span::new(self.def.file.clone(), line(node.span()), line(node.span()));
        if let Some((account, mut fields)) = account_and_fields(
            &node.base,
            &self.aliases,
            self.accounts,
            self.def.impl_is_accounts,
            self.param_accounts,
        ) {
            // The member itself is a field of the resolved account when the
            // base is exactly the account (`ctx.accounts.vault.authority`).
            fields.push(member);
            if let Some(field) = fields.first() {
                self.out.base.reads.push(StateRef {
                    account,
                    field: field.clone(),
                    span,
                });
            }
        } else if self.def.impl_ty.is_some()
            && !self.def.impl_is_accounts
            && let Some(chain) = field_chain(&node.base)
            && chain.first().map(String::as_str) == Some("self")
        {
            let field = chain.get(1).cloned().or(Some(member));
            if let Some(field) = field {
                self.out.self_reads.push((field, span));
            }
        }
        syn::visit::visit_expr_field(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        let name = node.method.to_string();
        let receiver = &node.receiver;
        let recv = self.receiver_info(receiver);
        let span = Span::new(self.def.file.clone(), line(node.span()), line(node.span()));

        // A token/lamport method is a sink when the receiver is a token
        // account or an unresolved/foreign value. A state method that happens
        // to be called `transfer` still resolves through the call graph.
        let foreign_or_token = match &recv {
            RecvInfo::Account(a) => self
                .accounts
                .get(a)
                .map(|p| p.kind.is_token())
                .unwrap_or(false),
            RecvInfo::Accounts | RecvInfo::SelfTy(_) | RecvInfo::Typed(_) => false,
            RecvInfo::Local(_) | RecvInfo::Stdlib | RecvInfo::Other => true,
        };
        if foreign_or_token && let Some(kind) = sink_method_kind(&name) {
            let (target, authority) = match &recv {
                RecvInfo::Account(a) => (a.clone(), first_method_arg_string(node)),
                _ => (receiver_string(receiver), first_method_arg_string(node)),
            };
            self.out.base.sinks.push(Sink {
                kind,
                target,
                authority_signer: authority,
                uses_signer_seeds: name == "invoke_signed",
                span: span.clone(),
                args: Vec::new(),
            });
        }

        let lamport_field_borrow = name == "borrow_mut"
            && matches!(receiver.as_ref(), Expr::Field(f) if member_name(&f.member) == "lamports");
        if name == "try_borrow_mut_lamports"
            || name == "borrow_mut_lamports"
            || lamport_field_borrow
        {
            let target = if lamport_field_borrow {
                match receiver.as_ref() {
                    Expr::Field(f) => receiver_string(&f.base),
                    _ => receiver_string(receiver),
                }
            } else {
                receiver_string(receiver)
            };
            self.out.base.sinks.push(Sink {
                kind: SinkKind::Other {
                    name: "lamport-mutation".into(),
                },
                target,
                authority_signer: None,
                uses_signer_seeds: false,
                span: span.clone(),
                args: Vec::new(),
            });
            if let Some((account, _)) = account_and_fields(
                receiver,
                &self.aliases,
                self.accounts,
                self.def.impl_is_accounts,
                self.param_accounts,
            ) && !self
                .out
                .base
                .writes
                .iter()
                .any(|w| w.account == account && w.field == "lamports" && w.span == span)
            {
                self.out.base.writes.push(StateRef {
                    account,
                    field: "lamports".into(),
                    span: span.clone(),
                });
            }
        }

        // SX07, the method-chain form of divide-before-multiply:
        // `x.checked_div(d)?.checked_mul(m)?` truncates before it scales, and
        // the binary-expression rule above cannot see it because the division
        // is a method call, not a `/` operator.
        if super::syntax::is_mul_method(&name)
            && super::syntax::is_quotient(receiver)
            && let Some(site) = div_mul_site(self.def.file.clone(), node)
        {
            self.out.base.arith.push(site);
        }

        let criteria = self
            .accounts_type
            .map(|t| vec![t.to_string()])
            .unwrap_or_default();
        self.out.calls.push(CallSite::Method {
            recv,
            name: name.clone(),
            span,
            criteria,
            demand: self.outcomes.demand_on(node),
        });
        syn::visit::visit_expr_method_call(self, node);
    }

    fn visit_expr_struct(&mut self, node: &'ast syn::ExprStruct) {
        let name = node
            .path
            .segments
            .last()
            .map(|s| s.ident.to_string())
            .unwrap_or_default();
        if CPI_STRUCTS.contains(&name.as_str()) {
            let args: Vec<SinkArg> = node
                .fields
                .iter()
                .filter_map(|f| {
                    let (account, rest) = account_and_fields(
                        &f.expr,
                        &self.aliases,
                        self.accounts,
                        self.def.impl_is_accounts,
                        self.param_accounts,
                    )?;
                    rest.is_empty().then(|| SinkArg {
                        role: member_name(&f.member),
                        account,
                    })
                })
                .collect();
            self.out.base.cpi_structs.push(CpiStruct {
                name,
                line: line(node.span()),
                args,
            });
        }
        syn::visit::visit_expr_struct(self, node);
    }

    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if let Expr::Path(p) = &*node.func {
            let segs: Vec<String> = p
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            let span = Span::new(self.def.file.clone(), line(node.span()), line(node.span()));
            if let Some(kind) = sink_call_kind(&segs) {
                let target = if segs.iter().any(|s| s == "system_program") {
                    "system-program".to_string()
                } else if segs
                    .iter()
                    .any(|s| s == "token" || s == "token_interface" || s == "token_2022")
                {
                    "token-program".to_string()
                } else {
                    first_arg_string(node).unwrap_or_else(|| segs.join("::"))
                };
                self.out.base.sinks.push(Sink {
                    kind,
                    target,
                    authority_signer: find_arg_containing(node, "authority"),
                    uses_signer_seeds: segs.iter().any(|s| s == "invoke_signed")
                        || segs.iter().any(|s| s == "new_with_signer"),
                    span: span.clone(),
                    args: Vec::new(),
                });
            }
            // CpiContext::new* builds the CPI; the sink is recorded above.
            if !is_cpi_constructor(&segs) {
                let (arg_accounts, arg_fields) = call_args(
                    &node.args,
                    &self.aliases,
                    self.accounts,
                    self.def.impl_is_accounts,
                    self.param_accounts,
                );
                self.out.calls.push(CallSite::Free {
                    path: segs,
                    span,
                    arg_accounts,
                    arg_fields,
                    passes_context: node.args.iter().any(is_context_argument),
                    demand: self.outcomes.demand_on(node),
                });
            }
        }
        syn::visit::visit_expr_call(self, node);
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        let id = node
            .path
            .segments
            .last()
            .map(|s| s.ident.to_string())
            .unwrap_or_default();
        if is_macro_shadowed(node, self.shadowed_macros) {
            let at = Span::new(self.def.file.clone(), line(node.span()), line(node.span()));
            self.out.base.unknowns.push(Unknown::at(
                format!("macro `{id}!` is declared or imported in this source and not expanded"),
                at,
            ));
            syn::visit::visit_macro(self, node);
            return;
        }
        let recorded = self.out.base.guards.len();
        match id.as_str() {
            "require" | "assert" | "invariant" => {
                let condition = super::syntax::macro_condition(node.tokens.clone());
                let whole = condition.as_ref().is_none_or(|c| {
                    every_comparison_holds_as_written(c) && !self.names_a_condition(c)
                });
                if let Some(cond) = condition.as_ref().filter(|_| !whole) {
                    self.record_condition(cond, true, node.span());
                } else {
                    self.record_whole_require(node);
                }
            }
            "assert_eq" | "assert_ne" | "require_eq" | "require_neq" | "require_gt"
            | "require_gte" | "require_keys_eq" | "require_keys_neq" | "assert_keys_eq"
            | "assert_keys_neq" => {
                let detail = normalize_address(node.tokens.to_string());
                let compact: String = detail.chars().filter(|c| !c.is_whitespace()).collect();
                let on_keys = compact.contains(".key()");
                let kind = if id.contains("keys_neq")
                    || on_keys && matches!(id.as_str(), "assert_ne" | "require_neq")
                {
                    GuardKind::KeyNeq
                } else if id.contains("keys_eq")
                    || on_keys && matches!(id.as_str(), "assert_eq" | "require_eq")
                {
                    GuardKind::KeyEq
                } else {
                    GuardKind::Require
                };
                self.push_guard(kind, detail, node.span());
            }
            name if is_effect_free_macro(name) => {}
            name => {
                let at = Span::new(self.def.file.clone(), line(node.span()), line(node.span()));
                self.out.base.unknowns.push(Unknown::at(
                    format!("macro `{name}!` is not expanded; a check or a write may be inside it"),
                    at,
                ));
            }
        }
        if self.out.base.guards.len() > recorded && !self.outcomes.macro_rejects(node) {
            self.out.base.guards.truncate(recorded);
            self.push_unproven(&format!("{id}!({})", node.tokens), node.span());
        }
        syn::visit::visit_macro(self, node);
    }

    fn visit_stmt(&mut self, node: &'ast syn::Stmt) {
        let has_cfg = anchor_stmt_has_cfg(node);
        if has_cfg {
            self.conditional_depth += 1;
        }
        syn::visit::visit_stmt(self, node);
        if has_cfg {
            self.conditional_depth -= 1;
        }
    }

    fn visit_expr_if(&mut self, node: &'ast syn::ExprIf) {
        match self.outcomes.needed(node) {
            Needed::Condition(want) => self.record_condition(&node.cond, want, node.span()),
            Needed::Unproven => self.note_unproven(&node.cond, node.span()),
            Needed::Nothing => {}
        }
        self.visit_expr(&node.cond);
        self.conditional_depth += 1;
        self.visit_block(&node.then_branch);
        if let Some((_, else_branch)) = &node.else_branch {
            self.visit_expr(else_branch);
        }
        self.conditional_depth -= 1;
        let then_s = node.then_branch.to_token_stream().to_string();
        if then_s.contains("return Ok") && !then_s.contains("return Err") {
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
}

fn anchor_attrs_have_cfg(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| a.path().is_ident("cfg"))
}

fn anchor_stmt_has_cfg(stmt: &syn::Stmt) -> bool {
    match stmt {
        syn::Stmt::Local(l) => anchor_attrs_have_cfg(&l.attrs),
        syn::Stmt::Macro(m) => anchor_attrs_have_cfg(&m.attrs),
        syn::Stmt::Expr(e, _) => match e {
            Expr::Macro(m) => anchor_attrs_have_cfg(&m.attrs),
            Expr::If(i) => anchor_attrs_have_cfg(&i.attrs),
            Expr::Call(c) => anchor_attrs_have_cfg(&c.attrs),
            Expr::MethodCall(m) => anchor_attrs_have_cfg(&m.attrs),
            Expr::Block(b) => anchor_attrs_have_cfg(&b.attrs),
            Expr::Match(m) => anchor_attrs_have_cfg(&m.attrs),
            _ => false,
        },
        syn::Stmt::Item(_) => false,
    }
}

fn is_context_argument(arg: &Expr) -> bool {
    field_chain(unwrap_expr(arg)).is_some_and(|chain| chain == ["ctx"])
}

fn is_effect_free_macro(name: &str) -> bool {
    matches!(
        name,
        "msg"
            | "emit"
            | "emit_cpi"
            | "err"
            | "error"
            | "bail"
            | "panic"
            | "todo"
            | "unimplemented"
            | "unreachable"
            | "format"
            | "format_args"
            | "print"
            | "println"
            | "eprintln"
            | "write"
            | "writeln"
            | "dbg"
            | "vec"
            | "matches"
            | "concat"
            | "stringify"
            | "line"
            | "file"
            | "env"
            | "include_bytes"
            | "include_str"
            | "pubkey"
            | "declare_id"
            | "solana_program_msg"
            | "debug_assert"
            | "debug_assert_eq"
            | "debug_assert_ne"
            | "size_of"
            | "sol_log"
            | "sol_log_data"
            | "try_from_slice"
            | "json"
    )
}

fn every_comparison_holds_as_written(cond: &Expr) -> bool {
    let required = super::syntax::comparisons_required_when(cond, true, &BTreeMap::new());
    required.len() == super::syntax::count_comparisons(cond)
        && required.iter().all(|c| c.required_equal == c.written_equal)
}

fn reads_a_key(compact: &str) -> bool {
    compact.contains(".key()") || compact.ends_with(".key")
}

impl<'a> Scan<'a> {
    fn push_guard(&mut self, kind: GuardKind, detail: String, at: PmSpan) {
        let span = Span::new(self.def.file.clone(), line(at), line(at));
        if self.conditional_depth > 0 || self.seen_early_return {
            self.out
                .base
                .unknowns
                .push(Unknown::at(format!("conditional check: {detail}"), span));
            return;
        }
        self.out.base.guards.push(Guard { kind, detail, span });
    }

    fn push_unproven(&mut self, check: &str, at: PmSpan) {
        self.out.base.unknowns.push(Unknown::at(
            super::rejection::unproven_reason(&normalize_address(check.to_string())),
            Span::new(self.def.file.clone(), line(at), line(at)),
        ));
    }

    fn note_unproven(&mut self, cond: &Expr, at: PmSpan) {
        let recorded = self.out.base.guards.len();
        self.record_condition(cond, true, at);
        self.record_condition(cond, false, at);
        if self.out.base.guards.len() > recorded {
            self.out.base.guards.truncate(recorded);
            self.push_unproven(&cond.to_token_stream().to_string(), at);
        }
    }

    fn names_a_condition(&self, cond: &Expr) -> bool {
        matches!(cond, Expr::Path(p) if p.path.get_ident()
            .is_some_and(|name| self.conditions.contains_key(&name.to_string())))
    }

    fn record_whole_require(&mut self, node: &syn::Macro) {
        let detail = normalize_address(node.tokens.to_string());
        // `to_token_stream().to_string()` puts spaces between every
        // token (`ctx . input_vault . key ()`), so match on a compact
        // form. Without this, a direction-dependent `require!` that
        // compares keys is recorded as a generic Require and the
        // relation parser never sees it (review E4).
        let compact: String = detail.chars().filter(|c| !c.is_whitespace()).collect();
        let kind = if compact.contains(".key()") {
            if compact.contains("!=") && !compact.contains("==") {
                GuardKind::KeyNeq
            } else {
                GuardKind::KeyEq
            }
        } else if compact.contains("is_signer") {
            GuardKind::Signer
        } else {
            GuardKind::Require
        };
        let bare_signer_read = compact.contains("is_signer")
            && !compact.contains(".key()")
            && !anchor_macro_requires_signer(&node.tokens);
        if !bare_signer_read {
            self.push_guard(kind, detail, node.span());
        }
    }

    fn record_condition(&mut self, cond: &Expr, want: bool, at: PmSpan) {
        let text = |e: &Expr| normalize_address(e.to_token_stream().to_string());
        let compact = |s: &str| -> String { s.chars().filter(|c| !c.is_whitespace()).collect() };
        for signer in super::syntax::signers_required_when(cond, want) {
            self.push_guard(
                GuardKind::Signer,
                format!("{} . is_signer", text(signer)),
                at,
            );
        }
        let required = super::syntax::comparisons_required_when(cond, want, &self.conditions);
        for c in &required {
            let (left, right) = (text(c.left), text(c.right));
            let (l, r) = (compact(&left), compact(&right));
            let reads = |needle: &str| l.contains(needle) || r.contains(needle);
            let keyed = reads_a_key(&l)
                || reads_a_key(&r)
                || (c.required_equal && !c.written_equal && reads("self."));
            let kind = match (keyed, c.required_equal) {
                (true, true) => GuardKind::KeyEq,
                (true, false) => GuardKind::KeyNeq,
                (false, true) if reads("owner") => GuardKind::OwnerEq,
                _ => continue,
            };
            let op = if c.required_equal { "==" } else { "!=" };
            self.push_guard(kind, format!("{left} {op} {right}"), at);
        }
        let whole = text(cond);
        let w = compact(&whole);
        let account_condition = w.contains(".key()") || w.contains("owner");
        if account_condition && required.len() < super::syntax::count_comparisons(cond).max(1) {
            let detail = match cond {
                _ if want => whole,
                Expr::Unary(u) if matches!(u.op, syn::UnOp::Not(_)) => text(&u.expr),
                _ => format!("!({whole})"),
            };
            self.push_guard(GuardKind::Require, detail, at);
        }
    }

    fn record_write(&mut self, left: &Expr) {
        let span = Span::new(self.def.file.clone(), line(left.span()), line(left.span()));
        if self.def.impl_ty.is_some()
            && !self.def.impl_is_accounts
            && let Some(chain) = field_chain(left)
            && chain.first().map(String::as_str) == Some("self")
            && let Some(field) = chain.get(1)
        {
            self.out.self_writes.push((field.clone(), span));
            return;
        }
        if self.def.impl_is_accounts
            && let Some(chain) = field_chain(left)
            && chain.first().map(String::as_str) == Some("self")
            && let Some((account, fields)) = account_and_fields(
                left,
                &self.aliases,
                self.accounts,
                self.def.impl_is_accounts,
                self.param_accounts,
            )
        {
            let field = fields
                .first()
                .cloned()
                .or_else(|| chain.get(2).cloned())
                .unwrap_or_default();
            if !field.is_empty() {
                self.out.self_account_writes.push((account, field, span));
            }
            return;
        }
        if let Some((account, fields)) = account_and_fields(
            left,
            &self.aliases,
            self.accounts,
            self.def.impl_is_accounts,
            self.param_accounts,
        ) && let Some(field) = fields.first()
        {
            self.out.base.writes.push(StateRef {
                account,
                field: field.clone(),
                span,
            });
        }
    }

    fn key_expr_account(&self, e: &Expr) -> Option<String> {
        let e = unwrap_expr(e);
        if let Expr::MethodCall(m) = e
            && m.method == "key"
            && let Some((a, _)) = account_and_fields(
                &m.receiver,
                &self.aliases,
                self.accounts,
                self.def.impl_is_accounts,
                self.param_accounts,
            )
        {
            return Some(a);
        }
        if let Expr::Path(p) = e
            && p.path.segments.len() == 1
        {
            let name = p.path.segments[0].ident.to_string();
            if self.accounts.contains_key(&name) {
                return Some(name);
            }
        }
        None
    }

    fn receiver_info(&self, e: &Expr) -> RecvInfo {
        if is_stdlib_receiver(e) {
            return RecvInfo::Stdlib;
        }
        if is_accounts_expr(e) {
            return RecvInfo::Accounts;
        }
        if let Some((account, fields)) = account_and_fields(
            e,
            &self.aliases,
            self.accounts,
            self.def.impl_is_accounts,
            self.param_accounts,
        ) && fields.is_empty()
        {
            return RecvInfo::Account(account);
        }
        let chain = field_chain(e);
        if self.def.impl_ty.is_some()
            && matches!(unwrap_expr(e), Expr::Path(p) if p.path.is_ident("self"))
        {
            return RecvInfo::SelfTy(self.def.impl_ty.clone().unwrap_or_default());
        }
        if let Some(chain) = &chain
            && chain.len() == 1
        {
            match self.aliases.get(&chain[0]) {
                Some(Alias::Typed(t)) => return RecvInfo::Typed(t.clone()),
                Some(Alias::Accounts) => return RecvInfo::Accounts,
                Some(Alias::Account(a)) => return RecvInfo::Account(a.clone()),
                None => {
                    if let Some((_, ty)) = self.def.params.iter().find(|(n, _)| n == &chain[0]) {
                        return RecvInfo::Local(Some(resolve_ty_string(ty)));
                    }
                    return RecvInfo::Local(None);
                }
            }
        }
        RecvInfo::Other
    }
}

// ---------------------------------------------------------------------------
// Type classification and constraints
// ---------------------------------------------------------------------------

fn resolve_type_alias(ty: &Type, aliases: &BTreeMap<String, Type>) -> Option<Type> {
    let (inner, _) = unwrap_option_box(ty, false);
    let Type::Path(tp) = inner else {
        return None;
    };
    let seg = tp.path.segments.last()?;
    let target = aliases.get(&seg.ident.to_string())?;
    if seg.ident == type_name(target) {
        return None;
    }
    Some(target.clone())
}

fn parse_account_param(path: &str, f: &Field, aliases: &BTreeMap<String, Type>) -> AccountParam {
    let name = f.ident.as_ref().map(|i| i.to_string()).unwrap_or_default();
    let (kind, optional) = classify_account_type(&f.ty);
    let (kind, optional) = if matches!(kind, AccountKind::Other { .. }) {
        match resolve_type_alias(&f.ty, aliases) {
            Some(t) => {
                let (k, o) = classify_account_type(&t);
                (k, optional || o)
            }
            None => (kind, optional),
        }
    } else {
        (kind, optional)
    };
    let mut constraints = Vec::new();
    for attr in &f.attrs {
        for (_, list) in extract_account_lists(attr) {
            constraints.extend(parse_account_constraints(&list));
        }
    }
    let writable = constraints.iter().any(|c| {
        matches!(
            c,
            Constraint::Mut
                | Constraint::Init { .. }
                | Constraint::Close
                | Constraint::Realloc { .. }
        ) || matches!(c, Constraint::Other { name, .. } if name == "zero")
    });
    let start = f
        .attrs
        .first()
        .map(|a| a.span().start().line as u32)
        .unwrap_or_else(|| f.span().start().line as u32);
    let span = Span::new(path, start, f.span().start().line as u32);
    AccountParam {
        name,
        kind,
        writable,
        optional,
        constraints,
        span,
    }
}

fn attribute_items(path: &str, f: &Field) -> Vec<AttributeItem> {
    let mut out = Vec::new();
    for attr in &f.attrs {
        for (cfg, list) in extract_account_lists(attr) {
            for part in split_top_commas(list.tokens.clone()) {
                if part.is_empty() {
                    continue;
                }
                let span = Span::new(
                    path,
                    part.span().start().line as u32,
                    part.span().end().line as u32,
                );
                let (key, value) = match split_assign(&part) {
                    Some((key, value)) => (key.to_string(), Some(value)),
                    None => (tokens_before_at(part).to_string(), None),
                };
                let key = key.replace(' ', "");
                let may_exist_already = key == "init_if_needed";
                let key = if may_exist_already {
                    "init".to_string()
                } else {
                    key
                };
                let value = value.map(tokens_before_at);
                out.push(AttributeItem {
                    may_exist_already,
                    target: value.clone().and_then(first_ident_before_at),
                    text: value.as_ref().map(ToString::to_string).unwrap_or_default(),
                    value: value.and_then(|tokens| syn::parse2(tokens).ok()),
                    key,
                    span,
                    cfg: cfg.clone(),
                });
            }
        }
    }
    out
}

fn parse_account_constraints(list: &syn::MetaList) -> Vec<Constraint> {
    let mut out = Vec::new();
    let mut seeds: Option<Vec<String>> = None;
    let mut bump = Bump::None;
    let mut bump_expr = None;
    for seg in split_top_commas(list.tokens.clone()) {
        if seg.is_empty() {
            continue;
        }
        match split_assign(&seg) {
            None => {
                let key = strip_at(seg.clone()).replace(' ', "");
                match key.as_str() {
                    "signer" => out.push(Constraint::Signer),
                    "mut" => out.push(Constraint::Mut),
                    "init" => out.push(Constraint::Init {
                        mode: InitMode::Init,
                    }),
                    "init_if_needed" => out.push(Constraint::Init {
                        mode: InitMode::InitIfNeeded,
                    }),
                    "close" => out.push(Constraint::Close),
                    // `close = destination` is the same constraint; the
                    // destination is not a relation we need here.
                    "bump" => bump = Bump::Canonical,
                    other => out.push(Constraint::Other {
                        name: other.to_string(),
                        value: String::new(),
                    }),
                }
            }
            Some((left, right)) => {
                let key = left.to_string().replace(' ', "");
                let value = strip_at(right.clone());
                match key.as_str() {
                    "has_one" => {
                        // `has_one = x @ Error::Variant`: the relation target is
                        // the first path before `@`, never the error variant.
                        let field = first_ident_before_at(right.clone())
                            .or_else(|| {
                                syn::parse2::<Expr>(right.clone())
                                    .ok()
                                    .and_then(|e| expr_last_ident(&e))
                            })
                            .unwrap_or_else(|| value.clone());
                        out.push(Constraint::HasOne { field });
                    }
                    "owner" => out.push(Constraint::Owner { expr: value }),
                    "address" => out.push(Constraint::Address { expr: value }),
                    "constraint" => out.push(Constraint::Constraint {
                        expr: normalize_address(value),
                    }),
                    "close" => out.push(Constraint::Close),
                    "realloc" => out.push(Constraint::Realloc { expr: value }),
                    "seeds" => {
                        seeds = Some(match syn::parse2::<Expr>(right.clone()) {
                            Ok(Expr::Array(arr)) => arr
                                .elems
                                .iter()
                                .map(|e| normalize_address(e.to_token_stream().to_string()))
                                .collect(),
                            _ => vec![value.clone()],
                        });
                    }
                    "bump" => {
                        bump = Bump::Expr;
                        bump_expr = Some(value);
                    }
                    k if k.contains("::") => {
                        let (ns, rest) = k.split_once("::").unwrap_or(("", k));
                        out.push(Constraint::Token {
                            namespace: ns.to_string(),
                            key: rest.to_string(),
                            value,
                        });
                    }
                    other => out.push(Constraint::Other {
                        name: other.to_string(),
                        value,
                    }),
                }
            }
        }
    }
    if let Some(s) = seeds {
        out.push(Constraint::Seeds {
            seeds: s,
            bump,
            bump_expr,
        });
    }
    out
}

fn split_top_commas(ts: proc_macro2::TokenStream) -> Vec<proc_macro2::TokenStream> {
    use proc_macro2::{TokenStream, TokenTree};
    let mut out = Vec::new();
    let mut cur = TokenStream::new();
    for tt in ts {
        if let TokenTree::Punct(p) = &tt
            && p.as_char() == ','
        {
            out.push(cur);
            cur = TokenStream::new();
            continue;
        }
        cur.extend(std::iter::once(tt));
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn split_assign(
    ts: &proc_macro2::TokenStream,
) -> Option<(proc_macro2::TokenStream, proc_macro2::TokenStream)> {
    use proc_macro2::{TokenStream, TokenTree};
    let mut left = TokenStream::new();
    let mut right = TokenStream::new();
    let mut seen = false;
    for tt in ts.clone() {
        if !seen {
            if let TokenTree::Punct(p) = &tt
                && p.as_char() == '='
            {
                seen = true;
                continue;
            }
            left.extend(std::iter::once(tt));
        } else {
            right.extend(std::iter::once(tt));
        }
    }
    if seen { Some((left, right)) } else { None }
}

fn strip_at(ts: proc_macro2::TokenStream) -> String {
    tokens_before_at(ts).to_string()
}

fn tokens_before_at(ts: proc_macro2::TokenStream) -> proc_macro2::TokenStream {
    use proc_macro2::{TokenStream, TokenTree};
    let mut kept = TokenStream::new();
    for tt in ts {
        if let TokenTree::Punct(p) = &tt
            && p.as_char() == '@'
        {
            break;
        }
        kept.extend(std::iter::once(tt));
    }
    kept
}

fn first_ident_before_at(ts: proc_macro2::TokenStream) -> Option<String> {
    use proc_macro2::{TokenStream, TokenTree};
    let mut kept = TokenStream::new();
    for tt in ts {
        if let TokenTree::Punct(p) = &tt
            && p.as_char() == '@'
        {
            break;
        }
        kept.extend(std::iter::once(tt));
    }
    let text = kept.to_string();
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .find(|s| !s.is_empty())
        .map(str::to_string)
}

fn expr_last_ident(expr: &Expr) -> Option<String> {
    if let Expr::Path(p) = expr {
        p.path.segments.last().map(|s| s.ident.to_string())
    } else {
        None
    }
}

fn normalize_address(text: String) -> String {
    text.replace(". address ()", ". key ()")
}

fn classify_account_type(ty: &Type) -> (AccountKind, bool) {
    let (inner, optional) = unwrap_option_box(ty, false);
    let name = type_name(inner);
    let arg = first_type_arg(inner);
    let token_owners = vec!["spl_token".to_string(), "spl_token_2022".to_string()];
    let token_ty = |t: &str| matches!(t, "TokenAccount" | "Mint" | "TokenInterface" | "Mint2022");
    let kind = match name.as_str() {
        "Account" | "AccountLoader" if arg.as_deref().map(token_ty).unwrap_or(false) => {
            AccountKind::TokenAccount {
                ty: arg.clone().unwrap_or_default(),
                owners: token_owners,
                interface: false,
            }
        }
        "InterfaceAccount" if arg.as_deref().map(token_ty).unwrap_or(false) => {
            AccountKind::TokenAccount {
                ty: arg.clone().unwrap_or_default(),
                owners: token_owners,
                interface: true,
            }
        }
        "Interface" if arg.as_deref() == Some("TokenInterface") => AccountKind::TokenAccount {
            ty: "TokenInterface".into(),
            owners: token_owners,
            interface: true,
        },
        "Account" => AccountKind::Typed {
            ty: arg.unwrap_or_default(),
        },
        "AccountLoader" => AccountKind::Loader {
            ty: arg.unwrap_or_default(),
        },
        "InterfaceAccount" => AccountKind::InterfaceAccount {
            ty: arg.unwrap_or_default(),
        },
        "Interface" => AccountKind::Interface {
            ty: arg.unwrap_or_default(),
        },
        "Program" => AccountKind::Program {
            program: arg.filter(|s| !s.is_empty()),
        },
        "Sysvar" => AccountKind::Sysvar {
            ty: arg.unwrap_or_default(),
        },
        "Signer" => AccountKind::Signer,
        "SystemAccount" => AccountKind::SystemAccount,
        "UncheckedAccount" => AccountKind::UncheckedAccount,
        "AccountInfo" => AccountKind::AccountInfo,
        other => AccountKind::Other {
            ty: other.to_string(),
        },
    };
    (kind, optional)
}

fn unwrap_option_box(ty: &Type, optional: bool) -> (&Type, bool) {
    match ty {
        Type::Path(tp) => {
            let Some(seg) = tp.path.segments.last() else {
                return (ty, optional);
            };
            let PathArguments::AngleBracketed(ab) = &seg.arguments else {
                return (ty, optional);
            };
            let Some(GenericArgument::Type(inner)) = ab.args.first() else {
                return (ty, optional);
            };
            match seg.ident.to_string().as_str() {
                "Option" => unwrap_option_box(inner, true),
                "Box" => unwrap_option_box(inner, optional),
                _ => (ty, optional || seg.ident == "Option"),
            }
        }
        Type::Reference(r) => unwrap_option_box(&r.elem, optional),
        Type::Paren(p) => unwrap_option_box(&p.elem, optional),
        _ => (ty, optional),
    }
}

fn flatten_accounts(
    model: &Model,
    name: &str,
    caller_file: &str,
    prefix: &str,
    depth: usize,
    out: &mut Vec<AccountParam>,
    seen: &mut BTreeSet<String>,
) -> Vec<Unknown> {
    let mut unlisted = Vec::new();
    let Some(raw) = model.account_for(name, caller_file) else {
        return unlisted;
    };
    if depth > MAX_COMPOSITE_DEPTH {
        unlisted.push(Unknown::at(
            format!(
                "the accounts of `{prefix}{name}` are nested more than {MAX_COMPOSITE_DEPTH} \
                 levels deep; they are not listed"
            ),
            raw.span.clone(),
        ));
        return unlisted;
    }
    for p in &raw.params {
        let full = format!("{prefix}{}", p.name);
        if let AccountKind::Other { ty } = &p.kind
            && model.accounts.contains_key(ty)
        {
            if !p.constraints.is_empty() {
                unlisted.push(Unknown::at(
                    format!("the constraints on the nested accounts field `{full}` are not listed"),
                    p.span.clone(),
                ));
            }
            unlisted.extend(flatten_accounts(
                model,
                ty,
                &raw.span.file,
                &format!("{full}."),
                depth + 1,
                out,
                seen,
            ));
            continue;
        }
        if seen.insert(full.clone()) {
            let mut q = p.clone();
            q.name = full;
            out.push(q);
        } else {
            unlisted.push(Unknown::at(
                format!("`{full}` is declared more than once; only the first is listed"),
                p.span.clone(),
            ));
        }
    }
    unlisted
}

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

fn line(s: PmSpan) -> u32 {
    s.start().line as u32
}

fn span_of(file: &str, start: PmSpan, end: PmSpan) -> Span {
    Span::new(file, start.start().line as u32, end.start().line as u32)
}

fn struct_span(file: &str, s: &syn::ItemStruct) -> Span {
    if let syn::Fields::Named(named) = &s.fields {
        span_of(
            file,
            named.brace_token.span.open(),
            named.brace_token.span.close(),
        )
    } else {
        span_of(file, s.ident.span(), s.ident.span())
    }
}

fn has_attr_path(attrs: &[syn::Attribute], name: &str) -> bool {
    attrs.iter().any(|a| a.path().is_ident(name))
}

fn has_derive(attrs: &[syn::Attribute], name: &str) -> bool {
    attrs
        .iter()
        .any(|a| a.path().is_ident("derive") && a.to_token_stream().to_string().contains(name))
}

fn pat_ident(p: &Pat) -> String {
    if let Pat::Ident(i) = p {
        i.ident.to_string()
    } else {
        String::new()
    }
}

fn member_name(m: &syn::Member) -> String {
    match m {
        syn::Member::Named(i) => i.to_string(),
        syn::Member::Unnamed(i) => i.index.to_string(),
    }
}

fn param_kind(ty: &str) -> ParamKind {
    const NUM: [&str; 12] = [
        "u8", "u16", "u32", "u64", "u128", "i8", "i16", "i32", "i64", "i128", "f32", "f64",
    ];
    if NUM.contains(&ty) {
        ParamKind::Numeric
    } else if ty == "Pubkey" {
        ParamKind::Identity
    } else {
        ParamKind::Other
    }
}

fn type_name(ty: &Type) -> String {
    // Strip references and parens so a `&mut PoolState` parameter resolves to
    // `PoolState`; without this a method call on a reference parameter is an
    // unresolved receiver and its writes are lost (review E4, `update_fee`).
    match ty {
        Type::Reference(r) => return type_name(&r.elem),
        Type::Paren(p) => return type_name(&p.elem),
        Type::Group(g) => return type_name(&g.elem),
        _ => {}
    }
    if let Type::Path(tp) = ty
        && let Some(seg) = tp.path.segments.last()
    {
        // Unwrap the smart-pointer wrappers that commonly hold state so a
        // method call resolves on the state type: `&mut RefMut<PoolState>` is
        // `PoolState` for method lookup (review E4, `update_fee`).
        if matches!(
            seg.ident.to_string().as_str(),
            "RefMut" | "Ref" | "Box" | "Arc" | "Rc" | "Pin"
        ) && let Some(inner) = first_type_arg(ty)
        {
            return inner;
        }
        return seg.ident.to_string();
    }
    type_to_string(ty)
}

fn resolve_ty_string(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    loop {
        if let Some(rest) = s.strip_prefix('&') {
            s = rest.trim_start_matches("mut").trim_start().to_string();
            continue;
        }
        if let Some(open) = s.find('<')
            && s.ends_with('>')
        {
            let head = &s[..open];
            if matches!(
                head,
                "RefMut" | "Ref" | "Box" | "Arc" | "Rc" | "Pin" | "Option"
            ) {
                s = s[open + 1..s.len() - 1].to_string();
                continue;
            }
        }
        break;
    }
    s
}

fn first_type_arg(ty: &Type) -> Option<String> {
    let Type::Path(tp) = ty else { return None };
    let seg = tp.path.segments.last()?;
    if let PathArguments::AngleBracketed(ab) = &seg.arguments {
        for arg in &ab.args {
            if let GenericArgument::Type(t) = arg {
                return Some(type_name(t));
            }
        }
    }
    None
}

fn type_to_string(ty: &Type) -> String {
    ty.to_token_stream().to_string().replace(' ', "")
}

fn context_generic(ty: &Type) -> Option<String> {
    let Type::Path(tp) = unwrap_option_box(ty, false).0 else {
        return None;
    };
    let seg = tp.path.segments.last()?;
    if seg.ident != "Context" {
        return None;
    }
    if let PathArguments::AngleBracketed(ab) = &seg.arguments {
        // Lifetimes come first; the accounts type is the last type argument.
        let mut inner = None;
        for arg in &ab.args {
            if let GenericArgument::Type(t) = arg {
                inner = Some(type_name(t));
            }
        }
        return inner;
    }
    None
}

type CallArgMap = (Vec<Option<String>>, Vec<Vec<(String, String)>>);

fn call_args(
    args: &syn::punctuated::Punctuated<Expr, syn::token::Comma>,
    aliases: &BTreeMap<String, Alias>,
    accounts: &BTreeMap<String, AccountParam>,
    impl_is_accounts: bool,
    param_accounts: &BTreeMap<String, String>,
) -> CallArgMap {
    let mut accs = Vec::new();
    let mut fields = Vec::new();
    for a in args {
        let acc = account_and_fields(a, aliases, accounts, impl_is_accounts, param_accounts)
            .map(|(x, _)| x);
        accs.push(acc);
        let mut fs = Vec::new();
        if let Expr::Struct(st) = unwrap_expr(a) {
            for f in &st.fields {
                let name = f.member.to_token_stream().to_string().replace(' ', "");
                if let Some((fa, _)) =
                    account_and_fields(&f.expr, aliases, accounts, impl_is_accounts, param_accounts)
                {
                    fs.push((name, fa));
                }
            }
        }
        fields.push(fs);
    }
    (accs, fields)
}

fn receiver_string(e: &Expr) -> String {
    e.to_token_stream().to_string().replace(' ', "")
}

fn first_arg_string(node: &syn::ExprCall) -> Option<String> {
    node.args
        .first()
        .map(|a| a.to_token_stream().to_string().replace(' ', ""))
}

fn first_method_arg_string(node: &syn::ExprMethodCall) -> Option<String> {
    node.args
        .first()
        .map(|a| a.to_token_stream().to_string().replace(' ', ""))
}

fn find_arg_containing(node: &syn::ExprCall, needle: &str) -> Option<String> {
    node.args
        .iter()
        .map(|a| a.to_token_stream().to_string().replace(' ', ""))
        .find(|s| s.contains(needle))
}

fn is_cpi_constructor(segs: &[String]) -> bool {
    segs.iter().any(|s| s == "CpiContext")
        && segs
            .last()
            .map(|s| s == "new" || s == "new_with_signer")
            .unwrap_or(false)
}

fn sink_call_kind(segs: &[String]) -> Option<SinkKind> {
    let last = segs.last()?;
    match last.as_str() {
        "transfer_checked" => Some(SinkKind::TokenTransferChecked),
        "transfer" => {
            if segs.iter().any(|s| s == "system_program") {
                Some(SinkKind::SystemTransfer)
            } else {
                Some(SinkKind::TokenTransfer)
            }
        }
        "invoke_signed" => Some(SinkKind::InvokeSigned),
        "invoke" => Some(SinkKind::Invoke),
        "new_with_signer" if segs.iter().any(|s| s == "CpiContext") => Some(SinkKind::InvokeSigned),
        "new" if segs.iter().any(|s| s == "CpiContext") => Some(SinkKind::Invoke),
        _ => None,
    }
}

fn anchor_macro_requires_signer(tokens: &proc_macro2::TokenStream) -> bool {
    let Some(cond) = super::syntax::macro_condition(tokens.clone()) else {
        return true;
    };
    !super::syntax::signers_required_when(&cond, true).is_empty()
}

fn sink_method_kind(name: &str) -> Option<SinkKind> {
    match name {
        "transfer_checked" => Some(SinkKind::TokenTransferChecked),
        "transfer" => Some(SinkKind::TokenTransfer),
        "invoke_signed" => Some(SinkKind::InvokeSigned),
        "invoke" => Some(SinkKind::Invoke),
        "sub_lamports" | "add_lamports" => Some(SinkKind::Other {
            name: "lamport-mutation".into(),
        }),
        _ => None,
    }
}

fn is_sink_method(name: &str) -> bool {
    sink_method_kind(name).is_some() || name == "try_borrow_mut_lamports"
}

fn is_external_path(path: &[String]) -> bool {
    let Some(first) = path.first() else {
        return false;
    };
    const EXTERNAL: [&str; 22] = [
        "anchor_lang",
        "anchor_spl",
        "solana_program",
        "spl_token",
        "spl_token_2022",
        "spl_associated_token_account",
        "system_program",
        "token",
        "token_interface",
        "token_2022",
        "associated_token",
        "std",
        "core",
        "alloc",
        "msg",
        "pubkey",
        "clock",
        "rent",
        "math",
        "require",
        "borsh",
        "bytemuck",
    ];
    // `Ok(())`, `Some(..)` and friends come from the prelude and carry no
    // hidden writes or sinks.
    const PRELUDE: [&str; 6] = ["Ok", "Err", "Some", "None", "Box", "vec"];
    const PRIMITIVES: [&str; 17] = [
        "bool", "char", "str", "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32",
        "i64", "i128", "isize", "f32", "f64",
    ];
    (path.len() == 1 && PRELUDE.contains(&first.as_str()))
        || EXTERNAL.contains(&first.as_str())
        || (path.len() == 2
            && (first.chars().next().is_some_and(|c| c.is_uppercase())
                || PRIMITIVES.contains(&first.as_str())))
}

fn is_stdlib_receiver(e: &Expr) -> bool {
    let Expr::MethodCall(m) = unwrap_expr(e) else {
        return false;
    };
    let name = m.method.to_string();
    const PRODUCERS: [&str; 53] = [
        "iter",
        "iter_mut",
        "into_iter",
        "enumerate",
        "zip",
        "chain",
        "skip",
        "take",
        "rev",
        "copied",
        "cloned",
        "filter",
        "filter_map",
        "flat_map",
        "flatten",
        "map",
        "map_err",
        "and_then",
        "or_else",
        "chars",
        "bytes",
        "lines",
        "split",
        "chunks",
        "windows",
        "keys",
        "values",
        "drain",
        "binary_search",
        "binary_search_by",
        "binary_search_by_key",
        "get",
        "get_mut",
        "first",
        "last",
        "find",
        "position",
        "rposition",
        "ok",
        "err",
        "ok_or",
        "ok_or_else",
        "as_ref",
        "as_mut",
        "as_deref",
        "as_deref_mut",
        "as_slice",
        "as_mut_slice",
        "as_bytes",
        "as_str",
        "to_vec",
        "into_vec",
        "transpose",
    ];
    PRODUCERS.contains(&name.as_str())
        || name.starts_with("checked_")
        || name.starts_with("saturating_")
        || name.starts_with("wrapping_")
        || name.starts_with("overflowing_")
        || name.starts_with("try_borrow")
}

fn method_is_safe(name: &str) -> bool {
    const SAFE: [&str; 127] = [
        "position",
        "rposition",
        "ok",
        "err",
        "is_ok",
        "is_err",
        "is_some",
        "is_none",
        "binary_search",
        "binary_search_by",
        "binary_search_by_key",
        "map_err",
        "map_or",
        "map_or_else",
        "or",
        "or_else",
        "and",
        "unwrap_err",
        "transpose",
        "copied",
        "cloned",
        "as_deref",
        "as_deref_mut",
        "flatten",
        "flat_map",
        "max",
        "min",
        "max_by",
        "min_by",
        "max_by_key",
        "min_by_key",
        "nth",
        "dedup",
        "sort_unstable",
        "sort_by_key",
        "to_vec",
        "into_vec",
        "as_bytes",
        "split",
        "chunks",
        "windows",
        "keys",
        "values",
        "unwrap",
        "expect",
        "unwrap_or",
        "unwrap_or_else",
        "unwrap_or_default",
        "clone",
        "to_string",
        "to_owned",
        "as_ref",
        "as_mut",
        "as_str",
        "as_slice",
        "as_mut_slice",
        "iter",
        "iter_mut",
        "into_iter",
        "len",
        "is_empty",
        "get",
        "get_mut",
        "first",
        "last",
        "push",
        "pop",
        "insert",
        "remove",
        "contains",
        "sort",
        "sort_by",
        "retain",
        "extend",
        "map",
        "and_then",
        "ok_or",
        "ok_or_else",
        "filter",
        "filter_map",
        "find",
        "any",
        "all",
        "count",
        "next",
        "rev",
        "skip",
        "take",
        "collect",
        "fold",
        "sum",
        "product",
        "chain",
        "zip",
        "enumerate",
        "key",
        "is_signer",
        "is_writable",
        "lamports",
        "data",
        "owner",
        "executable",
        "rent_epoch",
        "to_account_info",
        // Anchor CPI-context builders on an Accounts struct. The CPI itself is
        // recorded where the token/system helper is called.
        "cpi",
        "transfer_ctx",
        "mint_to_ctx",
        "burn_ctx",
        "try_borrow",
        "try_borrow_mut",
        "try_borrow_data",
        "try_borrow_mut_data",
        "load",
        "load_mut",
        "load_init",
        "reload",
        "exit",
        "checked_add",
        "checked_sub",
        "checked_mul",
        "checked_div",
        "checked_rem",
        "saturating_add",
        "saturating_sub",
        "saturating_mul",
        "saturating_div",
        "wrapping_add",
    ];
    SAFE.contains(&name)
        || name.starts_with("checked_")
        || name.starts_with("saturating_")
        || name.starts_with("wrapping_")
        || name.starts_with("to_")
        || name.starts_with("from_")
        || name.starts_with("as_")
        || name.starts_with("is_")
        || name.starts_with("try_into")
        || name.starts_with("try_from")
        || name.starts_with("into")
}

fn div_mul_site(file: String, node: &syn::ExprMethodCall) -> Option<ArithSite> {
    let args: Vec<String> = node
        .args
        .iter()
        .map(|a| a.to_token_stream().to_string())
        .collect();
    Some(ArithSite {
        kind: ArithKind::DivMul,
        expr: node.to_token_stream().to_string(),
        lhs: None,
        operands: vec![node.receiver.to_token_stream().to_string(), args.join(", ")],
        span: Span::new(file, line(node.span()), line(node.span())),
    })
}

fn dedup_state(v: Vec<StateRef>) -> Vec<StateRef> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for s in v {
        if seen.insert((s.account.clone(), s.field.clone())) {
            out.push(s);
        }
    }
    out
}

fn attach_cpi_args(sinks: &mut [Sink], structs: &[CpiStruct]) {
    for s in sinks.iter_mut() {
        let want: &[&str] = match s.kind {
            SinkKind::TokenTransfer | SinkKind::SystemTransfer => &["Transfer"],
            SinkKind::TokenTransferChecked => &["TransferChecked"],
            _ => continue,
        };
        let named = |c: &&CpiStruct| want.contains(&c.name.as_str());
        // An inline `token::transfer(CpiContext::new(p, Transfer { .. }), n)`
        // puts the struct on the call's own lines; otherwise the struct was
        // built earlier into a local.
        let inline = structs
            .iter()
            .filter(named)
            .filter(|c| c.line >= s.span.start && c.line <= s.span.start + 8)
            .min_by_key(|c| c.line);
        let best = inline.or_else(|| {
            structs
                .iter()
                .filter(named)
                .filter(|c| c.line < s.span.start)
                .max_by_key(|c| c.line)
        });
        if let Some(c) = best {
            s.args = c.args.clone();
        }
    }
}

fn dedup_sinks(v: Vec<Sink>) -> Vec<Sink> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for s in v {
        let key = format!("{:?}|{}|{}", s.kind, s.target, s.span.start);
        if seen.insert(key) {
            out.push(s);
        }
    }
    out
}

fn dedup_spans(v: Vec<Span>) -> Vec<Span> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for s in v {
        if seen.insert(s.clone()) {
            out.push(s);
        }
    }
    out
}

fn extract_account_lists(attr: &syn::Attribute) -> Vec<(Option<String>, syn::MetaList)> {
    let Meta::List(list) = &attr.meta else {
        return Vec::new();
    };
    if list.path.is_ident("account") {
        return vec![(None, list.clone())];
    }
    if !list.path.is_ident("cfg_attr") {
        return Vec::new();
    }
    extract_cfg_attr_lists(list, None)
}

fn extract_cfg_attr_lists(
    list: &syn::MetaList,
    outer: Option<&str>,
) -> Vec<(Option<String>, syn::MetaList)> {
    let parts = split_top_commas(list.tokens.clone());
    if parts.len() < 2 {
        return Vec::new();
    }
    let cond_raw = parts[0].to_string();
    let this_cond = format!("cfg({})", cond_raw.trim());
    let cond = match outer {
        Some(prev) => format!("{prev} && {this_cond}"),
        None => this_cond,
    };
    let mut out = Vec::new();
    for part in &parts[1..] {
        if let Ok(Meta::List(inner)) = syn::parse2::<Meta>(part.clone()) {
            if inner.path.is_ident("account") {
                out.push((Some(cond.clone()), inner));
            } else if inner.path.is_ident("cfg_attr") {
                out.extend(extract_cfg_attr_lists(&inner, Some(&cond)));
            }
        }
    }
    out
}

fn is_check_macro_name(name: &str) -> bool {
    matches!(
        name,
        "require"
            | "require_eq"
            | "require_neq"
            | "require_gt"
            | "require_gte"
            | "require_keys_eq"
            | "require_keys_neq"
            | "assert"
            | "assert_eq"
            | "assert_ne"
            | "assert_keys_eq"
            | "assert_keys_neq"
            | "invariant"
    )
}

fn collect_block_macros(block: &syn::Block, out: &mut BTreeSet<String>) {
    for stmt in &block.stmts {
        if let syn::Stmt::Item(Item::Macro(m)) = stmt
            && m.mac.path.is_ident("macro_rules")
            && let Some(ident) = &m.ident
        {
            out.insert(ident.to_string());
        }
    }
}

pub(super) fn is_macro_shadowed(mac: &syn::Macro, shadowed: &BTreeSet<String>) -> bool {
    let name = mac
        .path
        .segments
        .last()
        .map(|s| s.ident.to_string())
        .unwrap_or_default();
    if mac.path.segments.len() > 1 {
        let first = mac.path.segments[0].ident.to_string();
        if !matches!(first.as_str(), "anchor_lang" | "std" | "core" | "anyhow") {
            return true;
        }
    }
    shadowed.contains(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_check_macro_name_only_matches_check_macros() {
        assert!(is_check_macro_name("require"));
        assert!(is_check_macro_name("require_keys_eq"));
        assert!(is_check_macro_name("assert_eq"));
        assert!(!is_check_macro_name("msg"));
        assert!(!is_check_macro_name("my_helper"));
    }

    #[test]
    fn type_name_strips_references_and_mutability() {
        let t: syn::Type = syn::parse_quote!(&mut PoolState);
        assert_eq!(type_name(&t), "PoolState");
        let t: syn::Type = syn::parse_quote!(&AccountLoader<'info, PoolState>);
        assert_eq!(type_name(&t), "AccountLoader");
        let t: syn::Type = syn::parse_quote!((PoolState));
        assert_eq!(type_name(&t), "PoolState");
    }

    const SRC: &str = r#"
use anchor_lang::prelude::*;

#[program]
pub mod demo {
    use super::*;
    pub fn initialize(ctx: Context<Init>, amount: u64) -> Result<()> {
        let vault = &mut ctx.accounts.vault;
        vault.authority = ctx.accounts.authority.key();
        vault.total_shares = amount;
        token::transfer(ctx.accounts.transfer_ctx(), amount)?;
        Ok(())
    }
    pub fn skim(ctx: Context<Skim>, amount: u64) -> Result<()> {
        instructions::skim::handler(ctx, amount)
    }
}

mod instructions {
    pub mod skim {
        use super::super::*;
        pub fn handler(ctx: Context<Skim>, amount: u64) -> Result<()> {
            let vault = &mut ctx.accounts.vault;
            vault.total_shares += amount;
            vault.total_assets = 0;
            Ok(())
        }
    }
}

#[derive(Accounts)]
pub struct Init<'info> {
    #[account(init, payer = authority, space = 8 + 32)]
    pub vault: Account<'info, Vault>,
    #[account(mut)]
    pub authority: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct Skim<'info> {
    #[account(mut, has_one = authority @ ErrorCode::Bad)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}

#[account]
pub struct Vault {
    pub authority: Pubkey,
    pub total_shares: u64,
    pub total_assets: u64,
}
"#;

    fn parsed() -> Program {
        parse_files(
            &[("programs/demo/src/lib.rs".to_string(), SRC.to_string())],
            Some("0.30.1".into()),
        )
    }

    #[test]
    fn finds_both_instructions() {
        let p = parsed();
        let names: Vec<_> = p.entry_points.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["initialize", "skim"]);
    }

    #[test]
    fn resolves_accounts_struct_and_constraints() {
        let p = parsed();
        let w = p.entry_points.iter().find(|e| e.name == "skim").unwrap();
        assert_eq!(w.accounts_type.as_deref(), Some("Skim"));
        let vault = w.accounts.iter().find(|a| a.name == "vault").unwrap();
        assert!(vault.writable);
        assert!(vault.has(|c| matches!(c, Constraint::HasOne { field } if field == "authority")));
        assert!(vault.has(|c| matches!(c, Constraint::Mut)));
        assert_eq!(vault.state_type(), Some("Vault"));
    }

    #[test]
    fn init_and_signer_are_modelled() {
        let p = parsed();
        let i = p
            .entry_points
            .iter()
            .find(|e| e.name == "initialize")
            .unwrap();
        let vault = i.accounts.iter().find(|a| a.name == "vault").unwrap();
        assert!(vault.has(|c| matches!(
            c,
            Constraint::Init {
                mode: InitMode::Init
            }
        )));
        let authority = i.accounts.iter().find(|a| a.name == "authority").unwrap();
        assert!(authority.is_signer());
        assert_eq!(authority.kind, AccountKind::Signer);
    }

    #[test]
    fn state_struct_fields_are_known() {
        let p = parsed();
        let v = p.state_types.iter().find(|s| s.name == "Vault").unwrap();
        let fields: Vec<_> = v.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(fields, vec!["authority", "total_shares", "total_assets"]);
    }

    #[test]
    fn write_sets_cross_the_handler_call_graph() {
        let p = parsed();
        let skim = p.entry_points.iter().find(|e| e.name == "skim").unwrap();
        assert!(skim.body_resolved, "skim body must resolve");
        assert!(
            skim.writes.iter().any(|w| w.field == "total_shares"),
            "writes={:?}",
            skim.writes
        );
        assert!(skim.writes.iter().any(|w| w.field == "total_assets"));
        assert!(
            skim.handler_spans
                .iter()
                .any(|s| s.start != skim.span.start),
            "handler span must be recorded"
        );
    }

    #[test]
    fn sink_is_detected() {
        let p = parsed();
        let i = p
            .entry_points
            .iter()
            .find(|e| e.name == "initialize")
            .unwrap();
        assert!(
            i.sinks
                .iter()
                .any(|s| matches!(s.kind, SinkKind::TokenTransfer))
        );
    }

    #[test]
    fn program_param_is_classified() {
        let p = parsed();
        let i = p
            .entry_points
            .iter()
            .find(|e| e.name == "initialize")
            .unwrap();
        let sp = i
            .accounts
            .iter()
            .find(|a| a.name == "system_program")
            .unwrap();
        assert!(matches!(&sp.kind, AccountKind::Program { program: Some(p) } if p == "System"));
    }

    const CALL_GRAPH: &str = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn deposit(ctx: Context<Deposit>, amount: u64) -> Result<()> {
        instructions::deposit::handler(ctx, amount)
    }
    pub fn process(ctx: Context<Process>, amount: u64) -> Result<()> {
        ctx.accounts.process(amount)
    }
    pub fn state_method(ctx: Context<StateMethod>, amount: u64) -> Result<()> {
        let vault = &mut ctx.accounts.vault;
        vault.deposit(amount)
    }
}
mod instructions {
    pub mod deposit {
        use super::super::*;
        pub fn handler(ctx: Context<Deposit>, amount: u64) -> Result<()> {
            let vault = &mut ctx.accounts.vault;
            vault.total += amount;
            token_interface::transfer_checked(ctx.accounts.transfer_ctx(), amount, 6)?;
            Ok(())
        }
    }
}
#[derive(Accounts)]
pub struct Deposit<'info> {
    #[account(mut)]
    pub vault: Box<Account<'info, Vault>>,
    pub authority: Signer<'info>,
    pub token_program: Interface<'info, TokenInterface>,
}
#[derive(Accounts)]
pub struct Process<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[derive(Accounts)]
pub struct StateMethod<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
impl<'info> Process<'info> {
    pub fn process(&mut self, amount: u64) -> Result<()> {
        self.vault.total += amount;
        Ok(())
    }
}
impl Vault {
    pub fn deposit(&mut self, amount: u64) -> Result<()> {
        self.total += amount;
        Ok(())
    }
}
#[account]
pub struct Vault { pub authority: Pubkey, pub total: u64 }
"#;

    #[test]
    fn resolves_free_handler_box_and_methods() {
        let p = parse_files(
            &[("programs/demo/src/lib.rs".into(), CALL_GRAPH.into())],
            None,
        );
        let deposit = p.entry_points.iter().find(|e| e.name == "deposit").unwrap();
        assert!(deposit.body_resolved);
        assert!(deposit.writes.iter().any(|w| w.field == "total"));
        assert!(!deposit.sinks.is_empty(), "transfer_checked sink");
        let vault = deposit.accounts.iter().find(|a| a.name == "vault").unwrap();
        assert!(matches!(vault.kind, AccountKind::Typed { .. }));

        let process = p.entry_points.iter().find(|e| e.name == "process").unwrap();
        assert!(
            process
                .writes
                .iter()
                .any(|w| w.account == "vault" && w.field == "total")
        );

        let sm = p
            .entry_points
            .iter()
            .find(|e| e.name == "state_method")
            .unwrap();
        assert!(
            sm.writes
                .iter()
                .any(|w| w.account == "vault" && w.field == "total")
        );
    }

    #[test]
    fn method_sinks_and_close_are_recorded() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>, amount: u64) -> Result<()> {
        let from = &ctx.accounts.from;
        from.reload()?;
        from.transfer(amount)?;
        ctx.accounts.from.add_lamports(amount)?;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(mut)]
    pub from: Account<'info, TokenAccount>,
    #[account(mut, close = rent_destination)]
    pub vault: Account<'info, Vault>,
    pub rent_destination: Signer<'info>,
}
#[account]
pub struct Vault { pub total: u64 }
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let ep = &p.entry_points[0];
        assert!(
            ep.sinks
                .iter()
                .any(|s| matches!(s.kind, SinkKind::TokenTransfer)),
            "method transfer sink: {:?}",
            ep.sinks
        );
        assert!(
            ep.sinks.iter().any(
                |s| matches!(s.kind, SinkKind::Other { ref name } if name == "lamport-mutation")
            )
        );
        assert!(
            ep.sinks.iter().any(
                |s| matches!(s.kind, SinkKind::Other { ref name } if name == "close-lamports")
            ),
            "close = is a lamport sink: {:?}",
            ep.sinks
        );
    }

    #[test]
    fn option_box_and_token_kinds_resolve() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> { Ok(()) }
}
#[derive(Accounts)]
pub struct Go<'info> {
    pub maybe: Option<Box<Account<'info, Vault>>>,
    pub token: Account<'info, TokenAccount>,
    pub mint: InterfaceAccount<'info, Mint>,
    pub iface: Interface<'info, TokenInterface>,
}
#[account]
pub struct Vault { pub total: u64 }
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let ep = &p.entry_points[0];
        let kinds: BTreeMap<_, _> = ep
            .accounts
            .iter()
            .map(|a| (a.name.as_str(), (&a.kind, a.optional)))
            .collect();
        assert!(matches!(kinds["maybe"].0, AccountKind::Typed { ty } if ty == "Vault"));
        assert!(kinds["maybe"].1, "Option<Box<..>> is optional");
        assert!(
            matches!(kinds["token"].0, AccountKind::TokenAccount { ty, .. } if ty == "TokenAccount")
        );
        assert!(matches!(kinds["mint"].0, AccountKind::TokenAccount { ty, .. } if ty == "Mint"));
        assert!(
            matches!(kinds["iface"].0, AccountKind::TokenAccount { ty, interface, .. } if ty == "TokenInterface" && *interface)
        );
        assert_eq!(
            ep.accounts
                .iter()
                .filter(|a| matches!(a.kind, AccountKind::Other { .. }))
                .count(),
            0
        );
    }

    #[test]
    fn unresolved_call_is_reported_and_not_silently_empty() {
        let src = r#"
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
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let ep = &p.entry_points[0];
        assert!(ep.body_resolved);
        assert!(
            ep.unknowns
                .iter()
                .any(|u| u.reason.contains("mystery_helper")),
            "unknowns={:?}",
            ep.unknowns
        );
    }

    #[test]
    fn composite_accounts_are_flattened() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> {
        ctx.accounts.inner.vault.total = 1;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Go<'info> {
    pub inner: Inner<'info>,
}
#[derive(Accounts)]
pub struct Inner<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
}
#[account]
pub struct Vault { pub total: u64 }
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let ep = &p.entry_points[0];
        assert!(ep.accounts.iter().any(|a| a.name == "inner.vault"));
        assert!(ep.writes.iter().any(|w| w.account == "inner.vault"));
    }

    // ------------------------------------------------------------------
    // R3 B1: Anchor v2 ("anchor-next")
    // ------------------------------------------------------------------

    const V2_SRC: &str = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn run(c: &mut Context<Run>, amount: u64) -> Result<()> {
        c.accounts.vault.total = amount;
        Ok(())
    }
    pub fn check<'info>(context: &Context<Check>) -> Result<()> {
        require!(
            context.accounts.vault.authority.address() == context.accounts.authority.key(),
            ErrorCode::No
        );
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Run {
    #[account(mut)]
    pub vault: Account<Vault>,
    pub authority: Signer,
    pub dest: UncheckedAccount,
    pub system_program: Program<System>,
}
#[derive(Accounts)]
pub struct Check {
    pub vault: Account<Vault>,
    pub authority: Signer,
}
#[account]
pub struct Vault { pub authority: Pubkey, pub total: u64 }
"#;

    #[test]
    fn v2_reference_context_resolves_by_type_under_any_name() {
        let p = parse_files(&[("src/lib.rs".into(), V2_SRC.into())], None);
        let run = p.entry_points.iter().find(|e| e.name == "run").unwrap();
        assert_eq!(run.accounts_type.as_deref(), Some("Run"), "context by type");
        assert_eq!(run.accounts.len(), 4, "accounts={:?}", run.accounts);
        assert!(run.body_resolved);
        assert_eq!(
            run.accounts
                .iter()
                .find(|a| a.name == "vault")
                .unwrap()
                .state_type(),
            Some("Vault")
        );
        // The same `Context<T>` behind `&` on a named parameter.
        let check = p.entry_points.iter().find(|e| e.name == "check").unwrap();
        assert_eq!(check.accounts_type.as_deref(), Some("Check"));
        assert_eq!(check.accounts.len(), 2);
    }

    #[test]
    fn v2_lifetime_less_account_types_are_classified() {
        let p = parse_files(&[("src/lib.rs".into(), V2_SRC.into())], None);
        let run = p.entry_points.iter().find(|e| e.name == "run").unwrap();
        let kinds: BTreeMap<&str, &AccountKind> = run
            .accounts
            .iter()
            .map(|a| (a.name.as_str(), &a.kind))
            .collect();
        assert!(matches!(kinds["vault"], AccountKind::Typed { ty } if ty == "Vault"));
        assert_eq!(*kinds["authority"], AccountKind::Signer);
        assert_eq!(*kinds["dest"], AccountKind::UncheckedAccount);
        assert!(
            matches!(kinds["system_program"], AccountKind::Program { program: Some(p) } if p == "System")
        );
    }

    #[test]
    fn v2_address_is_read_like_key() {
        let p = parse_files(&[("src/lib.rs".into(), V2_SRC.into())], None);
        let check = p.entry_points.iter().find(|e| e.name == "check").unwrap();
        assert!(
            check
                .guards
                .iter()
                .any(|g| matches!(g.kind, GuardKind::KeyEq)),
            "guards={:?}",
            check.guards
        );
    }

    #[test]
    fn v1_and_v2_fixture_pairs_agree_modulo_spans() {
        let v1 = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> {
        ctx.accounts.vault.total = 1;
        token_interface::transfer_checked(ctx.accounts.transfer_ctx(), 1, 6)?;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
    #[account(mut)]
    pub dest: UncheckedAccount<'info>,
}
#[account]
pub struct Vault { pub authority: Pubkey, pub total: u64 }
"#;
        let v2 = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: &mut Context<Go>) -> Result<()> {
        ctx.accounts.vault.total = 1;
        token_interface::transfer_checked(ctx.accounts.transfer_ctx(), 1, 6)?;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Go {
    #[account(mut)]
    pub vault: Account<Vault>,
    pub authority: Signer,
    #[account(mut)]
    pub dest: UncheckedAccount,
}
#[account]
pub struct Vault { pub authority: Pubkey, pub total: u64 }
"#;
        let a = parse_files(&[("src/lib.rs".into(), v1.into())], Some("0.31.0".into()));
        let b = parse_files(&[("src/lib.rs".into(), v2.into())], Some("2.0.0".into()));
        let key = |p: &Program| -> Vec<String> {
            p.entry_points
                .iter()
                .flat_map(|e| {
                    let mut out = vec![format!(
                        "ep:{}:{}",
                        e.name,
                        e.accounts_type.clone().unwrap_or_default()
                    )];
                    out.extend(e.accounts.iter().map(|a| {
                        format!("{}:{:?}:{}:{:?}", a.name, a.kind, a.writable, a.constraints)
                    }));
                    out.extend(e.sinks.iter().map(|s| format!("sink:{:?}", s.kind)));
                    out.extend(
                        e.writes
                            .iter()
                            .map(|w| format!("w:{}:{}", w.account, w.field)),
                    );
                    out
                })
                .collect()
        };
        assert_eq!(key(&a), key(&b), "v1 and v2 must agree modulo spans");
        assert_eq!(a.framework, b.framework);
    }

    // ------------------------------------------------------------------
    // R3 B6: the survivors of run `46886848519` (shard 1, this file)
    // ------------------------------------------------------------------

    fn parse_src(src: &str) -> Program {
        parse_files(&[("src/lib.rs".to_string(), src.to_string())], None)
    }

    fn program_with(body: &str, rest: &str, accounts: &str) -> Program {
        let src = format!(
            "use anchor_lang::prelude::*;\n#[program]\npub mod demo {{\n    use super::*;\n{body}\n}}\n{rest}\n{accounts}"
        );
        parse_src(&src)
    }

    fn entry<'a>(p: &'a Program, name: &str) -> &'a EntryPoint {
        p.entry_points
            .iter()
            .find(|e| e.name == name)
            .unwrap_or_else(|| panic!("no entry point {name}: {:?}", p.unknowns))
    }

    fn no_unknown_like(ep: &EntryPoint, needle: &str) {
        assert!(
            !ep.unknowns.iter().any(|u| u.reason.contains(needle)),
            "unexpected `{needle}` in {:?}",
            ep.unknowns
        );
    }

    const RUN_ONE: &str = r#"
#[derive(Accounts)]
pub struct Run<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub authority: Pubkey, pub total: u64, pub fee: u64 }
"#;

    const RUN_TWO: &str = r#"
#[derive(Accounts)]
pub struct Run<'info> {
    #[account(mut)]
    pub vault_a: Account<'info, Vault>,
    #[account(mut)]
    pub vault_b: Account<'info, Vault>,
}
#[account]
pub struct Vault { pub authority: Pubkey, pub total: u64, pub fee: u64 }
"#;

    #[test]
    fn module_prefix_reads_the_module_path_out_of_a_file_path() {
        assert_eq!(
            module_prefix("programs/x/src/instructions/deposit.rs"),
            vec!["instructions".to_string(), "deposit".to_string()]
        );
        assert_eq!(
            module_prefix("src/instructions/deposit.rs"),
            vec!["instructions".to_string(), "deposit".to_string()]
        );
        assert_eq!(
            module_prefix("src//deposit.rs"),
            vec!["deposit".to_string()]
        );
        assert!(module_prefix("src/lib.rs").is_empty());
        assert!(module_prefix("src/main.rs").is_empty());
        assert!(module_prefix("src/mod.rs").is_empty());
        assert!(module_prefix("programs\\x\\src\\lib.rs").is_empty());
        assert_eq!(
            module_prefix("programs\\x\\src\\instructions\\deposit.rs"),
            vec!["instructions".to_string(), "deposit".to_string()]
        );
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
    fn fn_key_tells_two_definitions_apart() {
        let a = fndef("first");
        let b = fndef("second");
        assert_eq!(fn_key(&a), fn_key(&a));
        assert_ne!(fn_key(&a), fn_key(&b));
    }

    fn fndef(name: &str) -> FnDef {
        FnDef {
            file: "src/lib.rs".into(),
            module: Vec::new(),
            name: name.into(),
            impl_ty: None,
            impl_is_accounts: false,
            is_instruction: false,
            ctx_type: None,
            params: Vec::new(),
            inputs: Vec::new(),
            input_types: Vec::new(),
            output: None,
            attrs: Vec::new(),
            span: Span::new("src/lib.rs", 1, 1),
            returns: Returns::Nothing,
            block: syn::parse_quote!({}),
        }
    }

    #[test]
    fn merge_keeps_the_remaining_accounts_flag() {
        let mut dst = Effects::default();
        let src = Effects {
            uses_remaining_accounts: true,
            ..Effects::default()
        };
        merge(&mut dst, src);
        assert!(dst.uses_remaining_accounts);
    }

    #[test]
    fn has_derive_matches_only_a_derive_attribute() {
        let derive: Vec<syn::Attribute> = vec![syn::parse_quote!(#[derive(Accounts)])];
        assert!(has_derive(&derive, "Accounts"));
        let doc: Vec<syn::Attribute> = vec![syn::parse_quote!(#[doc = "Accounts"])];
        assert!(
            !has_derive(&doc, "Accounts"),
            "a doc string is not a derive"
        );
        assert!(has_attr_path(&[syn::parse_quote!(#[account])], "account"));
    }

    #[test]
    fn param_kind_reads_numbers_and_identities_only() {
        assert_eq!(param_kind("u64"), ParamKind::Numeric);
        assert_eq!(param_kind("Pubkey"), ParamKind::Identity);
        assert_eq!(param_kind("TokenAccount"), ParamKind::Other);
    }

    #[test]
    fn type_name_unwraps_a_token_group() {
        use proc_macro2::{Delimiter, Group, TokenStream, TokenTree};
        let inner: TokenStream = "& mut PoolState".parse().unwrap();
        let ts = TokenStream::from(TokenTree::Group(Group::new(Delimiter::None, inner)));
        let ty: syn::Type = syn::parse2(ts).unwrap();
        assert!(matches!(ty, syn::Type::Group(_)), "{ty:?}");
        assert_eq!(type_name(&ty), "PoolState");
    }

    #[test]
    fn resolve_ty_string_reduces_a_wrapper_type() {
        assert_eq!(resolve_ty_string("&mutRefMut<PoolState>"), "PoolState");
        assert_eq!(resolve_ty_string("&mut RefMut<PoolState>"), "PoolState");
        assert_eq!(resolve_ty_string("Option<&mut PoolState>"), "PoolState");
        assert_eq!(resolve_ty_string(" PoolState "), "PoolState");
        assert_eq!(resolve_ty_string("u64"), "u64");
    }

    #[test]
    fn receiver_and_argument_strings_drop_the_spaces() {
        let e: syn::Expr = syn::parse_str("ctx.accounts.vault").unwrap();
        assert_eq!(receiver_string(&e), "ctx.accounts.vault");
        let Expr::Call(c) = syn::parse_quote!(go(amount)) else {
            panic!("not a call");
        };
        assert_eq!(first_arg_string(&c), Some("amount".into()));
        assert_eq!(find_arg_containing(&c, "authority"), None);
        assert_eq!(find_arg_containing(&c, "mount"), Some("amount".into()));
        let Expr::Call(c) = syn::parse_quote!(go(a, authority)) else {
            panic!("not a call");
        };
        assert_eq!(
            find_arg_containing(&c, "authority"),
            Some("authority".into())
        );
        let Expr::MethodCall(m) = syn::parse_quote!(from.transfer(dest)) else {
            panic!("not a method call");
        };
        assert_eq!(first_method_arg_string(&m), Some("dest".into()));
        let Expr::Call(empty) = syn::parse_quote!(go()) else {
            panic!("not a call");
        };
        assert_eq!(first_arg_string(&empty), None);
    }

    #[test]
    fn cpi_constructors_and_sink_call_kinds() {
        let segs = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<String>>();
        assert!(is_cpi_constructor(&segs(&["CpiContext", "new"])));
        assert!(is_cpi_constructor(&segs(&[
            "CpiContext",
            "new_with_signer"
        ])));
        assert!(!is_cpi_constructor(&segs(&["foo", "new"])));
        assert!(!is_cpi_constructor(&segs(&["CpiContext", "other"])));

        assert_eq!(
            sink_call_kind(&segs(&["token", "transfer_checked"])),
            Some(SinkKind::TokenTransferChecked)
        );
        assert_eq!(
            sink_call_kind(&segs(&["system_program", "transfer"])),
            Some(SinkKind::SystemTransfer)
        );
        assert_eq!(
            sink_call_kind(&segs(&["token", "transfer"])),
            Some(SinkKind::TokenTransfer)
        );
        assert_eq!(
            sink_call_kind(&segs(&["invoke_signed"])),
            Some(SinkKind::InvokeSigned)
        );
        assert_eq!(sink_call_kind(&segs(&["invoke"])), Some(SinkKind::Invoke));
        assert_eq!(
            sink_call_kind(&segs(&["CpiContext", "new_with_signer"])),
            Some(SinkKind::InvokeSigned)
        );
        assert_eq!(
            sink_call_kind(&segs(&["CpiContext", "new"])),
            Some(SinkKind::Invoke)
        );
        assert_eq!(sink_call_kind(&segs(&["foo", "new_with_signer"])), None);
        assert_eq!(sink_call_kind(&segs(&["foo", "new"])), None);
        assert_eq!(sink_call_kind(&[]), None);

        assert_eq!(
            sink_method_kind("transfer_checked"),
            Some(SinkKind::TokenTransferChecked)
        );
        assert_eq!(sink_method_kind("transfer"), Some(SinkKind::TokenTransfer));
        assert_eq!(
            sink_method_kind("invoke_signed"),
            Some(SinkKind::InvokeSigned)
        );
        assert_eq!(sink_method_kind("invoke"), Some(SinkKind::Invoke));
        assert!(matches!(
            sink_method_kind("sub_lamports"),
            Some(SinkKind::Other { .. })
        ));
        assert_eq!(sink_method_kind("validate"), None);
    }

    #[test]
    fn is_sink_method_names_the_value_moving_methods() {
        assert!(is_sink_method("transfer"));
        assert!(is_sink_method("transfer_checked"));
        assert!(is_sink_method("invoke_signed"));
        assert!(is_sink_method("invoke"));
        assert!(is_sink_method("try_borrow_mut_lamports"));
        assert!(!is_sink_method("validate"));
    }

    #[test]
    fn is_external_path_knows_the_prelude_and_the_crates() {
        let segs = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<String>>();
        assert!(is_external_path(&segs(&["anchor_lang", "x"])));
        assert!(is_external_path(&segs(&["Ok"])));
        assert!(is_external_path(&segs(&["Go", "assoc"])));
        assert!(!is_external_path(&segs(&["go", "assoc"])));
        assert!(!is_external_path(&segs(&["handler"])));
        assert!(!is_external_path(&[]));
    }

    #[test]
    fn method_is_safe_covers_the_stdlib_prefixes() {
        assert!(method_is_safe("checked_add"));
        assert!(method_is_safe("checked_thing"));
        assert!(method_is_safe("saturating_thing"));
        assert!(method_is_safe("wrapping_thing"));
        assert!(method_is_safe("to_thing"));
        assert!(method_is_safe("from_thing"));
        assert!(method_is_safe("as_thing"));
        assert!(method_is_safe("is_thing"));
        assert!(method_is_safe("try_into_thing"));
        assert!(method_is_safe("try_from_thing"));
        assert!(method_is_safe("into_thing"));
        assert!(method_is_safe("unwrap"));
        assert!(!method_is_safe("validate"));
        assert!(!method_is_safe("frobnicate"));
    }

    fn chain_of(src: &str) -> Option<Vec<String>> {
        let e: syn::Expr = syn::parse_str(src).unwrap();
        field_chain(&e)
    }

    #[test]
    fn field_chain_unwraps_every_transparent_form() {
        let v = |parts: &[&str]| Some(parts.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(chain_of("vault.history[0]"), v(&["vault", "history"]));
        assert_eq!(chain_of("(vault.total)"), v(&["vault", "total"]));
        assert_eq!(chain_of("&vault.total"), v(&["vault", "total"]));
        assert_eq!(chain_of("vault.total?"), v(&["vault", "total"]));
        assert_eq!(chain_of("vault.key()"), v(&["vault"]));
        assert_eq!(chain_of("*vault"), v(&["vault"]));
        assert_eq!(chain_of("-vault"), None);
        assert_eq!(chain_of("1 + 2"), None);
    }

    #[test]
    fn unwrap_expr_peels_parens_references_derefs_and_try() {
        for src in ["(vault)", "&vault", "*vault", "vault?"] {
            let e: syn::Expr = syn::parse_str(src).unwrap();
            assert!(
                matches!(unwrap_expr(&e), Expr::Path(_)),
                "{src} was not unwrapped"
            );
        }
        let e: syn::Expr = syn::parse_str("!vault").unwrap();
        assert!(matches!(unwrap_expr(&e), Expr::Unary(_)));
    }

    #[test]
    fn alias_of_path_reads_the_last_segment_from_the_table() {
        let mut aliases: BTreeMap<String, Alias> = BTreeMap::new();
        aliases.insert("pool".into(), Alias::Typed("PoolState".into()));
        let e: syn::Expr = syn::parse_str("crate::ctx::pool").unwrap();
        match alias_of_path(&e, &aliases) {
            Some(Alias::Typed(t)) => assert_eq!(t, "PoolState"),
            other => panic!("{other:?}"),
        }
        let e: syn::Expr = syn::parse_str("other").unwrap();
        assert!(alias_of_path(&e, &aliases).is_none());
    }

    #[test]
    fn has_one_and_token_constraints_are_told_apart() {
        let p = program_with(
            "    pub fn go(ctx: Context<Run>) -> Result<()> { Ok(()) }",
            "",
            r#"
#[derive(Accounts)]
pub struct Run<'info> {
    #[account(has_one = authority @ ErrorCode::Bad, owner = program_id)]
    pub vault: Account<'info, Vault>,
    #[account(token::mint = authority, token::authority = authority)]
    pub token: Account<'info, TokenAccount>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub authority: Pubkey }
"#,
        );
        let ep = entry(&p, "go");
        let vault = ep.accounts.iter().find(|a| a.name == "vault").unwrap();
        assert!(vault.has(|c| matches!(c, Constraint::HasOne { field } if field == "authority")));
        assert!(
            vault.has(|c| matches!(c, Constraint::Owner { .. })),
            "owner = is an owner constraint, not a token one: {:?}",
            vault.constraints
        );
        let token = ep.accounts.iter().find(|a| a.name == "token").unwrap();
        assert!(
            token.has(|c| matches!(c, Constraint::Token { key, .. } if key == "mint")),
            "{:?}",
            token.constraints
        );
    }

    #[test]
    fn first_ident_before_at_stops_at_the_try_operator() {
        use quote::quote;
        assert_eq!(
            first_ident_before_at(quote!(x @ Error::Bad)),
            Some("x".to_string())
        );
        assert_eq!(
            first_ident_before_at(quote!(foo :: bar @ Error::Bad)),
            Some("foo".to_string())
        );
        assert_eq!(first_ident_before_at(quote!(_x)), Some("_x".to_string()));
        assert_eq!(first_ident_before_at(quote!(@x)), None);
    }

    #[test]
    fn expr_last_ident_reads_a_path_only() {
        let e: syn::Expr = syn::parse_str("a::b").unwrap();
        assert_eq!(expr_last_ident(&e), Some("b".to_string()));
        let e: syn::Expr = syn::parse_str("1u64").unwrap();
        assert_eq!(expr_last_ident(&e), None);
    }

    #[test]
    fn classify_account_type_reads_the_anchor_wrappers() {
        let t = |s: &str| -> syn::Type { syn::parse_str(s).unwrap() };
        assert!(
            matches!(
                classify_account_type(&t("InterfaceAccount<'info, Pool>")).0,
                AccountKind::InterfaceAccount { .. }
            ),
            "a non-token InterfaceAccount is not a token account"
        );
        assert!(matches!(
            classify_account_type(&t("Interface<'info, Foo>")).0,
            AccountKind::Interface { .. }
        ));
        assert!(matches!(
            classify_account_type(&t("Interface<'info, TokenInterface>")).0,
            AccountKind::TokenAccount { ref ty, .. } if ty == "TokenInterface"
        ));
        let (kind, optional) = classify_account_type(&t("(Option<Account<'info, Vault>>)"));
        assert!(matches!(kind, AccountKind::Typed { ref ty } if ty == "Vault"));
        assert!(optional, "a parenthesised Option is still optional");
        assert!(classify_account_type(&t("Option<Account<'info, Vault>>")).1);
        let (kind, optional) = classify_account_type(&t("Option<Account<Vault>>"));
        assert!(matches!(kind, AccountKind::Typed { ref ty } if ty == "Vault"));
        assert!(optional, "a lifetime-less v2 Option is still optional");
        assert!(!classify_account_type(&t("Account<'info, Vault>")).1);
    }

    #[test]
    fn a_plain_struct_is_not_a_state_type() {
        let p = parse_src(
            r#"
pub struct Helper { pub x: u64 }
#[account]
pub struct Vault { pub total: u64 }
"#,
        );
        assert_eq!(
            p.state_types
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Vault"]
        );
    }

    #[test]
    fn parameters_before_the_context_are_kept_as_parameters() {
        let p = program_with(
            "    pub fn go(amount: u64, ctx: Context<Run>) -> Result<()> { Ok(()) }",
            "",
            RUN_ONE,
        );
        let ep = entry(&p, "go");
        assert_eq!(
            ep.params
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            vec!["amount", "ctx"],
            "only the first parameter can be the context"
        );
        assert_eq!(ep.accounts_type, None);
    }

    #[test]
    fn a_body_with_facts_is_not_reported_as_producing_none() {
        let p = parse_files(
            &[("programs/demo/src/lib.rs".to_string(), SRC.to_string())],
            None,
        );
        let i = entry(&p, "initialize");
        no_unknown_like(i, "produced no resolvable facts");
    }

    #[test]
    fn an_empty_body_is_reported_as_producing_no_facts() {
        let p = program_with(
            "    pub fn noop(ctx: Context<Run>) -> Result<()> { Ok(()) }",
            "",
            RUN_ONE,
        );
        let ep = entry(&p, "noop");
        assert!(
            ep.unknowns
                .iter()
                .any(|u| u.reason.contains("produced no resolvable facts")),
            "{:?}",
            ep.unknowns
        );
    }

    #[test]
    fn the_handler_name_is_the_module_qualified_callee() {
        let p = parse_files(
            &[(
                "programs/demo/src/lib.rs".to_string(),
                r#"
#[program]
pub mod demo {
    use super::*;
    pub fn run(ctx: Context<Run>) -> Result<()> {
        instructions::call::handler(ctx)
    }
    pub fn solo(ctx: Context<Run>) -> Result<()> {
        Ok(())
    }
}
mod instructions {
    pub mod call {
        use super::super::*;
        pub fn handler(_ctx: Context<Run>) -> Result<()> { Ok(()) }
    }
}
#[derive(Accounts)]
pub struct Run<'info> { pub vault: Account<'info, Vault> }
#[account]
pub struct Vault { pub total: u64 }
"#
                .to_string(),
            )],
            None,
        );
        assert_eq!(entry(&p, "run").handler, "instructions::call::handler");
        assert_eq!(
            entry(&p, "solo").handler,
            "demo::solo",
            "an instruction with no callee is its own handler"
        );
    }

    #[test]
    fn instructions_in_a_nested_module_are_qualified_by_the_module_path() {
        let p = parse_src(
            r#"
#[program]
pub mod outer {
    pub mod inner {
        pub fn go(ctx: Context<Run>) -> Result<()> { Ok(()) }
    }
}
#[derive(Accounts)]
pub struct Run<'info> { pub vault: Account<'info, Vault> }
#[account]
pub struct Vault { pub total: u64 }
"#,
        );
        assert_eq!(entry(&p, "go").handler, "outer::inner::go");
    }

    fn depth_chain(levels: usize) -> String {
        let mut s = String::from(
            r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Run>) -> Result<()> {
        step1(ctx)
    }
}
"#,
        );
        for i in 1..=levels {
            if i == levels {
                // A leaf with no call at all: `Ok(())` would count as one.
                s.push_str(&format!(
                    "pub fn step{i}(ctx: Context<Run>) {{ ctx.accounts.vault.total = 1; }}\n"
                ));
            } else {
                s.push_str(&format!(
                    "pub fn step{i}(ctx: Context<Run>) -> Result<()> {{ step{}(ctx) }}\n",
                    i + 1
                ));
            }
        }
        s.push_str(RUN_ONE);
        s
    }

    #[test]
    fn a_call_chain_of_exactly_the_depth_limit_is_expanded() {
        let p = parse_src(&depth_chain(MAX_DEPTH));
        let ep = entry(&p, "go");
        no_unknown_like(ep, "call depth limit");
        no_unknown_like(ep, "effect-affecting gap");
        assert!(
            ep.writes
                .iter()
                .any(|w| w.account == "vault" && w.field == "total"),
            "{:?}",
            ep.writes
        );
    }

    #[test]
    fn a_call_chain_past_the_depth_limit_is_reported() {
        let p = parse_src(&depth_chain(MAX_DEPTH + 1));
        let ep = entry(&p, "go");
        assert!(
            ep.unknowns
                .iter()
                .any(|u| u.reason.contains("call depth limit")),
            "{:?}",
            ep.unknowns
        );
        assert!(
            !ep.writes.iter().any(|w| w.field == "total"),
            "the past-the-limit frame must not be read: {:?}",
            ep.writes
        );
    }

    fn method_chain(levels: usize) -> String {
        let mut s = String::from(
            r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Run>) -> Result<()> {
        let vault = &mut ctx.accounts.vault;
        vault.m1()
    }
}
impl Vault {
"#,
        );
        for i in 1..=levels {
            if i == levels {
                s.push_str(&format!(
                    "    pub fn m{i}(&mut self) -> Result<()> {{ self.total = 1; Ok(()) }}\n"
                ));
            } else {
                s.push_str(&format!(
                    "    pub fn m{i}(&mut self) -> Result<()> {{ self.m{}() }}\n",
                    i + 1
                ));
            }
        }
        s.push_str("}\n");
        s.push_str(RUN_ONE);
        s
    }

    #[test]
    fn a_self_method_chain_past_the_depth_limit_is_reported() {
        let p = parse_src(&method_chain(MAX_DEPTH + 1));
        let ep = entry(&p, "go");
        assert!(
            ep.unknowns
                .iter()
                .any(|u| u.reason.contains("call depth limit")),
            "{:?}",
            ep.unknowns
        );
        assert!(!ep.writes.iter().any(|w| w.field == "total"));
    }

    #[test]
    fn the_accounts_associated_function_route_counts_towards_the_depth_limit() {
        let mut s = String::from(
            r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Run>) -> Result<()> {
        Run::setup(ctx)
    }
}
impl<'info> Run<'info> {
    pub fn setup(ctx: &Context<Self>) -> Result<()> { a1(ctx) }
}
"#,
        );
        for i in 1..=MAX_DEPTH {
            if i == MAX_DEPTH {
                s.push_str(&format!(
                    "pub fn a{i}(ctx: Context<Run>) -> Result<()> {{ ctx.accounts.vault.total = 1; Ok(()) }}\n"
                ));
            } else {
                s.push_str(&format!(
                    "pub fn a{i}(ctx: Context<Run>) -> Result<()> {{ a{}(ctx) }}\n",
                    i + 1
                ));
            }
        }
        s.push_str(RUN_ONE);
        let p = parse_src(&s);
        let ep = entry(&p, "go");
        no_unknown_like(ep, "ambiguous crate call");
        assert!(
            ep.unknowns
                .iter()
                .any(|u| u.reason.contains("call depth limit")),
            "the associated-function hop is a hop: {:?}",
            ep.unknowns
        );
        assert!(!ep.writes.iter().any(|w| w.field == "total"));
    }

    #[test]
    fn a_state_method_self_read_lands_on_the_account() {
        let p = program_with(
            "    pub fn go(ctx: Context<Run>) -> Result<()> {\n        let vault = &ctx.accounts.vault;\n        vault.check()\n    }",
            "impl Vault {\n    pub fn check(&self) -> Result<()> { let _a = self.authority; Ok(()) }\n}",
            RUN_ONE,
        );
        let ep = entry(&p, "go");
        assert!(
            ep.reads
                .iter()
                .any(|r| r.account == "vault" && r.field == "authority"),
            "reads={:?}",
            ep.reads
        );
        assert!(!ep.reads.iter().any(|r| r.account.is_empty()));
    }

    #[test]
    fn a_method_receiver_named_like_the_state_type_still_lands_on_the_one_account() {
        let p = program_with(
            "    pub fn go(ctx: Context<Run>) -> Result<()> {\n        ctx.accounts.vault_a.poke()\n    }",
            "impl Vault {\n    pub fn poke(&mut self) -> Result<()> { self.total = 1; Ok(()) }\n}",
            RUN_TWO,
        );
        let ep = entry(&p, "go");
        assert!(
            ep.writes
                .iter()
                .any(|w| w.account == "vault_a" && w.field == "total"),
            "with two accounts of the type the receiver is still exact: {:?}",
            ep.writes
        );
        assert!(!ep.writes.iter().any(|w| w.account == "<self>"));
    }

    #[test]
    fn a_self_method_call_keeps_the_callers_account() {
        let p = program_with(
            "    pub fn go(ctx: Context<Run>) -> Result<()> {\n        let vault = &mut ctx.accounts.vault_a;\n        vault.outer()\n    }",
            "impl Vault {\n    pub fn outer(&mut self) -> Result<()> { self.inner() }\n    pub fn inner(&mut self) -> Result<()> { self.total = 1; Ok(()) }\n}",
            RUN_TWO,
        );
        let ep = entry(&p, "go");
        assert!(
            ep.writes
                .iter()
                .any(|w| w.account == "vault_a" && w.field == "total"),
            "`self.inner()` writes the caller's account: {:?}",
            ep.writes
        );
        assert!(!ep.writes.iter().any(|w| w.account == "<self>"));
    }

    // R5 §3.2: the token-program target is recognised from any one of the three
    // module names, and only a signed call form sets `uses_signer_seeds`.
    // R5 mutant kills: the primary handler is the first non-instruction function
    // reached (not the last), and a call resolves only to the free function it
    // names, never to an unrelated one or to an instruction of the same name.
    #[test]
    fn the_primary_handler_is_the_first_helper_and_calls_resolve_by_name() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> { run(ctx) }
    pub fn other(ctx: Context<Go>) -> Result<()> { Ok(()) }
}
fn run(ctx: Context<Go>) -> Result<()> {
    first(&mut ctx.accounts.vault);
    Ok(())
}
fn first(v: &mut Account<Vault>) { v.total = 1; deeper(v); }
fn deeper(v: &mut Account<Vault>) { v.total = 2; }
fn unrelated(ctx: Context<Go>) { ctx.accounts.vault.fee = 9; }
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
}
#[account]
pub struct Vault { pub total: u64, pub fee: u64 }
"#;
        let p = parse_src(src);
        let ep = entry(&p, "go");
        assert!(ep.handler.ends_with("run"), "handler was {}", ep.handler);
        assert!(ep.body_resolved);
        let fields: Vec<&str> = ep.writes.iter().map(|w| w.field.as_str()).collect();
        assert!(fields.contains(&"total"), "{fields:?}");
        assert!(
            !fields.contains(&"fee"),
            "an unrelated helper leaked in: {fields:?}"
        );
    }

    #[test]
    fn a_qualified_call_picks_the_function_in_that_module() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> { a::settle(&mut ctx.accounts.vault); Ok(()) }
}
mod a { use super::*; pub fn settle(v: &mut Account<Vault>) { v.total = 1; } }
mod b { use super::*; pub fn settle(v: &mut Account<Vault>) { v.fee = 1; } }
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
}
#[account]
pub struct Vault { pub total: u64, pub fee: u64 }
"#;
        let p = parse_src(src);
        let ep = entry(&p, "go");
        let fields: Vec<&str> = ep.writes.iter().map(|w| w.field.as_str()).collect();
        assert!(fields.contains(&"total"), "{fields:?}");
        assert!(
            !fields.contains(&"fee"),
            "wrong module resolved: {fields:?}"
        );
    }

    #[test]
    fn explicit_account_paths_need_ctx_accounts_and_a_name() {
        let accounts: BTreeMap<String, AccountParam> = BTreeMap::new();
        let path = |src: &str| {
            let e: Expr = syn::parse_str(src).unwrap();
            explicit_account_path(&e, &accounts)
        };
        assert_eq!(path("ctx.accounts.vault.total").as_deref(), Some("vault"));
        assert_eq!(path("ctx.accounts.vault").as_deref(), Some("vault"));
        // Too short, wrong root, or wrong second segment: not an account path.
        assert_eq!(path("ctx.accounts"), None);
        assert_eq!(path("ctx.other.vault.total"), None);
        assert_eq!(path("foo.accounts.vault.total"), None);
        assert_eq!(path("a.b.c"), None);
        assert_eq!(path("x.accounts.y"), None);
    }

    #[test]
    fn access_control_resolves_only_ctx_accounts_receivers() {
        let src = |attr: &str| {
            format!(
                r#"use anchor_lang::prelude::*;
#[program]
pub mod demo {{
    use super::*;
    #[access_control({attr})]
    pub fn go(ctx: Context<Go>) -> Result<()> {{ Ok(()) }}
}}
#[derive(Accounts)]
pub struct Go<'info> {{
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}}
impl<'info> Go<'info> {{
    fn check(&self) -> Result<()> {{
        require_keys_eq!(self.vault.authority, self.authority.key());
        Ok(())
    }}
}}
#[account]
pub struct Vault {{ pub authority: Pubkey }}
"#
            )
        };
        let with = parse_src(&src("ctx.accounts.check()"));
        assert!(
            !entry(&with, "go").guards.is_empty(),
            "the access_control method on ctx.accounts is resolved"
        );
        for other in ["ctx.other.check()", "helper.check()", "ctx.check()"] {
            let p = parse_src(&src(other));
            assert!(
                entry(&p, "go").guards.is_empty(),
                "{other} is not the accounts struct: {:?}",
                entry(&p, "go").guards
            );
        }
    }

    #[test]
    fn cpi_arguments_come_from_the_struct_on_or_just_before_the_call() {
        use crate::ir::{SinkArg, SinkKind};
        let sink = |kind: SinkKind, line: u32| Sink {
            kind,
            target: "t".into(),
            authority_signer: None,
            uses_signer_seeds: false,
            span: Span::new("a.rs", line, line),
            args: Vec::new(),
        };
        let cs = |name: &str, line: u32, acct: &str| CpiStruct {
            name: name.into(),
            line,
            args: vec![SinkArg {
                role: "from".into(),
                account: acct.into(),
            }],
        };
        let acct = |s: &Sink| s.args.first().map(|a| a.account.clone());
        let structs = vec![
            cs("Transfer", 10, "early"),
            cs("Transfer", 20, "late"),
            cs("TransferChecked", 30, "checked"),
            cs("MintTo", 40, "mint"),
        ];
        // The nearest preceding struct, never a later one beyond the window.
        let mut v = vec![sink(SinkKind::TokenTransfer, 25)];
        attach_cpi_args(&mut v, &structs);
        assert_eq!(acct(&v[0]).as_deref(), Some("late"));
        // A struct within the next eight lines wins over an earlier one; its
        // own line and the eighth line after both count, the ninth does not.
        for (call, want) in [(20, "late"), (12, "late"), (11, "early")] {
            let mut v = vec![sink(SinkKind::SystemTransfer, call)];
            attach_cpi_args(&mut v, &structs);
            let expect = if call == 11 { "early" } else { want };
            assert_eq!(acct(&v[0]).as_deref(), Some(expect), "call at {call}");
        }
        let mut v = vec![sink(SinkKind::TokenTransfer, 21)];
        attach_cpi_args(&mut v, &structs);
        assert_eq!(acct(&v[0]).as_deref(), Some("late"), "preceding fallback");
        // A call after the last struct but before any: nothing to attach.
        let mut v = vec![sink(SinkKind::TokenTransfer, 5)];
        attach_cpi_args(&mut v, &structs[..1]);
        assert_eq!(
            acct(&v[0]).as_deref(),
            Some("early"),
            "struct within 8 lines after"
        );
        let mut v = vec![sink(SinkKind::TokenTransfer, 1)];
        attach_cpi_args(&mut v, &structs[..1]);
        assert_eq!(
            acct(&v[0]),
            None,
            "struct more than 8 lines after, none before"
        );
        // The checked form pairs with TransferChecked only; other kinds get nothing.
        let mut v = vec![
            sink(SinkKind::TokenTransferChecked, 31),
            sink(SinkKind::Invoke, 31),
        ];
        attach_cpi_args(&mut v, &structs);
        assert_eq!(acct(&v[0]).as_deref(), Some("checked"));
        assert_eq!(acct(&v[1]), None);
        // A plain transfer never takes a TransferChecked struct.
        let mut v = vec![sink(SinkKind::TokenTransfer, 31)];
        attach_cpi_args(&mut v, &structs[2..]);
        assert_eq!(acct(&v[0]), None);
        // Two transfers each take their own struct.
        let mut v = vec![
            sink(SinkKind::TokenTransfer, 11),
            sink(SinkKind::TokenTransfer, 21),
        ];
        attach_cpi_args(&mut v, &structs);
        assert_eq!(acct(&v[0]).as_deref(), Some("early"));
        assert_eq!(acct(&v[1]).as_deref(), Some("late"));
    }

    #[test]
    fn a_free_cpi_call_names_its_program_and_signer_seeds_from_the_path() {
        let p = program_with(
            r#"    pub fn go(ctx: Context<Run>, amount: u64) -> Result<()> {
        token_interface::transfer_checked(ctx.accounts.a_ctx(), amount, 6)?;
        token_2022::transfer(ctx.accounts.b_ctx(), amount)?;
        token::transfer(ctx.accounts.c_ctx(), amount)?;
        system_program::transfer(ctx.accounts.d_ctx(), amount)?;
        other::transfer(ctx.accounts.e_ctx(), amount)?;
        invoke_signed(&ix, &accounts, &[])?;
        invoke(&ix, &accounts)?;
        Ok(())
    }"#,
            "",
            r#"
#[derive(Accounts)]
pub struct Run<'info> {
    #[account(mut)]
    pub from: Account<'info, TokenAccount>,
}
"#,
        );
        let ep = entry(&p, "go");
        let by_line = |kind: SinkKind, target: &str| {
            ep.sinks
                .iter()
                .find(|s| s.kind == kind && s.target == target)
                .unwrap_or_else(|| panic!("no {kind:?} sink to {target}: {:?}", ep.sinks))
        };
        assert!(!by_line(SinkKind::TokenTransferChecked, "token-program").uses_signer_seeds);
        let t22 = ep
            .sinks
            .iter()
            .filter(|s| s.kind == SinkKind::TokenTransfer && s.target == "token-program")
            .count();
        assert_eq!(t22, 2, "token_2022 and token both name the token program");
        assert!(!by_line(SinkKind::SystemTransfer, "system-program").uses_signer_seeds);
        let other = ep
            .sinks
            .iter()
            .find(|s| s.kind == SinkKind::TokenTransfer && s.target != "token-program")
            .expect("other::transfer keeps its first argument as the target");
        assert!(!other.uses_signer_seeds);
        assert!(
            ep.sinks
                .iter()
                .any(|s| s.kind == SinkKind::InvokeSigned && s.uses_signer_seeds)
        );
        assert!(
            ep.sinks
                .iter()
                .any(|s| s.kind == SinkKind::Invoke && !s.uses_signer_seeds)
        );
    }

    #[test]
    fn method_sinks_use_the_account_name_and_the_right_seed_flag() {
        let p = program_with(
            r#"    pub fn go(ctx: Context<Run>, amount: u64) -> Result<()> {
        ctx.accounts.from.transfer(amount)?;
        token::transfer(ctx.accounts.transfer_ctx(), amount)?;
        spl_token::transfer(&amount, amount)?;
        invoke_signed(&ix, &accounts, &[])?;
        Ok(())
    }"#,
            "",
            r#"
#[derive(Accounts)]
pub struct Run<'info> {
    #[account(mut)]
    pub from: Account<'info, TokenAccount>,
}
"#,
        );
        let ep = entry(&p, "go");
        let transfer = ep
            .sinks
            .iter()
            .find(|s| s.kind == SinkKind::TokenTransfer && s.target == "from")
            .unwrap_or_else(|| panic!("no `from` transfer sink: {:?}", ep.sinks));
        assert!(
            !transfer.uses_signer_seeds,
            "a plain transfer does not sign with seeds"
        );
        assert!(
            ep.sinks
                .iter()
                .any(|s| s.kind == SinkKind::TokenTransfer && s.target == "token-program"),
            "`token::transfer` targets the token program: {:?}",
            ep.sinks
        );
        assert!(
            ep.sinks
                .iter()
                .any(|s| s.kind == SinkKind::TokenTransfer && s.target == "&amount"),
            "`spl_token::transfer` is not recognised as the token program: {:?}",
            ep.sinks
        );
        let signed = ep
            .sinks
            .iter()
            .find(|s| s.kind == SinkKind::InvokeSigned)
            .unwrap_or_else(|| panic!("no invoke_signed sink: {:?}", ep.sinks));
        assert!(signed.uses_signer_seeds);
    }

    #[test]
    fn if_conditions_become_owner_and_signer_guards() {
        let p = program_with(
            r#"    pub fn owner_check(ctx: Context<Run>) -> Result<()> {
        if ctx.accounts.vault.owner != program_id {
            return Err(ErrorCode::Bad.into());
        }
        Ok(())
    }
    pub fn signer_check(ctx: Context<Run>) -> Result<()> {
        if !ctx.accounts.authority.is_signer {
            return Err(ErrorCode::Bad.into());
        }
        Ok(())
    }"#,
            "",
            RUN_ONE,
        );
        assert!(
            entry(&p, "owner_check")
                .guards
                .iter()
                .any(|g| g.kind == GuardKind::OwnerEq),
            "{:?}",
            entry(&p, "owner_check").guards
        );
        assert!(
            entry(&p, "signer_check")
                .guards
                .iter()
                .any(|g| g.kind == GuardKind::Signer),
            "{:?}",
            entry(&p, "signer_check").guards
        );
    }

    #[test]
    fn a_rejecting_if_on_self_is_an_equality_guard() {
        let p = program_with(
            "    pub fn go(ctx: Context<Run>) -> Result<()> {\n        let vault = &ctx.accounts.vault;\n        vault.assert_admin(&ctx.accounts.authority)\n    }",
            r#"impl Vault {
    pub fn assert_admin(&self, admin: &Signer) -> Result<()> {
        if self.authority != admin.key() {
            return Err(ErrorCode::NotAdmin.into());
        }
        Ok(())
    }
}"#,
            RUN_ONE,
        );
        let ep = entry(&p, "go");
        assert!(
            ep.guards
                .iter()
                .any(|g| g.kind == GuardKind::KeyEq && g.detail.contains("self . authority ==")),
            "the rejecting branch rewrites `!=` to `==`: {:?}",
            ep.guards
        );
    }

    #[test]
    fn access_control_attributes_resolve_the_method_they_name() {
        let p = program_with(
            r#"    #[access_control(ctx.accounts.vault.refresh())]
    pub fn go(ctx: Context<Run>) -> Result<()> { Ok(()) }
    #[access_control(admin.check())]
    pub fn other(ctx: Context<Run>) -> Result<()> { Ok(()) }"#,
            "impl<'info> Run<'info> {\n    pub fn refresh(&mut self) -> Result<()> { self.vault.total = 1; Ok(()) }\n}",
            RUN_ONE,
        );
        let go = entry(&p, "go");
        assert!(
            go.writes
                .iter()
                .any(|w| w.account == "vault" && w.field == "total"),
            "the access_control method runs before the body: {:?}",
            go.writes
        );
        let other = entry(&p, "other");
        assert!(
            other
                .unknowns
                .iter()
                .any(|u| u.reason.contains("unresolved receiver")),
            "a receiver that is not `ctx.accounts` stays unresolved: {:?}",
            other.unknowns
        );
    }

    #[test]
    fn aliases_are_collected_through_every_statement_form() {
        let p = program_with(
            r#"    pub fn go(ctx: Context<Run>) -> Result<()> {
        { let a = &mut ctx.accounts.vault; a.f_a = 1; }
        if true { let b = &mut ctx.accounts.vault; b.f_b = 2; }
        match 1 { _ => { let c = &mut ctx.accounts.vault; c.f_c = 3; } }
        for _ in 0..1 { let d = &mut ctx.accounts.vault; d.f_d = 4; }
        while false { let e = &mut ctx.accounts.vault; e.f_e = 5; }
        unsafe { let f = &mut ctx.accounts.vault; f.f_f = 6; }
        fn inner(ctx: &Context<Run>) { let g = &mut ctx.accounts.vault; g.f_g = 7; }
        mod inner_mod { pub fn h(ctx: &Context<Run>) { let i = &mut ctx.accounts.vault; i.f_h = 8; } }
        let j: &mut Account<Vault> = &mut ctx.accounts.vault;
        j.f_i = 9;
        Ok(())
    }"#,
            "",
            RUN_ONE,
        );
        let ep = entry(&p, "go");
        for field in [
            "f_a", "f_b", "f_c", "f_d", "f_e", "f_f", "f_g", "f_h", "f_i",
        ] {
            assert!(
                ep.writes.iter().any(|w| w.field == field),
                "the alias in `{field}` was not resolved: {:?}",
                ep.writes
            );
        }
    }

    #[test]
    fn an_assigned_key_call_is_an_equality_guard() {
        let p = program_with(
            r#"    pub fn go(ctx: Context<Run>) -> Result<()> {
        let dest = &mut ctx.accounts.market;
        ctx.accounts.record.receiver = dest.key();
        Ok(())
    }"#,
            "",
            r#"
#[derive(Accounts)]
pub struct Run<'info> {
    #[account(mut)]
    pub market: Account<'info, Vault>,
    #[account(mut)]
    pub record: Account<'info, Vault>,
}
#[account]
pub struct Vault { pub receiver: Pubkey, pub total: u64 }
"#,
        );
        let ep = entry(&p, "go");
        assert!(
            ep.guards
                .iter()
                .any(|g| g.kind == GuardKind::AssignBinding && g.detail.contains("market.key()")),
            "guards={:?}",
            ep.guards
        );
    }

    const RESOLVE_SRC: &str = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Run>) -> Result<()> {
        instructions::skim::run(ctx)
    }
    pub fn gate(ctx: Context<Run>) -> Result<()> {
        bridge::gate::route(ctx)
    }
    pub fn admin(ctx: Context<Run>) -> Result<()> {
        admin::solo(ctx)
    }
    pub fn admin_pair(ctx: Context<Run>) -> Result<()> {
        admin::pair(ctx)
    }
    pub fn admin_util(ctx: Context<Run>) -> Result<()> {
        admin::utility(ctx)
    }
    pub fn pick(ctx: Context<Run>) -> Result<()> {
        instructions::skim::helper(ctx)
    }
}
mod other {
    use super::*;
    pub fn handler(ctx: Context<Run>) -> Result<()> {
        ctx.accounts.vault.total_other = 1;
        Ok(())
    }
    pub fn path(ctx: Context<Other>) -> Result<()> {
        ctx.accounts.other_vault.fee = 1;
        Ok(())
    }
    pub fn solo(ctx: Context<Other>) -> Result<()> {
        ctx.accounts.other_vault.fee = 2;
        Ok(())
    }
    pub fn pair(ctx: Context<Other>) -> Result<()> {
        ctx.accounts.other_vault.fee = 3;
        Ok(())
    }
    pub fn utility(_x: u64) -> Result<()> { Ok(()) }
    pub fn run(ctx: Context<Other>) -> Result<()> {
        ctx.accounts.other_vault.fee = 4;
        Ok(())
    }
}
mod instructions {
    pub mod skim {
        use super::super::*;
        pub fn run(ctx: Context<Run>) -> Result<()> { handler(ctx) }
        pub fn handler(ctx: Context<Run>) -> Result<()> {
            let v = &mut ctx.accounts.vault;
            v.total = 1;
            Ok(())
        }
        pub fn other(ctx: Context<Run>) -> Result<()> { Ok(()) }
        pub fn path(ctx: Context<Run>) -> Result<()> {
            ctx.accounts.vault.fee = 5;
            Ok(())
        }
        pub fn solo(ctx: Context<Run>) -> Result<()> {
            ctx.accounts.vault.total = 6;
            Ok(())
        }
        pub fn pair(ctx: Context<Run>) -> Result<()> {
            ctx.accounts.vault.total = 7;
            Ok(())
        }
        pub fn helper(ctx: Context<Other>) -> Result<()> {
            ctx.accounts.other_vault.fee = 8;
            Ok(())
        }
    }
}
mod bridge {
    pub mod gate {
        use super::super::super::*;
        pub fn route(_ctx: Context<Run>) -> Result<()> { path(_ctx) }
    }
}
#[derive(Accounts)]
pub struct Run<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
}
#[derive(Accounts)]
pub struct Other<'info> {
    #[account(mut)]
    pub other_vault: Account<'info, Vault>,
}
#[account]
pub struct Vault { pub total: u64, pub total_other: u64, pub fee: u64 }
"#;

    #[test]
    fn a_bare_call_prefers_the_callers_module_over_a_sibling() {
        let p = parse_src(RESOLVE_SRC);
        let go = entry(&p, "go");
        assert!(
            go.writes.iter().any(|w| w.field == "total"),
            "the `handler` in the caller's module wins: {:?}",
            go.writes
        );
        assert!(!go.writes.iter().any(|w| w.field == "total_other"));
    }

    #[test]
    fn a_crate_call_resolves_by_the_module_suffix_of_its_path() {
        let p = parse_src(RESOLVE_SRC);
        let pick = entry(&p, "pick");
        no_unknown_like(pick, "ambiguous crate call");
        assert!(
            pick.writes.iter().any(|w| w.field == "fee"),
            "a three-segment path resolves by its module suffix: {:?}",
            pick.writes
        );
    }

    #[test]
    fn a_single_crate_function_of_that_name_resolves_even_without_a_module() {
        let p = parse_src(RESOLVE_SRC);
        let admin = entry(&p, "admin");
        no_unknown_like(admin, "ambiguous crate call");
        assert!(admin.body_resolved, "{:?}", admin.unknowns);
        let util = entry(&p, "admin_util");
        no_unknown_like(util, "ambiguous crate call");
    }

    #[test]
    fn two_same_named_functions_disambiguate_on_the_context_type() {
        let p = parse_src(RESOLVE_SRC);
        let pair = entry(&p, "admin_pair");
        no_unknown_like(pair, "ambiguous crate call");
        assert!(
            pair.writes.iter().any(|w| w.field == "total"),
            "the Context<Run> candidate wins: {:?}",
            pair.writes
        );
        assert!(!pair.writes.iter().any(|w| w.field == "fee"));
    }

    #[test]
    fn a_bare_handler_call_is_disambiguated_by_the_context_type() {
        let p = parse_src(RESOLVE_SRC);
        let gate = entry(&p, "gate");
        assert!(
            gate.writes
                .iter()
                .any(|w| w.account == "vault" && w.field == "fee"),
            "`path` on Context<Run> wins over Context<Other>: {:?}",
            gate.writes
        );
        assert!(!gate.writes.iter().any(|w| w.account == "other_vault"));
    }

    #[test]
    fn two_methods_with_one_name_stay_ambiguous() {
        let p = program_with(
            "    pub fn go(ctx: Context<Run>) -> Result<()> {\n        ctx.accounts.vault.update()\n    }",
            "impl Vault {\n    pub fn update(&mut self) -> Result<()> { self.total = 1; Ok(()) }\n}\nimpl Vault2 {\n    pub fn update(&mut self) -> Result<()> { self.total = 2; Ok(()) }\n}",
            r#"
#[derive(Accounts)]
pub struct Run<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
}
#[account]
pub struct Vault { pub total: u64 }
#[account]
pub struct Vault2 { pub total: u64 }
"#,
        );
        let ep = entry(&p, "go");
        assert!(
            ep.writes.iter().any(|w| w.field == "total"),
            "the method is on the account's own type: {:?}",
            ep.writes
        );
    }

    #[test]
    fn an_unresolved_receiver_names_the_crate_method_it_shadows() {
        let p = program_with(
            r#"    pub fn go(ctx: Context<Run>) -> Result<()> {
        let scratch = 1u64;
        scratch.frobnicate();
        scratch.zzz();
        Ok(())
    }"#,
            "impl Vault {\n    pub fn frobnicate(&mut self) -> Result<()> { self.total = 1; Ok(()) }\n}",
            RUN_ONE,
        );
        let ep = entry(&p, "go");
        assert!(
            ep.unknowns
                .iter()
                .any(|u| u.reason.contains("a crate method of that name exists")),
            "{:?}",
            ep.unknowns
        );
        assert!(
            ep.unknowns
                .iter()
                .any(|u| u.reason.contains("external method `zzz`")),
            "{:?}",
            ep.unknowns
        );
    }

    #[test]
    fn a_parameter_typed_as_a_wrapped_state_type_resolves_its_method() {
        let p = program_with(
            "    pub fn go(ctx: Context<Run>, pool: &mut RefMut<PoolState>) -> Result<()> {\n        pool.update_fee(1);\n        Ok(())\n    }",
            "impl PoolState {\n    pub fn update_fee(&mut self, fee: u64) -> Result<()> { self.fee = fee; Ok(()) }\n}",
            r#"
#[derive(Accounts)]
pub struct Run<'info> {
    #[account(mut)]
    pub pool: Account<'info, PoolState>,
}
#[account]
pub struct PoolState { pub fee: u64 }
"#,
        );
        let ep = entry(&p, "go");
        assert!(
            ep.writes
                .iter()
                .any(|w| w.account == "pool" && w.field == "fee"),
            "a named non-ctx parameter keeps its type: {:?}",
            ep.writes
        );
        assert!(!ep.writes.iter().any(|w| w.account == "<self>"));
    }

    #[test]
    fn a_typed_local_on_the_one_state_account_is_that_account() {
        let p = program_with(
            r#"    pub fn go(ctx: Context<Run>) -> Result<()> {
        let data = ctx.accounts.pool_a.data.borrow();
        let state: &mut RefMut<PoolState> = &mut PoolState::load_mut(&data)?;
        state.update_fee(1);
        Ok(())
    }"#,
            "impl PoolState {\n    pub fn update_fee(&mut self, fee: u64) -> Result<()> { self.fee = fee; Ok(()) }\n}",
            r#"
#[derive(Accounts)]
pub struct Run<'info> {
    #[account(mut)]
    pub pool_a: Account<'info, PoolState>,
}
#[account]
pub struct PoolState { pub fee: u64 }
"#,
        );
        let ep = entry(&p, "go");
        assert!(
            ep.writes
                .iter()
                .any(|w| w.account == "pool_a" && w.field == "fee"),
            "{:?}",
            ep.writes
        );
    }

    #[test]
    fn a_typed_local_with_two_candidates_stays_conservative() {
        let p = program_with(
            r#"    pub fn go(ctx: Context<Run>) -> Result<()> {
        let data = ctx.accounts.pool_a.data.borrow();
        let state: &mut RefMut<PoolState> = &mut PoolState::load_mut(&data)?;
        state.update_fee(1);
        Ok(())
    }"#,
            "impl PoolState {\n    pub fn update_fee(&mut self, fee: u64) -> Result<()> { self.fee = fee; Ok(()) }\n}",
            r#"
#[derive(Accounts)]
pub struct Run<'info> {
    #[account(mut)]
    pub pool_a: Account<'info, PoolState>,
    #[account(mut)]
    pub pool_b: Account<'info, PoolState>,
}
#[account]
pub struct PoolState { pub fee: u64 }
"#,
        );
        let ep = entry(&p, "go");
        assert!(
            ep.writes.iter().any(|w| w.account == "<self>"),
            "no unique candidate means the write is not attributed: {:?}",
            ep.writes
        );
        assert!(
            !ep.writes
                .iter()
                .any(|w| w.account == "pool_a" || w.account == "pool_b"),
            "{:?}",
            ep.writes
        );
    }

    #[test]
    fn a_trailing_self_method_on_a_non_self_receiver_is_reported() {
        let p = program_with(
            "    pub fn go(ctx: Context<Run>) -> Result<()> {\n        let vault = &ctx.accounts.vault;\n        vault.recompute()\n    }",
            r#"impl Vault {
    pub fn recompute(&self) -> Result<()> {
        let total_copy = self.total;
        total_copy.frobnicate();
        Ok(())
    }
    pub fn frobnicate(&mut self) -> Result<()> { self.total = 0; Ok(()) }
}"#,
            RUN_ONE,
        );
        let ep = entry(&p, "go");
        assert!(
            ep.unknowns
                .iter()
                .any(|u| u.reason.contains("unresolved receiver")),
            "a local receiver is not `self`: {:?}",
            ep.unknowns
        );
    }

    #[test]
    fn composite_accounts_stop_at_the_composite_depth_limit() {
        let p = program_with(
            "    pub fn go(ctx: Context<L0>) -> Result<()> { Ok(()) }",
            "",
            r#"
#[derive(Accounts)]
pub struct L0<'info> {
    #[account(mut)]
    pub leaf0: Account<'info, Vault>,
    pub l1: L1<'info>,
}
#[derive(Accounts)]
pub struct L1<'info> {
    #[account(mut)]
    pub leaf1: Account<'info, Vault>,
    pub l2: L2<'info>,
}
#[derive(Accounts)]
pub struct L2<'info> {
    #[account(mut)]
    pub leaf2: Account<'info, Vault>,
    pub l3: L3<'info>,
}
#[derive(Accounts)]
pub struct L3<'info> {
    #[account(mut)]
    pub leaf3: Account<'info, Vault>,
    pub l4: L4<'info>,
}
#[derive(Accounts)]
pub struct L4<'info> {
    #[account(mut)]
    pub leaf4: Account<'info, Vault>,
    pub l5: L5<'info>,
}
#[derive(Accounts)]
pub struct L5<'info> {
    #[account(mut)]
    pub leaf5: Account<'info, Vault>,
}
#[account]
pub struct Vault { pub total: u64 }
"#,
        );
        let ep = entry(&p, "go");
        let names: Vec<&str> = ep.accounts.iter().map(|a| a.name.as_str()).collect();
        assert!(names.contains(&"leaf0"), "{names:?}");
        assert!(names.contains(&"l1.leaf1"), "{names:?}");
        assert!(names.contains(&"l1.l2.l3.leaf3"), "{names:?}");
        assert!(
            names.contains(&"l1.l2.l3.l4.leaf4"),
            "depth 4 is still flattened: {names:?}"
        );
        assert!(
            !names.iter().any(|n| n.ends_with("leaf5")),
            "depth 5 is past the limit: {names:?}"
        );
    }

    #[test]
    fn a_called_function_keeps_its_account_argument_mapping() {
        let p = program_with(
            "    pub fn go(ctx: Context<Run>) -> Result<()> {\n        helper(&mut ctx.accounts.vault)\n    }",
            "pub fn helper(vault: &mut Account<Vault>) -> Result<()> { vault.total = 1; Ok(()) }",
            RUN_ONE,
        );
        let ep = entry(&p, "go");
        assert!(
            ep.writes
                .iter()
                .any(|w| w.account == "vault" && w.field == "total"),
            "the account argument is the callee's parameter: {:?}",
            ep.writes
        );
    }

    #[test]
    fn remaining_accounts_and_casts_are_recorded() {
        let p = program_with(
            r#"    pub fn go(ctx: Context<Run>, amount: u64) -> Result<()> {
        let scaled = amount as f64;
        for _a in ctx.remaining_accounts.iter() {}
        let _ = scaled;
        Ok(())
    }"#,
            "",
            RUN_ONE,
        );
        let ep = entry(&p, "go");
        assert!(ep.uses_remaining_accounts);
        assert!(
            ep.arith.iter().any(|a| a.kind == ArithKind::Cast),
            "{:?}",
            ep.arith
        );
    }

    #[test]
    fn span_lines_are_the_real_source_lines() {
        let p = parse_src(
            "#[program]\npub mod demo {\n    pub fn go(ctx: Context<Run>) -> Result<()> { Ok(()) }\n}\n#[derive(Accounts)]\npub struct Run<'info> { pub vault: Account<'info, Vault> }\n#[account]\npub struct Vault { pub total: u64 }\n",
        );
        let ep = entry(&p, "go");
        assert_eq!(ep.span.start, 3);
        assert_eq!(ep.span.end, 3);
    }

    #[test]
    fn a_self_method_inside_an_accounts_impl_is_reported() {
        let p = program_with(
            "    pub fn go(ctx: Context<Run>) -> Result<()> {\n        ctx.accounts.process(1)\n    }",
            "impl<'info> Run<'info> {\n    pub fn process(&mut self, amount: u64) -> Result<()> { self.vault.total = amount; Ok(()) }\n}",
            RUN_ONE,
        );
        let ep = entry(&p, "go");
        assert!(
            ep.writes
                .iter()
                .any(|w| w.account == "vault" && w.field == "total"),
            "{:?}",
            ep.writes
        );
    }

    // ------------------------------------------------------------------
    // R3 B6: the last four survivors of `46886848519` (shard 1, this file)
    // ------------------------------------------------------------------

    #[test]
    fn a_plain_field_copy_between_accounts_is_not_a_key_binding() {
        // `record.total = vault.total` copies a number; it does not bind
        // `record.total` to the vault's key. Only a `.key()` call (or a bare
        // account) on the right is a binding, and a longer field chain whose
        // base happens to be an account is not one either.
        const ACCOUNTS: &str = r#"
#[derive(Accounts)]
pub struct Run<'info> {
    #[account(mut)]
    pub record: Account<'info, Record>,
    pub vault: Account<'info, Vault>,
}
#[account]
pub struct Record { pub total: u64, pub keeper: Pubkey }
#[account]
pub struct Vault { pub total: u64 }
"#;
        let p = program_with(
            "    pub fn go(ctx: Context<Run>) -> Result<()> {\n        let vault = &ctx.accounts.vault;\n        ctx.accounts.record.total = vault.total;\n        Ok(())\n    }",
            "",
            ACCOUNTS,
        );
        let ep = entry(&p, "go");
        assert!(
            !ep.guards.iter().any(|g| g.kind == GuardKind::AssignBinding),
            "a field copy is not a key binding: {:?}",
            ep.guards
        );
        // The binding form is recognised from the same assignment position, so
        // the assertion above is not vacuous.
        let p = program_with(
            "    pub fn go(ctx: Context<Run>) -> Result<()> {\n        ctx.accounts.record.keeper = ctx.accounts.vault.key();\n        Ok(())\n    }",
            "",
            ACCOUNTS,
        );
        let ep = entry(&p, "go");
        assert!(
            ep.guards.iter().any(|g| g.kind == GuardKind::AssignBinding),
            "a `.key()` assignment is a key binding: {:?}",
            ep.guards
        );
    }

    #[test]
    fn a_method_on_ctx_accounts_keeps_its_context_when_a_state_type_shares_its_name() {
        // This frontend keys Accounts structs and state types by bare name, so a
        // program with `state::Config` and a `#[derive(Accounts)] Config` has two
        // types called `Config`. `ctx.accounts.run()` still runs on the Accounts
        // struct: its `self.config.total` write lands on the `config` account and
        // is not re-attributed to whatever single account is of the unrelated
        // `Config` state type.
        let p = parse_src(
            r#"
use anchor_lang::prelude::*;
pub mod state {
    #[account]
    pub struct Config { pub total: u64 }
}
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Config>) -> Result<()> {
        ctx.accounts.run()
    }
}
#[derive(Accounts)]
pub struct Config<'info> {
    #[account(mut)]
    pub config: Account<'info, state::Config>,
}
impl<'info> Config<'info> {
    pub fn run(&mut self) -> Result<()> {
        self.config.total = 1;
        Ok(())
    }
}
"#,
        );
        let ep = entry(&p, "go");
        assert!(
            ep.writes
                .iter()
                .any(|w| w.account == "config" && w.field == "total"),
            "writes={:?} unknowns={:?}",
            ep.writes,
            ep.unknowns
        );
    }

    #[test]
    fn a_macro_name_is_never_glued_to_its_bang_in_token_text() {
        // `TokenStream::to_string()` inserts a space before every token except
        // one that follows a *joint* punctuation, so the `!` of a macro never
        // touches its name. `visit_expr_if` matches on that text, which is why
        // its `contains("err!")` / `contains("error!")` / `contains("bail!")`
        // disjuncts cannot be selected by a macro invocation (the `Err` token of
        // the error type is what makes a rejecting branch match). This test is
        // the measurement behind the two equivalent mutants recorded in
        // `docs/mutants.md`; if a dependency ever changes the rendering, this
        // fails and those exclusions must be re-derived.
        let block: syn::Block =
            syn::parse_str("{ bail!(ErrorCode::Bad); error!(\"boom\"); }").unwrap();
        let text = block.to_token_stream().to_string();
        assert!(text.contains("bail !"), "{text}");
        assert!(text.contains("error !"), "{text}");
        for glued in ["bail!", "error!", "err!"] {
            assert!(!text.contains(glued), "{glued:?} is reachable in {text:?}");
        }
    }

    fn written_fields(p: &Program, n: &str) -> Vec<(String, String)> {
        let mut w: Vec<(String, String)> = entry(p, n)
            .writes
            .iter()
            .map(|w| (w.account.clone(), w.field.clone()))
            .collect();
        w.sort();
        w.dedup();
        w
    }

    const IMPORT_SRC: &str = r#"
use anchor_lang::prelude::*;
pub fn mark(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.total = 1; Ok(()) }
pub fn deep_mark(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.total = 2; Ok(()) }
pub mod other {
    use super::*;
    pub fn mark(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.other = 3; Ok(()) }
    pub fn deep_mark(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.other = 4; Ok(()) }
    pub fn renamed(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.other = 5; Ok(()) }
    pub fn grouped(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.other = 6; Ok(()) }
}
#[program]
pub mod demo {
    use super::*;
    use crate::helpers::crate_mark;
    use super::mark;
    use crate::helpers::*;
    use crate::helpers::grouped;
    use crate::helpers::renamed as alias_mark;
    pub fn by_crate(ctx: Context<Run>) -> Result<()> { crate_mark(ctx) }
    pub fn by_super(ctx: Context<Run>) -> Result<()> { mark(ctx) }
    pub fn by_glob(ctx: Context<Run>) -> Result<()> { globbed(ctx) }
    pub fn by_group(ctx: Context<Run>) -> Result<()> { grouped(ctx) }
    pub fn by_rename(ctx: Context<Run>) -> Result<()> { alias_mark(ctx) }
    pub fn by_path(ctx: Context<Run>) -> Result<()> { helpers::path_mark(ctx) }
    pub fn by_inner(ctx: Context<Run>) -> Result<()> { inner::call(ctx) }
    pub mod inner {
        use super::*;
        use super::super::deep_mark;
        pub fn call(ctx: Context<Run>) -> Result<()> { deep_mark(ctx) }
    }
}
pub mod helpers {
    use super::*;
    pub fn crate_mark(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.fee = 7; Ok(()) }
    pub fn globbed(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.fee = 8; Ok(()) }
    pub fn renamed(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.fee = 9; Ok(()) }
    pub fn grouped(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.fee = 10; Ok(()) }
    pub fn path_mark(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.fee = 11; Ok(()) }
}
#[derive(Accounts)]
pub struct Run<'info> { #[account(mut)] pub vault: Account<'info, Vault> }
#[account]
pub struct Vault { pub total: u64, pub other: u64, pub fee: u64 }
"#;

    #[test]
    fn calls_through_use_imports_reach_the_imported_helper() {
        let p = parse_src(IMPORT_SRC);
        let fee = |p: &Program, n: &str| {
            let w = written_fields(p, n);
            assert_eq!(
                w,
                vec![("vault".to_string(), "fee".to_string())],
                "{n}: {:?}",
                entry(p, n).unknowns
            );
        };
        fee(&p, "by_crate");
        fee(&p, "by_glob");
        fee(&p, "by_group");
        fee(&p, "by_path");
        assert_eq!(
            written_fields(&p, "by_super"),
            vec![("vault".to_string(), "total".to_string())],
            "{:?}",
            entry(&p, "by_super").unknowns
        );
        assert_eq!(
            written_fields(&p, "by_inner"),
            vec![("vault".to_string(), "total".to_string())],
            "{:?}",
            entry(&p, "by_inner").unknowns
        );
    }

    #[test]
    fn a_renamed_import_is_callable_under_its_alias() {
        let p = parse_src(
            r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    use crate::helpers::renamed as alias_mark;
    pub fn by_rename(ctx: Context<Run>) -> Result<()> { alias_mark(ctx) }
}
pub mod helpers {
    use super::*;
    pub fn renamed(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.fee = 7; Ok(()) }
}
pub mod other {
    use super::*;
    pub fn alias_mark(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.other = 4; Ok(()) }
}
#[derive(Accounts)]
pub struct Run<'info> { #[account(mut)] pub vault: Account<'info, Vault> }
#[account]
pub struct Vault { pub fee: u64, pub other: u64 }
"#,
        );
        assert_eq!(
            written_fields(&p, "by_rename"),
            vec![("vault".to_string(), "other".to_string())],
            "{:?}",
            entry(&p, "by_rename").unknowns
        );
    }

    #[test]
    fn a_method_on_a_composite_accounts_field_is_expanded_on_that_field() {
        let p = parse_src(
            r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Outer>) -> Result<()> {
        ctx.accounts.inner.bump()?;
        ctx.accounts.second.bump()
    }
    pub fn plain(ctx: Context<Outer>) -> Result<()> {
        ctx.accounts.vault.bump()
    }
}
#[derive(Accounts)]
pub struct Outer<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub inner: Inner<'info>,
    pub second: Second<'info>,
}
#[derive(Accounts)]
pub struct Inner<'info> {
    #[account(mut)]
    pub ledger: Account<'info, Vault>,
}
#[derive(Accounts)]
pub struct Second<'info> {
    #[account(mut)]
    pub book: Account<'info, Vault>,
}
impl<'info> Inner<'info> {
    pub fn bump(&mut self) -> Result<()> {
        self.ledger.total = 5;
        Ok(())
    }
}
impl<'info> Second<'info> {
    pub fn bump(&mut self) -> Result<()> {
        self.book.other = 6;
        Ok(())
    }
}
impl Vault {
    pub fn bump(&mut self) -> Result<()> {
        self.other = 9;
        Ok(())
    }
}
#[account]
pub struct Vault { pub total: u64, pub other: u64 }
"#,
        );
        assert_eq!(
            written_fields(&p, "go"),
            vec![
                ("inner.ledger".to_string(), "total".to_string()),
                ("second.book".to_string(), "other".to_string())
            ],
            "{:?}",
            entry(&p, "go").unknowns
        );
        assert_eq!(
            written_fields(&p, "plain"),
            vec![("vault".to_string(), "other".to_string())]
        );
    }

    #[test]
    fn lamport_borrows_record_one_write_per_account_and_line() {
        let p = parse_src(
            r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Run>) -> Result<()> {
        **ctx.accounts.vault.to_account_info().lamports.borrow_mut() -= 1;
        **ctx.accounts.vault.to_account_info().lamports.borrow_mut() -= 2;
        **ctx.accounts.other.to_account_info().lamports.borrow_mut() -= 3;
        let mut d = ctx.accounts.other.to_account_info().data.borrow_mut();
        d[0] = 1;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Run<'info> {
    #[account(mut)] pub vault: Account<'info, Vault>,
    #[account(mut)] pub other: Account<'info, Vault>,
}
#[account]
pub struct Vault { pub total: u64 }
"#,
        );
        let ep = entry(&p, "go");
        let mut w: Vec<(String, String, u32)> = ep
            .writes
            .iter()
            .map(|w| (w.account.clone(), w.field.clone(), w.span.start))
            .collect();
        w.sort();
        assert_eq!(
            w,
            vec![
                ("other".to_string(), "lamports".to_string(), 9),
                ("vault".to_string(), "lamports".to_string(), 7),
            ],
            "{w:?}"
        );
    }

    #[test]
    fn key_inequality_macros_are_told_apart_from_equalities_and_bare_signer_reads() {
        let p = parse_src(
            r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Run>) -> Result<()> {
        require!(ctx.accounts.vault.key() != ctx.accounts.other.key(), E::Bad);
        require!(ctx.accounts.vault.key() == ctx.accounts.other.key(), E::Bad);
        require!(ctx.accounts.vault.key() != ctx.accounts.other.key() && ctx.accounts.vault.key() == ctx.accounts.other.key(), E::Bad);
        require!(ctx.accounts.authority.is_signer, E::Bad);
        require!(!ctx.accounts.authority.is_signer, E::Bad);
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Run<'info> {
    pub vault: Account<'info, Vault>,
    pub other: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub total: u64 }
"#,
        );
        let ep = entry(&p, "go");
        let kinds: Vec<(GuardKind, u32)> =
            ep.guards.iter().map(|g| (g.kind, g.span.start)).collect();
        assert_eq!(
            kinds,
            vec![
                (GuardKind::KeyNeq, 7),
                (GuardKind::KeyEq, 8),
                (GuardKind::KeyEq, 9),
                (GuardKind::Signer, 10),
            ],
            "{kinds:?}"
        );
    }

    #[test]
    fn assigning_a_bare_account_name_binds_it_but_a_multi_segment_path_does_not() {
        let p = parse_src(
            r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Run>) -> Result<()> {
        ctx.accounts.vault.authority = ctx.accounts.other.key();
        ctx.accounts.vault.owner = other;
        ctx.accounts.vault.admin = crate::other;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Run<'info> {
    #[account(mut)] pub vault: Account<'info, Vault>,
    pub other: Account<'info, Vault>,
}
#[account]
pub struct Vault { pub authority: Pubkey, pub owner: Pubkey, pub admin: Pubkey }
"#,
        );
        let ep = entry(&p, "go");
        let mut g: Vec<String> = ep
            .guards
            .iter()
            .filter(|g| g.kind == GuardKind::AssignBinding)
            .map(|g| g.detail.clone())
            .collect();
        g.sort();
        assert_eq!(
            g,
            vec![
                "vault.authority , other.key()".to_string(),
                "vault.owner , other.key()".to_string()
            ]
        );
    }

    #[test]
    fn a_type_alias_carries_the_optionality_of_the_type_it_names() {
        let p = parse_src(
            r#"
use anchor_lang::prelude::*;
pub type MySigner<'info> = Signer<'info>;
pub type MaybeVault<'info> = Option<Account<'info, Vault>>;
pub type PlainVault<'info> = Account<'info, Vault>;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Run>) -> Result<()> { Ok(()) }
}
#[derive(Accounts)]
pub struct Run<'info> {
    pub authority: MySigner<'info>,
    pub maybe: MaybeVault<'info>,
    pub aliased: PlainVault<'info>,
    pub plain: Option<Account<'info, Vault>>,
}
#[account]
pub struct Vault { pub total: u64 }
"#,
        );
        let ep = entry(&p, "go");
        let got: Vec<(&str, bool, bool)> = ep
            .accounts
            .iter()
            .map(|a| {
                (
                    a.name.as_str(),
                    matches!(a.kind, AccountKind::Signer),
                    a.optional,
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                ("authority", true, false),
                ("maybe", false, true),
                ("aliased", false, false),
                ("plain", false, true),
            ]
        );
    }

    #[test]
    fn use_paths_resolve_from_crate_self_and_super() {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let from = v(&["demo", "kid"]);
        assert_eq!(
            resolve_use_target(&from, &v(&["self", "helpers"])),
            Some(v(&["demo", "kid", "helpers"]))
        );
        assert_eq!(
            resolve_use_target(&from, &v(&["self"])),
            Some(v(&["demo", "kid"]))
        );
        assert_eq!(
            resolve_use_target(&from, &v(&["crate", "helpers"])),
            Some(v(&["helpers"]))
        );
        assert_eq!(
            resolve_use_target(&from, &v(&["super", "helpers"])),
            Some(v(&["demo", "helpers"]))
        );
        assert_eq!(
            resolve_use_target(&from, &v(&["super", "super"])),
            Some(Vec::new())
        );
        assert_eq!(
            resolve_use_target(&from, &v(&["super", "super", "super"])),
            None
        );
        assert_eq!(
            resolve_use_target(&from, &v(&["helpers"])),
            Some(v(&["demo", "kid", "helpers"]))
        );
    }

    #[test]
    fn a_data_borrow_mut_is_not_a_lamport_borrow() {
        let p = parse_src(
            r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Run>) -> Result<()> {
        **ctx.accounts.vault.to_account_info().lamports.borrow_mut() -= 1;
        let mut d = ctx.accounts.other.to_account_info().data.borrow_mut();
        d[0] = 1;
        let mut e = ctx.accounts.third.to_account_info().try_borrow_mut_data()?;
        e[0] = 2;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Run<'info> {
    #[account(mut)] pub vault: Account<'info, Vault>,
    #[account(mut)] pub other: Account<'info, Vault>,
    #[account(mut)] pub third: Account<'info, Vault>,
}
#[account]
pub struct Vault { pub total: u64 }
"#,
        );
        let ep = entry(&p, "go");
        let mut w: Vec<(String, String)> = ep
            .writes
            .iter()
            .filter(|w| w.field == "lamports")
            .map(|w| (w.account.clone(), w.field.clone()))
            .collect();
        w.sort();
        assert_eq!(
            w,
            vec![("vault".to_string(), "lamports".to_string())],
            "{:?}",
            ep.writes
        );
        let sinks = ep
            .sinks
            .iter()
            .filter(|s| matches!(&s.kind, SinkKind::Other { name } if name == "lamport-mutation"))
            .count();
        assert_eq!(sinks, 1, "{:?}", ep.sinks);
    }

    fn fields_written(p: &Program, n: &str) -> Vec<(String, String)> {
        let mut w: Vec<(String, String)> = entry(p, n)
            .writes
            .iter()
            .map(|w| (w.account.clone(), w.field.clone()))
            .collect();
        w.sort();
        w.dedup();
        w
    }

    fn fee_only() -> Vec<(String, String)> {
        vec![("vault".to_string(), "fee".to_string())]
    }

    #[test]
    fn module_aliases_and_module_paths_reach_the_named_module() {
        let p = parse_src(
            r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    use crate::helpers as ops;
    use crate::other::deep as d;
    pub fn by_alias(ctx: Context<Run>) -> Result<()> { ops::mark(ctx) }
    pub fn by_alias2(ctx: Context<Run>) -> Result<()> { d::mark(ctx) }
    pub fn by_crate_mod(ctx: Context<Run>) -> Result<()> { crate::helpers::mark(ctx) }
}
pub mod helpers {
    use super::*;
    pub fn mark(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.fee = 1; Ok(()) }
}
pub mod other {
    use super::*;
    pub mod deep {
        use super::*;
        pub fn mark(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.fee = 2; Ok(()) }
    }
    pub fn mark(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.other = 3; Ok(()) }
}
#[derive(Accounts)]
pub struct Run<'info> { #[account(mut)] pub vault: Account<'info, Vault> }
#[account]
pub struct Vault { pub fee: u64, pub other: u64 }
"#,
        );
        for n in ["by_alias", "by_alias2", "by_crate_mod"] {
            assert_eq!(
                fields_written(&p, n),
                fee_only(),
                "{n}: {:?}",
                entry(&p, n).unknowns
            );
        }
    }

    #[test]
    fn a_name_imported_from_two_globs_is_disambiguated_by_the_context_type() {
        let p = parse_src(
            r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    use crate::a::*;
    use crate::b::*;
    pub fn go(ctx: Context<Run>) -> Result<()> { mark(ctx) }
    pub fn two(ctx: Context<Other>) -> Result<()> { mark(ctx) }
}
pub mod a {
    use super::*;
    pub fn mark(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.fee = 1; Ok(()) }
}
pub mod b {
    use super::*;
    pub fn mark(ctx: Context<Other>) -> Result<()> { ctx.accounts.other.total = 2; Ok(()) }
}
#[derive(Accounts)]
pub struct Run<'info> { #[account(mut)] pub vault: Account<'info, Vault> }
#[derive(Accounts)]
pub struct Other<'info> { #[account(mut)] pub other: Account<'info, Vault> }
#[account]
pub struct Vault { pub fee: u64, pub total: u64 }
"#,
        );
        assert_eq!(
            fields_written(&p, "go"),
            fee_only(),
            "{:?}",
            entry(&p, "go").unknowns
        );
        assert_eq!(
            fields_written(&p, "two"),
            vec![("other".to_string(), "total".to_string())],
            "{:?}",
            entry(&p, "two").unknowns
        );
    }

    #[test]
    fn an_instruction_called_by_name_resolves_only_through_its_own_module_path() {
        let p = parse_src(
            r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Run>) -> Result<()> { only_ix(ctx) }
    pub fn qualified(ctx: Context<Run>) -> Result<()> { second::only_ix(ctx) }
    pub fn wrong(ctx: Context<Run>) -> Result<()> { third::only_ix(ctx) }
}
#[program]
pub mod second {
    use super::*;
    pub fn only_ix(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.total = 4; Ok(()) }
}
#[derive(Accounts)]
pub struct Run<'info> { #[account(mut)] pub vault: Account<'info, Vault> }
#[account]
pub struct Vault { pub fee: u64, pub total: u64 }
"#,
        );
        let total = vec![("vault".to_string(), "total".to_string())];
        assert_eq!(fields_written(&p, "go"), total);
        assert_eq!(fields_written(&p, "qualified"), total);
        assert_eq!(fields_written(&p, "wrong"), Vec::<(String, String)>::new());
        assert!(
            entry(&p, "wrong")
                .unknowns
                .iter()
                .any(|u| u.reason.contains("third::only_ix")),
            "{:?}",
            entry(&p, "wrong").unknowns
        );
    }

    #[test]
    fn a_lamport_field_borrow_sink_names_the_borrowed_account_info() {
        let p = parse_src(
            r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Run>) -> Result<()> {
        **ctx.accounts.vault.to_account_info().lamports.borrow_mut() -= 1;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Run<'info> {
    #[account(mut)] pub vault: Account<'info, Vault>,
}
#[account]
pub struct Vault { pub total: u64 }
"#,
        );
        let ep = entry(&p, "go");
        let targets: Vec<&str> = ep
            .sinks
            .iter()
            .filter(|s| matches!(&s.kind, SinkKind::Other { name } if name == "lamport-mutation"))
            .map(|s| s.target.as_str())
            .collect();
        assert_eq!(
            targets,
            vec!["ctx.accounts.vault.to_account_info()"],
            "{:?}",
            ep.sinks
        );
    }

    #[test]
    fn a_state_method_on_a_type_sharing_an_accounts_struct_name_stays_on_its_account() {
        let p = parse_src(
            r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Vault>) -> Result<()> {
        ctx.accounts.vault.bump()
    }
    pub fn nested(ctx: Context<Vault>) -> Result<()> {
        ctx.accounts.inner.bump()
    }
}
#[derive(Accounts)]
pub struct Vault<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub inner: Inner<'info>,
}
#[derive(Accounts)]
pub struct Inner<'info> {
    #[account(mut)]
    pub ledger: Account<'info, Vault>,
}
impl Vault {
    pub fn bump(&mut self) -> Result<()> {
        self.vault.total = 1;
        Ok(())
    }
}
impl<'info> Inner<'info> {
    pub fn bump(&mut self) -> Result<()> {
        self.ledger.total = 2;
        Ok(())
    }
}
#[account]
pub struct Vault { pub total: u64 }
"#,
        );
        // impl Vault is keyed as an Accounts impl because the Accounts struct is
        // also called Vault, so self.vault.total is only attributed when the
        // call is treated as an Accounts-struct method, which it is not.
        assert_eq!(
            fields_written(&p, "go"),
            Vec::<(String, String)>::new(),
            "{:?}",
            entry(&p, "go").unknowns
        );
        assert_eq!(
            fields_written(&p, "nested"),
            vec![("inner.ledger".to_string(), "total".to_string())],
            "{:?}",
            entry(&p, "nested").unknowns
        );
    }

    #[test]
    fn a_qualified_call_prefers_the_module_the_qualifier_resolves_to() {
        let p = parse_src(
            r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Run>) -> Result<()> { a::mark(ctx) }
}
pub mod a {
    use super::*;
    pub fn mark(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.fee = 1; Ok(()) }
}
pub mod other {
    use super::*;
    pub mod a {
        use super::*;
        pub fn mark(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.total = 2; Ok(()) }
    }
}
#[derive(Accounts)]
pub struct Run<'info> { #[account(mut)] pub vault: Account<'info, Vault> }
#[account]
pub struct Vault { pub fee: u64, pub total: u64 }
"#,
        );
        // Two modules end in a, and neither is the caller's own module, so the
        // direct candidates stay ambiguous; only the scope lookup would pick a.
        assert_eq!(
            fields_written(&p, "go"),
            Vec::<(String, String)>::new(),
            "{:?}",
            entry(&p, "go").unknowns
        );
        assert!(
            entry(&p, "go")
                .unknowns
                .iter()
                .any(|u| u.reason.contains("ambiguous crate call")),
            "{:?}",
            entry(&p, "go").unknowns
        );
    }

    #[test]
    fn a_qualified_call_through_two_globs_is_disambiguated_by_the_context_type() {
        let p = parse_src(
            r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Run>) -> Result<()> { helpers::mark(ctx) }
    pub fn two(ctx: Context<Other>) -> Result<()> { helpers::mark(ctx) }
}
pub mod helpers {
    use super::*;
    use crate::a::*;
    use crate::b::*;
}
pub mod a {
    use super::*;
    pub fn mark(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.fee = 1; Ok(()) }
}
pub mod b {
    use super::*;
    pub fn mark(ctx: Context<Other>) -> Result<()> { ctx.accounts.other.total = 2; Ok(()) }
}
pub mod c {
    use super::*;
    pub fn mark(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.total = 3; Ok(()) }
}
#[derive(Accounts)]
pub struct Run<'info> { #[account(mut)] pub vault: Account<'info, Vault> }
#[derive(Accounts)]
pub struct Other<'info> { #[account(mut)] pub other: Account<'info, Vault> }
#[account]
pub struct Vault { pub fee: u64, pub total: u64 }
"#,
        );
        assert_eq!(
            fields_written(&p, "go"),
            fee_only(),
            "{:?}",
            entry(&p, "go").unknowns
        );
        assert_eq!(
            fields_written(&p, "two"),
            vec![("other".to_string(), "total".to_string())],
            "{:?}",
            entry(&p, "two").unknowns
        );
    }

    #[test]
    fn a_module_path_suffix_reaches_a_nested_module_but_an_unknown_path_does_not() {
        let p = parse_src(
            r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Run>) -> Result<()> { deep::mark(ctx) }
    pub fn missing(ctx: Context<Run>) -> Result<()> { nowhere::mark(ctx) }
}
pub mod outer {
    pub mod deep {
        use crate::src_mod::mark;
    }
}
pub mod src_mod {
    use super::*;
    pub fn mark(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.fee = 1; Ok(()) }
}
pub mod stray {
    use super::*;
    pub fn mark(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.total = 2; Ok(()) }
}
#[derive(Accounts)]
pub struct Run<'info> { #[account(mut)] pub vault: Account<'info, Vault> }
#[account]
pub struct Vault { pub fee: u64, pub total: u64 }
"#,
        );
        assert_eq!(
            fields_written(&p, "go"),
            fee_only(),
            "{:?}",
            entry(&p, "go").unknowns
        );
        assert_eq!(
            fields_written(&p, "missing"),
            Vec::<(String, String)>::new(),
            "{:?}",
            entry(&p, "missing").unknowns
        );
    }

    #[test]
    fn a_module_alias_reexport_is_read_from_the_callers_own_module_only() {
        let p = parse_src(
            r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    use crate::helpers as ops;
    pub fn go(ctx: Context<Run>) -> Result<()> { ops::mark(ctx) }
}
pub mod side {
    use crate::stray as ops;
    use crate::helpers as alt;
}
pub mod helpers {
    use super::*;
    pub fn mark(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.fee = 1; Ok(()) }
}
pub mod stray {
    use super::*;
    pub fn mark(ctx: Context<Run>) -> Result<()> { ctx.accounts.vault.total = 2; Ok(()) }
}
#[derive(Accounts)]
pub struct Run<'info> { #[account(mut)] pub vault: Account<'info, Vault> }
#[account]
pub struct Vault { pub fee: u64, pub total: u64 }
"#,
        );
        assert_eq!(
            fields_written(&p, "go"),
            fee_only(),
            "{:?}",
            entry(&p, "go").unknowns
        );
    }

    #[test]
    fn a_known_account_is_not_reinterpreted_as_a_composite_field_of_the_caller() {
        let p = parse_src(
            r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Outer>) -> Result<()> {
        Group::touch(ctx)
    }
}
#[derive(Accounts)]
pub struct Outer<'info> {
    pub inner: Inner<'info>,
    pub group: Group<'info>,
}
#[derive(Accounts)]
pub struct Inner<'info> {
    #[account(mut)]
    pub ledger: Account<'info, Vault>,
}
#[derive(Accounts)]
pub struct Group<'info> {
    pub inner: Signer<'info>,
}
impl<'info> Group<'info> {
    pub fn touch(&mut self) -> Result<()> {
        self.inner.bump()
    }
}
impl Vault {
    pub fn bump(&mut self) -> Result<()> {
        self.total = 2;
        Ok(())
    }
}
impl<'info> Inner<'info> {
    pub fn bump(&mut self) -> Result<()> {
        self.ledger.other = 3;
        Ok(())
    }
}
#[account]
pub struct Vault { pub total: u64, pub other: u64 }
"#,
        );
        assert_eq!(
            fields_written(&p, "go"),
            Vec::<(String, String)>::new(),
            "{:?}",
            entry(&p, "go").unknowns
        );
    }

    #[test]
    fn a_lamport_borrow_bound_to_a_local_is_still_a_write_of_that_account() {
        let p = parse_src(
            r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Run>) -> Result<()> {
        let l = ctx.accounts.vault.to_account_info().lamports.borrow_mut();
        **l -= 1;
        let m = ctx.accounts.other.try_borrow_mut_lamports()?;
        drop(m);
        Ok(())
    }
    pub fn after_field(ctx: Context<Run>) -> Result<()> {
        ctx.accounts.vault.total = 1; let l = ctx.accounts.vault.to_account_info().lamports.borrow_mut(); **l -= 1;
        Ok(())
    }
    pub fn same_line(ctx: Context<Run>) -> Result<()> {
        let l = ctx.accounts.vault.to_account_info().lamports.borrow_mut(); **l -= 1; let m = ctx.accounts.other.try_borrow_mut_lamports()?; drop(m);
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Run<'info> {
    #[account(mut)] pub vault: Account<'info, Vault>,
    #[account(mut)] pub other: Account<'info, Vault>,
}
#[account]
pub struct Vault { pub total: u64 }
"#,
        );
        let both = vec![
            ("other".to_string(), "lamports".to_string()),
            ("vault".to_string(), "lamports".to_string()),
        ];
        assert_eq!(
            fields_written(&p, "go"),
            both,
            "{:?}",
            entry(&p, "go").unknowns
        );
        // A field write on the same account and line must not suppress the lamport write.
        assert_eq!(
            fields_written(&p, "after_field"),
            vec![
                ("vault".to_string(), "lamports".to_string()),
                ("vault".to_string(), "total".to_string())
            ],
            "{:?}",
            entry(&p, "after_field").unknowns
        );
        assert_eq!(
            fields_written(&p, "same_line"),
            both,
            "{:?}",
            entry(&p, "same_line").unknowns
        );
    }

    #[test]
    fn a_method_defined_in_two_crates_resolves_to_the_callers_own_crate() {
        let a = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo_a {
    use super::*;
    pub fn go(ctx: Context<Run>) -> Result<()> {
        ctx.accounts.vault.bump()
    }
}
#[derive(Accounts)]
pub struct Run<'info> { #[account(mut)] pub vault: Account<'info, Vault> }
#[account]
pub struct Vault { pub total: u64, pub fee: u64 }
impl Vault {
    pub fn bump(&mut self) -> Result<()> {
        self.fee = 1;
        Ok(())
    }
}
"#;
        let b = r#"
use anchor_lang::prelude::*;
#[account]
pub struct Vault { pub total: u64, pub fee: u64 }
impl Vault {
    pub fn bump(&mut self) -> Result<()> {
        self.total = 2;
        Ok(())
    }
}
"#;
        let p = parse_files(
            &[
                ("programs/a/src/lib.rs".to_string(), a.to_string()),
                ("programs/b/src/lib.rs".to_string(), b.to_string()),
            ],
            None,
        );
        assert_eq!(
            fields_written(&p, "go"),
            fee_only(),
            "{:?}",
            entry(&p, "go").unknowns
        );
    }

    #[test]
    fn stdlib_method_chains_on_self_fields_do_not_resolve_to_program_struct() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn run(ctx: Context<Run>, key: Pubkey) -> Result<()> {
        let _ = ctx.accounts.pool.find_custody(&key)?;
        let _ = ctx.accounts.tx.has_approved(key);
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Run<'info> {
    pub pool: Account<'info, Pool>,
    pub tx: Account<'info, MsTransaction>,
}
#[account]
pub struct Pool {
    pub custodies: Vec<Pubkey>,
}
impl Pool {
    pub fn find_custody(&self, custody: &Pubkey) -> Result<usize> {
        self.custodies
            .iter()
            .position(|&k| k == *custody)
            .ok_or(ProgramError::InvalidArgument.into())
    }
}
#[account]
pub struct MsTransaction {
    pub approved: Vec<Pubkey>,
}
impl MsTransaction {
    pub fn has_approved(&self, member: Pubkey) -> Option<usize> {
        self.approved.binary_search(&member).ok()
    }
}
"#;
        let p = parse_src(src);
        let ep = &p.entry_points[0];
        assert!(
            ep.unknowns.is_empty(),
            "stdlib iterator/Result chains must not emit struct-method unknowns: {:?}",
            ep.unknowns
        );
    }

    #[test]
    fn same_named_accounts_structs_across_crates_propagate_composite_validate() {
        let merge_lib = r#"
use anchor_lang::prelude::*;
#[program]
pub mod merge_mine {
    use super::*;
    #[access_control(ctx.accounts.validate())]
    pub fn claim_rewards(ctx: Context<ClaimRewards>) -> Result<()> {
        Ok(())
    }
}
#[derive(Accounts)]
pub struct ClaimRewards<'info> {
    pub reward_vault: Account<'info, Vault>,
    pub stake: QuarryStake<'info>,
}
#[derive(Accounts)]
pub struct QuarryStake<'info> {
    pub mm: Account<'info, MergeMiner>,
    pub miner: Account<'info, Miner>,
}
#[account]
pub struct Vault { pub owner: Pubkey }
#[account]
pub struct MergeMiner { pub pool: Pubkey }
#[account]
pub struct Miner { pub authority: Pubkey }
impl<'info> ClaimRewards<'info> {
    pub fn validate(&self) -> Result<()> {
        self.stake.validate()?;
        assert_keys_eq!(self.reward_vault.owner, self.stake.mm);
        Ok(())
    }
}
impl<'info> QuarryStake<'info> {
    pub fn validate(&self) -> Result<()> {
        assert_keys_eq!(self.mm, self.miner.authority);
        Ok(())
    }
}
"#;
        let mine_lib = r#"
use anchor_lang::prelude::*;
#[program]
pub mod mine {
    use super::*;
    pub fn claim_rewards(ctx: Context<ClaimRewards>) -> Result<()> {
        Ok(())
    }
}
#[derive(Accounts)]
pub struct ClaimRewards<'info> {
    pub miner: Account<'info, Miner>,
}
"#;
        let p = parse_files(
            &[
                ("programs/merge-mine/src/lib.rs".into(), merge_lib.into()),
                ("programs/mine/src/lib.rs".into(), mine_lib.into()),
            ],
            None,
        );
        let merge_ep = p
            .entry_points
            .iter()
            .find(|e| e.span.file.contains("merge-mine"))
            .expect("merge-mine claim_rewards");
        assert!(
            merge_ep.unknowns.is_empty(),
            "self.stake.validate() must resolve cleanly: {:?}",
            merge_ep.unknowns
        );
        assert!(
            merge_ep.accounts.iter().any(|a| a.name == "stake.miner"),
            "merge-mine ClaimRewards must keep its composite stake accounts: {:?}",
            merge_ep
                .accounts
                .iter()
                .map(|a| &a.name)
                .collect::<Vec<_>>()
        );
        assert!(
            merge_ep.guards.iter().any(
                |g| g.detail.contains("stake.mm") && g.detail.contains("stake.miner.authority")
            ),
            "nested QuarryStake::validate guard must be rewritten with stake.* prefix: {:?}",
            merge_ep.guards
        );
    }

    #[test]
    fn substitute_params_respects_boundaries() {
        assert_eq!(
            substitute_params(
                "x, self.mm, self.mm_owner",
                &BTreeMap::from([("self.mm".to_string(), "stake.mm".to_string())])
            ),
            "x, stake.mm, self.mm_owner"
        );
    }

    #[test]
    fn is_stdlib_receiver_covers_producers_and_prefixes() {
        for expr_src in [
            "xs.iter()",
            "a.checked_add(1)",
            "a.saturating_sub(1)",
            "a.wrapping_mul(2)",
            "a.overflowing_add(1)",
            "acct.try_borrow_data()",
        ] {
            let e: Expr = syn::parse_str(expr_src).unwrap();
            assert!(
                is_stdlib_receiver(&e),
                "expected stdlib receiver: {expr_src}"
            );
        }
        for expr_src in ["xs.custom_helper()", "pool"] {
            let e: Expr = syn::parse_str(expr_src).unwrap();
            assert!(
                !is_stdlib_receiver(&e),
                "unexpected stdlib receiver: {expr_src}"
            );
        }
    }
}
