use std::collections::{BTreeMap, BTreeSet};

use super::names::{Identifiers, names_account, with_accounts_renamed};
use super::{Change, ChangeKind, Rename};
use crate::checks::{
    Check, CheckKind, CheckReport, EnforcedAt, Enforcement, FORM_NOT_FOLLOWED, SELECTS_A_BRANCH,
    Side, Statement,
};
use crate::ir::{EntryPoint, Program};
use crate::map::{AccountMap, AccountStatus, Gap, InstructionMap, Map};
use crate::span::Span;

const SAME_INSTRUCTION: f64 = 0.8;
const OR: &str = " || ";
const AND: &str = " && ";

type SameInstruction<'a> = &'a dyn Fn(&Instruction, &Instruction) -> bool;
type SameAccount<'a> = &'a dyn Fn(&AccountMap, &AccountMap) -> bool;
type Tree<'a> = (&'a Program, &'a Map);

#[derive(Clone)]
struct Rule {
    text: String,
    checked: String,
    subject: Subject,
    accounts: BTreeSet<String>,
    enforcement: Enforcement,
    span: Span,
}

type Ranked = (u8, String);

impl Rule {
    fn renamed(&self, accounts: &BTreeMap<String, String>) -> Rule {
        let name = |name: &String| accounts.get(name).unwrap_or(name).clone();
        let words = |text: &str| with_accounts_renamed(text, accounts);
        let (text, subject) = match &self.subject {
            Subject::Sides { equal, sides } => comparison(
                *equal,
                sides
                    .iter()
                    .map(|(rank, text)| (*rank, words(text)))
                    .collect(),
            ),
            Subject::Signer(a) => (words(&self.text), Subject::Signer(name(a))),
            Subject::Type(a) => (words(&self.text), Subject::Type(name(a))),
            Subject::Other(text) => (words(&self.text), Subject::Other(words(text))),
        };
        Rule {
            text,
            checked: words(&self.checked),
            subject,
            accounts: self.accounts.iter().map(name).collect(),
            ..self.clone()
        }
    }

    fn both_orders(&self) -> impl Iterator<Item = String> {
        let turned_round = match &self.subject {
            Subject::Sides { equal, sides } => {
                let texts: Vec<&str> = sides.iter().rev().map(|(_, text)| text.as_str()).collect();
                Some(texts.join(operator(*equal)))
            }
            _ => None,
        };
        [Some(self.text.clone()), turned_round]
            .into_iter()
            .flatten()
    }
}

fn names_an_identity(check: &Check, report: &CheckReport) -> bool {
    report
        .unresolved
        .iter()
        .any(|gap| gap.span == check.span && gap.reason.starts_with(FORM_NOT_FOLLOWED))
}

fn operator(equal: bool) -> &'static str {
    if equal { " == " } else { " != " }
}

fn comparison(equal: bool, mut sides: Vec<Ranked>) -> (String, Subject) {
    sides.sort();
    let texts: Vec<&str> = sides.iter().map(|(_, text)| text.as_str()).collect();
    (texts.join(operator(equal)), Subject::Sides { equal, sides })
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Subject {
    Signer(String),
    Type(String),
    Sides { equal: bool, sides: Vec<Ranked> },
    Other(String),
}

struct Instruction<'a> {
    program: &'a Program,
    name: String,
    root: String,
    ep: &'a EntryPoint,
    map: &'a InstructionMap,
    rules: BTreeMap<String, Rule>,
}

pub(super) fn programs(old: Tree, new: Tree) -> (Vec<Change>, Vec<Rename>) {
    let ids = Identifiers::of(old.0, new.0);
    let (olds, news) = (instructions(old), instructions(new));
    let pairs = pair_instructions(&olds, &news, &ids);
    let mut changes = Vec::new();
    let mut renames = Vec::new();
    for (i, before) in olds.iter().enumerate() {
        match pairs.get(&i) {
            Some(&j) => {
                let after = &news[j];
                if before.name != after.name {
                    renames.push(Rename {
                        what: "instruction".into(),
                        instruction: after.name.clone(),
                        old: before.name.clone(),
                        new: after.name.clone(),
                    });
                }
                compare(before, after, &ids, &mut changes, &mut renames);
            }
            None if was_not_read(new.0, &before.ep.span) => changes.push(Change {
                reason: Some(format!(
                    "{} was not read in the new version, so this instruction may still be there",
                    before.ep.span.file
                )),
                old_span: Some(before.ep.span.clone()),
                ..change(ChangeKind::Unclear, &before.name)
            }),
            None => changes.push(Change {
                old_span: Some(before.ep.span.clone()),
                ..change(ChangeKind::InstructionRemoved, &before.name)
            }),
        }
    }
    let matched: BTreeSet<usize> = pairs.values().copied().collect();
    for (j, after) in news.iter().enumerate() {
        if !matched.contains(&j) {
            changes.push(Change {
                reason: was_not_read(old.0, &after.ep.span).then(|| {
                    format!(
                        "{} was not read in the old version, so this instruction may not be new",
                        after.ep.span.file
                    )
                }),
                new_span: Some(after.ep.span.clone()),
                ..change(ChangeKind::InstructionAdded, &after.name)
            });
            no_signer(None, after, &mut changes);
            for account in &after.map.accounts {
                if account.status == AccountStatus::Unbound {
                    changes.push(unbound(after, account, None));
                }
            }
        }
    }
    renames.sort();
    renames.dedup();
    (grouped(changes), renames)
}

fn was_not_read(version: &Program, place: &Span) -> bool {
    version
        .files_not_read
        .iter()
        .any(|unread| unread.file == place.file)
}

fn change(kind: ChangeKind, instruction: &str) -> Change {
    Change {
        kind,
        instructions: vec![instruction.to_string()],
        account: None,
        was: None,
        now: None,
        reason: None,
        old_span: None,
        new_span: None,
    }
}

fn grouped(changes: Vec<Change>) -> Vec<Change> {
    let mut groups: BTreeMap<Change, BTreeSet<String>> = BTreeMap::new();
    for mut change in changes {
        let names = std::mem::take(&mut change.instructions);
        groups.entry(change).or_default().extend(names);
    }
    groups
        .into_iter()
        .map(|(mut change, names)| {
            change.instructions = names.into_iter().collect();
            change
        })
        .collect()
}

fn instructions<'a>((program, map): Tree<'a>) -> Vec<Instruction<'a>> {
    program
        .entry_points
        .iter()
        .zip(&map.instructions)
        .map(|(ep, ins)| Instruction {
            program,
            name: ep.name.clone(),
            root: ep
                .span
                .file
                .find("src/")
                .map_or("", |at| &ep.span.file[..at])
                .to_string(),
            ep,
            map: ins,
            rules: rules(ep, ins),
        })
        .collect()
}

fn rules(ep: &EntryPoint, ins: &InstructionMap) -> BTreeMap<String, Rule> {
    let mut found: Vec<Rule> = match &ep.checks {
        Some(report) => report
            .checks
            .iter()
            .filter(|check| limits_who_or_what(check) || names_an_identity(check, report))
            .filter_map(access_rule)
            .collect(),
        None => legacy_rules(ep, ins),
    };
    found.reverse();
    found.sort_by_key(|rule| rule.enforcement.is_always());
    found
        .into_iter()
        .map(|rule| (rule.text.clone(), rule))
        .collect()
}

fn limits_who_or_what(check: &Check) -> bool {
    check.signer.is_some()
        || !check.identifies.is_empty()
        || !check.identifies_in_some.is_empty()
        || !check.bonds.is_empty()
        || !check.compares_the_key_of.is_empty()
        || check
            .statement
            .iter()
            .chain(&check.one_of)
            .any(ties_two_accounts)
        || matches!(
            check.kind,
            CheckKind::KeyEq | CheckKind::KeyNeq | CheckKind::Init
        )
}

fn access_rule(check: &Check) -> Option<Rule> {
    let only_selects = matches!(
        &check.enforcement,
        Enforcement::Sometimes { condition, .. } if condition == SELECTS_A_BRANCH
    );
    if check.at == EnforcedAt::CpiCallee || only_selects {
        return None;
    }
    let (text, subject) = match (&check.signer, &check.statement) {
        (Some(signer), _) => (
            format!("{signer} must sign"),
            Subject::Signer(signer.clone()),
        ),
        (None, Some(statement)) => comparison(statement.equal, sides(statement)),
        (None, None) => {
            let on = check
                .accounts
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            match check.kind {
                CheckKind::Type => (format!("{on}: {}", check.text), Subject::Type(on)),
                CheckKind::Init => (format!("{on} is {}", check.text), Subject::Other(on)),
                _ => (
                    with_accounts_left_unsaid(check),
                    Subject::Other(format!("{:?} {on}", check.kind)),
                ),
            }
        }
    };
    let enforcement = match (&check.only_with, &check.enforcement) {
        (Some(optional), Enforcement::Always)
            if check.signer.is_some() || !check.accounts.contains(optional) =>
        {
            Enforcement::Sometimes {
                condition: format!("the optional account `{optional}` is given"),
                span: check.span.clone(),
            }
        }
        (_, enforcement) => enforcement.clone(),
    };
    Some(Rule {
        text,
        checked: check.text.clone(),
        subject,
        accounts: check.accounts.clone(),
        enforcement,
        span: check.span.clone(),
    })
}

fn with_accounts_left_unsaid(check: &Check) -> String {
    let unsaid: Vec<&str> = check
        .accounts
        .iter()
        .filter(|account| !names_account(&check.text, account))
        .map(String::as_str)
        .collect();
    if unsaid.is_empty() {
        check.text.clone()
    } else {
        format!("{} (about {})", check.text, unsaid.join(", "))
    }
}

fn ties_two_accounts(statement: &Statement) -> bool {
    let (left, right) = (statement.left.accounts(), statement.right.accounts());
    statement.equal && !left.is_empty() && !right.is_empty() && left.is_disjoint(&right)
}

fn sides(statement: &Statement) -> Vec<Ranked> {
    let ranked = |side: &Side| match side {
        Side::Field { account, path } => (0, format!("{account}.{path}")),
        Side::OwnerProgram { account } => (1, format!("the program that owns {account}")),
        Side::Key { account } => (2, format!("{account}.key()")),
        Side::Derived { text, .. } => (3, text.clone()),
        Side::Value { text } => (4, text.clone()),
    };
    vec![ranked(&statement.left), ranked(&statement.right)]
}

fn legacy_rules(ep: &EntryPoint, ins: &InstructionMap) -> Vec<Rule> {
    let mut out: Vec<Rule> = ep
        .guards
        .iter()
        .map(|g| Rule {
            text: crate::pretty::rust_spacing(&g.detail),
            checked: String::new(),
            subject: Subject::Other(format!("{:?}", g.kind)),
            accounts: BTreeSet::new(),
            enforcement: Enforcement::Always,
            span: g.span.clone(),
        })
        .collect();
    for account in &ins.accounts {
        for c in account.constraints.iter().filter(|c| c.kind != "mut") {
            out.push(Rule {
                text: format!("{}: {}", account.name, c.detail),
                checked: String::new(),
                subject: Subject::Other(format!("{} {}", account.name, c.kind)),
                accounts: BTreeSet::from([account.name.clone()]),
                enforcement: c.enforcement.clone(),
                span: c.span.clone(),
            });
        }
    }
    out
}

fn pair_instructions(
    olds: &[Instruction],
    news: &[Instruction],
    ids: &Identifiers,
) -> BTreeMap<usize, usize> {
    let mut pairs = BTreeMap::new();
    let mut taken = BTreeSet::new();
    for (i, j) in pairs_in_one_place(olds, news, ids) {
        pairs.insert(i, j);
        taken.insert(j);
    }
    let same_name = |a: &Instruction, b: &Instruction| {
        a.name == b.name
            && olds.iter().filter(|o| o.name == a.name).count() == 1
            && news.iter().filter(|n| n.name == b.name).count() == 1
    };
    let same_rules = |a: &Instruction, b: &Instruction| {
        !news.iter().any(|n| n.name == a.name)
            && !olds.iter().any(|o| o.name == b.name)
            && likeness(a, b, ids) >= SAME_INSTRUCTION
    };
    let is_same: [SameInstruction; 2] = [&same_name, &same_rules];
    for is_same in is_same {
        for (i, a) in olds.iter().enumerate() {
            if pairs.contains_key(&i) {
                continue;
            }
            let candidates: Vec<usize> = (0..news.len())
                .filter(|j| !taken.contains(j) && is_same(a, &news[*j]))
                .collect();
            if let [j] = candidates[..] {
                pairs.insert(i, j);
                taken.insert(j);
            }
        }
    }
    pairs
}

fn pairs_in_one_place(
    olds: &[Instruction],
    news: &[Instruction],
    ids: &Identifiers,
) -> Vec<(usize, usize)> {
    let by_place = |all: &[Instruction]| {
        let mut places: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
        for (i, ins) in all.iter().enumerate() {
            let place = (ins.root.clone(), ins.name.clone());
            places.entry(place).or_default().push(i);
        }
        places
    };
    let mut news_by_place = by_place(news);
    let mut pairs = Vec::new();
    for (place, mut before) in by_place(olds) {
        let mut after = news_by_place.remove(&place).unwrap_or_default();
        let is_one_to_one = matches!((&before[..], &after[..]), ([_], [_]));
        if !is_one_to_one {
            before.retain(|i| {
                let same = after
                    .iter()
                    .position(|j| is_unchanged(&olds[*i], &news[*j], ids));
                pairs.extend(same.map(|at| (*i, after.remove(at))));
                same.is_none()
            });
        }
        if before.len() == after.len() {
            pairs.extend(before.into_iter().zip(after));
        }
    }
    pairs
}

fn is_unchanged(a: &Instruction, b: &Instruction, ids: &Identifiers) -> bool {
    [(a, b), (b, a)].into_iter().all(|(before, after)| {
        let (mut changes, mut renames) = (Vec::new(), Vec::new());
        compare(before, after, ids, &mut changes, &mut renames);
        changes.is_empty() && renames.is_empty()
    })
}

fn likeness(a: &Instruction, b: &Instruction, ids: &Identifiers) -> f64 {
    if a.map.accounts.len() != b.map.accounts.len() || a.rules.is_empty() {
        return 0.0;
    }
    let renames = pair_accounts(a, b, ids);
    let olds: BTreeSet<String> = a
        .rules
        .values()
        .map(|rule| rule.renamed(&renames).text)
        .collect();
    let news: BTreeSet<String> = b.rules.keys().cloned().collect();
    olds.intersection(&news).count() as f64 / olds.union(&news).count() as f64
}

fn last_segment(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

fn pair_accounts(
    before: &Instruction,
    after: &Instruction,
    ids: &Identifiers,
) -> BTreeMap<String, String> {
    let unmatched = |of: &InstructionMap, other: &InstructionMap| -> Vec<AccountMap> {
        of.accounts
            .iter()
            .filter(|a| !other.accounts.iter().any(|b| b.name == a.name))
            .cloned()
            .collect()
    };
    let mut olds = unmatched(before.map, after.map);
    let mut news = unmatched(after.map, before.map);
    let mut renames = BTreeMap::new();
    let same_field =
        |a: &AccountMap, b: &AccountMap| last_segment(&a.name) == last_segment(&b.name);
    let same_word = |a: &AccountMap, b: &AccountMap| ids.is_a_rename(&a.name, &b.name);
    let same_rules = |a: &AccountMap, b: &AccountMap| {
        let one = BTreeMap::from([(a.name.clone(), b.name.clone())]);
        let of = |ins: &Instruction, name: &str, renames: &BTreeMap<String, String>| {
            ins.rules
                .values()
                .filter(|r| r.accounts.contains(name))
                .map(|r| r.renamed(renames).text)
                .collect::<BTreeSet<String>>()
        };
        let (old, new) = (
            of(before, &a.name, &one),
            of(after, &b.name, &BTreeMap::new()),
        );
        a.kind == b.kind && a.writable == b.writable && !old.is_empty() && old == new
    };
    let is_same: [SameAccount; 3] = [&same_field, &same_word, &same_rules];
    for is_same in is_same {
        olds.retain(|a| {
            let candidates: Vec<usize> =
                (0..news.len()).filter(|j| is_same(a, &news[*j])).collect();
            match candidates[..] {
                [j] => {
                    renames.insert(a.name.clone(), news.remove(j).name);
                    false
                }
                _ => true,
            }
        });
    }
    renames
}

fn compare(
    before: &Instruction,
    after: &Instruction,
    ids: &Identifiers,
    changes: &mut Vec<Change>,
    renames: &mut Vec<Rename>,
) {
    let accounts = pair_accounts(before, after, ids);
    renames.extend(accounts.iter().map(|(old, new)| Rename {
        what: "account".into(),
        instruction: after.name.clone(),
        old: old.clone(),
        new: new.clone(),
    }));
    if before.map.body_resolved && !after.map.body_resolved {
        changes.push(Change {
            reason: Some("the body of this instruction could be read before and cannot now".into()),
            old_span: Some(before.ep.span.clone()),
            new_span: Some(after.ep.span.clone()),
            ..change(ChangeKind::Unclear, &after.name)
        });
        return;
    }
    let renamed = |name: &String| accounts.get(name).unwrap_or(name).clone();
    let olds: Vec<Rule> = before
        .rules
        .values()
        .map(|r| r.renamed(&accounts))
        .collect();
    let mut gone: Vec<Rule> = Vec::new();
    let mut fresh: BTreeMap<String, Rule> = after.rules.clone();
    for old in olds {
        match fresh.remove(&old.text) {
            Some(new) => moved_between_paths(&old, &new, after, changes),
            None => gone.push(old),
        }
    }
    gone.retain(|old| {
        let candidates: Vec<String> = fresh
            .values()
            .filter(|new| {
                let mut wordings = new.both_orders();
                wordings.any(|text| ids.is_a_rename(&old.text, &text))
            })
            .map(|new| new.text.clone())
            .collect();
        match &candidates[..] {
            [text] => {
                if let Some(new) = fresh.remove(text) {
                    renames.push(Rename {
                        what: "check".into(),
                        instruction: after.name.clone(),
                        old: old.text.clone(),
                        new: new.text.clone(),
                    });
                    moved_between_paths(old, &new, after, changes);
                }
                false
            }
            _ => true,
        }
    });
    let old_names: BTreeSet<String> = before
        .map
        .accounts
        .iter()
        .map(|a| renamed(&a.name))
        .collect();
    let new_names: BTreeSet<String> = after.map.accounts.iter().map(|a| a.name.clone()).collect();
    for old in &gone {
        lost(old, after, &new_names, &mut fresh, changes);
    }
    for new in fresh.values() {
        if new.accounts.iter().any(|a| old_names.contains(a)) {
            changes.push(Change {
                account: subject_account(new),
                now: Some(described(new)),
                new_span: Some(new.span.clone()),
                ..change(ChangeKind::Added, &after.name)
            });
        }
    }
    for account in &after.map.accounts {
        let earlier = before
            .map
            .accounts
            .iter()
            .find(|a| renamed(&a.name) == account.name);
        became(before, after, earlier, account, changes);
    }
    no_signer(Some(before), after, changes);
}

fn described(rule: &Rule) -> String {
    match &rule.enforcement {
        Enforcement::Always => rule.text.clone(),
        Enforcement::Sometimes { condition, .. } => format!("{}, when {condition}", rule.text),
        Enforcement::Unknown { reason } => format!("{} ({reason})", rule.text),
    }
}

fn subject_account(rule: &Rule) -> Option<String> {
    match &rule.subject {
        Subject::Signer(account) | Subject::Type(account) => Some(account.clone()),
        Subject::Sides { .. } | Subject::Other(_) => {
            match rule.accounts.iter().collect::<Vec<_>>()[..] {
                [only] => Some(only.clone()),
                _ => None,
            }
        }
    }
}

fn moved_between_paths(old: &Rule, new: &Rule, after: &Instruction, changes: &mut Vec<Change>) {
    let (kind, reason) = match (&old.enforcement, &new.enforcement) {
        (Enforcement::Always, Enforcement::Sometimes { condition, .. }) => {
            (ChangeKind::Weakened, format!("now only when {condition}"))
        }
        (Enforcement::Always, Enforcement::Unknown { reason }) => {
            (ChangeKind::Unclear, reason.clone())
        }
        (Enforcement::Sometimes { condition, .. }, Enforcement::Always) => (
            ChangeKind::Strengthened,
            format!("before, only when {condition}"),
        ),
        _ => return,
    };
    changes.push(Change {
        account: subject_account(new),
        was: Some(old.text.clone()),
        now: Some(new.text.clone()),
        reason: Some(reason),
        old_span: Some(old.span.clone()),
        new_span: Some(new.span.clone()),
        ..change(kind, &after.name)
    });
}

fn lost(
    old: &Rule,
    after: &Instruction,
    new_names: &BTreeSet<String>,
    fresh: &mut BTreeMap<String, Rule>,
    changes: &mut Vec<Change>,
) {
    if was_not_read(after.program, &old.span) {
        changes.push(Change {
            account: subject_account(old),
            was: Some(described(old)),
            reason: Some(format!("{} was not read in the new version", old.span.file)),
            old_span: Some(old.span.clone()),
            new_span: Some(after.ep.span.clone()),
            ..change(ChangeKind::Unclear, &after.name)
        });
        return;
    }
    let is_a_signer = matches!(old.subject, Subject::Signer(_));
    let still_there = |a: &String| new_names.contains(a);
    if !is_a_signer && !old.accounts.is_empty() && !old.accounts.iter().any(still_there) {
        return;
    }
    let place = after
        .map
        .accounts
        .iter()
        .find(|a| old.accounts.contains(&a.name))
        .map_or(&after.ep.span, |a| &a.span);
    let base = Change {
        account: subject_account(old),
        was: Some(described(old)),
        old_span: Some(old.span.clone()),
        new_span: Some(place.clone()),
        ..change(ChangeKind::Removed, &after.name)
    };
    let checks = || after.ep.checks.iter().flat_map(|r| &r.checks);
    let always = |text: &str| checks().find(|c| c.enforcement.is_always() && c.text == text);
    let alternative = checks().find(|c| {
        c.kind == CheckKind::OneOf
            && alternatives(&c.text).any(|all| all.contains(&old.checked.as_str()))
    });
    if let Some(check) = alternative {
        fresh.retain(|_, new| new.checked != check.text);
        changes.push(Change {
            kind: ChangeKind::Weakened,
            now: Some(check.text.clone()),
            reason: Some("it is now one of several alternatives".into()),
            new_span: Some(check.span.clone()),
            ..base
        });
        return;
    }
    let had_alternatives = alternatives(&old.checked).count() > 1;
    let only_one_left = alternatives(&old.checked).find_map(|all| {
        all.iter()
            .map(|text| always(text))
            .collect::<Option<Vec<_>>>()
    });
    if had_alternatives
        && let Some(left) = only_one_left
        && let [first, ..] = left[..]
    {
        let texts: Vec<&str> = left.iter().map(|check| check.text.as_str()).collect();
        fresh.retain(|_, new| !texts.contains(&new.checked.as_str()));
        changes.push(Change {
            kind: ChangeKind::Strengthened,
            now: Some(texts.join(AND)),
            reason: Some("before, it was one of several alternatives".into()),
            new_span: Some(first.span.clone()),
            ..base
        });
        return;
    }
    let replacement: Vec<String> = fresh
        .values()
        .filter(|new| replaces(old, new))
        .map(|new| new.text.clone())
        .collect();
    if let [text] = &replacement[..]
        && let Some(new) = fresh.remove(text)
    {
        changes.push(Change {
            kind: ChangeKind::Changed,
            now: Some(described(&new)),
            new_span: Some(new.span),
            ..base
        });
        return;
    }
    if let Some(gap) = gap_about(after, &old.accounts, fresh) {
        changes.push(Change {
            kind: ChangeKind::Unclear,
            reason: Some(gap.reason.clone()),
            new_span: Some(gap.span.clone()),
            ..base
        });
        return;
    }
    changes.push(base);
}

fn alternatives(text: &str) -> impl Iterator<Item = Vec<&str>> {
    text.split(OR).map(|all| all.split(AND).collect())
}

fn replaces(old: &Rule, new: &Rule) -> bool {
    old.enforcement.is_always() == new.enforcement.is_always()
        && match (&old.subject, &new.subject) {
            (
                Subject::Sides { equal, sides },
                Subject::Sides {
                    equal: new_equal,
                    sides: new_sides,
                },
            ) => equal == new_equal && sides.iter().any(|side| new_sides.contains(side)),
            (Subject::Type(a), Subject::Type(b)) => a == b,
            (Subject::Other(a), Subject::Other(b)) => a == b,
            _ => false,
        }
}

fn gap_about<'a>(
    after: &'a Instruction,
    accounts: &BTreeSet<String>,
    fresh: &BTreeMap<String, Rule>,
) -> Option<&'a Gap> {
    let is_at = |gap: &Gap, rule: &Rule| rule.span == gap.span;
    let was_there_before = |gap: &Gap| {
        gap.reason.starts_with(FORM_NOT_FOLLOWED)
            && after.rules.values().any(|rule| is_at(gap, rule))
            && !fresh.values().any(|rule| is_at(gap, rule))
    };
    after.map.unresolved.iter().find(|gap| {
        gap.leaves_a_question
            && gap.accounts.iter().any(|a| accounts.contains(a))
            && !was_there_before(gap)
    })
}

fn unbound(after: &Instruction, account: &AccountMap, was: Option<String>) -> Change {
    let now = match account.status {
        _ if !account.checks_that_name_no_identity().is_empty() => {
            "none of its checks says which account it must be"
        }
        _ if account.only_picks_a_branch().is_some() => {
            "it is only tested to pick a branch; the test rejects nothing by itself"
        }
        AccountStatus::TypeOnly => "only its type is checked",
        _ => "no check was found for it",
    };
    Change {
        account: Some(account.name.clone()),
        was,
        now: Some(now.into()),
        new_span: Some(account.span.clone()),
        ..change(ChangeKind::Unbound, &after.name)
    }
}

fn became(
    before: &Instruction,
    after: &Instruction,
    earlier: Option<&AccountMap>,
    account: &AccountMap,
    changes: &mut Vec<Change>,
) {
    let was_tied = |a: &AccountMap| {
        matches!(
            a.status,
            AccountStatus::Bound | AccountStatus::Checked | AccountStatus::Sometimes
        )
    };
    match (earlier, account.status) {
        (None, AccountStatus::Unbound) => changes.push(unbound(after, account, None)),
        (Some(old), AccountStatus::Unbound | AccountStatus::TypeOnly) if was_tied(old) => {
            let was = if old.bound_to.is_empty() {
                "checked".to_string()
            } else {
                let partners: BTreeSet<&str> =
                    old.bound_to.iter().map(|b| b.account.as_str()).collect();
                format!(
                    "bound to {}",
                    partners.into_iter().collect::<Vec<_>>().join(", ")
                )
            };
            changes.push(Change {
                old_span: Some(old.span.clone()),
                ..unbound(after, account, Some(was))
            });
        }
        (Some(old), AccountStatus::Unknown) if was_tied(old) && before.map.body_resolved => {
            changes.push(Change {
                account: Some(account.name.clone()),
                reason: account.unresolved.first().map(|gap| gap.reason.clone()),
                old_span: Some(old.span.clone()),
                new_span: account.unresolved.first().map(|gap| gap.span.clone()),
                ..change(ChangeKind::Unclear, &after.name)
            });
        }
        _ => {}
    }
}

fn no_signer(before: Option<&Instruction>, after: &Instruction, changes: &mut Vec<Change>) {
    let Some(now) = &after.map.no_signer else {
        return;
    };
    if before.is_some_and(|b| b.map.no_signer.is_some()) {
        return;
    }
    changes.push(Change {
        now: Some(now.note.clone()),
        old_span: before.map(|b| b.ep.span.clone()),
        new_span: Some(now.span.clone()),
        ..change(ChangeKind::NoSigner, &after.name)
    });
}
