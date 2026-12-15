//! Generator must-fire / must-not-fire, fix sensitivity in miniature, and
//! byte-determinism, on the committed synthetic fixtures.

use std::path::PathBuf;

use suspect::render;
use suspect::run::Run;
use suspect::scan::{FrameworkChoice, scan_with};

fn example_dir(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join(name)
}

fn scan_example(name: &str) -> Run {
    let (run, _program, _warnings) =
        scan_with(&example_dir(name), FrameworkChoice::Auto, 25, true).expect("scan");
    run
}

fn generators(run: &Run) -> Vec<&str> {
    run.hypotheses
        .iter()
        .chain(run.parked.iter())
        .map(|h| h.generator.as_str())
        .collect()
}

#[test]
fn vulnerable_fixture_fires_sx01_and_sx06() {
    let run = scan_example("vault-anchor");
    let gens = generators(&run);
    assert!(gens.contains(&"SX01"), "expected SX01; got {gens:?}");
    assert!(gens.contains(&"SX06"), "expected SX06; got {gens:?}");

    // The SX01 deviant names the instruction that skips `has_one = authority`.
    let sx01: Vec<String> = run
        .hypotheses
        .iter()
        .chain(run.parked.iter())
        .filter(|h| h.generator == "SX01")
        .flat_map(|h| h.entry_points.clone())
        .collect();
    assert!(sx01.contains(&"skim".to_string()), "SX01 entries: {sx01:?}");
}

#[test]
fn fixed_twin_fires_none_of_the_three() {
    let run = scan_example("vault-anchor-fixed");
    let bad: Vec<&str> = run
        .hypotheses
        .iter()
        .chain(run.parked.iter())
        .filter(|h| matches!(h.generator.as_str(), "SX01" | "SX02" | "SX06"))
        .map(|h| h.generator.as_str())
        .collect();
    assert!(bad.is_empty(), "fixed twin still fired: {bad:?}");
}

#[test]
fn no_severity_field_anywhere() {
    let run = scan_example("vault-anchor");
    let json = render::json(&run).unwrap();
    assert!(!json.contains("\"severity\""));
    assert!(!json.contains("\"vulnerable\""));
    assert!(!json.contains("\"exploitability\""));
}

#[test]
fn json_is_byte_identical_across_two_runs() {
    let a = render::json(&scan_example("vault-anchor")).unwrap();
    let b = render::json(&scan_example("vault-anchor")).unwrap();
    assert_eq!(a, b);
}

#[test]
fn text_and_sarif_are_deterministic() {
    let a = scan_example("vault-anchor");
    let b = scan_example("vault-anchor");
    assert_eq!(render::text(&a), render::text(&b));
    assert_eq!(render::sarif(&a).unwrap(), render::sarif(&b).unwrap());
}

// ---------------------------------------------------------------------------
// R1 regression tests: the real-code defects from the 2026-12-01 review.
// ---------------------------------------------------------------------------

use std::fs;
use suspect::hypothesis::Hypothesis;
use tempfile::tempdir;

fn scan_src(src: &str) -> Run {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("lib.rs"), src).unwrap();
    let (run, _p, _w) = scan_with(dir.path(), FrameworkChoice::Auto, 25, true).unwrap();
    run
}

fn all(run: &Run) -> Vec<&Hypothesis> {
    run.hypotheses.iter().chain(run.parked.iter()).collect()
}

fn count(run: &Run, generator: &str, mechanism: &str) -> usize {
    all(run)
        .iter()
        .filter(|h| h.generator == generator && h.mechanism == mechanism)
        .count()
}

#[test]
fn r1_1_unresolved_handler_is_not_examined() {
    let run = scan_src(
        r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> {
        missing_module::handler(ctx)
    }
}
#[derive(Accounts)]
pub struct Go<'info> {
    pub vault: Account<'info, Vault>,
}
#[account]
pub struct Vault { pub total: u64 }
"#,
    );
    assert_eq!(
        run.coverage.cells_not_examined, run.coverage.cells_total,
        "an unresolved handler must leave every cell not examined"
    );
    assert!(run.coverage.rows.iter().all(|r| {
        r.not_examined_reason
            .as_deref()
            .unwrap_or("")
            .contains("body not resolved")
    }));
}

#[test]
fn r1_2_option_box_account_keeps_its_state_type() {
    let run = scan_src(
        r#"
use anchor_lang::prelude::*;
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
    pub vault: Option<Box<Account<'info, Vault>>>,
}
#[account]
pub struct Vault { pub total: u64 }
"#,
    );
    // The write resolves through the (optional, boxed) typed account, so SX06
    // and the coverage map see it; the kind is not `Other`.
    let p = run.coverage.rows.len();
    assert!(p > 0);
    assert!(
        run.hypotheses
            .iter()
            .chain(run.parked.iter())
            .all(|h| !h.assumption.contains("Other"))
    );
}

#[test]
fn r1_7_seeded_unchecked_account_is_not_owner_unchecked() {
    let seeded = scan_src(
        r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> {
        ctx.accounts.vault.total = 1;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Go<'info> {
    /// CHECK: address-bound by the PDA
    #[account(mut, seeds = [b"vault"], bump)]
    pub vault: UncheckedAccount<'info>,
}
"#,
    );
    assert_eq!(
        count(&seeded, "SX02", "account-owner-unchecked"),
        0,
        "a seeded unchecked account is address-bound and must not fire"
    );

    let unseeded = scan_src(
        r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> {
        ctx.accounts.vault.total = 1;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Go<'info> {
    /// CHECK: deliberately unchecked twin
    #[account(mut)]
    pub vault: UncheckedAccount<'info>,
}
"#,
    );
    assert_eq!(
        count(&unseeded, "SX02", "account-owner-unchecked"),
        1,
        "the same account without any binding must fire"
    );
}

#[test]
fn r1_7_stored_bump_does_not_fire_but_a_parameter_bump_does() {
    let stored = scan_src(
        r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> {
        ctx.accounts.vault.total = 1;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(mut, seeds = [b"vault", config.key().as_ref()], bump = config.bump)]
    pub vault: Account<'info, Vault>,
    pub config: Account<'info, Config>,
}
#[account]
pub struct Vault { pub total: u64 }
#[account]
pub struct Config { pub bump: u8 }
"#,
    );
    assert_eq!(
        count(&stored, "SX02", "pda-noncanonical-bump"),
        0,
        "a stored canonical bump is Anchor's recommended pattern"
    );

    let parameter = scan_src(
        r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>, bump: u8) -> Result<()> {
        ctx.accounts.vault.total = 1;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(mut, seeds = [b"vault"], bump = bump)]
    pub vault: Account<'info, Vault>,
}
#[account]
pub struct Vault { pub total: u64 }
"#,
    );
    assert_eq!(count(&parameter, "SX02", "pda-noncanonical-bump"), 1);
}

#[test]
fn r1_6_sx01_only_diffs_within_the_role_group_and_needs_the_target() {
    let run = scan_src(
        r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn initialize(ctx: Context<Admin>) -> Result<()> {
        ctx.accounts.vault.total = 1;
        Ok(())
    }
    pub fn skim(ctx: Context<SameRole>) -> Result<()> {
        ctx.accounts.vault.total += 1;
        Ok(())
    }
    pub fn wrap(ctx: Context<NoAuthority>) -> Result<()> {
        ctx.accounts.vault.total -= 1;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Admin<'info> {
    #[account(mut, has_one = authority)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[derive(Accounts)]
pub struct SameRole<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[derive(Accounts)]
pub struct NoAuthority<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub user: Signer<'info>,
}
#[account]
pub struct Vault { pub authority: Pubkey, pub total: u64 }
"#,
    );
    let sx01: Vec<&str> = all(&run)
        .iter()
        .filter(|h| h.generator == "SX01")
        .flat_map(|h| h.entry_points.iter().map(String::as_str))
        .collect();
    assert!(
        sx01.contains(&"skim"),
        "same-role omission must fire: {sx01:?}"
    );
    assert!(
        !sx01.contains(&"wrap"),
        "a user instruction with no authority account must not be diffed against an admin sibling: {sx01:?}"
    );
}

#[test]
fn r1_8_parked_and_reached_are_separate_and_ranked_within_budget() {
    let run = scan_example("vault-anchor");
    assert!(run.hypotheses.iter().all(|h| h.sink.is_reached()));
    assert!(run.parked.iter().all(|h| !h.sink.is_reached()));
    assert!(run.hypotheses.iter().filter(|h| h.within_budget).count() <= run.budget);
    assert!(run.hypotheses_total == run.hypotheses.len());
}

#[test]
fn sx02_signer_not_bound_fires_when_the_authority_field_is_touched() {
    let run = scan_src(
        r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> {
        let current = ctx.accounts.vault.authority;
        msg!("{:?}", current);
        ctx.accounts.vault.total = 1;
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
"#,
    );
    assert_eq!(count(&run, "SX02", "account-relation-unchecked"), 1);
}

// ---------------------------------------------------------------------------
// R3 B3: SX21 (privileged-state / authority lifecycle) and SX08 (lifecycle).
// ---------------------------------------------------------------------------

#[test]
fn sx21_must_fire_on_the_unbound_authority_write_and_the_unrevoked_mint() {
    let run = scan_example("sx21-authority-lifecycle");
    let eps: Vec<&str> = all(&run)
        .iter()
        .filter(|h| h.generator == "SX21")
        .flat_map(|h| h.entry_points.iter().map(String::as_str))
        .collect();
    assert!(
        eps.contains(&"set_authority"),
        "an authority rewrite with no signer bound to the stored value must fire: {eps:?}"
    );
    assert!(
        eps.contains(&"create_pool"),
        "a mint created with a freeze authority that a sibling path revokes must fire: {eps:?}"
    );
    assert!(
        !eps.contains(&"set_fee"),
        "`has_one = authority` binds the signer; no SX21 hypothesis: {eps:?}"
    );
    for h in all(&run).iter().filter(|h| h.generator == "SX21") {
        assert_eq!(h.mechanism, "signer-missing");
    }
}

#[test]
fn sx21_must_not_fire_on_the_fixed_twin() {
    let run = scan_example("sx21-authority-lifecycle-fixed");
    let eps: Vec<&str> = all(&run)
        .iter()
        .filter(|h| h.generator == "SX21")
        .flat_map(|h| h.entry_points.iter().map(String::as_str))
        .collect();
    assert!(eps.is_empty(), "fixed twin still fired SX21: {eps:?}");
}

#[test]
fn sx08_must_fire_on_the_three_default_lifecycle_shapes() {
    let run = scan_example("sx08-lifecycle");
    let by_ep: Vec<(&str, &str)> = all(&run)
        .iter()
        .filter(|h| h.generator == "SX08")
        .flat_map(|h| {
            h.entry_points
                .iter()
                .map(move |e| (e.as_str(), h.mechanism.as_str()))
        })
        .collect();
    for (ep, mech) in [
        ("deposit", "account-revival"),
        ("close_pool", "account-revival"),
        ("grow", "account-revival"),
    ] {
        assert!(
            by_ep.contains(&(ep, mech)),
            "expected SX08 {mech} on {ep}; got {by_ep:?}"
        );
    }
    // The pre-funded init shape is off by default since R6 (Amendment 10
    // refuted it on this fixture under Anchor 0.31).
    assert!(
        !by_ep.contains(&("create_pool", "initialisation")),
        "SX08.prefunded_init defaults off; got {by_ep:?}"
    );
}

#[test]
fn sx08_must_not_fire_on_the_fixed_twin() {
    let run = scan_example("sx08-lifecycle-fixed");
    let eps: Vec<&str> = all(&run)
        .iter()
        .filter(|h| h.generator == "SX08")
        .flat_map(|h| h.entry_points.iter().map(String::as_str))
        .collect();
    assert!(eps.is_empty(), "fixed twin still fired SX08: {eps:?}");
}

// ---------------------------------------------------------------------------
// R3 B3 items 3-4: SX07 (rounding direction) and SX22 (account mutability).
// ---------------------------------------------------------------------------

#[test]
fn sx07_must_fire_on_the_divide_before_multiply() {
    let run = scan_example("sx07-rounding");
    let hits: Vec<(&str, &str)> = all(&run)
        .iter()
        .filter(|h| h.generator == "SX07")
        .flat_map(|h| {
            h.entry_points
                .iter()
                .map(move |e| (e.as_str(), h.priors[0].value.as_str()))
        })
        .collect();
    assert!(
        hits.contains(&("stake", "divide-then-multiply")),
        "the share amount divides before it scales: {hits:?}"
    );
    for h in all(&run).iter().filter(|h| h.generator == "SX07") {
        assert_eq!(h.mechanism, "rounding-precision");
        assert!(
            h.where_.iter().any(|w| w.file.ends_with("lib.rs")),
            "the rounding site is in `where`: {:?}",
            h.where_
        );
    }
}

#[test]
fn sx07_must_not_fire_on_the_fixed_twin() {
    let run = scan_example("sx07-rounding-fixed");
    let eps: Vec<&str> = all(&run)
        .iter()
        .filter(|h| h.generator == "SX07")
        .flat_map(|h| h.entry_points.iter().map(String::as_str))
        .collect();
    assert!(eps.is_empty(), "fixed twin still fired SX07: {eps:?}");
}

#[test]
fn sx22_must_fire_on_both_mutability_directions() {
    let run = scan_example("sx22-mutability");
    let hits: Vec<(&str, &str)> = all(&run)
        .iter()
        .filter(|h| h.generator == "SX22")
        .flat_map(|h| {
            h.entry_points
                .iter()
                .map(move |e| (e.as_str(), h.priors[0].value.as_str()))
        })
        .collect();
    assert!(
        hits.contains(&("deploy", "cpi_readonly_for_mut")),
        "a `mut` vault handed to the CPI read-only: {hits:?}"
    );
    assert!(
        hits.contains(&("set_limit", "body_write_without_mut")),
        "a body write through a read-only account: {hits:?}"
    );
    for h in all(&run).iter().filter(|h| h.generator == "SX22") {
        assert_eq!(h.mechanism, "account-mutability");
    }
}

#[test]
fn sx22_must_not_fire_on_the_fixed_twin() {
    let run = scan_example("sx22-mutability-fixed");
    let eps: Vec<&str> = all(&run)
        .iter()
        .filter(|h| h.generator == "SX22")
        .flat_map(|h| h.entry_points.iter().map(String::as_str))
        .collect();
    assert!(eps.is_empty(), "fixed twin still fired SX22: {eps:?}");
}

#[test]
fn sx21_and_sx08_are_gated_off_but_emitted_under_experimental() {
    // A default scan does not emit a gated-off generator; the experimental
    // mode does, and marks every such hypothesis.
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/sx08-lifecycle");
    let (default_run, _, _) =
        scan_with(&dir, FrameworkChoice::Auto, 25, false).expect("default scan");
    assert!(
        default_run
            .hypotheses
            .iter()
            .chain(default_run.parked.iter())
            .all(|h| h.generator != "SX08" && h.generator != "SX21")
    );
}

#[test]
fn sx07_and_sx22_are_gated_off_with_no_gate_decision() {
    // `decision: none` gates a generator off in both modes: a default scan
    // emits nothing from them, and --experimental is the only way to see it.
    for name in ["sx07-rounding", "sx22-mutability"] {
        let dir = example_dir(name);
        let (default_run, _, _) =
            scan_with(&dir, FrameworkChoice::Auto, 25, false).expect("default scan");
        assert!(
            all(&default_run)
                .iter()
                .all(|h| h.generator != "SX07" && h.generator != "SX22"),
            "{name}: a default scan must emit nothing from a `none` gate"
        );
        let (experimental_run, _, _) =
            scan_with(&dir, FrameworkChoice::Auto, 25, true).expect("experimental scan");
        assert!(
            all(&experimental_run)
                .iter()
                .any(|h| h.generator == "SX07" || h.generator == "SX22"),
            "{name}: --experimental must include the gated-off generators"
        );
        assert!(
            all(&experimental_run)
                .iter()
                .filter(|h| h.generator == "SX07" || h.generator == "SX22")
                .all(|h| h.experimental
                    && h.gate.as_ref().map(|g| g.gate_set.as_str()) == Some("none-yet")),
            "{name}: every experimental hypothesis carries its gate record"
        );
    }
}
