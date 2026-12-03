//! SX07: rounding direction on value paths (`rounding-precision`).
//!
//! Integer arithmetic in a value path rounds, and the rounding direction
//! decides who pays for it. Two shapes, both read from the IR's arithmetic
//! sites:
//!
//! 1. **Divide before multiply.** `(a / b) * c` truncates `a / b` first and
//!    scales the truncated quotient, so the result is `floor(a / b) * c`
//!    instead of `floor(a * c / b)` and is short by up to `c - 1` units on
//!    every call. The multiplication-first form is the safe one; the order is
//!    recorded by the frontend as [`ArithKind::DivMul`].
//! 2. **Narrowing cast of a quotient.** A division result cast with `as u64`
//!    (or any integer narrower than the computed type) throws away the high
//!    bits with no check, so a value the pool owes becomes a small number
//!    silently.
//!
//! Both are hypotheses, not findings: the truncation can be intended, the
//! difference can be unclaimable, and the caller can bound the value. Each
//! hypothesis says which side the rounding favours and what would kill it.

use std::collections::BTreeMap;

use crate::facts::Facts;
use crate::hypothesis::{Evidence, Hypothesis, Prior, Status};
use crate::ir::{ArithKind, ArithSite, EntryPoint, Program};

pub fn generate(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    let mut out = Vec::new();
    out.extend(divide_before_multiply(program, facts));
    out.extend(narrowing_cast(program, facts));
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// 1. `(a / b) * c`: the truncation happens before the scale.
fn divide_before_multiply(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    if !crate::params::flag("SX07.div_before_mul") {
        return Vec::new();
    }
    let cap = crate::params::count("SX07.max_per_entry");
    let mut out = Vec::new();
    for ep in &program.entry_points {
        let sites: Vec<&ArithSite> = ep
            .arith
            .iter()
            .filter(|a| a.kind == ArithKind::DivMul)
            .collect();
        for site in capped(sites, cap) {
            let Some(h) = rounding_hypothesis(program, facts, ep, site, "divide_then_multiply")
            else {
                continue;
            };
            out.push(h);
        }
    }
    out
}

/// 2. `(.. / ..) as u64`: a quotient narrowed with an unchecked cast.
fn narrowing_cast(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    if !crate::params::flag("SX07.narrowing_cast") {
        return Vec::new();
    }
    let cap = crate::params::count("SX07.max_per_entry");
    let mut out = Vec::new();
    for ep in &program.entry_points {
        let sites: Vec<&ArithSite> = ep
            .arith
            .iter()
            .filter(|a| a.kind == ArithKind::Cast)
            .filter(|a| {
                cast_target(&a.expr).map(is_narrow_int).unwrap_or(false) && source_is_quotient(a)
            })
            .collect();
        for site in capped(sites, cap) {
            let Some(h) = rounding_hypothesis(program, facts, ep, site, "truncating_cast") else {
                continue;
            };
            out.push(h);
        }
    }
    out
}

/// At most `cap` sites per entry point, in source order. `0` means no cap.
fn capped(sites: Vec<&ArithSite>, cap: usize) -> Vec<&ArithSite> {
    let mut sites = sites;
    sites.sort_by(|a, b| {
        (&a.span.file, a.span.start, a.span.end)
            .cmp(&(&b.span.file, b.span.start, b.span.end))
            .then_with(|| a.expr.cmp(&b.expr))
    });
    if cap > 0 {
        sites.truncate(cap);
    }
    sites
}

/// The type a cast narrows to, from the recorded expression text (`x as u64`).
fn cast_target(expr: &str) -> Option<&str> {
    let tail = expr.rsplit_once(" as ")?.1;
    let ty = tail.trim();
    (!ty.is_empty()).then_some(ty)
}

/// Integer types narrower than the arithmetic that produced the value.
fn is_narrow_int(ty: &str) -> bool {
    matches!(
        ty,
        "u8" | "u16" | "u32" | "u64" | "i8" | "i16" | "i32" | "i64" | "usize" | "isize"
    )
}

/// Whether the cast's *source* is a quotient. "Contains a `/`" is not enough:
/// `div_rounding_up` is `x / y + U256::from((x % y > 0) as u8)`, and the cast
/// there is of a boolean, not of a truncated quotient. The recorded operand text
/// is re-parsed and the question is asked of the AST.
fn source_is_quotient(site: &ArithSite) -> bool {
    let Some(text) = site.operands.first() else {
        return false;
    };
    crate::frontend::syntax::quotient_in_text(text)
}

#[allow(clippy::too_many_arguments)]
fn rounding_hypothesis(
    _program: &Program,
    facts: &Facts,
    ep: &EntryPoint,
    site: &ArithSite,
    tag: &str,
) -> Option<Hypothesis> {
    let sink = facts.sink_ref(
        ep,
        None,
        "rounding site reaches no value sink and feeds none",
    );
    if crate::params::flag("SX07.require_sink") && !sink.is_reached() {
        return None;
    }
    let (assumption, inversion, falsifier, kill_conditions, prior_value) = match tag {
        "divide_then_multiply" => (
            format!(
                "`{}` assumes `(a / b) * c` equals `(a * c) / b` for the amount it computes.",
                ep.name
            ),
            format!(
                "Integer division truncates toward zero, so `{}` drops the whole remainder of `a / b` before scaling. The result is short by up to `c - 1` units on every call, and the party that receives the output of `{}` is the one that loses it; a caller can repeat the call and lose the remainder each time.",
                compact(&site.expr),
                ep.name
            ),
            format!(
                "Call `{}` with `a` smaller than `b` on a non-empty pool and compare `(a / b) * c` with `(a * c) / b`. If the two are equal on every reachable input, or the code credits the difference back, the hypothesis is dead.",
                ep.name
            ),
            vec![
                "the bootstrap or zero-divisor branch makes `b <= a` on every reachable call, so no remainder is dropped".to_string(),
                "the value is a metric or a share price scaled by a constant that divides it exactly".to_string(),
                "the multiply-first form would overflow the wider type, and rounding down first is the documented behaviour".to_string(),
            ],
            "divide-then-multiply",
        ),
        _ => {
            let ty = cast_target(&site.expr).unwrap_or("a narrower integer");
            (
                format!(
                    "`{}` assumes the quotient `{}` fits `{ty}`.",
                    ep.name,
                    compact(&site.expr)
                ),
                format!(
                    "The cast truncates the high bits instead of checking them: the quotient `{}` is silently reduced modulo `{ty}`, so the party owed that amount is paid a wrapped, much smaller number and the difference stays in the program.",
                    compact(&site.expr)
                ),
                format!(
                    "Drive `{}` with inputs that make the quotient exceed `{ty}::MAX` (a large amount, a small denominator). If the value cannot exceed the type, or a bound check rejects it before the cast, the hypothesis is dead.",
                    ep.name
                ),
                vec![
                    format!("a `require!`/`if` bound on the quotient before the `as {ty}` is not modelled as a guard"),
                    "the quotient is provably below the type's maximum on every reachable input".to_string(),
                    "the truncated value is not paid out or stored as a balance".to_string(),
                ],
                "truncating-cast",
            )
        }
    };
    let mut rank_features = BTreeMap::new();
    rank_features.insert(
        "sink_reach".to_string(),
        if sink.is_reached() { 1.0 } else { 0.0 },
    );
    Some(
        Hypothesis {
            id: String::new(),
            generator: "SX07".into(),
            mechanism: "rounding-precision".into(),
            assumption,
            inversion,
            where_: super::spans_with(ep, std::slice::from_ref(&site.span)),
            entry_points: vec![ep.name.clone()],
            attacker_capability: format!(
                "a caller who can choose the amount and repeat the call on `{}`",
                ep.name
            ),
            sink,
            evidence: vec![
                Evidence {
                    claim: format!("`{}` computes `{}`", ep.name, compact(&site.expr)),
                    span: site.span.clone(),
                },
                Evidence {
                    claim: format!("the rounding order is `{prior_value}` and no round-up or remainder carry is applied"),
                    span: site.span.clone(),
                },
            ],
            falsifier,
            kill_conditions,
            priors: vec![Prior {
                name: "rounding_direction".into(),
                value: prior_value.into(),
                note: "who the truncation favours".into(),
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

/// Whitespace-collapsed expression text for one-line evidence.
fn compact(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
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
                        .find(|p| p.name == "rounding_direction")
                        .map(|p| p.value.clone())
                        .unwrap_or_default(),
                )
            })
            .collect()
    }

    const HEADER: &str =
        "use anchor_lang::prelude::*;\n#[program]\npub mod demo {\n use super::*;\n";

    /// A stake instruction whose share minting divides before it multiplies,
    /// reached through a helper and a method chain (`stake_v2::utils` shape).
    fn vulnerable() -> String {
        format!(
            "{HEADER} pub fn stake(ctx: Context<Stake>, amount: u64) -> Result<()> {{\n\
                 let out = share_value(amount, ctx.accounts.pool.total, ctx.accounts.pool.supply)?;\n\
                 ctx.accounts.pool.minted = out;\n\
                 token::transfer(ctx.accounts.cpi(), amount)?;\n\
                 Ok(())\n\
             }} }}\n\
             pub fn share_value(a: u64, total: u64, supply: u64) -> Result<u64> {{\n\
                 let out = (a as u128).checked_div(total as u128).ok_or(E::Bad)?.checked_mul(supply as u128).ok_or(E::Bad)?;\n\
                 u64::try_from(out).map_err(|_| E::Bad.into())\n\
             }}\n\
             #[derive(Accounts)]\npub struct Stake<'info> {{ #[account(mut)] pub pool: Account<'info, Pool>, #[account(mut)] pub user: Signer<'info>, #[account(mut)] pub vault: SystemAccount<'info> }}\n\
             #[account]\npub struct Pool {{ pub total: u64, pub supply: u64, pub minted: u64 }}\n\
             #[error_code]\npub enum E {{ #[msg(\"bad\")] Bad }}\n"
        )
    }

    // R5 §3.2: `compact` collapses whitespace in the evidence text; the claim
    // must carry the expression exactly once, with single spaces.
    #[test]
    fn the_evidence_quotes_the_expression_with_collapsed_whitespace() {
        let out = run(&vulnerable());
        let claims: Vec<&str> = out
            .iter()
            .flat_map(|h| h.evidence.iter())
            .map(|e| e.claim.as_str())
            .filter(|c| c.contains("computes"))
            .collect();
        assert_eq!(claims.len(), 1, "{claims:?}");
        assert!(claims[0].starts_with("`stake` computes `"), "{}", claims[0]);
        assert!(!claims[0].contains("  "), "{}", claims[0]);
        assert!(!claims[0].contains("xyzzy"), "{}", claims[0]);
        assert_eq!(compact("a   b\n c"), "a b c");
        assert!(!compact("x").is_empty());
    }

    // R5 §3.2: a narrow cast whose source is not a quotient is not the shape;
    // `narrow && quotient` must stay a conjunction.
    #[test]
    fn a_narrow_cast_of_a_non_quotient_does_not_fire() {
        let src = format!(
            "{HEADER} pub fn stake(ctx: Context<Stake>, amount: u64) -> Result<()> {{\n\
                 let out = (amount + 7) as u32;\n\
                 ctx.accounts.pool.minted = out as u64;\n\
                 token::transfer(ctx.accounts.cpi(), amount)?;\n\
                 Ok(())\n\
             }} }}\n\
             #[derive(Accounts)]\npub struct Stake<'info> {{ #[account(mut)] pub pool: Account<'info, Pool> }}\n\
             #[account]\npub struct Pool {{ pub minted: u64 }}\n"
        );
        assert!(run(&src).is_empty(), "{:?}", run(&src));
        let quotient = src.replace("(amount + 7) as u32", "(amount / 7) as u32");
        assert_ne!(quotient, src);
        assert_eq!(run(&quotient).len(), 1, "the quotient source is the shape");
    }

    #[test]
    fn a_divide_then_multiply_on_a_value_path_fires() {
        assert_eq!(
            shapes(&run(&vulnerable())),
            vec![("stake".into(), "divide-then-multiply".into())]
        );
    }

    #[test]
    fn the_multiply_first_form_does_not_fire() {
        let fixed = vulnerable().replace(
            ".checked_div(total as u128).ok_or(E::Bad)?.checked_mul(supply as u128)",
            ".checked_mul(supply as u128).ok_or(E::Bad)?.checked_div(total as u128)",
        );
        assert_ne!(fixed, vulnerable(), "the fixture line moved");
        assert!(
            run(&fixed).is_empty(),
            "multiply-then-divide is the safe order: {:?}",
            run(&fixed)
        );
    }

    #[test]
    fn the_binary_operator_form_is_seen() {
        let src = format!(
            "{HEADER} pub fn pay(ctx: Context<Pay>, a: u64, b: u64, c: u64) -> Result<()> {{\n\
                 let out = (a / b) * c;\n\
                 ctx.accounts.pool.total = out;\n\
                 token::transfer(ctx.accounts.cpi(), out)?;\n\
                 Ok(())\n\
             }} }}\n\
             #[derive(Accounts)]\npub struct Pay<'info> {{ #[account(mut)] pub pool: Account<'info, Pool>, #[account(mut)] pub user: Signer<'info> }}\n\
             #[account]\npub struct Pool {{ pub total: u64 }}\n"
        );
        let out = run(&src);
        assert_eq!(
            shapes(&out),
            vec![("pay".into(), "divide-then-multiply".into())]
        );
    }

    #[test]
    fn a_narrowing_cast_of_a_quotient_fires_and_a_checked_conversion_does_not() {
        let narrow = format!(
            "{HEADER} pub fn pay(ctx: Context<Pay>, a: u64, b: u64) -> Result<()> {{\n\
                 let out = ((a as u128) / (b as u128)) as u64;\n\
                 ctx.accounts.pool.total = out;\n\
                 token::transfer(ctx.accounts.cpi(), out)?;\n\
                 Ok(())\n\
             }} }}\n\
             #[derive(Accounts)]\npub struct Pay<'info> {{ #[account(mut)] pub pool: Account<'info, Pool>, #[account(mut)] pub user: Signer<'info> }}\n\
             #[account]\npub struct Pool {{ pub total: u64 }}\n"
        );
        assert_eq!(
            shapes(&run(&narrow)),
            vec![("pay".into(), "truncating-cast".into())]
        );

        let checked = narrow.replace(
            "((a as u128) / (b as u128)) as u64",
            "u64::try_from((a as u128) / (b as u128)).map_err(|_| E::Bad)?",
        );
        assert_ne!(checked, narrow);
        assert!(
            run(&checked).is_empty(),
            "a checked conversion is not a narrowing cast: {:?}",
            run(&checked)
        );
    }

    #[test]
    fn a_widening_cast_is_not_a_narrowing_cast() {
        // The vulnerable fixture widens with `as u128` on every operand; none of
        // those casts is a narrowing cast, so only rule 1 may fire.
        let out = run(&vulnerable());
        assert!(
            out.iter()
                .all(|h| h.priors[0].value == "divide-then-multiply"),
            "a widening `as u128` is not a narrowing cast: {out:?}"
        );
    }

    #[test]
    fn a_site_without_a_sink_is_skipped_when_the_sink_is_required() {
        let src = format!(
            "{HEADER} pub fn pay(ctx: Context<Pay>, a: u64, b: u64, c: u64) -> Result<()> {{\n\
                 ctx.accounts.pool.total = (a / b) * c;\n\
                 Ok(())\n\
             }} }}\n\
             #[derive(Accounts)]\npub struct Pay<'info> {{ #[account(mut)] pub pool: Account<'info, Pool> }}\n\
             #[account]\npub struct Pool {{ pub total: u64 }}\n"
        );
        assert!(
            run(&src).is_empty(),
            "no value sink on the path, and the sink is required: {:?}",
            run(&src)
        );
    }

    #[test]
    fn the_cast_readers_are_closed_lists() {
        assert_eq!(cast_target("(a / b) as u64"), Some("u64"));
        assert_eq!(cast_target("x as u128"), Some("u128"));
        assert_eq!(cast_target("u64::try_from(x)"), None);
        assert_eq!(cast_target("as"), None);
        assert!(is_narrow_int("u64"));
        assert!(is_narrow_int("i8"));
        assert!(!is_narrow_int("u128"));
        assert!(!is_narrow_int("f64"));
        assert!(!is_narrow_int("Pubkey"));
    }

    #[test]
    fn the_source_is_a_quotient_reader_reads_the_operand() {
        let site = ArithSite {
            kind: ArithKind::Cast,
            expr: "(a / b) as u64".into(),
            lhs: None,
            operands: vec!["a / b".into(), "u64".into()],
            span: crate::span::Span::new("src/lib.rs", 1, 1),
        };
        assert!(source_is_quotient(&site));
        let plain = ArithSite {
            operands: vec!["a * b".into(), "u64".into()],
            ..site.clone()
        };
        assert!(!source_is_quotient(&plain));
        // `div_rounding_up` in raydium-clmm: the cast is of a boolean, and the
        // expression merely *contains* a division. Not this shape.
        let found_in_rounding_up = ArithSite {
            operands: vec!["x % y > U256 :: default ()".into(), "u8".into()],
            ..site.clone()
        };
        assert!(!source_is_quotient(&found_in_rounding_up));
        let empty = ArithSite {
            operands: Vec::new(),
            expr: "x as u64".into(),
            ..site
        };
        assert!(!source_is_quotient(&empty));
    }

    #[test]
    fn a_multiplication_of_a_sum_that_contains_a_division_does_not_fire() {
        // marginfi-v2 `bank.rs`: `price * (1 + bps / 10_000)` scales a sum, not a
        // rounded quotient. The recorded site must not exist at all.
        let src = format!(
            "{HEADER} pub fn pay(ctx: Context<Pay>, price: u64, bps: u64) -> Result<()> {{\n\
                 let capped = price * (1 + bps / 10_000);\n\
                 ctx.accounts.pool.total = capped;\n\
                 token::transfer(ctx.accounts.cpi(), capped)?;\n\
                 Ok(())\n\
             }} }}\n\
             #[derive(Accounts)]\npub struct Pay<'info> {{ #[account(mut)] pub pool: Account<'info, Pool>, #[account(mut)] pub user: Signer<'info> }}\n\
             #[account]\npub struct Pool {{ pub total: u64 }}\n"
        );
        let p = prog(&src);
        assert!(
            !p.entry_points[0]
                .arith
                .iter()
                .any(|a| a.kind == ArithKind::DivMul),
            "the quotient is inside an added term: {:?}",
            p.entry_points[0].arith
        );
        assert!(run(&src).is_empty(), "{:?}", run(&src));
    }

    #[test]
    fn the_per_entry_point_cap_trims_in_source_order() {
        let sites: Vec<ArithSite> = (0..3)
            .map(|i| ArithSite {
                kind: ArithKind::DivMul,
                expr: format!("(a / b) * c{i}"),
                lhs: None,
                operands: vec![],
                span: crate::span::Span::new("src/lib.rs", i + 1, i + 1),
            })
            .collect();
        let all: Vec<&ArithSite> = sites.iter().collect();
        assert_eq!(capped(all.clone(), 0).len(), 3, "0 means no cap");
        let two = capped(all, 2);
        assert_eq!(two.len(), 2);
        assert_eq!(two[0].span.start, 1, "source order is kept");
        assert_eq!(two[1].span.start, 2);
    }
}
