//! SX01: constraint lattice, cross-instruction consistency diff (core novelty).
//!
//! For each logical account, compute the enforced relation set in every
//! instruction that touches it (review R1-3's lattice), then diff within a
//! signer-role group: instruction X enforces `vault.authority == authority`,
//! sibling instruction Y writes `vault` and does not.
//!
//! Relevance (review R1-6): a hypothesis needs the omitted relation's target
//! account to be present in this instruction. A user instruction is never
//! compared with an admin-gated sibling, and an account already bound by a
//! seed that includes the target key is treated as bound. This is what removes
//! the `wrap`/`sync` and `close_position` classes of false positive.

use std::collections::{BTreeMap, BTreeSet};

use crate::facts::Facts;
use crate::hypothesis::{Evidence, Hypothesis, Prior, Status};
use crate::ir::{Constraint, Program};
use crate::relations::{self, InstructionRelations, Relation};

pub fn generate(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    let rels = relations::build(program);

    // Only fields some instruction declares with an explicit Anchor `has_one`
    // are SX01 candidates. A body-only equality (e.g. `require!(member.key()
    // == batch.creator)`) is a local check, not a relation every writer of the
    // account must re-check (review E4).
    let mut declared: BTreeSet<String> = BTreeSet::new();
    for r in &rels {
        for a in &r.accounts {
            declared.extend(a.has_one.iter().cloned());
        }
    }

    // (entry point index, state type) -> enforced relations
    let mut enforced: BTreeMap<(usize, String), BTreeSet<Relation>> = BTreeMap::new();
    for (i, r) in rels.iter().enumerate() {
        for a in &r.accounts {
            if let Some(t) = &a.state_type {
                for rel in &a.relations {
                    enforced
                        .entry((i, t.clone()))
                        .or_default()
                        .insert(rel.clone());
                }
            }
        }
    }

    let mut out = Vec::new();
    // R3 B2.2: per-state-type emission cap (`SX01.max_per_group`).
    let mut per_group: BTreeMap<String, usize> = BTreeMap::new();
    for (i, ep) in program.entry_points.iter().enumerate() {
        // State types this entry point writes through a writable, typed,
        // non-init account. `init` establishes the relation; it is not a write
        // that should have to re-check it.
        let mut written: BTreeSet<String> = BTreeSet::new();
        for a in &ep.accounts {
            if a.writable
                && !a.has(|c| matches!(c, Constraint::Init { .. }))
                && let Some(t) = a.state_type()
            {
                written.insert(t.to_string());
            }
        }

        for t in &written {
            // Candidate relations enforced anywhere on this state type.
            let mut candidates: BTreeSet<Relation> = BTreeSet::new();
            for ((_, ty), set) in &enforced {
                if ty == t {
                    candidates.extend(set.iter().cloned());
                }
            }

            for rel in candidates {
                let Relation::FieldEq { field, target } = &rel else {
                    continue;
                };
                // A candidate is an explicit `has_one`, or a field whose name
                // marks it as an authority. A body-only equality on an
                // unrelated field (`batch.creator`, `list_state.get_x()`) is
                // not a relation every writer must re-check (review E4).
                if !declared.contains(field) && !relations::is_authority_name(field) {
                    continue;
                }
                if enforced
                    .get(&(i, t.clone()))
                    .map(|s| s.contains(&rel))
                    .unwrap_or(false)
                    || rels[i].accounts.iter().any(|a| {
                        a.state_type.as_deref() == Some(t.as_str()) && a.established.contains(&rel)
                    })
                {
                    continue;
                }
                // The field is bound to *some* account on this path (e.g. a
                // direction-dependent `token_vault_0 == input_vault ||
                // token_vault_1 == output_vault`). The specific sibling target
                // is then not a missing binding.
                if enforced
                    .get(&(i, t.clone()))
                    .map(|s| {
                        s.iter()
                            .any(|r| matches!(r, Relation::FieldEq { field: f, .. } if f == field))
                    })
                    .unwrap_or(false)
                {
                    continue;
                }
                // The account may already be bound by a seed that includes the
                // relation target, by an address equality, or by being itself
                // address-/seed-bound (review D5; reader findings).
                if bound_another_way(&rels[i], t, target) {
                    continue;
                }
                if rels[i]
                    .account(target)
                    .map(|a| a.address_checked || a.seeded)
                    .unwrap_or(false)
                {
                    continue;
                }
                // Relevance: the target account must be passed by this
                // instruction. A sibling's relation about an account this
                // instruction never sees is not an omission it can fix.
                let target_param = ep.accounts.iter().find(|a| &a.name == target);
                if target_param.is_none() && crate::params::flag("SX01.require_target_present") {
                    continue;
                }
                let target_span = target_param
                    .map(|p| p.span.clone())
                    .unwrap_or_else(|| ep.span.clone());
                // A relation the state account has with itself (`pool_id ==
                // pool_state.key()`) is a self-consistency check, not a
                // cross-account binding.
                let state_account = ep
                    .accounts
                    .iter()
                    .find(|a| a.writable && a.state_type() == Some(t.as_str()));
                if state_account.map(|a| &a.name) == Some(target) {
                    continue;
                }
                // If the target is already bound by some relation on another
                // account in this instruction (e.g. `rebalance_order.has_one =
                // marginfi_account`), the binding exists through that chain.
                if target_bound_elsewhere(&rels[i], target) {
                    continue;
                }
                // A symmetric pair (`A.record == record.key()` and
                // `record.account == account.key()`) is one binding written
                // from either side.
                if let Some(state_account) = state_account
                    && rels[i].accounts.iter().any(|a| {
                        a.name != state_account.name
                            && a.relations.contains(&Relation::FieldEq {
                                field: state_account.name.clone(),
                                target: state_account.name.clone(),
                            })
                    })
                {
                    continue;
                }

                // Same role group only.
                let siblings: Vec<(usize, crate::span::Span)> = (0..program.entry_points.len())
                    .filter(|j| *j != i)
                    .filter(|j| same_role(&rels, i, *j))
                    .filter(|j| {
                        enforced
                            .get(&(*j, t.clone()))
                            .map(|s| s.contains(&rel))
                            .unwrap_or(false)
                    })
                    .map(|j| {
                        let span = program.entry_points[j]
                            .accounts
                            .iter()
                            .find(|a| a.state_type() == Some(t.as_str()))
                            .map(|a| a.span.clone())
                            .unwrap_or_else(|| program.entry_points[j].span.clone());
                        (j, span)
                    })
                    .collect();
                if siblings.is_empty() {
                    continue;
                }

                let group_size = role_group_size(&rels, i);
                let share = siblings.len() as f64 / group_size.max(1) as f64;
                let sink = facts.sink_ref_field(
                    ep,
                    Some(t),
                    Some(field),
                    "instruction writes the account but reaches no value sink and feeds none",
                );
                // R3 B2.2: named, documented filters. Defaults are today's
                // behaviour, so the parameter set can only widen or narrow it.
                if share < crate::params::get("SX01.sibling_share_min") {
                    continue;
                }
                if crate::params::flag("SX01.require_sink") && !sink.is_reached() {
                    continue;
                }
                let cap = crate::params::count("SX01.max_per_group");
                if cap > 0 && *per_group.entry(t.clone()).or_insert(0) >= cap {
                    continue;
                }
                *per_group.entry(t.clone()).or_insert(0) += 1;

                let mut evidence = vec![
                    Evidence {
                        claim: format!(
                            "instruction `{}` writes account type `{}` without the relation `{}.{} == {}.key()`",
                            ep.name, t, t, field, target
                        ),
                        span: ep.span.clone(),
                    },
                    Evidence {
                        claim: format!(
                            "`{}` is passed as `{}` but not bound to `{}.{}`",
                            target, target, t, field
                        ),
                        span: target_span.clone(),
                    },
                ];
                for (j, sp) in siblings.iter().take(5) {
                    evidence.push(Evidence {
                        claim: format!(
                            "same-role sibling `{}` enforces `has_one = {}` (or an equivalent relation)",
                            program.entry_points[*j].name, field
                        ),
                        span: sp.clone(),
                    });
                }

                let mut rank_features = BTreeMap::new();
                rank_features.insert(
                    "sink_reach".to_string(),
                    if sink.is_reached() { 1.0 } else { 0.0 },
                );
                rank_features.insert("sibling_strength".to_string(), siblings.len() as f64);
                rank_features.insert("role_share".to_string(), share);

                out.push(
                    Hypothesis {
                        id: String::new(),
                        generator: "SX01".into(),
                        mechanism: "account-relation-unchecked".into(),
                        assumption: format!(
                            "`{}` assumes the `{}` on `{}` is bound to the account it authorises, but it does not enforce that relation.",
                            ep.name, field, t
                        ),
                        inversion: format!(
                            "An attacker supplies a `{}` whose `{}` is an account they control; `{}` writes it without the relation its same-role siblings enforce.",
                            t, field, ep.name
                        ),
                        where_: hypothesis_spans(ep),
                        entry_points: vec![ep.name.clone()],
                        attacker_capability: format!(
                            "a writable `{}` account and an account to bind as `{}`",
                            t, field
                        ),
                        sink,
                        evidence,
                        falsifier: format!(
                            "Build a `{}` whose `{}` is the attacker's key, call `{}`, and assert the write lands while the relation is not checked. If the call is rejected, or a helper enforces the relation, the hypothesis is dead.",
                            t, field, ep.name
                        ),
                        kill_conditions: vec![
                            format!("the relation is enforced in a helper that `{}` calls", ep.name),
                            format!("`{}` cannot be written by an attacker through this path", t),
                            "a committed test pins the omission as intended".to_string(),
                        ],
                        priors: vec![Prior {
                            name: "sibling_consistency".into(),
                            value: siblings.len().to_string(),
                            note: format!("of {group_size} same-role instructions"),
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
                );
            }
        }
    }

    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

fn target_bound_elsewhere(ir: &InstructionRelations, target: &str) -> bool {
    ir.accounts.iter().any(|a| {
        a.name != target
            && a.relations.iter().any(|r| match r {
                Relation::FieldEq { target: t, .. } => t == target,
                Relation::KeyEq { a: x, b: y } => x == target || y == target,
                Relation::SeedsInclude { target: t }
                | Relation::TokenAuthority { target: t }
                | Relation::TokenMint { target: t }
                | Relation::AuthorizedBy { target: t } => t == target,
                Relation::CalleeBinds { other, .. } => other == target,
            })
    })
}

fn same_role(rels: &[InstructionRelations], i: usize, j: usize) -> bool {
    rels[i].role == rels[j].role
}

fn role_group_size(rels: &[InstructionRelations], i: usize) -> usize {
    rels.iter().filter(|r| r.role == rels[i].role).count()
}

/// True when the state account is bound by a seed or key equality that already
/// includes the relation target (review D4: `close_position`).
fn bound_another_way(r: &InstructionRelations, ty: &str, target: &str) -> bool {
    r.accounts.iter().any(|a| {
        a.state_type.as_deref() == Some(ty)
            && a.relations.iter().any(|rel| match rel {
                Relation::SeedsInclude { target: t } => t == target,
                Relation::KeyEq { a: x, b: y } => x == target || y == target,
                Relation::AuthorizedBy { target: t } => t == target,
                _ => false,
            })
    })
}

/// `where` includes the instruction span and every resolved handler span so a
/// ground-truth span in a handler can match (review D7 / Amendment 1).
pub(crate) fn hypothesis_spans(ep: &crate::ir::EntryPoint) -> Vec<crate::span::Span> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for s in std::iter::once(&ep.span).chain(ep.handler_spans.iter()) {
        if seen.insert(s.clone()) {
            out.push(s.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::relations::{AccountRelations, Role};

    fn ar(name: &str, ty: Option<&str>) -> AccountRelations {
        AccountRelations {
            name: name.into(),
            state_type: ty.map(str::to_string),
            ..AccountRelations::default()
        }
    }

    fn irs(role: Role, accounts: Vec<AccountRelations>) -> InstructionRelations {
        InstructionRelations { accounts, role }
    }

    #[test]
    fn target_bound_elsewhere_sees_every_relation_kind() {
        let mut market = ar("market", Some("Market"));
        market.relations.insert(Relation::FieldEq {
            field: "authority".into(),
            target: "auth_a".into(),
        });
        let mut record = ar("record", Some("Record"));
        record.relations.insert(Relation::KeyEq {
            a: "key_a".into(),
            b: "key_b".into(),
        });
        let mut seed = ar("seed", Some("Seed"));
        seed.relations.insert(Relation::SeedsInclude {
            target: "seed_t".into(),
        });
        let mut authz = ar("authz", Some("Authz"));
        authz.relations.insert(Relation::AuthorizedBy {
            target: "authz_t".into(),
        });
        let mut callee = ar("callee", Some("Callee"));
        callee.relations.insert(Relation::CalleeBinds {
            other: "callee_t".into(),
            callee: "spl_token::transfer".into(),
            text: "t".into(),
            at: crate::span::Span::new("a.rs", 1, 1),
        });
        let ir = irs(Role::User, vec![market, record, seed, authz, callee]);
        for target in ["auth_a", "key_a", "key_b", "seed_t", "authz_t", "callee_t"] {
            assert!(target_bound_elsewhere(&ir, target), "{target} is bound");
        }
        assert!(!target_bound_elsewhere(&ir, "unrelated"));
        assert!(
            !target_bound_elsewhere(&ir, "market"),
            "an account does not bind itself"
        );
    }

    #[test]
    fn same_role_compares_the_role() {
        let rels = vec![
            irs(Role::User, Vec::new()),
            irs(Role::Admin, Vec::new()),
            irs(Role::User, Vec::new()),
        ];
        assert!(same_role(&rels, 0, 2));
        assert!(!same_role(&rels, 0, 1));
    }

    #[test]
    fn role_group_size_counts_the_same_role() {
        let rels = vec![
            irs(Role::User, Vec::new()),
            irs(Role::Admin, Vec::new()),
            irs(Role::User, Vec::new()),
        ];
        assert_eq!(role_group_size(&rels, 0), 2);
        assert_eq!(role_group_size(&rels, 1), 1);
    }

    // ------------------------------------------------------------------
    // R3 B6: the survivors of run `46886848519` inside `generate` (10)
    // ------------------------------------------------------------------
    //
    // Each fixture is a whole Anchor program: two same-role instructions that
    // both write the same state type, where the second one enforces the
    // relation and the first one is the deviant. The `has_one`/`constraint` on
    // the second is the *relation* the deviant omits, so the assertion names
    // the relation (`Vault.keeper == keeper.key()`) and not just the entry
    // point: an entry-point-name assertion is satisfied by any other relation
    // the same instruction happens to omit.

    use crate::frontend::anchor::parse_files;

    const HEADER: &str =
        "use anchor_lang::prelude::*;\n#[program]\npub mod demo {\n    use super::*;\n";

    fn run(src: &str) -> Vec<Hypothesis> {
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let f = Facts::build(&p);
        generate(&p, &f)
    }

    /// True when some hypothesis names this exact relation.
    fn reports(hs: &[Hypothesis], relation: &str) -> bool {
        hs.iter()
            .any(|h| h.evidence[0].claim.contains(&format!("`{relation}`")))
    }

    fn summary(hs: &[Hypothesis]) -> Vec<String> {
        hs.iter()
            .map(|h| format!("{}: {}", h.entry_points[0], h.evidence[0].claim))
            .collect()
    }

    #[test]
    fn a_candidate_needs_a_declared_relation_or_an_authority_field_name() {
        // The checked writer enforces two relations on `Vault`: `keeper` through
        // a declared `has_one` (not an authority name) and `authority` through a
        // `constraint` (an authority name, never declared). The deviant omits
        // both, so both are the omission SX01 exists to find.
        const TAIL: &str = r#"
    pub fn set_total(ctx: Context<SetTotal>, total: u64) -> Result<()> {
        ctx.accounts.vault.total = total;
        Ok(())
    }
    pub fn set_total_checked(ctx: Context<SetTotalChecked>, total: u64) -> Result<()> {
        ctx.accounts.vault.total = total;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct SetTotal<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    /// CHECK: the has_one target
    pub keeper: UncheckedAccount<'info>,
    pub authority: Signer<'info>,
}
#[derive(Accounts)]
pub struct SetTotalChecked<'info> {
    #[account(mut, has_one = keeper, constraint = vault.authority == authority.key())]
    pub vault: Account<'info, Vault>,
    /// CHECK: the has_one target
    pub keeper: UncheckedAccount<'info>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub keeper: Pubkey, pub authority: Pubkey, pub total: u64 }
"#;
        let out = run(&format!("{HEADER}{TAIL}"));
        assert_eq!(out.len(), 2, "{:?}", summary(&out));
        for relation in [
            "Vault.keeper == keeper.key()",
            "Vault.authority == authority.key()",
        ] {
            assert!(
                reports(&out, relation),
                "{relation} missing: {:?}",
                summary(&out)
            );
        }
        assert!(
            out.iter()
                .all(|h| h.entry_points == vec!["set_total".to_string()]),
            "{:?}",
            summary(&out)
        );
    }

    #[test]
    fn a_relation_the_body_establishes_is_not_an_omission() {
        // `set_total` writes `Vault` but establishes `vault.keeper` itself, so
        // it is not a writer that forgot the relation. The same body without
        // that line is the deviant.
        const TAIL: &str = r#"
    pub fn set_total(ctx: Context<SetTotal>, total: u64) -> Result<()> {
        ctx.accounts.vault.keeper = ctx.accounts.keeper.key();
        ctx.accounts.vault.total = total;
        Ok(())
    }
    pub fn set_total_checked(ctx: Context<SetTotalChecked>, total: u64) -> Result<()> {
        ctx.accounts.vault.total = total;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct SetTotal<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    /// CHECK: the has_one target
    pub keeper: UncheckedAccount<'info>,
}
#[derive(Accounts)]
pub struct SetTotalChecked<'info> {
    #[account(mut, has_one = keeper)]
    pub vault: Account<'info, Vault>,
    /// CHECK: the has_one target
    pub keeper: UncheckedAccount<'info>,
}
#[account]
pub struct Vault { pub keeper: Pubkey, pub total: u64 }
"#;
        let out = run(&format!("{HEADER}{TAIL}"));
        assert!(
            out.is_empty(),
            "an established relation is not an omission: {:?}",
            summary(&out)
        );
        let without = TAIL.replace(
            "        ctx.accounts.vault.keeper = ctx.accounts.keeper.key();\n",
            "",
        );
        assert_ne!(without, TAIL, "the fixture line moved");
        let live = run(&format!("{HEADER}{without}"));
        assert_eq!(
            live.len(),
            1,
            "the same body without the binding: {:?}",
            summary(&live)
        );
        assert!(reports(&live, "Vault.keeper == keeper.key()"));
    }

    #[test]
    fn a_relation_established_on_another_state_type_is_not_this_types_binding() {
        // `set_total` establishes `record.keeper` (on `Record`) and writes
        // `Vault` without binding `Vault.keeper`. A binding on a different state
        // type does not make this instruction's omission go away — the vault it
        // writes is still unbound. `Vault` lives in another crate here (the
        // usual shared-state layout), which is why the frontend cannot attach
        // that guard to the vault account and the account's own state type is
        // the only thing that separates the two.
        const TAIL: &str = r#"
    pub fn set_total(ctx: Context<SetTotal>, total: u64) -> Result<()> {
        ctx.accounts.record.keeper = ctx.accounts.keeper.key();
        ctx.accounts.vault.total = total;
        Ok(())
    }
    pub fn set_total_checked(ctx: Context<SetTotalChecked>, total: u64) -> Result<()> {
        ctx.accounts.vault.total = total;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct SetTotal<'info> {
    #[account(mut)]
    pub record: Account<'info, Record>,
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    /// CHECK: the has_one target
    pub keeper: UncheckedAccount<'info>,
}
#[derive(Accounts)]
pub struct SetTotalChecked<'info> {
    #[account(mut, has_one = keeper)]
    pub vault: Account<'info, Vault>,
    /// CHECK: the has_one target
    pub keeper: UncheckedAccount<'info>,
}
#[account]
pub struct Record { pub keeper: Pubkey }
"#;
        let out = run(&format!("{HEADER}{TAIL}"));
        assert_eq!(out.len(), 1, "{:?}", summary(&out));
        assert!(
            reports(&out, "Vault.keeper == keeper.key()"),
            "{:?}",
            summary(&out)
        );
    }

    #[test]
    fn a_target_the_instruction_already_address_checks_is_not_a_missing_binding() {
        // The deviant pins `authority` to a fixed address, so the account it
        // passes is already bound: a `has_one`-enforcing sibling has nothing to
        // add. The same instruction without the `address` constraint is the
        // deviant SX01 reports.
        const TAIL: &str = r#"
    pub fn set_total(ctx: Context<SetTotal>, total: u64) -> Result<()> {
        ctx.accounts.vault.total = total;
        Ok(())
    }
    pub fn set_total_checked(ctx: Context<SetTotalChecked>, total: u64) -> Result<()> {
        ctx.accounts.vault.total = total;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct SetTotal<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    #[account(address = crate::ADMIN)]
    pub authority: Signer<'info>,
}
#[derive(Accounts)]
pub struct SetTotalChecked<'info> {
    #[account(mut, has_one = authority)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub authority: Pubkey, pub total: u64 }
"#;
        let out = run(&format!("{HEADER}{TAIL}"));
        assert!(
            out.is_empty(),
            "an address-checked target is bound: {:?}",
            summary(&out)
        );
        let without = TAIL.replace("    #[account(address = crate::ADMIN)]\n", "");
        assert_ne!(without, TAIL, "the fixture line moved");
        let live = run(&format!("{HEADER}{without}"));
        assert_eq!(
            live.len(),
            1,
            "without the address constraint: {:?}",
            summary(&live)
        );
        assert!(reports(&live, "Vault.authority == authority.key()"));
    }

    #[test]
    fn the_state_account_of_a_write_is_the_writable_one_of_that_type() {
        // `payer` comes first and is writable; the state account is `vault`.
        // The relation binds `payer`, which is *not* the state account, so the
        // omission the deviant makes is real; picking any writable account as
        // "the state account" would silence it.
        const TAIL: &str = r#"
    pub fn pay(ctx: Context<Pay>, total: u64) -> Result<()> {
        ctx.accounts.vault.total = total;
        Ok(())
    }
    pub fn pay_checked(ctx: Context<PayChecked>, total: u64) -> Result<()> {
        ctx.accounts.vault.total = total;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Pay<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,
    #[account(mut)]
    pub vault: Account<'info, Vault>,
}
#[derive(Accounts)]
pub struct PayChecked<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,
    #[account(mut, constraint = vault.authority == payer.key())]
    pub vault: Account<'info, Vault>,
}
#[account]
pub struct Vault { pub authority: Pubkey, pub total: u64 }
"#;
        let out = run(&format!("{HEADER}{TAIL}"));
        assert_eq!(out.len(), 1, "{:?}", summary(&out));
        assert!(
            reports(&out, "Vault.authority == payer.key()"),
            "{:?}",
            summary(&out)
        );
    }

    #[test]
    fn a_binding_written_from_the_record_side_is_not_an_omission() {
        // `record.vault == vault.key()` binds the vault through the record, the
        // symmetric-pair shape: one binding written from either side. The
        // deviant that writes the vault therefore omits nothing. Without the
        // record constraint the same body is reported.
        const TAIL: &str = r#"
    pub fn set_total(ctx: Context<SetTotal>, total: u64) -> Result<()> {
        ctx.accounts.vault.total = total;
        Ok(())
    }
    pub fn set_total_checked(ctx: Context<SetTotalChecked>, total: u64) -> Result<()> {
        ctx.accounts.vault.total = total;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct SetTotal<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    #[account(constraint = record.vault == vault.key())]
    pub record: Account<'info, Record>,
    /// CHECK: the has_one target
    pub keeper: UncheckedAccount<'info>,
}
#[derive(Accounts)]
pub struct SetTotalChecked<'info> {
    #[account(mut, has_one = keeper)]
    pub vault: Account<'info, Vault>,
    /// CHECK: the has_one target
    pub keeper: UncheckedAccount<'info>,
}
#[account]
pub struct Vault { pub keeper: Pubkey, pub total: u64 }
#[account]
pub struct Record { pub vault: Pubkey }
"#;
        let out = run(&format!("{HEADER}{TAIL}"));
        assert!(
            out.is_empty(),
            "the record binds the vault from the other side: {:?}",
            summary(&out)
        );
        let without = TAIL.replace(
            "    #[account(constraint = record.vault == vault.key())]\n    pub record: Account<'info, Record>,\n",
            "",
        );
        assert_ne!(without, TAIL, "the fixture lines moved");
        let live = run(&format!("{HEADER}{without}"));
        assert_eq!(
            live.len(),
            1,
            "without the record it is a deviant: {:?}",
            summary(&live)
        );
        assert!(reports(&live, "Vault.keeper == keeper.key()"));
    }

    #[test]
    fn the_sibling_share_is_the_ratio_of_enforcing_siblings_to_the_group() {
        // Two same-role instructions write `Vault`, one of them enforces the
        // relation: the share is 1/2. `%` gives 1.0 and `*` gives 2.0.
        const TAIL: &str = r#"
    pub fn set_total(ctx: Context<SetTotal>, total: u64) -> Result<()> {
        ctx.accounts.vault.total = total;
        Ok(())
    }
    pub fn set_total_checked(ctx: Context<SetTotalChecked>, total: u64) -> Result<()> {
        ctx.accounts.vault.total = total;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct SetTotal<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    /// CHECK: the has_one target
    pub keeper: UncheckedAccount<'info>,
}
#[derive(Accounts)]
pub struct SetTotalChecked<'info> {
    #[account(mut, has_one = keeper)]
    pub vault: Account<'info, Vault>,
    /// CHECK: the has_one target
    pub keeper: UncheckedAccount<'info>,
}
#[account]
pub struct Vault { pub keeper: Pubkey, pub total: u64 }
"#;
        let out = run(&format!("{HEADER}{TAIL}"));
        assert_eq!(out.len(), 1, "{:?}", summary(&out));
        assert_eq!(out[0].rank_features.get("sibling_strength"), Some(&1.0));
        assert_eq!(
            out[0].rank_features.get("role_share"),
            Some(&0.5),
            "{:?}",
            out[0].rank_features
        );
    }

    #[test]
    fn bound_another_way_only_binds_the_named_target() {
        let mut vault = ar("vault", Some("Vault"));
        vault.relations.insert(Relation::SeedsInclude {
            target: "seed_t".into(),
        });
        let mut config = ar("config", Some("Config"));
        config.relations.insert(Relation::AuthorizedBy {
            target: "authz_t".into(),
        });
        let mut record = ar("record", Some("Vault"));
        record.relations.insert(Relation::KeyEq {
            a: "key_a".into(),
            b: "key_b".into(),
        });
        let ir = irs(Role::User, vec![vault, config, record]);
        assert!(bound_another_way(&ir, "Vault", "seed_t"));
        assert!(bound_another_way(&ir, "Vault", "key_b"));
        assert!(bound_another_way(&ir, "Config", "authz_t"));
        assert!(
            !bound_another_way(&ir, "Vault", "authz_t"),
            "a relation on another state type is not this type's binding"
        );
        assert!(!bound_another_way(&ir, "Vault", "unrelated"));
        assert!(!bound_another_way(&ir, "Other", "seed_t"));
    }
}
