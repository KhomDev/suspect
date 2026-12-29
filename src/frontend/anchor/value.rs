use std::collections::{BTreeMap, BTreeSet};

use crate::checks::{CheckKind, EnforcedAt, Enforcement, SELECTS_A_BRANCH, Side, Statement};
use crate::span::Span;

pub(super) type Names = BTreeSet<String>;
pub(super) type Facts = BTreeMap<Fact, Info>;

const MAX_TEXT: usize = 2000;
const MAX_ALTERNATIVES: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Fact {
    Signer(String),
    Compare {
        left: Side,
        equal: bool,
        right: Side,
        identity: bool,
    },
    AnyOf(Vec<Vec<Fact>>),
    Holds {
        text: String,
        mentions: Names,
        carries: Names,
    },
    Property {
        account: String,
        kind: CheckKind,
        text: String,
    },
    Callee {
        callee: String,
        text: String,
        accounts: Names,
        signer: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Info {
    pub(super) kind: Option<CheckKind>,
    pub(super) span: Span,
    pub(super) at: EnforcedAt,
    pub(super) declared_on: Option<String>,
    pub(super) enforcement: Enforcement,
    pub(super) also_at: BTreeSet<Span>,
}

impl Info {
    fn places(&self) -> impl Iterator<Item = &Span> {
        std::iter::once(&self.span).chain(&self.also_at)
    }

    fn found_also_in<'i>(mut self, others: impl IntoIterator<Item = &'i Info>) -> Info {
        for place in others.into_iter().flat_map(Info::places) {
            if *place != self.span {
                self.also_at.insert(place.clone());
            }
        }
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Cond {
    pub(super) yes: Option<Facts>,
    pub(super) no: Option<Facts>,
    pub(super) text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Val {
    Context,
    Accounts {
        prefix: String,
        ty: String,
    },
    Account {
        name: String,
        raw: bool,
    },
    Data {
        account: String,
        path: String,
        ty: Option<String>,
    },
    Key(String),
    Owner(String),
    Bytes(String),
    Derived {
        text: String,
        accounts: Names,
    },
    Struct {
        name: String,
        fields: BTreeMap<String, Val>,
    },
    Items(Vec<Val>),
    Bool(Cond),
    Success {
        value: Box<Val>,
        when_ok: Facts,
        certain: bool,
    },
    Failure,
    Closure(usize),
    Opaque {
        text: String,
        mentions: Names,
        carries: Names,
    },
}

pub(super) fn clip(text: String) -> String {
    if text.chars().count() <= MAX_TEXT {
        return text;
    }
    let fingerprint = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("an expression too long to print, number {fingerprint:016x}")
}

const COMPARISONS: [(&str, &str); 6] = [
    (" == ", " != "),
    (" != ", " == "),
    (" <= ", " > "),
    (" >= ", " < "),
    (" < ", " >= "),
    (" > ", " <= "),
];

pub(super) fn opposite(text: &str) -> String {
    if let Some(inner) = in_parentheses(text) {
        return opposite(inner);
    }
    for (operator, other) in [(" || ", " && "), (" && ", " || ")] {
        let parts = split_outside_brackets(text, operator);
        if parts.len() > 1 {
            let parts: Vec<String> = parts.into_iter().map(opposite).collect();
            return if other == " && " {
                all_of(&parts)
            } else {
                parts.join(other)
            };
        }
    }
    if let Some(inner) = text.strip_prefix('!').and_then(in_parentheses) {
        return inner.to_string();
    }
    let mut compared = COMPARISONS.iter().filter_map(|(operator, other)| {
        match split_outside_brackets(text, operator)[..] {
            [left, right] => Some(format!("{left}{other}{right}")),
            [_] => None,
            _ => Some(format!("!({text})")),
        }
    });
    match (compared.next(), compared.next()) {
        (Some(only), None) => only,
        (Some(_), Some(_)) => format!("!({text})"),
        (None, _) => match text.strip_prefix('!') {
            Some(inner) if !inner.contains(' ') => inner.to_string(),
            _ if text.contains(' ') => format!("!({text})"),
            _ => format!("!{text}"),
        },
    }
}

pub(super) fn all_of(parts: &[String]) -> String {
    let mut terms: Vec<&str> = Vec::new();
    for term in parts
        .iter()
        .flat_map(|part| split_outside_brackets(part, " && "))
    {
        if !terms.contains(&term) {
            terms.push(term);
        }
    }
    let is_one = terms.len() == 1;
    let in_a_row = |term: &str| {
        if is_one || split_outside_brackets(term, " || ").len() == 1 {
            term.to_string()
        } else {
            format!("({term})")
        }
    };
    terms
        .into_iter()
        .map(in_a_row)
        .collect::<Vec<_>>()
        .join(" && ")
}

fn any_of(alternatives: &BTreeSet<String>) -> String {
    let without_what_is_implied = |alternative: &String| -> String {
        let needed: Vec<String> = split_outside_brackets(alternative, " && ")
            .into_iter()
            .filter(|term| !alternatives.contains(&opposite(term)))
            .map(str::to_string)
            .collect();
        if needed.is_empty() {
            alternative.clone()
        } else {
            all_of(&needed)
        }
    };
    let shortened: BTreeSet<String> = alternatives.iter().map(without_what_is_implied).collect();
    shortened.into_iter().collect::<Vec<_>>().join(" || ")
}

fn in_parentheses(text: &str) -> Option<&str> {
    let inner = text.strip_prefix('(')?.strip_suffix(')')?;
    let mut depth = 0_i32;
    for c in inner.chars() {
        depth += bracket(c);
        if depth < 0 {
            return None;
        }
    }
    (depth == 0).then_some(inner)
}

fn bracket(c: char) -> i32 {
    match c {
        '(' | '[' | '{' => 1,
        ')' | ']' | '}' => -1,
        _ => 0,
    }
}

fn split_outside_brackets<'t>(text: &'t str, operator: &str) -> Vec<&'t str> {
    if text.contains(['"', '\'']) {
        return vec![text];
    }
    let mut parts = Vec::new();
    let (mut start, mut depth) = (0, 0_i32);
    for (at, c) in text.char_indices() {
        depth += bracket(c);
        if depth == 0 && at >= start && text[at..].starts_with(operator) {
            parts.push(&text[start..at]);
            start = at + operator.len();
        }
    }
    parts.push(&text[start..]);
    parts
}

impl Cond {
    pub(super) fn constant(value: bool) -> Cond {
        Cond {
            yes: value.then(Facts::new),
            no: (!value).then(Facts::new),
            text: value.to_string(),
        }
    }

    pub(super) fn unknown(text: String) -> Cond {
        Cond {
            yes: Some(Facts::new()),
            no: Some(Facts::new()),
            text,
        }
    }

    pub(super) fn negated(self) -> Cond {
        Cond {
            text: opposite(&self.text),
            yes: self.no,
            no: self.yes,
        }
    }

    pub(super) fn and(self, other: Cond) -> Cond {
        Cond {
            yes: match (self.yes, other.yes) {
                (Some(a), Some(b)) => Some(both(a, b)),
                _ => None,
            },
            no: match (self.no, other.no) {
                (Some(a), Some(b)) => Some(either(a, b)),
                (a, b) => a.or(b),
            },
            text: clip(format!("{} && {}", self.text, other.text)),
        }
    }

    pub(super) fn or(self, other: Cond) -> Cond {
        let text = clip(format!("{} || {}", self.text, other.text));
        let mut out = self.negated().and(other.negated()).negated();
        out.text = text;
        out
    }
}

pub(super) fn both(mut a: Facts, b: Facts) -> Facts {
    for (fact, info) in b {
        add(&mut a, fact, info);
    }
    a
}

pub(super) fn add(facts: &mut Facts, fact: Fact, info: Info) {
    match facts.get_mut(&fact) {
        Some(known) if !known.enforcement.is_always() && info.enforcement.is_always() => {
            *known = info;
        }
        Some(known) => {
            if let (
                Enforcement::Sometimes { condition: one, .. },
                Enforcement::Sometimes {
                    condition: other, ..
                },
            ) = (&known.enforcement, &info.enforcement)
                && one != other
            {
                if other == SELECTS_A_BRANCH {
                    return;
                }
                if one == SELECTS_A_BRANCH {
                    *known = info;
                    return;
                }
                let condition = clip(any_of(&[one.clone(), other.clone()].into()));
                let mut joined = known.clone().found_also_in([&info]);
                if let Enforcement::Sometimes { condition: old, .. } = &mut joined.enforcement {
                    *old = condition;
                }
                *known = joined;
            }
        }
        None => {
            facts.insert(fact, info);
        }
    }
}

pub(super) fn either(a: Facts, b: Facts) -> Facts {
    let sure = |facts: Facts| -> Facts {
        facts
            .into_iter()
            .filter(|(_, info)| info.enforcement.is_always())
            .collect()
    };
    let (a, b) = (sure(a), sure(b));
    let mut out: Facts = a
        .iter()
        .filter(|(fact, _)| b.contains_key(*fact))
        .map(|(fact, info)| (fact.clone(), info.clone()))
        .collect();
    let rest = |facts: &Facts| -> Vec<(Fact, Info)> {
        facts
            .iter()
            .filter(|(fact, _)| !out.contains_key(*fact))
            .map(|(fact, info)| (fact.clone(), info.clone()))
            .collect()
    };
    let (left, right) = (rest(&a), rest(&b));
    let Some(info) = left.first().map(|(_, info)| info.clone()) else {
        return out;
    };
    if right.is_empty() {
        return out;
    }
    let mut alternatives = as_alternatives(left);
    for alternative in as_alternatives(right) {
        if !alternatives.contains(&alternative) {
            alternatives.push(alternative);
        }
    }
    alternatives.sort();
    alternatives.truncate(MAX_ALTERNATIVES);
    out.insert(Fact::AnyOf(alternatives), info);
    out
}

fn as_alternatives(facts: Vec<(Fact, Info)>) -> Vec<Vec<Fact>> {
    if let [(Fact::AnyOf(alternatives), _)] = facts.as_slice() {
        return alternatives.clone();
    }
    vec![facts.into_iter().map(|(fact, _)| fact).collect()]
}

pub(super) fn under(facts: Facts, condition: &str, span: &Span) -> Facts {
    facts
        .into_iter()
        .map(|(fact, mut info)| {
            if info.enforcement.is_always() {
                info.enforcement = Enforcement::Sometimes {
                    condition: condition.to_string(),
                    span: span.clone(),
                };
            }
            (fact, info)
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Label {
    pub(super) text: String,
    pub(super) span: Span,
}

impl Label {
    pub(super) fn inside(self, outer: &Option<Label>) -> Label {
        match outer {
            Some(outer) => Label {
                text: all_of(&[outer.text.clone(), self.text]),
                span: self.span,
            },
            None => self,
        }
    }
}

pub(super) fn merge(ways: Vec<(Facts, Option<Label>)>) -> Facts {
    if ways.len() == 1 {
        return ways.into_iter().next().map(|w| w.0).unwrap_or_default();
    }
    let every: BTreeSet<&Fact> = ways.iter().flat_map(|(facts, _)| facts.keys()).collect();
    let mut out = Facts::new();
    for fact in every {
        out.insert(fact.clone(), across_ways(fact, &ways));
    }
    for (fact, info) in alternatives_across(&ways) {
        add(&mut out, fact, info);
    }
    out
}

pub(super) fn selects(enforcement: &Enforcement) -> bool {
    matches!(enforcement, Enforcement::Sometimes { condition, .. } if condition == SELECTS_A_BRANCH)
}

fn assumes(condition: &str, statement: &str) -> bool {
    let sides = |text: &str| -> BTreeSet<String> {
        split_outside_brackets(text, " == ")
            .into_iter()
            .map(str::to_string)
            .collect()
    };
    split_outside_brackets(condition, " || ").iter().all(|way| {
        split_outside_brackets(way, " && ").iter().any(|part| {
            *part == statement || sides(part).len() > 1 && sides(part) == sides(statement)
        })
    })
}

fn across_ways(fact: &Fact, ways: &[(Facts, Option<Label>)]) -> Info {
    let known: Vec<&Info> = ways
        .iter()
        .filter_map(|(facts, _)| facts.get(fact))
        .collect();
    let same_everywhere =
        known.len() == ways.len() && known.iter().all(|i| i.enforcement == known[0].enforcement);
    if same_everywhere {
        return known[0].clone().found_also_in(known);
    }
    let undecided = known
        .iter()
        .find(|info| matches!(info.enforcement, Enforcement::Unknown { .. }));
    let only_selects = known.iter().all(|info| selects(&info.enforcement));
    if let Some(info) = undecided.or(known.first().filter(|_| only_selects)) {
        return (*info).clone();
    }
    let mut runs = Vec::new();
    let mut is_skipped = Vec::new();
    let mut place = None;
    for (facts, label) in ways {
        let on_this_way = label.as_ref().map(|l| l.text.clone());
        place = place.or_else(|| label.as_ref().map(|l| l.span.clone()));
        let both = |condition: String| match &on_this_way {
            Some(label) => Some(all_of(&[label.clone(), condition])),
            None => Some(condition),
        };
        match facts.get(fact).map(|info| &info.enforcement) {
            Some(Enforcement::Always) => runs.push(on_this_way),
            Some(only_selects) if selects(only_selects) => is_skipped.push(on_this_way),
            Some(Enforcement::Sometimes { condition, .. }) => {
                runs.push(both(condition.clone()));
                is_skipped.push(both(opposite(condition)));
            }
            Some(Enforcement::Unknown { .. }) => {}
            None => is_skipped.push(on_this_way),
        }
    }
    let own_text = fact.text();
    let picks_a_branch = || Info {
        enforcement: Enforcement::Sometimes {
            condition: SELECTS_A_BRANCH.to_string(),
            span: known[0].span.clone(),
        },
        ..known[0].clone()
    };
    let has_other_reasons = runs
        .iter()
        .any(|way| !way.as_ref().is_some_and(|c| assumes(c, &own_text)));
    if !has_other_reasons && !runs.is_empty() {
        return picks_a_branch();
    }
    runs.retain(|way| !way.as_ref().is_some_and(|c| assumes(c, &own_text)));
    let ways_that_skip = is_skipped.len();
    is_skipped.retain(|way| !way.as_ref().is_some_and(|c| contradicts_itself(c)));
    let one_place_always_runs = is_skipped.is_empty() && ways_that_skip > 0;
    let all_named = |conditions: Vec<Option<String>>| -> Option<String> {
        Some(any_of(&conditions.into_iter().collect::<Option<_>>()?))
    };
    let when_run = all_named(runs);
    let unless_skipped = all_named(is_skipped).map(|text| opposite(&text));
    let condition = [when_run, unless_skipped]
        .into_iter()
        .flatten()
        .min_by_key(|text| text.chars().count())
        .unwrap_or_else(|| "on some paths only".to_string());
    if !one_place_always_runs && assumes(&condition, &own_text) {
        return picks_a_branch();
    }
    let condition = without_alternatives_that_assume(&condition, &own_text);
    let info = known
        .iter()
        .find(|info| !selects(&info.enforcement))
        .unwrap_or(&known[0]);
    let condition = match ways.first().and_then(|(_, label)| label.as_ref()) {
        Some(label) if one_place_always_runs => {
            format!("`{}` decides which of these places runs it", label.text)
        }
        _ => condition,
    };
    let checking = known
        .iter()
        .copied()
        .filter(|info| !selects(&info.enforcement));
    Info {
        enforcement: Enforcement::Sometimes {
            condition: clip(condition),
            span: place.unwrap_or_else(|| info.span.clone()),
        },
        ..(*info).clone().found_also_in(checking)
    }
}

fn without_alternatives_that_assume(condition: &str, statement: &str) -> String {
    let others: Vec<&str> = split_outside_brackets(condition, " || ")
        .into_iter()
        .filter(|alternative| !assumes(alternative, statement))
        .collect();
    others.join(" || ")
}

fn contradicts_itself(condition: &str) -> bool {
    let terms = split_outside_brackets(condition, " && ");
    terms
        .iter()
        .any(|term| terms.contains(&opposite(term).as_str()))
}

fn alternatives_across(ways: &[(Facts, Option<Label>)]) -> Vec<(Fact, Info)> {
    let mut accounts: Option<Names> = None;
    for (facts, _) in ways {
        let here: Names = facts
            .iter()
            .filter(|(_, info)| info.enforcement.is_always())
            .flat_map(|(fact, _)| fact.identifies())
            .collect();
        accounts = Some(match accounts {
            None => here,
            Some(before) => before.intersection(&here).cloned().collect(),
        });
    }
    let mut out = Vec::new();
    for account in accounts.unwrap_or_default() {
        let on_every_way = |fact: &Fact| {
            ways.iter().all(|(facts, _)| {
                facts
                    .get(fact)
                    .is_some_and(|info| info.enforcement.is_always())
            })
        };
        let mut already_tied = false;
        let mut every_way_adds_one = true;
        let mut alternatives: Vec<Vec<Fact>> = Vec::new();
        let mut first: Option<Info> = None;
        for (facts, _) in ways {
            let naming = facts.iter().filter(|(fact, info)| {
                info.enforcement.is_always() && fact.identifies().contains(&account)
            });
            let (shared, own): (Vec<_>, Vec<_>) = naming.partition(|(fact, _)| on_every_way(fact));
            already_tied |= shared
                .iter()
                .any(|(fact, _)| !matches!(fact, Fact::Signer(_) | Fact::Property { .. }));
            every_way_adds_one &= !own.is_empty();
            first = first.or_else(|| own.first().map(|(_, info)| (*info).clone()));
            let alternative: Vec<Fact> = own.iter().map(|(fact, _)| (*fact).clone()).collect();
            let nested = match alternative.as_slice() {
                [Fact::AnyOf(nested)] => nested.clone(),
                _ => vec![alternative],
            };
            for alternative in nested {
                if !alternatives.contains(&alternative) {
                    alternatives.push(alternative);
                }
            }
        }
        alternatives.sort();
        if !already_tied
            && every_way_adds_one
            && alternatives.len() <= MAX_ALTERNATIVES
            && let Some(info) = first
        {
            out.push((Fact::AnyOf(alternatives), info));
        }
    }
    out
}

pub(super) fn common(a: Option<Facts>, b: &Facts) -> Facts {
    match a {
        None => b.clone(),
        Some(a) => a
            .into_iter()
            .filter(|(fact, info)| {
                info.enforcement.is_always()
                    && b.get(fact)
                        .is_some_and(|other| other.enforcement.is_always())
            })
            .collect(),
    }
}

impl Fact {
    pub(super) fn text(&self) -> String {
        match self {
            Fact::Signer(account) => format!("{account}.is_signer"),
            Fact::Compare {
                left, equal, right, ..
            } => format!(
                "{} {} {}",
                side_text(left),
                if *equal { "==" } else { "!=" },
                side_text(right)
            ),
            Fact::AnyOf(alternatives) => alternatives
                .iter()
                .map(|facts| {
                    facts
                        .iter()
                        .map(Fact::text)
                        .collect::<Vec<_>>()
                        .join(" && ")
                })
                .collect::<Vec<_>>()
                .join(" || "),
            Fact::Holds { text, .. } | Fact::Property { text, .. } => text.clone(),
            Fact::Callee { callee, text, .. } => format!("{callee}: {text}"),
        }
    }

    pub(super) fn mentions(&self) -> Names {
        match self {
            Fact::Signer(account) | Fact::Property { account, .. } => {
                Names::from([account.clone()])
            }
            Fact::Compare { left, right, .. } => {
                let mut out = left.accounts();
                out.extend(right.accounts());
                out
            }
            Fact::AnyOf(alternatives) => alternatives
                .iter()
                .flatten()
                .flat_map(Fact::mentions)
                .collect(),
            Fact::Holds {
                mentions, carries, ..
            } => mentions.union(carries).cloned().collect(),
            Fact::Callee { accounts, .. } => accounts.clone(),
        }
    }

    pub(super) fn identities_it_could_settle(&self) -> Names {
        match self {
            Fact::AnyOf(alternatives) => alternatives
                .iter()
                .flatten()
                .flat_map(Fact::identities_it_could_settle)
                .collect(),
            Fact::Compare {
                left,
                right,
                identity,
                ..
            } => Fact::Compare {
                left: left.clone(),
                equal: true,
                right: right.clone(),
                identity: *identity,
            }
            .identifies(),
            Fact::Holds { carries, .. } => carries.clone(),
            other => other.identifies(),
        }
    }

    pub(super) fn is_about_a_signature(&self) -> bool {
        match self {
            Fact::Signer(_) => true,
            Fact::AnyOf(alternatives) => alternatives
                .iter()
                .flatten()
                .any(Fact::is_about_a_signature),
            _ => false,
        }
    }

    pub(super) fn identifies(&self) -> Names {
        match self {
            Fact::Signer(account) => Names::from([account.clone()]),
            Fact::Property { account, kind, .. } => match kind {
                CheckKind::Type | CheckKind::Owner | CheckKind::Address | CheckKind::Init => {
                    Names::from([account.clone()])
                }
                _ => Names::new(),
            },
            Fact::Compare {
                left,
                equal: true,
                right,
                identity: true,
            } => {
                let mut out = Names::new();
                for (side, other) in [(left, right), (right, left)] {
                    match side {
                        Side::Key { account } | Side::Field { account, .. }
                            if other.accounts() != Names::from([account.clone()]) =>
                        {
                            out.insert(account.clone());
                        }
                        Side::OwnerProgram { account } => {
                            out.insert(account.clone());
                        }
                        Side::Derived { accounts, .. } => out.extend(accounts.iter().cloned()),
                        _ => {}
                    }
                }
                out
            }
            Fact::AnyOf(alternatives) => {
                let mut all: Option<Names> = None;
                for facts in alternatives {
                    let here: Names = facts.iter().flat_map(Fact::identifies).collect();
                    all = Some(match all {
                        None => here,
                        Some(before) => before.intersection(&here).cloned().collect(),
                    });
                }
                all.unwrap_or_default()
            }
            Fact::Callee { .. } | Fact::Compare { .. } | Fact::Holds { .. } => Names::new(),
        }
    }

    pub(super) fn statement(&self) -> Option<Statement> {
        match self {
            Fact::Compare {
                left, equal, right, ..
            } => Some(Statement {
                left: left.clone(),
                equal: *equal,
                right: right.clone(),
            }),
            _ => None,
        }
    }

    pub(super) fn statements_in_alternatives(&self) -> Vec<Statement> {
        let Fact::AnyOf(alternatives) = self else {
            return Vec::new();
        };
        alternatives
            .iter()
            .flatten()
            .flat_map(|fact| {
                fact.statement()
                    .into_iter()
                    .chain(fact.statements_in_alternatives())
            })
            .collect()
    }

    pub(super) fn says_what_an_account_is(&self) -> bool {
        match self {
            Fact::Holds { .. } => !self.compares_the_key_of().is_empty(),
            Fact::AnyOf(alternatives) => alternatives
                .iter()
                .flatten()
                .any(Fact::says_what_an_account_is),
            _ => !self.is_a_difference(),
        }
    }

    pub(super) fn is_a_difference(&self) -> bool {
        match self {
            Fact::Compare { equal, .. } => !equal,
            Fact::Holds { text, .. } => {
                text.starts_with('!') || split_outside_brackets(text, " != ").len() > 1
            }
            Fact::AnyOf(alternatives) => alternatives.iter().flatten().all(Fact::is_a_difference),
            _ => false,
        }
    }

    pub(super) fn compares_the_key_of(&self) -> Names {
        match self {
            Fact::Compare { left, right, .. } => [left, right]
                .into_iter()
                .filter_map(|side| match side {
                    Side::Key { account } => Some(account.clone()),
                    _ => None,
                })
                .collect(),
            Fact::Holds { text, mentions, .. } => mentions
                .iter()
                .filter(|account| names_the_key_of(text, account))
                .cloned()
                .collect(),
            Fact::AnyOf(alternatives) => alternatives
                .iter()
                .flatten()
                .flat_map(Fact::compares_the_key_of)
                .collect(),
            _ => Names::new(),
        }
    }

    pub(super) fn identifies_in_some_alternative(&self) -> Names {
        match self {
            Fact::AnyOf(alternatives) => {
                let every = self.identifies();
                alternatives
                    .iter()
                    .flatten()
                    .flat_map(|fact| {
                        let mut out = fact.identifies();
                        out.extend(fact.identifies_in_some_alternative());
                        out
                    })
                    .filter(|account| !every.contains(account))
                    .collect()
            }
            _ => Names::new(),
        }
    }

    pub(super) fn bonds(&self) -> BTreeMap<(String, String), String> {
        let mut out = BTreeMap::new();
        let mut bond = |a: &String, b: &String, via: &str| {
            if a != b {
                let pair = if a < b { (a, b) } else { (b, a) };
                out.insert((pair.0.clone(), pair.1.clone()), via.to_string());
            }
        };
        match self {
            Fact::Compare {
                left,
                equal: true,
                right,
                identity: true,
            } => {
                let via = match (left, right) {
                    (Side::Key { .. }, Side::Key { .. }) => "key equality",
                    (Side::Derived { .. }, _) | (_, Side::Derived { .. }) => "PDA seeds",
                    (Side::OwnerProgram { .. }, _) | (_, Side::OwnerProgram { .. }) => {
                        "program owner"
                    }
                    _ => "field equality",
                };
                for a in left.accounts() {
                    for b in right.accounts() {
                        bond(&a, &b, via);
                    }
                }
            }
            Fact::Callee {
                callee, accounts, ..
            } => {
                for a in accounts {
                    for b in accounts {
                        bond(a, b, &format!("cpi-callee {callee}"));
                    }
                }
            }
            Fact::AnyOf(alternatives) => {
                let mut every = alternatives.iter().map(|facts| {
                    facts
                        .iter()
                        .flat_map(Fact::bonds)
                        .collect::<BTreeMap<_, _>>()
                });
                let mut shared = every.next().unwrap_or_default();
                for other in every {
                    shared.retain(|pair, _| other.contains_key(pair));
                }
                out = shared;
            }
            _ => {}
        }
        out
    }

    pub(super) fn required_signer(&self) -> Option<String> {
        match self {
            Fact::Signer(account) => Some(account.clone()),
            Fact::Callee { signer, .. } => signer.clone(),
            Fact::AnyOf(alternatives) => {
                let mut names = Names::new();
                for facts in alternatives {
                    names.insert(facts.iter().find_map(Fact::required_signer)?);
                }
                Some(names.into_iter().collect::<Vec<_>>().join(" or "))
            }
            _ => None,
        }
    }

    pub(super) fn kind(&self) -> CheckKind {
        match self {
            Fact::Signer(_) => CheckKind::Signer,
            Fact::Property { kind, .. } => *kind,
            Fact::AnyOf(_) => CheckKind::OneOf,
            Fact::Holds { .. } => CheckKind::Require,
            Fact::Callee { .. } => CheckKind::CpiCallee,
            Fact::Compare {
                left,
                equal,
                right,
                identity,
            } => {
                let owner = matches!(left, Side::OwnerProgram { .. })
                    || matches!(right, Side::OwnerProgram { .. });
                match (identity, equal) {
                    (true, true) if owner => CheckKind::Owner,
                    (true, true) if matches!(right, Side::Derived { .. }) => CheckKind::Seeds,
                    (true, true) => CheckKind::KeyEq,
                    (true, false) => CheckKind::KeyNeq,
                    (false, _) => CheckKind::Require,
                }
            }
        }
    }

    pub(super) fn hidden_identities(&self) -> Names {
        match self {
            Fact::Holds { carries, .. } => carries.clone(),
            Fact::AnyOf(alternatives) => alternatives
                .iter()
                .flatten()
                .flat_map(Fact::hidden_identities)
                .collect(),
            _ => Names::new(),
        }
    }
}

fn names_the_key_of(text: &str, account: &str) -> bool {
    let key = format!("{account}.key()");
    text.match_indices(&key)
        .any(|(at, _)| !text[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '.'))
}

fn owning_program(account: &str) -> String {
    format!("program that owns {account}")
}

pub(super) fn side_text(side: &Side) -> String {
    match side {
        Side::Key { account } => format!("{account}.key()"),
        Side::Field { account, path } if path.is_empty() => account.clone(),
        Side::Field { account, path } => format!("{account}.{path}"),
        Side::OwnerProgram { account } => owning_program(account),
        Side::Derived { text, .. } | Side::Value { text } => text.clone(),
    }
}

fn side_rank(side: &Side) -> u8 {
    match side {
        Side::Field { .. } => 0,
        Side::OwnerProgram { .. } => 1,
        Side::Key { .. } => 2,
        Side::Derived { .. } => 3,
        Side::Value { text } if text.starts_with(|c: char| c.is_alphabetic() || c == '_') => 4,
        Side::Value { .. } => 5,
    }
}

pub(super) fn comparison(left: Side, equal: bool, right: Side, identity: bool) -> Fact {
    let swap = (side_rank(&left), side_text(&left)) > (side_rank(&right), side_text(&right));
    let (left, right) = if swap { (right, left) } else { (left, right) };
    Fact::Compare {
        left,
        equal,
        right,
        identity,
    }
}

impl Val {
    pub(super) fn opaque(text: impl Into<String>) -> Val {
        Val::Opaque {
            text: clip(text.into()),
            mentions: Names::new(),
            carries: Names::new(),
        }
    }

    pub(super) fn success(value: Val) -> Val {
        Val::Success {
            value: Box::new(value),
            when_ok: Facts::new(),
            certain: true,
        }
    }

    pub(super) fn fallible(value: Val) -> Val {
        Val::Success {
            value: Box::new(value),
            when_ok: Facts::new(),
            certain: false,
        }
    }

    pub(super) fn text(&self) -> String {
        match self {
            Val::Context => "ctx".to_string(),
            Val::Accounts { prefix, .. } if prefix.is_empty() => "ctx.accounts".to_string(),
            Val::Accounts { prefix, .. } => prefix.trim_end_matches('.').to_string(),
            Val::Account { name, .. } => name.clone(),
            Val::Data { account, path, .. } if path.is_empty() => account.clone(),
            Val::Data { account, path, .. } => format!("{account}.{path}"),
            Val::Key(account) => format!("{account}.key()"),
            Val::Owner(account) => owning_program(account),
            Val::Bytes(account) => format!("{account}.data"),
            Val::Derived { text, .. } | Val::Opaque { text, .. } => text.clone(),
            Val::Struct { name, .. } => format!("{name} {{ .. }}"),
            Val::Items(items) => clip(format!(
                "[{}]",
                items.iter().map(Val::text).collect::<Vec<_>>().join(", ")
            )),
            Val::Bool(cond) => cond.text.clone(),
            Val::Success { value, .. } => value.text(),
            Val::Failure => "an error".to_string(),
            Val::Closure(_) => "|..| ..".to_string(),
        }
    }

    pub(super) fn is_simple(&self) -> bool {
        !matches!(
            self,
            Val::Opaque { .. } | Val::Bool(_) | Val::Struct { .. } | Val::Items(_)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_opposite_of_a_condition_is_written_as_a_reader_would() {
        for (text, expected) in [
            ("a == b", "a != b"),
            ("a <= b", "a > b"),
            ("a", "!a"),
            ("!a", "a"),
            ("!(x is `Some(y)`)", "x is `Some(y)`"),
            ("x is `Some(y)`", "!(x is `Some(y)`)"),
            ("a && b", "!a || !b"),
            ("a || b", "!a && !b"),
            ("a || b && c", "!a && (!b || !c)"),
            ("(a || b) && c", "!a && !b || !c"),
            ("f(a == b)", "!(f(a == b))"),
            ("f(a && b) == c", "f(a && b) != c"),
            ("a == (b == c)", "a != (b == c)"),
        ] {
            assert_eq!(opposite(text), expected, "{text}");
        }
    }

    #[test]
    fn text_with_a_quoted_string_is_never_taken_apart() {
        assert_eq!(opposite("name == \" || \""), "!(name == \" || \")");
    }
}
