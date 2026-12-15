//! SX08: lifecycle and initialisation (`initialisation`).
//!
//! Three IR-visible lifecycle shapes, one hypothesis each:
//!
//! 1. **`init_if_needed` reinitialisation.** An account can be re-initialised
//!    by a later call; if it holds an authority or a balance, the second call
//!    resets it.
//! 2. **Pre-funded `init` (squatting).** `init` on a PDA whose lamports are not
//!    constrained to zero: anyone can send lamports to the address first, so the
//!    account exists and the create fails (a griefing lock-out), or a
//!    program-written `init` overwrites state a squatter funded.
//! 3. **Close with a live re-init path.** An instruction closes an account and
//!    another instruction (or the same one) can `init` the same state type in
//!    the same program, with no body write to the account before the close:
//!    the classic revival pair. (Anchor >= 0.29 zeroes closed data, which is the
//!    documented false-negative direction of this rule.)
//! 4. **`realloc` with no write.** The account grows and the new bytes are
//!    whatever the runtime left there; the instruction writes nothing.
//!
//! Everything here reads account constraints and body write sets. Nothing
//! guesses a value.

use std::collections::BTreeMap;

use crate::facts::Facts;
use crate::hypothesis::{Evidence, Hypothesis, Prior, Status};
use crate::ir::{AccountParam, Constraint, EntryPoint, InitMode, Program};

pub fn generate(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    let mut out = Vec::new();
    out.extend(init_if_needed(program, facts));
    out.extend(prefunded_init(program, facts));
    out.extend(close_with_reinit(program, facts));
    out.extend(realloc_without_write(program, facts));
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// 1. `init_if_needed`: a second call re-initialises an existing account.
fn init_if_needed(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    if !crate::params::flag("SX08.init_if_needed") {
        return Vec::new();
    }
    let mut out = Vec::new();
    for ep in &program.entry_points {
        for a in &ep.accounts {
            if !a.has(|c| {
                matches!(
                    c,
                    Constraint::Init {
                        mode: InitMode::InitIfNeeded
                    }
                )
            }) {
                continue;
            }
            let ty = a.state_type().unwrap_or("(untyped)").to_string();
            out.push(
                make(
                    program,
                    facts,
                    ep,
                    a,
                    "account-revival",
                    format!("`{}` is initialised only if needed", a.name),
                    format!(
                        "`{}` assumes an account it finds already initialised is the one it expects.",
                        ep.name
                    ),
                    format!(
                        "A caller who already controls an initialised `{}` calls `{}` again; the initialisation block runs a second time over state that is already in use, so authority, balances or counters reset to the call's values.",
                        ty, ep.name
                    ),
                    format!(
                        "Call `{}` twice on the same `{}` with different authority arguments and read the account after each call. If the second call is rejected, or changes nothing an attacker controls, the hypothesis is dead.",
                        ep.name, a.name
                    ),
                    vec![
                        format!("the second call cannot reach the initialisation block (`{}` requires a fresh account)", ep.name),
                        "the field re-set on the second call is not attacker-chosen".to_string(),
                    ],
                    "init_if_needed",
                ),
            );
        }
    }
    out
}

/// 2. Pre-funded `init` on a PDA: no lamport constraint.
///
/// Off by default since R6 (SX08.prefunded_init = 0): Anchor's init takes a
/// transfer/allocate/assign path when the address already holds lamports, so
/// the create does not fail. Route L refuted this shape on the committed
/// fixture under Amendment 10 (eval/results/confirm-a10-fixtures-r6.json).
fn prefunded_init(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    if !crate::params::flag("SX08.prefunded_init") {
        return Vec::new();
    }
    prefunded_init_shapes(program, facts)
}

fn prefunded_init_shapes(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    let mut out = Vec::new();
    for ep in &program.entry_points {
        for a in &ep.accounts {
            if !a.has(|c| {
                matches!(
                    c,
                    Constraint::Init {
                        mode: InitMode::Init
                    }
                )
            }) {
                continue;
            }
            // Only a PDA can be pre-funded without its keypair being held:
            // `init` on a keypair-signed account cannot be squatted.
            if !a.has(|c| matches!(c, Constraint::Seeds { .. })) {
                continue;
            }
            if lamports_constrained(a) {
                continue;
            }
            out.push(
                make(
                    program,
                    facts,
                    ep,
                    a,
                    "initialisation",
                    format!("`{}` is created at a deterministic address", a.name),
                    format!(
                        "`{}` assumes the account at the derived address does not exist yet.",
                        ep.name
                    ),
                    format!(
                        "Anyone can transfer lamports to the derived address of `{}` before `{}` is called; the account then exists with no data, the system-program create fails, and the pool can never be initialised at that address (a griefing lock-out), or the second initialiser inherits an account a squatter funded.",
                        a.name, ep.name
                    ),
                    format!(
                        "Send 1 lamport to the PDA of `{}`, then call `{}`. If it succeeds, or rejects with a message that shows the lamports were checked, the hypothesis is dead.",
                        a.name, ep.name
                    ),
                    vec![
                        format!("the create in `{}` checks that the target holds no lamports", ep.name),
                        "the address is not attacker-derivable (it includes a secret seed)".to_string(),
                    ],
                    "prefunded_init",
                ),
            );
        }
    }
    out
}

fn lamports_constrained(a: &AccountParam) -> bool {
    a.constraints.iter().any(|c| match c {
        Constraint::Constraint { expr } => {
            let compact: String = expr.chars().filter(|c| !c.is_whitespace()).collect();
            compact.contains("lamports")
        }
        Constraint::Other { name, value } => {
            name.to_ascii_lowercase().contains("lamport")
                || value.to_ascii_lowercase().contains("lamport")
        }
        _ => false,
    })
}

/// 3. A close whose state type some instruction can `init`, with no write.
fn close_with_reinit(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    if !crate::params::flag("SX08.close_reinit") {
        return Vec::new();
    }
    let mut inittable: BTreeMap<String, &EntryPoint> = BTreeMap::new();
    for ep in &program.entry_points {
        for a in &ep.accounts {
            if a.has(|c| matches!(c, Constraint::Init { .. }))
                && let Some(ty) = a.state_type()
            {
                inittable.entry(ty.to_string()).or_insert(ep);
            }
        }
    }
    let mut out = Vec::new();
    for ep in &program.entry_points {
        for a in &ep.accounts {
            if !a.has(|c| matches!(c, Constraint::Close)) {
                continue;
            }
            let Some(ty) = a.state_type() else { continue };
            let Some(init_ep) = inittable.get(ty) else {
                continue;
            };
            if writes_account(ep, &a.name) {
                continue;
            }
            out.push(
                make(
                    program,
                    facts,
                    ep,
                    a,
                    "account-revival",
                    format!("`{}` is closed without a body write", a.name),
                    format!(
                        "`{}` assumes a closed `{}` cannot be revived at the same address.",
                        ep.name, ty
                    ),
                    format!(
                        "`{}` closes `{}` and `{}` can initialise a `{}` at the same address in a later instruction of the same transaction, so the closed account is revived with a fresh discriminator and the rent is re-locked by the attacker rather than the program.",
                        ep.name, a.name, init_ep.name, ty
                    ),
                    format!(
                        "In one transaction, call `{}` and then `{}` on the same `{}`, and check whether the second call re-creates the account. If it fails, or the account data stays zeroed, the hypothesis is dead.",
                        ep.name, init_ep.name, a.name
                    ),
                    vec![
                        "the runtime zeroes the closed account and the discriminator cannot be written by an attacker".to_string(),
                        format!("`{}` is not reachable after `{}` in one transaction", init_ep.name, ep.name),
                    ],
                    "close_without_zeroing",
                ),
            );
        }
    }
    out
}

/// 4. `realloc` with no write in the same instruction.
fn realloc_without_write(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    if !crate::params::flag("SX08.realloc") {
        return Vec::new();
    }
    let mut out = Vec::new();
    for ep in &program.entry_points {
        for a in &ep.accounts {
            if !a.has(|c| matches!(c, Constraint::Realloc { .. })) {
                continue;
            }
            if writes_account(ep, &a.name) {
                continue;
            }
            let ty = a.state_type().unwrap_or("(untyped)").to_string();
            out.push(
                make(
                    program,
                    facts,
                    ep,
                    a,
                    "account-revival",
                    format!("`{}` is reallocated with no write", a.name),
                    format!(
                        "`{}` assumes the bytes a realloc of `{}` adds are zero.",
                        ep.name, a.name
                    ),
                    format!(
                        "`{}` grows `{}` and never writes the new bytes; if the runtime leaves them non-zero, fields read past the old length take attacker-influenced values.",
                        ep.name, ty
                    ),
                    format!(
                        "Grow `{}` through `{}` with non-zero bytes at the new length (a previous realloc by another path), then read the new fields. If they are always zero, the hypothesis is dead.",
                        a.name, ep.name
                    ),
                    vec![
                        "the runtime zeroes the new bytes on realloc".to_string(),
                        "the new length is a constant and the fields are written elsewhere".to_string(),
                    ],
                    "realloc_without_zero_init",
                ),
            );
        }
    }
    out
}

fn writes_account(ep: &EntryPoint, account: &str) -> bool {
    ep.writes.iter().any(|w| w.account == account)
}

#[allow(clippy::too_many_arguments)]
fn make(
    _program: &Program,
    facts: &Facts,
    ep: &EntryPoint,
    a: &AccountParam,
    mechanism: &str,
    assumption: String,
    assumption2: String,
    inversion: String,
    falsifier: String,
    kill_conditions: Vec<String>,
    tag: &str,
) -> Hypothesis {
    let ty = a.state_type().map(str::to_string);
    let sink = facts.sink_ref(
        ep,
        ty.as_deref(),
        "lifecycle path reaches no value sink and feeds none",
    );
    let mut rank_features = BTreeMap::new();
    rank_features.insert(
        "sink_reach".to_string(),
        if sink.is_reached() { 1.0 } else { 0.0 },
    );
    Hypothesis {
        id: String::new(),
        generator: "SX08".into(),
        mechanism: mechanism.into(),
        assumption: format!("{assumption}; {assumption2}"),
        inversion,
        where_: super::spans_with(ep, std::slice::from_ref(&a.span)),
        entry_points: vec![ep.name.clone()],
        attacker_capability: format!(
            "a caller able to reach `{}` with the `{}` account in the required state",
            ep.name, a.name
        ),
        sink,
        evidence: vec![
            Evidence {
                claim: format!("`{}` has the `{}` lifecycle shape", a.name, tag),
                span: a.span.clone(),
            },
            Evidence {
                claim: format!("`{}` is the instruction that carries it", ep.name),
                span: ep.span.clone(),
            },
        ],
        falsifier,
        kill_conditions,
        priors: vec![Prior {
            name: "lifecycle_shape".into(),
            value: tag.to_string(),
            note: String::new(),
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
    .with_stable_id()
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
                        .find(|p| p.name == "lifecycle_shape")
                        .map(|p| p.value.clone())
                        .unwrap_or_default(),
                )
            })
            .collect()
    }

    const HEADER: &str =
        "use anchor_lang::prelude::*;\n#[program]\npub mod demo {\n use super::*;\n";

    #[test]
    fn init_if_needed_fires_and_init_does_not() {
        let needed = format!(
            "{HEADER} pub fn go(ctx: Context<Go>) -> Result<()> {{ ctx.accounts.v.total = 1; Ok(()) }} }}\n\
             #[derive(Accounts)]\npub struct Go<'info> {{ #[account(init_if_needed, payer = payer, space = 16)] pub v: Account<'info, V>, #[account(mut)] pub payer: Signer<'info> }}\n\
             #[account]\npub struct V {{ pub total: u64 }}\n"
        );
        assert_eq!(
            shapes(&run(&needed)),
            vec![("go".into(), "init_if_needed".into())]
        );

        let plain = needed.replace("init_if_needed", "init");
        let out = run(&plain);
        assert!(
            out.iter()
                .all(|h| !h.assumption.contains("initialised only if needed")),
            "a plain `init` is not a reinitialisation: {out:?}"
        );
    }

    #[test]
    fn a_prefundable_pda_init_fires_unless_lamports_are_checked() {
        let prefundable = format!(
            "{HEADER} pub fn go(ctx: Context<Go>) -> Result<()> {{ Ok(()) }} }}\n\
             #[derive(Accounts)]\npub struct Go<'info> {{ #[account(init, payer = payer, space = 16, seeds = [b\"v\"], bump)] pub v: Account<'info, V>, #[account(mut)] pub payer: Signer<'info> }}\n\
             #[account]\npub struct V {{ pub total: u64 }}\n"
        );
        // Off by default (R6, Amendment 10 refutation): the full generator is silent.
        assert!(
            run(&prefundable).is_empty(),
            "SX08.prefunded_init defaults off"
        );

        let shape = |src: &str| {
            let p = prog(src);
            let f = Facts::build(&p);
            prefunded_init_shapes(&p, &f)
        };
        let out = shape(&prefundable);
        assert_eq!(shapes(&out), vec![("go".into(), "prefunded_init".into())]);

        let guarded = prefundable.replace("bump)]", "bump, constraint = v.lamports == 0)]");
        assert!(
            shape(&guarded).is_empty(),
            "a lamport guard removes the pre-funding shape"
        );

        let signed = prefundable.replace(", seeds = [b\"v\"], bump", "");
        assert!(
            shape(&signed).is_empty(),
            "a keypair-signed account cannot be squatted"
        );
    }

    #[test]
    fn a_close_only_fires_when_the_same_type_can_be_reinitialised() {
        let paired = format!(
            "{HEADER} pub fn make(ctx: Context<Make>) -> Result<()> {{ Ok(()) }}\n\
             pub fn shut(ctx: Context<Shut>) -> Result<()> {{ Ok(()) }} }}\n\
             #[derive(Accounts)]\npub struct Make<'info> {{ #[account(init, payer = payer, space = 16)] pub v: Account<'info, V>, #[account(mut)] pub payer: Signer<'info> }}\n\
             #[derive(Accounts)]\npub struct Shut<'info> {{ #[account(mut, close = payer)] pub v: Account<'info, V>, #[account(mut)] pub payer: Signer<'info> }}\n\
             #[account]\npub struct V {{ pub total: u64 }}\n"
        );
        let out = run(&paired);
        assert!(
            out.iter()
                .any(|h| h.entry_points == vec!["shut".to_string()]),
            "close + a live init of the same type is the revival pair: {out:?}"
        );

        let no_init = paired.replace("pub fn make(ctx: Context<Make>) -> Result<()> { Ok(()) }", "pub fn make(ctx: Context<Shut>) -> Result<()> { Ok(()) }").replace("#[derive(Accounts)]\npub struct Make<'info> { #[account(init, payer = payer, space = 16)] pub v: Account<'info, V>, #[account(mut)] pub payer: Signer<'info>, pub system_program: Program<'info, System> }", "");
        assert!(
            run(&no_init).is_empty(),
            "no init of the closed type means no revival: {no_init}"
        );
    }

    #[test]
    fn realloc_fires_only_without_a_write() {
        let bare = format!(
            "{HEADER} pub fn grow(ctx: Context<Grow>) -> Result<()> {{ Ok(()) }} }}\n\
             #[derive(Accounts)]\npub struct Grow<'info> {{ #[account(mut, realloc = 32, realloc::payer = payer)] pub v: Account<'info, V>, #[account(mut)] pub payer: Signer<'info> }}\n\
             #[account]\npub struct V {{ pub total: u64 }}\n"
        );
        assert_eq!(
            shapes(&run(&bare)),
            vec![("grow".into(), "realloc_without_zero_init".into())]
        );

        let written = bare.replace(
            "Result<()> { Ok(()) }",
            "Result<()> { ctx.accounts.v.total = 0; Ok(()) }",
        );
        assert!(run(&written).is_empty(), "a write covers the new bytes");
    }

    #[test]
    fn the_lamport_guard_reader_looks_at_constraints_and_other() {
        let p = prog(&format!(
            "{HEADER} pub fn go(ctx: Context<Go>) -> Result<()> {{ Ok(()) }} }}\n\
             #[derive(Accounts)]\npub struct Go<'info> {{ #[account(init, payer = payer, space = 16, seeds = [b\"v\"], bump, constraint = v.lamports == 0)] pub v: Account<'info, V>, #[account(mut)] pub payer: Signer<'info> }}\n\
             #[account]\npub struct V {{ pub total: u64 }}\n"
        ));
        let ep = &p.entry_points[0];
        let v = ep.accounts.iter().find(|a| a.name == "v").unwrap();
        assert!(lamports_constrained(v));
        let payer = ep.accounts.iter().find(|a| a.name == "payer").unwrap();
        assert!(!lamports_constrained(payer));
    }

    /// An account constraint this build does not model by name still carries
    /// its text, and a lamport guard is recognised on either side of it.
    fn other_constraint(name: &str, value: &str) -> AccountParam {
        AccountParam {
            name: "v".into(),
            kind: crate::ir::AccountKind::Typed { ty: "V".into() },
            writable: true,
            optional: false,
            constraints: vec![Constraint::Other {
                name: name.into(),
                value: value.into(),
            }],
            span: crate::span::Span::new("src/lib.rs", 1, 1),
        }
    }

    #[test]
    fn a_lamport_guard_in_an_unmodelled_constraint_is_read() {
        assert!(lamports_constrained(&other_constraint("lamports", "0")));
        assert!(lamports_constrained(&other_constraint(
            "custom",
            "v.lamports == 0"
        )));
        assert!(!lamports_constrained(&other_constraint("space", "16")));
    }
}
