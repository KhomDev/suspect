//! SX-A1: the Anchor frontend (`syn`).
//!
//! Parses `#[program]` modules (instructions), `#[derive(Accounts)]` structs and
//! their `#[account(...)]` constraints, and `#[account]` state structs, then
//! scans each instruction body for value sinks, read/write sets, arithmetic and
//! guards.
//!
//! Resolution is exact or `Unknown`: a construct this frontend does not model
//! becomes an [`crate::ir::Unknown`] with a reason, never a guess.

use std::collections::BTreeMap;

use proc_macro2::Span as PmSpan;
use quote::ToTokens;
use syn::spanned::Spanned;
use syn::visit::Visit;
use syn::{Expr, Field, FnArg, GenericArgument, Item, Meta, Pat, PathArguments, Type};

use crate::ir::*;
use crate::span::Span;

/// Parse a set of (repo-relative path, source) files into a [`Program`].
/// `anchor_version` is recorded verbatim (constraint semantics are version-aware
/// in the generator layer).
pub fn parse_files(files: &[(String, String)], anchor_version: Option<String>) -> Program {
    let mut program = Program::empty(Framework::Anchor);
    program.anchor_version = anchor_version;
    let mut rel: Vec<String> = files.iter().map(|(p, _)| p.clone()).collect();
    rel.sort();
    program.files = rel;

    let mut accounts_by_name: BTreeMap<String, RawAccounts> = BTreeMap::new();
    let mut state_by_name: BTreeMap<String, StateType> = BTreeMap::new();
    let mut instrs: Vec<InstrParts> = Vec::new();

    for (path, src) in files {
        let ast = match syn::parse_file(src) {
            Ok(a) => a,
            Err(e) => {
                program
                    .unknowns
                    .push(Unknown::new(format!("{path}: parse error: {e}")));
                continue;
            }
        };
        for item in &ast.items {
            match item {
                Item::Mod(m) if has_attr_path(&m.attrs, "program") => {
                    if let Some((_, items)) = &m.content {
                        for sub in items {
                            if let Item::Fn(f) = sub
                                && let Some(parts) = parse_instruction(path, f)
                            {
                                instrs.push(parts);
                            }
                        }
                    }
                }
                Item::Struct(s) if has_derive(&s.attrs, "Accounts") => {
                    let name = s.ident.to_string();
                    let span = struct_span(path, s);
                    let mut params = Vec::new();
                    let mut fields = Vec::new();
                    if let syn::Fields::Named(named) = &s.fields {
                        for f in &named.named {
                            fields
                                .push(f.ident.as_ref().map(|i| i.to_string()).unwrap_or_default());
                            params.push(parse_account_param(path, f));
                        }
                    } else {
                        program.unknowns.push(Unknown::at(
                            format!("Accounts struct {name} has unnamed fields"),
                            span.clone(),
                        ));
                    }
                    accounts_by_name.insert(
                        name.clone(),
                        RawAccounts {
                            name,
                            span,
                            params,
                            fields,
                        },
                    );
                }
                Item::Struct(s) if has_attr_path(&s.attrs, "account") => {
                    let name = s.ident.to_string();
                    let span = struct_span(path, s);
                    let mut fields = Vec::new();
                    if let syn::Fields::Named(named) = &s.fields {
                        for f in &named.named {
                            let fname = f.ident.as_ref().map(|i| i.to_string()).unwrap_or_default();
                            fields.push(StateField {
                                name: fname,
                                ty: type_to_string(&f.ty),
                            });
                        }
                    }
                    state_by_name.insert(name.clone(), StateType { name, span, fields });
                }
                _ => {}
            }
        }
    }

    // Deterministic order: instructions by (file, start line).
    instrs.sort_by(|a, b| {
        (a.span.file.clone(), a.span.start).cmp(&(b.span.file.clone(), b.span.start))
    });

    for parts in instrs {
        let accounts = match &parts.accounts_type {
            Some(t) => match accounts_by_name.get(t) {
                Some(acc) => acc.params.clone(),
                None => {
                    program.unknowns.push(Unknown::at(
                        format!(
                            "instruction {} references unknown Accounts struct {t}",
                            parts.name
                        ),
                        parts.span.clone(),
                    ));
                    Vec::new()
                }
            },
            None => Vec::new(),
        };
        program.entry_points.push(EntryPoint {
            name: parts.name,
            handler: parts.handler,
            span: parts.span,
            accounts_type: parts.accounts_type,
            params: parts.params,
            accounts,
            writes: dedup_state(parts.body.writes),
            reads: dedup_state(parts.body.reads),
            sinks: dedup_sinks(parts.body.sinks),
            arith: parts.body.arith,
            guards: parts.body.guards,
            uses_remaining_accounts: parts.body.uses_remaining_accounts,
            unknowns: parts.body.unknowns,
        });
    }

    program.accounts_structs = accounts_by_name
        .into_values()
        .map(|a| AccountsStruct {
            name: a.name,
            span: a.span,
            fields: a.fields,
        })
        .collect();
    program.state_types = state_by_name.into_values().collect();
    program
}

// ---------------------------------------------------------------------------
// Instructions
// ---------------------------------------------------------------------------

#[derive(Default)]
struct BodyScan {
    sinks: Vec<Sink>,
    writes: Vec<StateRef>,
    reads: Vec<StateRef>,
    arith: Vec<ArithSite>,
    guards: Vec<Guard>,
    uses_remaining_accounts: bool,
    unknowns: Vec<Unknown>,
}

struct InstrParts {
    name: String,
    handler: String,
    accounts_type: Option<String>,
    params: Vec<Param>,
    span: Span,
    body: BodyScan,
}

fn parse_instruction(path: &str, f: &syn::ItemFn) -> Option<InstrParts> {
    let name = f.sig.ident.to_string();
    let span = span_of(
        path,
        f.sig.fn_token.span(),
        f.block.brace_token.span.close(),
    );

    let mut accounts_type = None;
    let mut params = Vec::new();
    for (i, input) in f.sig.inputs.iter().enumerate() {
        if let FnArg::Typed(pt) = input {
            let pname = pat_ident(&pt.pat);
            if i == 0 && pname == "ctx" {
                accounts_type = context_generic(&pt.ty);
            } else {
                let ty = type_to_string(&pt.ty);
                params.push(Param {
                    name: pname,
                    kind: param_kind(&ty),
                    ty,
                });
            }
        }
    }

    let mut scan = Scan {
        file: path,
        out: BodyScan::default(),
    };
    scan.visit_block(&f.block);

    Some(InstrParts {
        name: name.clone(),
        handler: name,
        accounts_type,
        params,
        span,
        body: scan.out,
    })
}

/// Extract `X` from `Context<'a, 'b, 'c, 'info, X<'info>>`.
fn context_generic(ty: &Type) -> Option<String> {
    let Type::Path(tp) = ty else { return None };
    let seg = tp.path.segments.last()?;
    if seg.ident != "Context" {
        return None;
    }
    if let PathArguments::AngleBracketed(ab) = &seg.arguments {
        for arg in &ab.args {
            if let GenericArgument::Type(inner) = arg {
                return Some(type_name(inner));
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Account constraint parsing
// ---------------------------------------------------------------------------

struct RawAccounts {
    name: String,
    span: Span,
    params: Vec<AccountParam>,
    fields: Vec<String>,
}

fn parse_account_param(path: &str, f: &Field) -> AccountParam {
    let name = f.ident.as_ref().map(|i| i.to_string()).unwrap_or_default();
    let (kind, optional) = classify_account_type(&f.ty);
    let mut constraints = Vec::new();
    for attr in &f.attrs {
        if let Meta::List(list) = &attr.meta
            && list.path.is_ident("account")
        {
            constraints.extend(parse_account_constraints(list));
        }
    }
    let writable = constraints.iter().any(|c| matches!(c, Constraint::Mut));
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

fn parse_account_constraints(list: &syn::MetaList) -> Vec<Constraint> {
    let mut out = Vec::new();
    let mut seeds: Option<Vec<String>> = None;
    let mut bump = Bump::None;
    for seg in split_top_commas(list.tokens.clone()) {
        if seg.is_empty() {
            continue;
        }
        match split_assign(&seg) {
            None => {
                let key = seg.to_string().replace(' ', "");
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
                    "bump" => bump = Bump::Canonical,
                    other => out.push(Constraint::Other {
                        name: other.to_string(),
                        value: String::new(),
                    }),
                }
            }
            Some((left, right)) => {
                let key = left.to_string().replace(' ', "");
                let value = right.to_string();
                match key.as_str() {
                    "has_one" => {
                        let field = syn::parse2::<Expr>(right)
                            .ok()
                            .and_then(|e| expr_last_ident(&e))
                            .unwrap_or_else(|| value.clone());
                        out.push(Constraint::HasOne { field });
                    }
                    "owner" => out.push(Constraint::Owner { expr: value }),
                    "address" => out.push(Constraint::Address { expr: value }),
                    "constraint" => out.push(Constraint::Constraint { expr: value }),
                    "realloc" => out.push(Constraint::Realloc { expr: value }),
                    "seeds" => {
                        seeds = Some(match syn::parse2::<Expr>(right.clone()) {
                            Ok(Expr::Array(arr)) => arr
                                .elems
                                .iter()
                                .map(|e| e.to_token_stream().to_string())
                                .collect(),
                            _ => vec![value.clone()],
                        });
                    }
                    "bump" => bump = Bump::Expr,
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
        out.push(Constraint::Seeds { seeds: s, bump });
    }
    out
}

/// Split a token stream on commas that are not inside a delimited group.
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

/// Split `key = value` at the first top-level `=`.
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

fn expr_last_ident(expr: &Expr) -> Option<String> {
    if let Expr::Path(p) = expr {
        p.path.segments.last().map(|s| s.ident.to_string())
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Type classification
// ---------------------------------------------------------------------------

fn classify_account_type(ty: &Type) -> (AccountKind, bool) {
    // Option<T> wrapper
    if let Type::Path(tp) = ty
        && let Some(seg) = tp.path.segments.last()
        && seg.ident == "Option"
        && let PathArguments::AngleBracketed(ab) = &seg.arguments
        && let Some(GenericArgument::Type(inner)) = ab.args.first()
    {
        let (k, _) = classify_account_type(inner);
        return (k, true);
    }
    let name = type_name(ty);
    let inner = first_type_arg(ty);
    let kind = match name.as_str() {
        "Account" => AccountKind::Typed {
            ty: inner.unwrap_or_default(),
        },
        "AccountLoader" => AccountKind::Loader {
            ty: inner.unwrap_or_default(),
        },
        "InterfaceAccount" => AccountKind::InterfaceAccount {
            ty: inner.unwrap_or_default(),
        },
        "Interface" => AccountKind::Interface {
            ty: inner.unwrap_or_default(),
        },
        "Program" => AccountKind::Program {
            program: inner.filter(|s| !s.is_empty()),
        },
        "Sysvar" => AccountKind::Sysvar {
            ty: inner.unwrap_or_default(),
        },
        "Signer" => AccountKind::Signer,
        "SystemAccount" => AccountKind::SystemAccount,
        "UncheckedAccount" => AccountKind::UncheckedAccount,
        "AccountInfo" => AccountKind::AccountInfo,
        other => AccountKind::Other {
            ty: other.to_string(),
        },
    };
    (kind, false)
}

/// The name of a type: the last path segment's ident, or the whole type string.
fn type_name(ty: &Type) -> String {
    if let Type::Path(tp) = ty
        && let Some(seg) = tp.path.segments.last()
    {
        return seg.ident.to_string();
    }
    type_to_string(ty)
}

/// First type argument's name, e.g. `Vault` in `Account<'info, Vault>`.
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

// ---------------------------------------------------------------------------
// Body scanning
// ---------------------------------------------------------------------------

struct Scan<'a> {
    file: &'a str,
    out: BodyScan,
}

impl Scan<'_> {
    fn line(&self, s: PmSpan) -> u32 {
        s.start().line as u32
    }
}

impl<'ast> Visit<'ast> for Scan<'_> {
    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if let Expr::Path(p) = &*node.func {
            let segs: Vec<String> = p
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            let last = segs.last().cloned().unwrap_or_default();
            let kind = match (segs.first().map(String::as_str), last.as_str()) {
                (_, "transfer_checked") => Some(SinkKind::TokenTransferChecked),
                (Some("system_program"), "transfer") => Some(SinkKind::SystemTransfer),
                (_, "transfer") => Some(SinkKind::TokenTransfer),
                (_, "invoke_signed") => Some(SinkKind::InvokeSigned),
                (_, "invoke") => Some(SinkKind::Invoke),
                _ => None,
            };
            if let Some(kind) = kind {
                let target = segs.first().cloned().unwrap_or_default();
                self.out.sinks.push(Sink {
                    kind,
                    target,
                    authority_signer: None,
                    uses_signer_seeds: segs.iter().any(|s| s == "invoke_signed"),
                    span: Span::new(
                        self.file,
                        self.line(node.func.span()),
                        self.line(node.func.span()),
                    ),
                });
            }
        }
        syn::visit::visit_expr_call(self, node);
    }

    fn visit_expr_assign(&mut self, node: &'ast syn::ExprAssign) {
        if let Some((account, field)) = field_of(&node.left) {
            self.out.writes.push(StateRef {
                account,
                field,
                span: Span::new(
                    self.file,
                    self.line(node.left.span()),
                    self.line(node.left.span()),
                ),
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
        if is_assign && let Some((account, field)) = field_of(&node.left) {
            self.out.writes.push(StateRef {
                account,
                field,
                span: Span::new(
                    self.file,
                    self.line(node.left.span()),
                    self.line(node.left.span()),
                ),
            });
        }
        if matches!(node.op, syn::BinOp::Div(_)) {
            self.out.arith.push(ArithSite {
                kind: ArithKind::Div,
                expr: node.to_token_stream().to_string(),
                lhs: None,
                operands: vec![
                    node.left.to_token_stream().to_string(),
                    node.right.to_token_stream().to_string(),
                ],
                span: Span::new(self.file, self.line(node.span()), self.line(node.span())),
            });
        }
        syn::visit::visit_expr_binary(self, node);
    }

    fn visit_expr_cast(&mut self, node: &'ast syn::ExprCast) {
        self.out.arith.push(ArithSite {
            kind: ArithKind::Cast,
            expr: node.to_token_stream().to_string(),
            lhs: None,
            operands: vec![
                node.expr.to_token_stream().to_string(),
                node.ty.to_token_stream().to_string(),
            ],
            span: Span::new(self.file, self.line(node.span()), self.line(node.span())),
        });
        syn::visit::visit_expr_cast(self, node);
    }

    fn visit_expr_field(&mut self, node: &'ast syn::ExprField) {
        let field = member_name(&node.member);
        if field == "remaining_accounts" {
            self.out.uses_remaining_accounts = true;
        }
        if let Some(account) = base_ident(&node.base)
            && account != "ctx"
            && is_state_field(&field)
        {
            self.out.reads.push(StateRef {
                account,
                field,
                span: Span::new(self.file, self.line(node.span()), self.line(node.span())),
            });
        }
        syn::visit::visit_expr_field(self, node);
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        let id = node
            .path
            .segments
            .last()
            .map(|s| s.ident.to_string())
            .unwrap_or_default();
        if matches!(
            id.as_str(),
            "require"
                | "require_eq"
                | "require_neq"
                | "require_gt"
                | "require_gte"
                | "require_keys_eq"
                | "require_keys_neq"
        ) {
            self.out.guards.push(Guard {
                kind: GuardKind::Require,
                detail: node.tokens.to_string(),
                span: Span::new(self.file, self.line(node.span()), self.line(node.span())),
            });
        }
        syn::visit::visit_macro(self, node);
    }
}

fn is_state_field(name: &str) -> bool {
    !matches!(
        name,
        "accounts"
            | "remaining_accounts"
            | "program"
            | "signer"
            | "system_program"
            | "token_program"
            | "associated_token_program"
            | "rent"
            | "clock"
            | "lamports"
            | "data"
            | "owner"
            | "executable"
            | "key"
    )
}

fn field_of(expr: &Expr) -> Option<(String, String)> {
    match expr {
        Expr::Field(f) => {
            let field = member_name(&f.member);
            let account = base_ident(&f.base)?;
            if account == "ctx" || field == "accounts" {
                return None;
            }
            Some((account, field))
        }
        Expr::Unary(u) if matches!(u.op, syn::UnOp::Deref(_)) => field_of(&u.expr),
        Expr::Paren(p) => field_of(&p.expr),
        _ => None,
    }
}

/// The account name at the base of a field chain: `vault` in `vault.shares` or
/// `ctx.accounts.vault` (one field deep).
fn base_ident(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
        Expr::Field(f) => Some(member_name(&f.member)),
        _ => None,
    }
}

fn member_name(m: &syn::Member) -> String {
    match m {
        syn::Member::Named(i) => i.to_string(),
        syn::Member::Unnamed(i) => i.index.to_string(),
    }
}

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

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

fn dedup_state(v: Vec<StateRef>) -> Vec<StateRef> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for s in v {
        if seen.insert((s.account.clone(), s.field.clone())) {
            out.push(s);
        }
    }
    out
}

fn dedup_sinks(v: Vec<Sink>) -> Vec<Sink> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for s in v {
        let key = format!("{:?}|{}|{}", s.kind, s.target, s.span.start);
        if seen.insert(key) {
            out.push(s);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
    pub fn withdraw(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
        let vault = &mut ctx.accounts.vault;
        vault.total_shares -= amount;
        Ok(())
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
pub struct Withdraw<'info> {
    #[account(mut, has_one = authority)]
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
        assert_eq!(names, vec!["initialize", "withdraw"]);
    }

    #[test]
    fn resolves_accounts_struct_and_constraints() {
        let p = parsed();
        let w = p
            .entry_points
            .iter()
            .find(|e| e.name == "withdraw")
            .unwrap();
        assert_eq!(w.accounts_type.as_deref(), Some("Withdraw"));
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
    fn write_sets_are_extracted() {
        let p = parsed();
        let i = p
            .entry_points
            .iter()
            .find(|e| e.name == "initialize")
            .unwrap();
        let fields: Vec<_> = i.writes.iter().map(|w| w.field.as_str()).collect();
        assert!(fields.contains(&"total_shares"), "writes={fields:?}");
        let w = p
            .entry_points
            .iter()
            .find(|e| e.name == "withdraw")
            .unwrap();
        assert!(w.writes.iter().any(|x| x.field == "total_shares"));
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
}
