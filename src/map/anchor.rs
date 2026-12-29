use std::collections::{BTreeMap, BTreeSet};

use super::{
    AccountMap, AccountStatus, Binding, Callee, Comparison, ConstraintFact, DISAGREEMENT_NOTE,
    Disagreement, Gap, GuardFact, MAJORITY, MINORITY_NOTE, Site, constraint_detail,
    constraint_kind, examined, kind_name,
};
use crate::checks::{
    Check, CheckKind, CheckReport, EnforcedAt, Enforcement, SELECTS_A_BRANCH, Side, Statement,
    Unresolved,
};
use crate::ir::{AccountParam, Constraint, EntryPoint, Program};
use crate::span::Span;

pub(super) fn only_with(account: &str, span: &Span) -> Enforcement {
    Enforcement::Sometimes {
        condition: format!("the optional account `{account}` is given"),
        span: span.clone(),
    }
}

fn enforcement_for(check: &Check, account: &str) -> Enforcement {
    match &check.only_with {
        Some(optional) if optional != account && check.enforcement.is_always() => {
            only_with(optional, &check.span)
        }
        _ => check.enforcement.clone(),
    }
}

pub(crate) fn only_selects(enforcement: &Enforcement) -> bool {
    matches!(enforcement, Enforcement::Sometimes { condition, .. } if condition == SELECTS_A_BRANCH)
}

fn kind_text(kind: CheckKind) -> &'static str {
    match kind {
        CheckKind::Signer => "signer",
        CheckKind::Type => "type",
        CheckKind::Owner => "owner-eq",
        CheckKind::Address => "address",
        CheckKind::HasOne => "has-one",
        CheckKind::Seeds => "seeds",
        CheckKind::Token => "token",
        CheckKind::Init => "init",
        CheckKind::KeyEq => "key-eq",
        CheckKind::KeyNeq => "key-neq",
        CheckKind::OneOf => "one-of",
        CheckKind::Require => "require",
        CheckKind::CpiCallee => "cpi-callee",
        CheckKind::Other => "other",
    }
}

fn via_text(check: &Check, via: &str, account: &str) -> String {
    let token_field = check.kind == CheckKind::Token;
    let via = match &check.statement {
        Some(s) if token_field => match &s.left {
            Side::Field { path, .. } if path == "mint" => "token mint",
            Side::Field { path, .. } if path == "owner" => "token authority",
            _ => via,
        },
        _ => via,
    };
    match &check.declared_on {
        Some(on) if on != account => format!("{via}, declared on {on}"),
        _ => via.to_string(),
    }
}

fn status(report: &CheckReport, account: &str, bound_to: &[Binding]) -> AccountStatus {
    let mut pinned = false;
    let mut typed = false;
    let mut partly = bound_to.iter().any(|b| !b.enforcement.is_always());
    let can_reject = |check: &&Check| !only_selects(&check.enforcement);
    for check in report.checks.iter().filter(can_reject) {
        partly |= check.identifies_in_some.contains(account);
        if !check.identifies.contains(account) {
            continue;
        }
        if !enforcement_for(check, account).is_always() {
            partly = true;
        } else if matches!(check.kind, CheckKind::Type)
            || check.kind == CheckKind::Owner && check.statement.is_none()
        {
            typed = true;
        } else {
            pinned = true;
        }
    }
    let unresolved = report
        .unresolved
        .iter()
        .any(|u| u.accounts.contains(account));
    if bound_to.iter().any(|b| b.enforcement.is_always()) {
        AccountStatus::Bound
    } else if pinned {
        AccountStatus::Checked
    } else if unresolved {
        AccountStatus::Unknown
    } else if partly {
        AccountStatus::Sometimes
    } else if typed {
        AccountStatus::TypeOnly
    } else {
        AccountStatus::Unbound
    }
}

pub(super) fn accounts(ep: &EntryPoint, report: &CheckReport) -> Vec<AccountMap> {
    ep.accounts
        .iter()
        .map(|a| account_map(ep, report, a))
        .collect()
}

fn is_written_on_another_account(check: &Check, account: &str) -> bool {
    check.bonds.is_empty()
        && !check.identifies.contains(account)
        && check
            .declared_on
            .as_deref()
            .is_some_and(|written_on| written_on != account)
}

fn account_map(ep: &EntryPoint, report: &CheckReport, a: &AccountParam) -> AccountMap {
    let (only_compared, about): (Vec<&Check>, Vec<&Check>) = report
        .checks
        .iter()
        .filter(|c| c.accounts.contains(&a.name))
        .partition(|c| only_selects(&c.enforcement));
    let guards = about
        .iter()
        .filter(|c| c.at != EnforcedAt::Attribute || is_written_on_another_account(c, &a.name))
        .map(|c| GuardFact {
            kind: kind_text(c.kind).to_string(),
            detail: c.text.clone(),
            span: c.span.clone(),
            enforced_at: c.at,
            enforcement: enforcement_for(c, &a.name),
            also_at: c.also_at.iter().cloned().collect(),
        })
        .collect();
    let mut bound: BTreeMap<(String, String), Vec<Binding>> = BTreeMap::new();
    for check in &about {
        for bond in &check.bonds {
            let other = match &bond.accounts {
                (one, two) if *one == a.name => two,
                (one, two) if *two == a.name => one,
                _ => continue,
            };
            let binding = Binding {
                account: other.clone(),
                via: via_text(check, &bond.via, &a.name),
                span: check.span.clone(),
                enforcement: enforcement_for(check, &a.name),
                also_at: check.also_at.iter().cloned().collect(),
            };
            let key = (binding.account.clone(), binding.via.clone());
            let known = bound.entry(key).or_default();
            if binding.enforcement.is_always() {
                if !known.iter().any(|b| b.enforcement.is_always()) {
                    *known = vec![binding];
                }
            } else if known.iter().all(|b| {
                !b.enforcement.is_always()
                    && (&b.span, &b.enforcement) != (&binding.span, &binding.enforcement)
            }) {
                known.push(binding);
            }
        }
    }
    let bound_to: Vec<Binding> = bound.into_values().flatten().collect();
    let status = status(report, &a.name, &bound_to);
    let is_absence = matches!(status, AccountStatus::Unbound | AccountStatus::TypeOnly);
    AccountMap {
        name: a.name.clone(),
        kind: kind_name(&a.kind),
        writable: a.writable,
        signer: about.iter().any(|c| {
            c.signer.as_deref() == Some(a.name.as_str())
                && c.at != EnforcedAt::CpiCallee
                && c.enforcement.is_always()
        }),
        optional: a.optional,
        span: a.span.clone(),
        by_type: about
            .iter()
            .find(|c| {
                c.at == EnforcedAt::Attribute
                    && c.statement.is_none()
                    && c.span == a.span
                    && matches!(
                        c.kind,
                        CheckKind::Type | CheckKind::Owner | CheckKind::Address | CheckKind::Other
                    )
            })
            .map(|c| c.text.clone()),
        constraints: a
            .constraints
            .iter()
            .map(|c| ConstraintFact {
                kind: constraint_kind(c).to_string(),
                detail: crate::pretty::rust_spacing(&constraint_detail(c)),
                span: a.span.clone(),
                enforced_at: EnforcedAt::Attribute,
                enforcement: Enforcement::Always,
            })
            .collect(),
        guards,
        compared: only_compared
            .iter()
            .filter(|c| {
                c.identifies.contains(&a.name)
                    || c.identifies_in_some.contains(&a.name)
                    || !c.bonds.is_empty()
                    || c.compares_the_key_of.contains(&a.name)
                    || a.kind.says_nothing_about_the_account()
            })
            .map(|c| Comparison {
                detail: c.text.clone(),
                span: c.span.clone(),
            })
            .collect(),
        bound_to,
        status,
        unbound: status == AccountStatus::Unbound,
        examined: if is_absence { examined(ep) } else { Vec::new() },
        unresolved: if status == AccountStatus::Unknown {
            about_account(&report.unresolved, &a.name)
        } else {
            Vec::new()
        },
        passed_to: if is_absence {
            let mut out: Vec<Callee> = report
                .passed_to
                .iter()
                .filter(|p| p.account == a.name)
                .map(|p| Callee {
                    callee: p.callee.clone(),
                    span: p.span.clone(),
                })
                .collect();
            out.sort();
            out.dedup();
            out
        } else {
            Vec::new()
        },
    }
}

fn about_account(unresolved: &[Unresolved], account: &str) -> Vec<Gap> {
    unresolved
        .iter()
        .filter(|u| u.accounts.contains(account))
        .map(|u| Gap {
            reason: u.reason.clone(),
            span: u.span.clone(),
            accounts: Vec::new(),
            leaves_a_question: true,
        })
        .collect()
}

fn last_segment(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

fn is_fresh(account: &AccountParam) -> bool {
    account.has(|c| {
        matches!(c, Constraint::Init { .. })
            || matches!(c, Constraint::Other { name, .. } if name == "zero")
    })
}

fn crate_root(ep: &EntryPoint) -> &str {
    ep.span
        .file
        .find("src/")
        .map_or("", |at| &ep.span.file[..at])
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Rule {
    root: String,
    state_type: String,
    path: String,
    other: Other,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Other {
    KeyOfAnAccount,
    FieldOf { state_type: String, path: String },
    Constant(String),
}

struct Use {
    account: String,
    partner: Option<String>,
    site: Site,
    enforcement: Enforcement,
}

fn state_type_of<'e>(ep: &'e EntryPoint, account: &str) -> Option<&'e str> {
    ep.accounts.iter().find(|a| a.name == account)?.state_type()
}

fn sides_of<'s>(
    ep: &'s EntryPoint,
    statement: &'s Statement,
) -> impl Iterator<Item = (&'s str, &'s String, Other, Option<String>)> {
    let both = [
        (&statement.left, &statement.right),
        (&statement.right, &statement.left),
    ];
    both.into_iter()
        .filter(|_| statement.equal)
        .filter_map(move |(mine, theirs)| {
            let Side::Field { account, path } = mine else {
                return None;
            };
            let (other, partner) = match theirs {
                Side::Key { account: other } if other != account => {
                    (Other::KeyOfAnAccount, Some(other.clone()))
                }
                Side::Field {
                    account: other,
                    path,
                } if other != account => (
                    Other::FieldOf {
                        state_type: state_type_of(ep, other).unwrap_or("a token account").into(),
                        path: path.clone(),
                    },
                    Some(other.clone()),
                ),
                Side::Value { text } => (Other::Constant(text.clone()), None),
                _ => return None,
            };
            Some((account.as_str(), path, other, partner))
        })
}

fn rules_of(ep: &EntryPoint, report: &CheckReport) -> Vec<(Rule, Use)> {
    let mut out = Vec::new();
    for check in &report.checks {
        let Some(statement) = &check.statement else {
            continue;
        };
        if check.identifies.is_empty() {
            continue;
        }
        for (account, path, other, partner) in sides_of(ep, statement) {
            let Some(state_type) = state_type_of(ep, account) else {
                continue;
            };
            out.push((
                Rule {
                    root: crate_root(ep).to_string(),
                    state_type: state_type.to_string(),
                    path: path.clone(),
                    other,
                },
                Use {
                    account: account.to_string(),
                    partner,
                    site: Site {
                        instruction: ep.name.clone(),
                        account: account.to_string(),
                        partner: None,
                        span: check.span.clone(),
                        condition: None,
                        examined: Vec::new(),
                    },
                    enforcement: enforcement_for(check, account),
                },
            ));
        }
    }
    out
}

fn is_one_of_the_alternatives<'r>(
    ep: &EntryPoint,
    report: &'r CheckReport,
    account: &str,
    rule: &Rule,
) -> Option<&'r Check> {
    report.checks.iter().find(|check| {
        check.one_of.iter().any(|statement| {
            sides_of(ep, statement).any(|(mine, path, other, _)| {
                mine == account && *path == rule.path && other == rule.other
            })
        })
    })
}

fn is_signer(ep: &EntryPoint, account: &str) -> bool {
    ep.checks.iter().flat_map(|r| &r.checks).any(|c| {
        c.signer.as_deref() == Some(account)
            && c.enforcement.is_always()
            && c.at != EnforcedAt::CpiCallee
    })
}

fn signs_for_a_call(ep: &EntryPoint, account: &str) -> bool {
    ep.checks
        .iter()
        .flat_map(|r| &r.checks)
        .any(|c| c.signer.as_deref() == Some(account) && c.at == EnforcedAt::CpiCallee)
}

pub(super) fn disagreements(program: &Program) -> (Vec<Disagreement>, Vec<Disagreement>) {
    let mut rules: BTreeMap<Rule, Vec<(usize, Use)>> = BTreeMap::new();
    for (i, ep) in program.entry_points.iter().enumerate() {
        let Some(report) = &ep.checks else { continue };
        for (rule, used) in rules_of(ep, report) {
            rules.entry(rule).or_default().push((i, used));
        }
    }
    let (mut common, mut rare) = (Vec::new(), Vec::new());
    for (rule, uses) in &rules {
        if let Some((disagreement, is_common)) = disagreement(program, rule, uses) {
            if is_common { &mut common } else { &mut rare }.push(disagreement);
        }
    }
    (common, rare)
}

fn disagreement(
    program: &Program,
    rule: &Rule,
    uses: &[(usize, Use)],
) -> Option<(Disagreement, bool)> {
    let always: Vec<&(usize, Use)> = uses
        .iter()
        .filter(|(_, u)| u.enforcement.is_always())
        .collect();
    let partner = usual_partner(&always)?;
    let mut names: BTreeSet<String> = always
        .iter()
        .filter_map(|(_, u)| u.partner.as_deref())
        .map(|p| last_segment(p).to_string())
        .collect();
    names.insert(last_segment(&rule.path).to_string());
    let by_signer = always.iter().any(|(i, u)| {
        u.partner
            .as_deref()
            .is_some_and(|p| is_signer(&program.entry_points[*i], p))
    });

    let mut enforced_in: Vec<Site> = Vec::new();
    let (mut missing_in, mut sometimes_in, mut unknown_in) = (Vec::new(), Vec::new(), Vec::new());
    for (i, ep) in program.entry_points.iter().enumerate() {
        let Some(report) = &ep.checks else { continue };
        if crate_root(ep) != rule.root {
            continue;
        }
        for account in &ep.accounts {
            if account.state_type() != Some(rule.state_type.as_str())
                || !account.writable
                || is_fresh(account)
            {
                continue;
            }
            let mine: Vec<&Use> = uses
                .iter()
                .filter(|(at, u)| *at == i && u.account == account.name)
                .map(|(_, u)| u)
                .collect();
            if let Some(used) = mine.iter().find(|u| u.enforcement.is_always()) {
                let mut at = used.site.clone();
                at.partner = used
                    .partner
                    .as_deref()
                    .map(last_segment)
                    .filter(|name| *name != partner)
                    .map(str::to_string);
                enforced_in.push(at);
                continue;
            }
            if !takes_the_partner(ep, account, rule, &names, by_signer) {
                continue;
            }
            let site = |condition: Option<String>, examined: Vec<String>| Site {
                instruction: ep.name.clone(),
                account: account.name.clone(),
                partner: None,
                span: account.span.clone(),
                condition,
                examined,
            };
            let enforced_on_some_path = mine.iter().find(|u| !only_selects(&u.enforcement));
            if let Some(used) = enforced_on_some_path {
                let condition = match &used.enforcement {
                    Enforcement::Sometimes { condition, .. } => condition.clone(),
                    Enforcement::Unknown { reason } => reason.clone(),
                    Enforcement::Always => String::new(),
                };
                let mut at = site(Some(condition), Vec::new());
                at.span = used.site.span.clone();
                sometimes_in.push(at);
                continue;
            }
            if let Some(check) = is_one_of_the_alternatives(ep, report, &account.name, rule) {
                let mut at = site(Some(format!("one of: {}", check.text)), Vec::new());
                at.span = check.span.clone();
                sometimes_in.push(at);
                continue;
            }
            if field_is_checked_another_way(report, &account.name, &rule.path) {
                continue;
            }
            let hiding = about_account(&report.unresolved, &account.name);
            if let Some(gap) = hiding.first() {
                let mut at = site(Some(gap.reason.clone()), Vec::new());
                at.span = gap.span.clone();
                unknown_in.push(at);
                continue;
            }
            missing_in.push(site(None, examined(ep)));
        }
    }
    if missing_in.is_empty() && sometimes_in.is_empty() || enforced_in.is_empty() {
        return None;
    }
    if !is_declared_here(program, &rule.state_type) {
        let roles: BTreeSet<String> = enforced_in
            .iter()
            .map(|site| last_segment(&site.account).to_string())
            .collect();
        for sites in [&mut missing_in, &mut sometimes_in, &mut unknown_in] {
            sites.retain(|site| roles.contains(last_segment(&site.account)));
        }
        if missing_in.is_empty() && sometimes_in.is_empty() {
            return None;
        }
    }
    let enforcing: BTreeSet<&str> = instructions_of(&[&enforced_in]);
    let comparable = instructions_of(&[&enforced_in, &missing_in, &sometimes_in, &unknown_in]);
    let is_common = enforcing.len() * MAJORITY >= comparable.len();
    let other = match &rule.other {
        Other::KeyOfAnAccount => format!("{partner}.key()"),
        Other::FieldOf { path, .. } => format!("{partner}.{path}"),
        Other::Constant(text) => text.clone(),
    };
    Some((
        Disagreement {
            state_type: rule.state_type.clone(),
            relation: format!("{} == {other}", rule.path),
            enforced_in,
            missing_in,
            sometimes_in,
            unknown_in,
            note: if is_common {
                DISAGREEMENT_NOTE
            } else {
                MINORITY_NOTE
            }
            .to_string(),
        },
        is_common,
    ))
}

fn usual_partner<'a>(always: &[&'a (usize, Use)]) -> Option<&'a str> {
    let mut times: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, used) in always {
        let name = used.partner.as_deref().map_or("an account", last_segment);
        *times.entry(name).or_default() += 1;
    }
    let most = *times.values().max()?;
    times
        .into_iter()
        .find(|(_, n)| *n == most)
        .map(|(name, _)| name)
}

fn is_declared_here(program: &Program, state_type: &str) -> bool {
    program.state_types.iter().any(|s| s.name == state_type)
}

fn instructions_of<'a>(lists: &[&'a Vec<Site>]) -> BTreeSet<&'a str> {
    lists
        .iter()
        .flat_map(|sites| sites.iter())
        .map(|site| site.instruction.as_str())
        .collect()
}

fn takes_the_partner(
    ep: &EntryPoint,
    account: &AccountParam,
    rule: &Rule,
    names: &BTreeSet<String>,
    by_signer: bool,
) -> bool {
    if matches!(rule.other, Other::Constant(_)) {
        return true;
    }
    ep.accounts.iter().any(|other| {
        other.name != account.name
            && !is_fresh(other)
            && !is_tied_to_another_field(ep, &account.name, &other.name, rule)
            && (names.contains(last_segment(&other.name))
                || by_signer && is_signer(ep, &other.name) && !signs_for_a_call(ep, &other.name))
    })
}

fn is_tied_to_another_field(ep: &EntryPoint, account: &str, partner: &str, rule: &Rule) -> bool {
    let is_the_partner_side = |side: &Side| match (&rule.other, side) {
        (Other::KeyOfAnAccount, Side::Key { account: a }) => a == partner,
        (
            Other::FieldOf { path, .. },
            Side::Field {
                account: a,
                path: p,
            },
        ) => a == partner && p == path,
        _ => false,
    };
    let is_another_field = |side: &Side| matches!(side, Side::Field { account: a, path } if a == account && *path != rule.path);
    ep.checks.iter().flat_map(|r| &r.checks).any(|c| {
        c.enforcement.is_always()
            && c.statement.as_ref().is_some_and(|s| {
                s.equal
                    && (is_the_partner_side(&s.left) && is_another_field(&s.right)
                        || is_the_partner_side(&s.right) && is_another_field(&s.left))
            })
    })
}

fn field_is_checked_another_way(report: &CheckReport, account: &str, path: &str) -> bool {
    report.checks.iter().any(|c| {
        c.enforcement.is_always()
            && c.statement.as_ref().is_some_and(|s| {
                s.equal
                    && [&s.left, &s.right].iter().any(|side| {
                        matches!(side, Side::Field { account: a, path: p } if a == account && p == path)
                    })
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_writable_non_init_accounts_count_as_writers_in_a_disagreement() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn guarded(ctx: Context<Guarded>) -> Result<()> { ctx.accounts.vault.total = 1; Ok(()) }
    pub fn unguarded(ctx: Context<Unguarded>) -> Result<()> { ctx.accounts.vault.total = 2; Ok(()) }
    pub fn reader(ctx: Context<Reader>) -> Result<()> { Ok(()) }
    pub fn creator(ctx: Context<Creator>) -> Result<()> { Ok(()) }
}
#[derive(Accounts)]
pub struct Guarded<'info> {
    #[account(mut, has_one = authority)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[derive(Accounts)]
pub struct Unguarded<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[derive(Accounts)]
pub struct Reader<'info> {
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[derive(Accounts)]
pub struct Creator<'info> {
    #[account(init, payer = authority, space = 64)]
    pub vault: Account<'info, Vault>,
    #[account(mut)]
    pub authority: Signer<'info>,
    pub system_program: Program<'info, System>,
}
#[account]
pub struct Vault { pub total: u64, pub authority: Pubkey }
"#;
        let p = crate::frontend::anchor::parse_files(
            &[("src/lib.rs".to_string(), src.to_string())],
            None,
        );
        let (d, rare) = disagreements(&p);
        assert!(rare.is_empty(), "{rare:?}");
        assert_eq!(d.len(), 1, "{d:?}");
        assert_eq!(d[0].state_type, "Vault");
        let names = |sites: &[Site]| -> Vec<String> {
            sites.iter().map(|s| s.instruction.clone()).collect()
        };
        assert_eq!(names(&d[0].enforced_in), ["guarded"]);
        // The read-only instruction and the init instruction are not writers.
        assert_eq!(names(&d[0].missing_in), ["unguarded"]);
    }
}
