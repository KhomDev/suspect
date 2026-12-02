//! SX22: account mutability (`account-mutability`, maps to `access-control`).
//!
//! An account a path must write can be accepted read-only, or an account it
//! must not write can be handed to a CPI as writable. Three shapes:
//!
//! 1. **Body write without `mut`.** The instruction writes a field of an
//!    account it declares without `mut` (and without `init`/`close`/`realloc`,
//!    which imply writability): the runtime rejects the write, or a native path
//!    drops it, so the state the program believes it updated did not move.
//! 2. **`mut` account passed read-only to a CPI.** The instruction declares the
//!    account writable but builds the CPI with the immutable handle
//!    (`cpi_handle()` where the same account set uses `cpi_handle_mut()`
//!    elsewhere), so the callee cannot debit or update it and the path fails or
//!    silently skips the transfer.
//! 3. **Read-only account passed writable to a CPI.** The mirror: the account
//!    is not `mut` but the CPI is given the mutable handle, so the callee's
//!    write is rejected or the declared writability of the instruction is a
//!    lie about what the caller must grant.
//!
//! Rules 2 and 3 read the resolved handler text for the anchor-v2 CPI
//! accessors (`cpi_handle` / `cpi_handle_mut`), because the IR normalises a CPI
//! *target*, not the mutability of each account meta. Rule 1 is pure IR. A
//! program on the older `.to_account_info()` API has no mut/immutable handle to
//! distinguish, so rules 2 and 3 are silent on it (a documented limit, not a
//! clean pass).

use std::collections::BTreeMap;

use crate::facts::Facts;
use crate::hypothesis::{Evidence, Hypothesis, Prior, Status};
use crate::ir::{AccountParam, EntryPoint, Program};
use crate::span::Span;

/// The immutable CPI handle of the anchor-v2 `Accounts` API.
const READONLY_HANDLE: &str = ".cpi_handle()";
/// The mutable CPI handle of the same API.
const MUTABLE_HANDLE: &str = ".cpi_handle_mut()";

pub fn generate(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    let mut out = Vec::new();
    out.extend(write_without_mut(program, facts));
    out.extend(cpi_handle_mismatch(program, facts));
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// 1. The body writes an account the instruction declares read-only.
fn write_without_mut(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    if !crate::params::flag("SX22.write_without_mut") {
        return Vec::new();
    }
    let mut out = Vec::new();
    for ep in &program.entry_points {
        for a in &ep.accounts {
            // `init`/`close`/`realloc` imply `mut`, so `writable` covers them.
            // `#[account(zero)]` does not, but a zeroed account is one the same
            // instruction created first (`create_account` in a CPI), and a
            // created account is writable in the transaction. The rule's premise
            // ("the transaction grants it read-only") is false there, and both
            // panel items the seeded precision sample found are that shape.
            if a.writable || a.has(is_zero_constraint) {
                continue;
            }
            let written = written_fields(ep, &a.name);
            if written.is_empty() {
                continue;
            }
            if let Some(h) = make(
                facts,
                ep,
                a,
                "body_write_without_mut",
                &written,
                0,
                format!(
                    "`{}` writes `{}.{}` through an account it declares without `mut`.",
                    ep.name, a.name, written[0]
                ),
                format!(
                    "The transaction grants `{}` read-only; the runtime rejects a data write to a read-only account (or a native path drops it), so the update `{}` believes it made never lands.",
                    a.name, ep.name
                ),
                format!(
                    "Call `{}` with `{}` passed read-only, as the declaration requires. If the call succeeds and the field retains the new value, the hypothesis is dead.",
                    ep.name, a.name
                ),
                vec![
                    format!("`{}` is not written on any other path, so this write is the only one", a.name),
                    "the field is inside a zero-copy account whose write is committed by the runtime without a mut check".to_string(),
                    "the account is `init`/`close`/`realloc`, which imply `mut` (excluded)".to_string(),
                ],
            ) {
                out.push(h);
            }
        }
    }
    out
}

/// 2 and 3. A `mut` account handed read-only to a CPI, or the mirror.
fn cpi_handle_mismatch(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    let readonly_on_mut = crate::params::flag("SX22.cpi_readonly_for_mut");
    let mutable_on_readonly = crate::params::flag("SX22.cpi_writable_for_readonly");
    if !readonly_on_mut && !mutable_on_readonly {
        return Vec::new();
    }
    let min_siblings = crate::params::count("SX22.min_sibling_mut_handles");
    let mut out = Vec::new();
    for ep in &program.entry_points {
        if !ep.body_resolved {
            continue;
        }
        let lines = handler_lines(program, ep);
        if lines.is_empty() {
            continue;
        }
        // How many *other* accounts of this instruction get the mutable handle.
        let mut handles: Vec<(String, bool, bool, Option<Span>)> = Vec::new();
        for a in &ep.accounts {
            let readonly = lines
                .iter()
                .find(|(_, _, text)| uses_handle(text, &a.name, READONLY_HANDLE));
            let mutable = lines
                .iter()
                .find(|(_, _, text)| uses_handle(text, &a.name, MUTABLE_HANDLE));
            if readonly.is_none() && mutable.is_none() {
                continue;
            }
            let span = readonly
                .or(mutable)
                .map(|(file, line, _)| Span::new(file.clone(), *line, *line));
            handles.push((a.name.clone(), readonly.is_some(), mutable.is_some(), span));
        }
        let mut_handles = handles.iter().filter(|h| h.2).count();
        for a in &ep.accounts {
            let Some((_, readonly, mutable, span)) = handles.iter().find(|h| h.0 == a.name) else {
                continue;
            };
            let (tag, assumption, inversion, falsifier, kill) = if a.writable
                && *readonly
                && readonly_on_mut
            {
                let siblings = mut_handles.saturating_sub(usize::from(*mutable));
                if siblings < min_siblings {
                    continue;
                }
                (
                    "cpi_readonly_for_mut",
                    format!(
                        "`{}` declares `{}` writable but hands it to the CPI through the immutable handle.",
                        ep.name, a.name
                    ),
                    format!(
                        "The CPI receives `{}` read-only, so the debit or store it performs on that account is rejected or skipped; the callee's instruction fails, or the program's own accounting records a movement that never happened.",
                        a.name
                    ),
                    format!(
                        "Build the CPI account set for `{}` with the mutable handle for `{}` and call `{}` on a vault holding more than the amount. If the call already succeeds and the vault balance falls, the hypothesis is dead.",
                        ep.name, a.name, ep.name
                    ),
                    vec![
                        format!("`{}` is only read by the callee on this path, so the immutable handle is correct", a.name),
                        "the callee validates its own metas and rejects the account before touching it (then the path is a hard error, not a silent skip)".to_string(),
                    ],
                )
            } else if !a.writable && *mutable && mutable_on_readonly {
                (
                    "cpi_writable_for_readonly",
                    format!(
                        "`{}` declares `{}` read-only but hands it to the CPI through the mutable handle.",
                        ep.name, a.name
                    ),
                    format!(
                        "The CPI is told to write `{}` although the instruction received it read-only: the runtime rejects the escalated meta, or the callee's write is authorised against an account the caller never agreed to lend.",
                        a.name
                    ),
                    format!(
                        "Call `{}` with `{}` read-only, as the declaration requires, and let the CPI run. If the call succeeds, the account set was never actually read-only and the hypothesis is dead.",
                        ep.name, a.name
                    ),
                    vec![
                        "the runtime accepts the CPI because a duplicate writable meta for the same account is present".to_string(),
                        "the callee never writes the account despite the mutable handle".to_string(),
                    ],
                )
            } else {
                continue;
            };
            if let Some(h) = make(
                facts,
                ep,
                a,
                tag,
                &[],
                mut_handles,
                assumption,
                inversion,
                falsifier,
                kill,
            ) {
                out.push(attach_span(h, span.clone()));
            }
        }
    }
    out
}

/// Anchor's `zero` constraint: the account was created just before this
/// instruction and its data is asserted to be all zero, so it is writable.
fn is_zero_constraint(c: &crate::ir::Constraint) -> bool {
    matches!(c, crate::ir::Constraint::Other { name, .. } if name == "zero")
}

/// Fields of `account` an entry point writes, deduplicated in source order.
fn written_fields(ep: &EntryPoint, account: &str) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for w in &ep.writes {
        if w.account == account && seen.insert(w.field.clone()) {
            out.push(w.field.clone());
        }
    }
    out
}

/// `(file, line, text)` for every resolved handler line of `ep`.
fn handler_lines<'a>(program: &'a Program, ep: &EntryPoint) -> Vec<(String, u32, &'a str)> {
    let mut out = Vec::new();
    let mut spans: Vec<&Span> = ep.handler_spans.iter().collect();
    spans.push(&ep.span);
    for span in spans {
        let Some((_, text)) = program.sources.iter().find(|(p, _)| p == &span.file) else {
            continue;
        };
        for (n, line) in text.lines().enumerate() {
            let line_no = n as u32 + 1;
            if line_no >= span.start && line_no <= span.end {
                out.push((span.file.clone(), line_no, line));
            }
        }
    }
    out
}

/// Whether `text` passes `account` to a CPI with the given handle. The dot and
/// the parentheses are part of the needle, so `cpi_handle_mut()` never matches
/// the immutable `cpi_handle()`.
fn uses_handle(text: &str, account: &str, handle: &str) -> bool {
    let Some(pos) = text.find(&format!(".{account}")) else {
        return false;
    };
    text[pos..].starts_with(&format!(".{account}{handle}"))
}

#[allow(clippy::too_many_arguments)]
fn make(
    facts: &Facts,
    ep: &EntryPoint,
    a: &AccountParam,
    tag: &str,
    written: &[String],
    mut_handles: usize,
    assumption: String,
    inversion: String,
    falsifier: String,
    kill_conditions: Vec<String>,
) -> Option<Hypothesis> {
    let sink = facts.sink_ref(
        ep,
        a.state_type(),
        "mutability path reaches no value sink and feeds none",
    );
    if crate::params::flag("SX22.require_sink") && !sink.is_reached() {
        return None;
    }
    let mut rank_features = BTreeMap::new();
    rank_features.insert(
        "sink_reach".to_string(),
        if sink.is_reached() { 1.0 } else { 0.0 },
    );
    rank_features.insert("mut_handles".to_string(), mut_handles as f64);
    let mut evidence = vec![
        Evidence {
            claim: format!("`{}` carries the `{tag}` shape", a.name),
            span: a.span.clone(),
        },
        Evidence {
            claim: format!(
                "`{}` is the instruction that carries it (declared writable: {})",
                ep.name, a.writable
            ),
            span: ep.span.clone(),
        },
    ];
    if !written.is_empty() {
        evidence.push(Evidence {
            claim: format!("the body writes `{}` field(s) of it", written.join("`, `")),
            span: ep.span.clone(),
        });
    }
    Some(
        Hypothesis {
            id: String::new(),
            generator: "SX22".into(),
            mechanism: "account-mutability".into(),
            assumption,
            inversion,
            where_: super::spans_with(ep, std::slice::from_ref(&a.span)),
            entry_points: vec![ep.name.clone()],
            attacker_capability: format!(
                "a caller of `{}` who supplies `{}` with the writability its declaration asks for",
                ep.name, a.name
            ),
            sink,
            evidence,
            falsifier,
            kill_conditions,
            priors: vec![Prior {
                name: "mutability_shape".into(),
                value: tag.into(),
                note: format!("declared writable: {}", a.writable),
            }],
            rank_score: 0.0,
            rank_features,
            filters: Vec::new(),
            status: Status::Open,
            rank_position: 0,
            within_budget: true,
            experimental: false,
            gate: None,
        }
        .with_stable_id(),
    )
}

/// Put the CPI-handle line into `where` when one was found, so the evidence
/// span is the site the hypothesis is about rather than only the account.
fn attach_span(mut h: Hypothesis, span: Option<Span>) -> Hypothesis {
    if let Some(s) = span
        && !h.where_.contains(&s)
    {
        h.where_.push(s);
        h.where_.sort();
    }
    h.with_stable_id()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::anchor::parse_files;

    fn prog(src: &str) -> Program {
        parse_files(&[("src/lib.rs".into(), src.into())], None)
    }

    fn run(src: &str) -> Vec<Hypothesis> {
        let p = prog(src);
        let f = Facts::build(&p);
        generate(&p, &f)
    }

    fn shapes(out: &[Hypothesis]) -> Vec<(String, String)> {
        out.iter()
            .map(|h| {
                (
                    h.entry_points.join(","),
                    h.priors
                        .iter()
                        .find(|p| p.name == "mutability_shape")
                        .map(|p| p.value.clone())
                        .unwrap_or_default(),
                )
            })
            .collect()
    }

    const HEADER: &str =
        "use anchor_lang::prelude::*;\n#[program]\npub mod demo {\n use super::*;\n";

    /// The anchor-v2 shape: a `mut` vault handed to the CPI read-only while the
    /// other accounts of the same account set use the mutable handle.
    fn readonly_vault() -> String {
        format!(
            "{HEADER} pub fn deploy(ctx: &mut Context<Deploy>, amount: u64) -> Result<()> {{\n\
                 let cpi = CpiContext::new(\n\
                     ctx.accounts.other_program.address(),\n\
                     Other::Deposit {{\n\
                         state: ctx.accounts.state.cpi_handle_mut(),\n\
                         source_vault: ctx.accounts.vault.cpi_handle(),\n\
                     }},\n\
                 );\n\
                 other::cpi::deposit(cpi, amount)?;\n\
                 Ok(())\n\
             }} }}\n\
             #[derive(Accounts)]\npub struct Deploy {{ #[account(mut)] pub state: Account<State>, #[account(mut)] pub vault: UncheckedAccount, pub other_program: UncheckedAccount }}\n\
             #[account]\npub struct State {{ pub total: u64 }}\n"
        )
    }

    #[test]
    fn a_mut_account_passed_readonly_to_a_cpi_fires() {
        assert_eq!(
            shapes(&run(&readonly_vault())),
            vec![("deploy".into(), "cpi_readonly_for_mut".into())]
        );
    }

    #[test]
    fn the_mutable_handle_on_the_same_account_removes_it() {
        let fixed = readonly_vault().replace(
            "source_vault: ctx.accounts.vault.cpi_handle(),",
            "source_vault: ctx.accounts.vault.cpi_handle_mut(),",
        );
        assert_ne!(fixed, readonly_vault(), "the fixture line moved");
        assert!(run(&fixed).is_empty(), "both handles mutable: {fixed}");
    }

    #[test]
    fn a_readonly_account_passed_writable_to_a_cpi_is_the_mirror() {
        let src = format!(
            "{HEADER} pub fn deploy(ctx: &mut Context<Deploy>) -> Result<()> {{\n\
                 let cpi = CpiContext::new(\n\
                     ctx.accounts.other_program.address(),\n\
                     Other::Deposit {{ state: ctx.accounts.state.cpi_handle_mut(), destination: ctx.accounts.dest.cpi_handle_mut() }},\n\
                 );\n\
                 other::cpi::deposit(cpi, 1)?;\n\
                 Ok(())\n\
             }} }}\n\
             #[derive(Accounts)]\npub struct Deploy {{ #[account(mut)] pub state: Account<State>, pub dest: UncheckedAccount, pub other_program: UncheckedAccount }}\n\
             #[account]\npub struct State {{ pub total: u64 }}\n"
        );
        assert_eq!(
            shapes(&run(&src)),
            vec![("deploy".into(), "cpi_writable_for_readonly".into())]
        );
    }

    // R5 §3.2: only `zero` exempts a read-only account; any other constraint
    // (a seeds check here) leaves the write a hypothesis.
    #[test]
    fn a_non_zero_constraint_does_not_make_a_readonly_write_writable() {
        let src = format!(
            "{HEADER} pub fn set_limit(ctx: Context<SetLimit>, limit: u64) -> Result<()> {{\n\
                 ctx.accounts.config.limit = limit;\n\
                 token::transfer(ctx.accounts.cpi(), limit)?;\n\
                 Ok(())\n\
             }} }}\n\
             #[derive(Accounts)]\npub struct SetLimit<'info> {{ #[account(seeds = [b\"cfg\"], bump)] pub config: Account<'info, Config> }}\n\
             #[account]\npub struct Config {{ pub limit: u64 }}\n"
        );
        assert_eq!(
            shapes(&run(&src)),
            vec![("set_limit".into(), "body_write_without_mut".into())]
        );
    }

    // R5 §3.2: the evidence names the written fields only when there are some.
    #[test]
    fn the_write_evidence_is_present_for_a_write_and_absent_for_a_cpi_handle() {
        let claims = |out: &[Hypothesis]| -> Vec<String> {
            out.iter()
                .flat_map(|h| h.evidence.iter().map(|e| e.claim.clone()))
                .collect()
        };
        let write = format!(
            "{HEADER} pub fn set_limit(ctx: Context<SetLimit>, limit: u64) -> Result<()> {{\n\
                 ctx.accounts.config.limit = limit;\n\
                 token::transfer(ctx.accounts.cpi(), limit)?;\n\
                 Ok(())\n\
             }} }}\n\
             #[derive(Accounts)]\npub struct SetLimit<'info> {{ pub config: Account<'info, Config> }}\n\
             #[account]\npub struct Config {{ pub limit: u64 }}\n"
        );
        let c = claims(&run(&write));
        assert!(
            c.iter()
                .any(|x| x.contains("the body writes `limit` field(s) of it")),
            "{c:?}"
        );
        let cpi = claims(&run(&readonly_vault()));
        assert!(!cpi.is_empty());
        assert!(
            !cpi.iter().any(|x| x.contains("the body writes")),
            "{cpi:?}"
        );
    }

    #[test]
    fn a_body_write_without_mut_fires() {
        let src = format!(
            "{HEADER} pub fn set_limit(ctx: Context<SetLimit>, limit: u64) -> Result<()> {{\n\
                 let config = &mut ctx.accounts.config;\n\
                 config.limit = limit;\n\
                 token::transfer(ctx.accounts.cpi(), limit)?;\n\
                 Ok(())\n\
             }} }}\n\
             #[derive(Accounts)]\npub struct SetLimit<'info> {{ pub config: Account<'info, Config> }}\n\
             #[account]\npub struct Config {{ pub limit: u64 }}\n"
        );
        assert_eq!(
            shapes(&run(&src)),
            vec![("set_limit".into(), "body_write_without_mut".into())]
        );

        let fixed = src.replace(
            "pub config: Account<'info, Config>",
            "#[account(mut)] pub config: Account<'info, Config>",
        );
        assert_ne!(fixed, src);
        assert!(run(&fixed).is_empty(), "`mut` removes it: {fixed}");
    }

    #[test]
    fn an_init_account_is_not_a_write_without_mut() {
        // `init` implies `mut`; the declaration is writable even though no
        // `mut` clause was written.
        let src = format!(
            "{HEADER} pub fn make(ctx: Context<Make>) -> Result<()> {{\n\
                 ctx.accounts.config.limit = 1;\n\
                 Ok(())\n\
             }} }}\n\
             #[derive(Accounts)]\npub struct Make<'info> {{ #[account(init, payer = payer, space = 16)] pub config: Account<'info, Config>, #[account(mut)] pub payer: Signer<'info> }}\n\
             #[account]\npub struct Config {{ pub limit: u64 }}\n"
        );
        assert!(run(&src).is_empty(), "{:?}", run(&src));
    }

    #[test]
    fn a_zero_account_was_created_here_so_it_is_writable() {
        // kamino-klend's `init_lending_market`: the account is `#[account(zero)]`
        // because the same instruction created it, so it is writable in the
        // transaction even without a `mut` clause.
        let src = format!(
            "{HEADER} pub fn init_market(ctx: Context<InitMarket>) -> Result<()> {{\n\
                 ctx.accounts.market.version = 1;\n\
                 token::transfer(ctx.accounts.cpi(), 1)?;\n\
                 Ok(())\n\
             }} }}\n\
             #[derive(Accounts)]\npub struct InitMarket<'info> {{ #[account(zero)] pub market: AccountLoader<'info, Market>, #[account(mut)] pub user: Signer<'info> }}\n\
             #[account]\npub struct Market {{ pub version: u64 }}\n"
        );
        assert!(
            run(&src).is_empty(),
            "a zeroed account is writable: {:?}",
            run(&src)
        );

        let unguarded = src.replace("#[account(zero)] ", "");
        assert_ne!(unguarded, src, "the fixture line moved");
        assert_eq!(
            shapes(&run(&unguarded)),
            vec![("init_market".into(), "body_write_without_mut".into())],
            "the same write with no constraint at all is the shape"
        );
    }

    #[test]
    fn the_sibling_threshold_suppresses_a_lone_mutable_handle() {
        // No other account in the same account set uses the mutable handle, so
        // with the default threshold the read-only `mut` account is not the
        // deviant shape.
        let lone = format!(
            "{HEADER} pub fn deploy(ctx: &mut Context<Deploy>) -> Result<()> {{\n\
                 let cpi = CpiContext::new(ctx.accounts.other_program.address(), Other::Deposit {{ source: ctx.accounts.vault.cpi_handle() }});\n\
                 other::cpi::deposit(cpi, 1)?;\n\
                 Ok(())\n\
             }} }}\n\
             #[derive(Accounts)]\npub struct Deploy {{ #[account(mut)] pub vault: UncheckedAccount, pub other_program: UncheckedAccount }}\n"
        );
        assert!(
            run(&lone).is_empty(),
            "with min_sibling_mut_handles = 1 a lone read-only handle is not deviant: {:?}",
            run(&lone)
        );
    }

    #[test]
    fn handler_lines_covers_exactly_the_resolved_spans() {
        let p = prog(&readonly_vault());
        let ep = &p.entry_points[0];
        let lines = handler_lines(&p, ep);
        assert!(!lines.is_empty(), "the fixture has a resolved body");
        assert!(
            lines.iter().any(|(file, n, text)| file.ends_with("lib.rs")
                && *n >= ep.span.start
                && *n <= ep.span.end
                && text.contains("deploy")),
            "the instruction's own lines are in the window: {lines:?}"
        );
        assert!(
            lines.iter().any(|(_, _, text)| text.contains("cpi_handle")),
            "the CPI account set is in the window"
        );
        // Every line is inside at least one span, and nothing outside a span
        // leaks in: the window is built from the spans, not from the file.
        let mut spans: Vec<&Span> = ep.handler_spans.iter().collect();
        spans.push(&ep.span);
        for (file, n, _) in &lines {
            assert!(
                spans
                    .iter()
                    .any(|s| &s.file == file && *n >= s.start && *n <= s.end),
                "{file}:{n} is outside every resolved span"
            );
        }
        assert!(
            lines.iter().all(|(_, n, _)| *n > 0),
            "line numbers are 1-based, never 0"
        );
    }

    #[test]
    fn attach_span_adds_once_and_keeps_where_sorted() {
        let p = prog(&readonly_vault());
        let ep = &p.entry_points[0];
        let vault = ep.accounts.iter().find(|a| a.name == "vault").unwrap();
        let facts = Facts::build(&p);
        let base = make(
            &facts,
            ep,
            vault,
            "cpi_readonly_for_mut",
            &[],
            1,
            "a".into(),
            "i".into(),
            "f".into(),
            Vec::new(),
        )
        .expect("the fixture reaches a sink");
        let site = Span::new("src/lib.rs", 5, 5);
        let once = attach_span(base.clone(), Some(site.clone()));
        assert!(once.where_.contains(&site));
        let twice = attach_span(once.clone(), Some(site.clone()));
        assert_eq!(
            twice.where_.iter().filter(|s| **s == site).count(),
            1,
            "the same span is never added twice"
        );
        let sorted = twice.where_.clone();
        let mut expect = sorted.clone();
        expect.sort();
        assert_eq!(sorted, expect, "`where` stays in span order");
        // No span at all leaves the hypothesis untouched.
        let none = attach_span(once.clone(), None);
        assert_eq!(none.where_, once.where_);
    }

    #[test]
    fn the_handle_reader_needs_the_full_handle_text() {
        assert!(uses_handle(
            "source_vault: ctx.accounts.vault.cpi_handle(),",
            "vault",
            READONLY_HANDLE
        ));
        assert!(!uses_handle(
            "source_vault: ctx.accounts.vault.cpi_handle_mut(),",
            "vault",
            READONLY_HANDLE
        ));
        assert!(uses_handle(
            "source_vault: ctx.accounts.vault.cpi_handle_mut(),",
            "vault",
            MUTABLE_HANDLE
        ));
        assert!(!uses_handle("no handles here", "vault", READONLY_HANDLE));
        assert!(
            !uses_handle(
                "source: ctx.accounts.vault_token_account.cpi_handle(),",
                "vault",
                READONLY_HANDLE
            ),
            "a longer account name is not the account"
        );
    }

    #[test]
    fn written_fields_covers_only_the_named_account() {
        let p = prog(&format!(
            "{HEADER} pub fn go(ctx: Context<Go>) -> Result<()> {{ ctx.accounts.a.x = 1; ctx.accounts.b.y = 2; ctx.accounts.a.z = 3; Ok(()) }} }}\n\
             #[derive(Accounts)]\npub struct Go {{ #[account(mut)] pub a: Account<Alpha>, #[account(mut)] pub b: Account<Beta> }}\n\
             #[account]\npub struct Alpha {{ pub x: u64, pub z: u64 }}\n#[account]\npub struct Beta {{ pub y: u64 }}\n"
        ));
        let ep = &p.entry_points[0];
        assert_eq!(
            written_fields(ep, "a"),
            vec!["x".to_string(), "z".to_string()]
        );
        assert_eq!(written_fields(ep, "b"), vec!["y".to_string()]);
        assert!(written_fields(ep, "c").is_empty());
    }

    #[test]
    fn a_program_with_no_cpi_handle_api_is_silent_not_clean() {
        // `.to_account_info()` carries no mutability, so rules 2 and 3 cannot
        // speak: the absence of a hypothesis here is not a clean pass.
        let src = format!(
            "{HEADER} pub fn deploy(ctx: Context<Deploy>) -> Result<()> {{\n\
                 token::transfer(ctx.accounts.cpi(), 1)?;\n\
                 Ok(())\n\
             }} }}\n\
             #[derive(Accounts)]\npub struct Deploy<'info> {{ #[account(mut)] pub vault: UncheckedAccount<'info>, pub other_program: UncheckedAccount<'info> }}\n"
        );
        assert!(run(&src).is_empty(), "{:?}", run(&src));
    }
}
