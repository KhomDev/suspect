use std::collections::{BTreeMap, BTreeSet};

use crate::checks::{CheckKind, EnforcedAt, Enforcement, SELECTS_A_BRANCH, Side, Statement};
use crate::span::Span;

pub(super) type Names = BTreeSet<String>;
pub(super) type Facts = BTreeMap<Fact, Info>;

const ON_SOME_PATHS: &str = "on some paths only";
const MAX_TEXT: usize = 2000;
const MAX_CONDITION: usize = 400;
pub(super) const CREATED: &str = "created by this instruction";
pub(super) const CREATED_IF_NEEDED: &str = "created by this instruction if it does not exist yet";
const MAX_VALUES_SHOWN: usize = 4;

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
        may_need_a_signature: bool,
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
    Bytes {
        account: String,
        part: String,
    },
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
        asked: Option<String>,
    },
    Failure,
    Closure(usize),
    Opaque {
        text: String,
        mentions: Names,
        carries: Names,
        may_need_a_signature: bool,
        is_read_as_a_type: bool,
    },
}

pub(super) fn clip(text: String) -> String {
    no_longer_than(MAX_TEXT, text)
}

pub(super) fn clip_condition(text: String) -> String {
    no_longer_than(MAX_CONDITION, text)
}

fn no_longer_than(limit: usize, text: String) -> String {
    if text.chars().count() <= limit {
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
                one_of(parts)
            };
        }
    }
    if let Some(inner) = text.strip_prefix('!').and_then(in_parentheses) {
        return inner.to_string();
    }
    if split_outside_brackets(text, " or ").len() > 1 {
        return format!("!({text})");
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
    for term in parts.iter().flat_map(|part| terms_of(part)) {
        if !terms.contains(&term) {
            terms.push(term);
        }
    }
    if let Some(shorter) = without_what_other_terms_decide(&terms) {
        return all_of(&shorter);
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

fn without_what_other_terms_decide(terms: &[&str]) -> Option<Vec<String>> {
    let joined = (0..terms.len()).find_map(|at| {
        let one = split_outside_brackets(terms[at], " || ");
        terms[at + 1..]
            .iter()
            .enumerate()
            .find_map(|(after, other)| {
                let other = split_outside_brackets(other, " || ");
                let shared = joined_when_one_term_is_opposite(&one, &other)?;
                Some((at, at + 1 + after, shared.join(" || ")))
            })
    });
    if let Some((at, other, shared)) = joined {
        let mut shorter: Vec<String> = terms.iter().map(|term| term.to_string()).collect();
        shorter.remove(other);
        shorter[at] = shared;
        return Some(shorter);
    }
    let refused: Vec<String> = terms.iter().map(|term| opposite(term)).collect();
    let is_ruled_out = |alternative: &&str| {
        terms_of(alternative)
            .iter()
            .any(|part| refused.iter().any(|refused| refused == part))
    };
    terms.iter().enumerate().find_map(|(at, term)| {
        let alternatives = split_outside_brackets(term, " || ");
        if alternatives.len() == 1 {
            return None;
        }
        let holds_already = alternatives.iter().any(|one| terms.contains(one));
        let possible: Vec<&str> = alternatives
            .iter()
            .copied()
            .filter(|alternative| !is_ruled_out(alternative))
            .collect();
        if !holds_already && (possible.len() == alternatives.len() || possible.is_empty()) {
            return None;
        }
        let mut shorter: Vec<String> = terms.iter().map(|term| term.to_string()).collect();
        if holds_already {
            shorter.remove(at);
        } else {
            shorter[at] = possible.join(" || ");
        }
        Some(shorter)
    })
}

pub(super) fn any_of(conditions: &BTreeSet<String>) -> String {
    let alternatives: Vec<String> = conditions
        .iter()
        .flat_map(|condition| split_outside_brackets(condition, " || "))
        .map(str::to_string)
        .collect();
    if alternatives.len() == 1 {
        return all_of(&alternatives);
    }
    let without_what_is_implied = |alternative: &String| -> String {
        let needed: Vec<String> = terms_of(alternative)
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
    one_of(shortened)
}

fn joined_when_one_term_is_opposite(one: &[&str], other: &[&str]) -> Option<Vec<String>> {
    let extra: Vec<&str> = one.iter().copied().filter(|t| !other.contains(t)).collect();
    let missing: Vec<&str> = other.iter().copied().filter(|t| !one.contains(t)).collect();
    match (&extra[..], &missing[..]) {
        ([a], [b]) if one.len() > 1 && opposite(a) == *b => {
            let shared = one.iter().filter(|t| *t != a);
            Some(shared.map(|t| t.to_string()).collect())
        }
        _ => None,
    }
}

fn one_of(alternatives: impl IntoIterator<Item = String>) -> String {
    let mut different: Vec<String> = Vec::new();
    for alternative in alternatives {
        if !different.contains(&alternative) {
            different.push(alternative);
        }
    }
    let joined = (0..different.len()).find_map(|at| {
        let one = terms_of(&different[at]);
        different[at + 1..]
            .iter()
            .enumerate()
            .find_map(|(after, other)| {
                let shared = joined_when_one_term_is_opposite(&one, &terms_of(other))?;
                Some((at, at + 1 + after, all_of(&shared)))
            })
    });
    if let Some((at, other, shared)) = joined {
        different.remove(other);
        different[at] = shared;
        return one_of(different);
    }
    let needed: Vec<BTreeSet<&str>> = different
        .iter()
        .map(|alternative| terms_of(alternative).into_iter().collect())
        .collect();
    let needs_no_more_than_another = |terms: &BTreeSet<&str>| {
        !needed
            .iter()
            .any(|less| less.len() < terms.len() && less.is_subset(terms))
    };
    let kept: Vec<&str> = different
        .iter()
        .zip(&needed)
        .filter(|(_, terms)| needs_no_more_than_another(terms))
        .map(|(alternative, _)| alternative.as_str())
        .collect();
    kept.join(" || ")
}

pub(super) fn bytes_of(account: &str) -> Val {
    Val::Bytes {
        account: account.to_string(),
        part: String::new(),
    }
}

pub(super) fn part_of_bytes(whole: &Val, step: &str) -> Val {
    match whole {
        Val::Bytes { account, part } => Val::Bytes {
            account: account.clone(),
            part: format!("{part}{step}"),
        },
        other => other.clone(),
    }
}

pub(super) fn one_value_of(texts: BTreeSet<String>) -> String {
    let different: BTreeSet<String> = texts
        .iter()
        .flat_map(|text| match in_parentheses(text) {
            Some(inner) => split_outside_brackets(inner, " or "),
            None => vec![text.as_str()],
        })
        .map(str::to_string)
        .collect();
    match different.len() {
        1 => different.into_iter().collect(),
        2..=MAX_VALUES_SHOWN => format!("({})", Vec::from_iter(different).join(" or ")),
        many => format!("one of {many} values"),
    }
}

fn in_parentheses(text: &str) -> Option<&str> {
    let inner = text.strip_prefix('(')?.strip_suffix(')')?;
    let mut depth = 0_i32;
    for (_, c) in outside_literals(inner) {
        depth += bracket(c);
        if depth < 0 {
            return None;
        }
    }
    (depth == 0).then_some(inner)
}

fn outside_literals(text: &str) -> impl Iterator<Item = (usize, char)> {
    let mut literal_ends = 0;
    text.char_indices().filter(move |(at, c)| {
        if *at >= literal_ends
            && matches!(c, '"' | '\'')
            && let Some(length) = length_of_a_literal(&text[*at..])
        {
            literal_ends = at + length;
        }
        *at >= literal_ends
    })
}

fn length_of_a_literal(text: &str) -> Option<usize> {
    let quote = text.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let mut is_escaped = false;
    for (count, (at, c)) in text.char_indices().skip(1).enumerate() {
        match c {
            _ if is_escaped => is_escaped = false,
            '\\' => is_escaped = true,
            _ if c == quote => return Some(at + c.len_utf8()),
            _ if quote == '\'' && count > 0 && !text.starts_with("'\\") => return None,
            _ => {}
        }
    }
    None
}

fn bracket(c: char) -> i32 {
    match c {
        '(' | '[' | '{' => 1,
        ')' | ']' | '}' => -1,
        _ => 0,
    }
}

fn terms_of(text: &str) -> Vec<&str> {
    if split_outside_brackets(text, " || ").len() > 1 {
        vec![text]
    } else {
        split_outside_brackets(text, " && ")
    }
}

fn split_outside_brackets<'t>(text: &'t str, operator: &str) -> Vec<&'t str> {
    if !text.contains(operator) {
        return vec![text];
    }
    let mut parts = Vec::new();
    let (mut start, mut depth) = (0, 0_i32);
    for (at, c) in outside_literals(text) {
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
            text: clip(all_of(&[self.text, other.text])),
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
                let one_is_unknown = one.contains(ON_SOME_PATHS) || other.contains(ON_SOME_PATHS);
                let condition = if one_is_unknown {
                    ON_SOME_PATHS.to_string()
                } else {
                    clip_condition(any_of(&[one.clone(), other.clone()].into()))
                };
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
            match &mut info.enforcement {
                Enforcement::Always => {
                    info.enforcement = Enforcement::Sometimes {
                        condition: condition.to_string(),
                        span: span.clone(),
                    };
                }
                Enforcement::Sometimes { condition: own, .. }
                    if own != SELECTS_A_BRANCH && !own.contains(ON_SOME_PATHS) =>
                {
                    *own = clip_condition(all_of(&[own.clone(), condition.to_string()]));
                }
                Enforcement::Sometimes { .. } | Enforcement::Unknown { .. } => {}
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
                text: clip_condition(all_of(&[outer.text.clone(), self.text])),
                span: self.span,
            },
            None => self,
        }
    }

    pub(super) fn of_any<'l>(
        ways: impl Iterator<Item = Option<&'l Label>>,
        outer: &Option<Label>,
    ) -> Option<Label> {
        let known = outer
            .as_ref()
            .map_or(Vec::new(), |outer| terms_of(&outer.text));
        let mut span = None;
        let mut conditions = BTreeSet::new();
        for way in ways {
            let own = way.map_or(Vec::new(), |label| terms_of(&label.text));
            let own: Vec<String> = own
                .into_iter()
                .filter(|term| !known.contains(term))
                .map(str::to_string)
                .collect();
            if own.is_empty() {
                return outer.clone();
            }
            span = span.or_else(|| way.map(|label| label.span.clone()));
            conditions.insert(all_of(&own));
        }
        let text = clip_condition(any_of(&conditions));
        span.map(|span| Label { text, span }.inside(outer))
    }

    pub(super) fn without(self, asked: &[String], outer: &Option<Label>) -> Option<Label> {
        let known = outer
            .as_ref()
            .map_or(Vec::new(), |outer| terms_of(&outer.text));
        let asked: Vec<&str> = asked.iter().flat_map(|text| terms_of(text)).collect();
        let kept: Vec<String> = terms_of(&self.text)
            .into_iter()
            .filter(|term| known.contains(term) || !asked.contains(term))
            .map(str::to_string)
            .collect();
        (!kept.is_empty()).then(|| Label {
            text: all_of(&kept),
            span: self.span.clone(),
        })
    }
}

fn with_the_rest_named(ways: &mut [(Facts, Option<Label>)]) {
    let named: Vec<&Label> = ways
        .iter()
        .filter_map(|(_, label)| label.as_ref())
        .collect();
    if named.is_empty() || named.len() + 1 != ways.len() {
        return;
    }
    let others = named.iter().map(|label| label.text.clone()).collect();
    let rest = Label {
        text: clip_condition(opposite(&any_of(&others))),
        span: named[0].span.clone(),
    };
    for (_, label) in ways {
        label.get_or_insert_with(|| rest.clone());
    }
}

pub(super) fn merge(mut ways: Vec<(Facts, Option<Label>)>) -> Facts {
    if ways.len() == 1 {
        return ways.into_iter().next().map(|w| w.0).unwrap_or_default();
    }
    with_the_rest_named(&mut ways);
    let every: BTreeSet<&Fact> = ways.iter().flat_map(|(facts, _)| facts.keys()).collect();
    let mut out = Facts::new();
    for fact in every {
        out.insert(fact.clone(), across_ways(fact, &ways));
    }
    for (fact, info) in alternatives_across(&ways) {
        add(&mut out, fact, info);
    }
    if let Some((fact, info)) = signer_of_each_way(&ways, &out) {
        add(&mut out, fact, info);
    }
    out
}

pub(super) fn selects(enforcement: &Enforcement) -> bool {
    matches!(enforcement, Enforcement::Sometimes { condition, .. } if condition == SELECTS_A_BRANCH)
}

const QUESTIONS_ABOUT_ELEMENTS: [&str; 2] = ["any(", "all("];
const QUESTIONS_ABOUT_AN_OPTION: [&str; 4] =
    [".is_some_and(", ".is_ok_and(", ".is_none_or(", ".map_or("];

fn asked_of_a_value(question: &str) -> &str {
    let of_elements = QUESTIONS_ABOUT_ELEMENTS
        .iter()
        .find_map(|ask| question.strip_prefix(ask));
    let of_an_option = || {
        QUESTIONS_ABOUT_AN_OPTION
            .iter()
            .find_map(|ask| Some(question.split_once(ask)?.1))
    };
    of_elements
        .or_else(of_an_option)
        .and_then(|asked| asked.strip_suffix(')'))
        .and_then(|asked| split_outside_brackets(asked, ", ").pop())
        .unwrap_or(question)
}

fn assumes(condition: &str, statement: &str) -> bool {
    fn sides(text: &str) -> BTreeSet<&str> {
        split_outside_brackets(text, " == ").into_iter().collect()
    }
    let stated = sides(statement);
    split_outside_brackets(condition, " || ").iter().all(|way| {
        terms_of(way)
            .into_iter()
            .flat_map(|term| terms_of(asked_of_a_value(term)))
            .any(|part| sides(part) == stated)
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
        let both = |condition: String| {
            let label = on_this_way
                .clone()
                .filter(|_| !condition.contains(ON_SOME_PATHS))?;
            Some(all_of(&[label, condition]))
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
    is_skipped.retain(|way| !way.as_ref().is_some_and(|c| contradicts_itself(c)));
    let one_place_always_runs = is_skipped.is_empty();
    let all_named = |conditions: Vec<Option<String>>| -> Option<String> {
        Some(any_of(&conditions.into_iter().collect::<Option<_>>()?))
    };
    let when_run = all_named(runs);
    let unless_skipped = all_named(is_skipped).map(|text| opposite(&text));
    let condition = [when_run, unless_skipped]
        .into_iter()
        .flatten()
        .min_by_key(|text| text.chars().count())
        .unwrap_or_else(|| ON_SOME_PATHS.to_string());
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
            condition: clip_condition(condition),
            span: place.unwrap_or_else(|| info.span.clone()),
        },
        ..(*info).clone().found_also_in(checking)
    }
}

fn without_alternatives_that_assume(condition: &str, statement: &str) -> String {
    let refused = opposite(statement);
    let without_its_opposite = |alternative: &str| {
        let others: Vec<String> = terms_of(alternative)
            .into_iter()
            .filter(|term| *term != refused)
            .map(str::to_string)
            .collect();
        if others.is_empty() {
            alternative.to_string()
        } else {
            all_of(&others)
        }
    };
    let others = split_outside_brackets(condition, " || ")
        .into_iter()
        .filter(|alternative| !assumes(alternative, statement))
        .map(without_its_opposite);
    one_of(others)
}

fn contradicts_itself(condition: &str) -> bool {
    split_outside_brackets(condition, " || ").iter().all(|way| {
        let terms = terms_of(way);
        terms.len() > 1
            && terms
                .iter()
                .any(|term| terms.contains(&opposite(term).as_str()))
    })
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
            && let Some(info) = first
        {
            out.push((Fact::AnyOf(alternatives), info));
        }
    }
    out
}

fn signer_of_each_way(ways: &[(Facts, Option<Label>)], merged: &Facts) -> Option<(Fact, Info)> {
    let must_sign = |(fact, info): &(&Fact, &Info)| {
        info.enforcement.is_always() && fact.required_signer().is_some()
    };
    if merged.iter().any(|entry| must_sign(&entry)) {
        return None;
    }
    let mut alternatives: BTreeSet<Vec<Fact>> = BTreeSet::new();
    let mut first: Option<Info> = None;
    for (facts, _) in ways {
        let (fact, info) = facts.iter().find(must_sign)?;
        first = first.or_else(|| Some(info.clone()));
        match fact {
            Fact::AnyOf(nested) => alternatives.extend(nested.iter().cloned()),
            other => {
                alternatives.insert(vec![other.clone()]);
            }
        }
    }
    Some((Fact::AnyOf(alternatives.into_iter().collect()), first?))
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
                    let mut terms: Vec<String> =
                        facts.iter().map(Fact::text_among_others).collect();
                    let mut seen = Names::new();
                    terms.retain(|term| seen.insert(term.clone()));
                    terms.join(" && ")
                })
                .collect::<Vec<_>>()
                .join(" || "),
            Fact::Holds { text, .. } | Fact::Property { text, .. } => text.clone(),
            Fact::Callee { callee, text, .. } => format!("{callee}: {text}"),
        }
    }

    fn text_among_others(&self) -> String {
        match self {
            Fact::Callee {
                callee,
                text,
                accounts,
                ..
            } => {
                let names: Vec<&str> = accounts.iter().map(String::as_str).collect();
                format!("{callee} with {}: {text}", names.join(", "))
            }
            other => other.text(),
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
            _ => self.hides_a_signature(),
        }
    }

    pub(super) fn says_who_did_not_sign(&self) -> bool {
        matches!(self, Fact::Holds { text, .. } if text.starts_with('!') && text.ends_with(".is_signer"))
    }

    pub(super) fn hides_a_signature(&self) -> bool {
        match self {
            Fact::Holds {
                may_need_a_signature,
                ..
            } => *may_need_a_signature,
            Fact::AnyOf(alternatives) => alternatives.iter().flatten().any(Fact::hides_a_signature),
            _ => false,
        }
    }

    pub(super) fn identifies(&self) -> Names {
        match self {
            Fact::Signer(account) => Names::from([account.clone()]),
            Fact::Property { text, .. } if text == CREATED_IF_NEEDED => Names::new(),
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

    pub(super) fn unless(self, earlier: &str) -> Fact {
        let Fact::AnyOf(mut alternatives) = self else {
            return self;
        };
        alternatives
            .retain(|facts| !matches!(&facts[..], [Fact::Holds { text, .. }] if text == earlier));
        match &mut alternatives[..] {
            [only] if only.len() == 1 => only.remove(0),
            _ => Fact::AnyOf(alternatives),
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
                out.insert((a.min(b).clone(), a.max(b).clone()), via.to_string());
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

pub(super) fn owning_program(account: &str) -> String {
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
    let mut sides = [left, right];
    sides.sort_by_key(|side| (side_rank(side), side_text(side)));
    let [left, right] = sides;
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
            may_need_a_signature: false,
            is_read_as_a_type: false,
        }
    }

    pub(super) fn read_as_a_type(mut self, yes: bool) -> Val {
        if let Val::Opaque {
            is_read_as_a_type, ..
        } = &mut self
        {
            *is_read_as_a_type = yes;
        }
        self
    }

    pub(super) fn success(value: Val) -> Val {
        Val::Success {
            value: Box::new(value),
            when_ok: Facts::new(),
            certain: true,
            asked: None,
        }
    }

    pub(super) fn fallible(value: Val) -> Val {
        Val::Success {
            value: Box::new(value),
            when_ok: Facts::new(),
            certain: false,
            asked: None,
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
            Val::Bytes { account, part } => format!("{account}.data{part}"),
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
            ("!a is `b`", "!(!a is `b`)"),
        ] {
            assert_eq!(opposite(text), expected, "{text}");
        }
    }

    #[test]
    fn operators_and_brackets_inside_quotes_are_not_operators() {
        for (text, expected) in [
            ("name == \" || \"", "name != \" || \""),
            ("name == \"(\" || b", "name != \"(\" && !b"),
            ("c == '(' && b", "c != '(' || !b"),
            ("c == '\\'' && b", "c != '\\'' || !b"),
            ("name == \"\\\" && \" || b", "name != \"\\\" && \" && !b"),
            ("a::<'info>(x) && b", "!a::<'info>(x) || !b"),
            ("f::<'a>(x) && g::<'a>(y)", "!f::<'a>(x) || !g::<'a>(y)"),
            ("c == '\\u{28}' && b", "c != '\\u{28}' || !b"),
            (
                "a == \"\" && b == \"x || y\"",
                "a != \"\" || b != \"x || y\"",
            ),
            ("a == \"(\" && b == \")\"", "a != \"(\" || b != \")\""),
            (
                "name == \"\u{e9} && \" && \u{e9}",
                "name != \"\u{e9} && \" || !\u{e9}",
            ),
        ] {
            assert_eq!(opposite(text), expected, "{text}");
        }
    }

    #[test]
    fn an_alternative_that_needs_more_than_another_adds_nothing() {
        for (alternatives, expected) in [
            (["a", "a && b"], "a"),
            (["a && b", "a"], "a"),
            (["a && b", "b && c"], "a && b || b && c"),
            (["a", "a"], "a"),
        ] {
            assert_eq!(one_of(alternatives.map(str::to_string)), expected);
        }
    }

    #[test]
    fn a_long_text_is_replaced_by_its_fnv_1a_hash() {
        assert_eq!(clip("a".repeat(MAX_TEXT)), "a".repeat(MAX_TEXT));
        assert_eq!(
            clip("a".repeat(2001)),
            "an expression too long to print, number 26bf4b6d7b46bd3c"
        );
    }

    fn is_true(expr: &syn::Expr, values: usize) -> bool {
        match expr {
            syn::Expr::Paren(inner) => is_true(&inner.expr, values),
            syn::Expr::Unary(not) => !is_true(&not.expr, values),
            syn::Expr::Path(name) => {
                let name = name.path.get_ident().unwrap().to_string();
                values & (1 << (name.as_bytes()[0] - b'a')) != 0
            }
            syn::Expr::Binary(pair) => {
                let (left, right) = (is_true(&pair.left, values), is_true(&pair.right, values));
                match pair.op {
                    syn::BinOp::And(_) => left && right,
                    syn::BinOp::Or(_) => left || right,
                    _ => panic!("not a condition of this test"),
                }
            }
            _ => panic!("not a condition of this test"),
        }
    }

    fn truth_table(text: &str) -> Vec<bool> {
        let expr = syn::parse_str(text).unwrap_or_else(|e| panic!("{text}: {e}"));
        (0..16).map(|values| is_true(&expr, values)).collect()
    }

    fn conditions() -> impl proptest::strategy::Strategy<Value = String> {
        use proptest::prelude::*;
        let name = proptest::sample::select(vec!["a", "b", "c", "d", "!a", "!b", "!c", "!d"]);
        name.prop_map(str::to_string)
            .prop_recursive(3, 12, 2, |inner| {
                (inner.clone(), inner, 0..4_u8).prop_map(|(x, y, shape)| match shape {
                    0 => format!("({x}) && ({y})"),
                    1 => format!("{x} || {y}"),
                    2 => all_of(&[x, y]),
                    _ => format!("!({x}) || {y}"),
                })
            })
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(4000))]

        #[test]
        fn joined_conditions_mean_what_was_joined(one in conditions(), other in conditions()) {
            let (a, b) = (truth_table(&one), truth_table(&other));
            let pairs = || a.iter().copied().zip(b.iter().copied());
            let both: Vec<bool> = pairs().map(|(x, y)| x && y).collect();
            let either: Vec<bool> = pairs().map(|(x, y)| x || y).collect();
            let neither: Vec<bool> = a.iter().map(|x| !x).collect();

            let joined = all_of(&[one.clone(), other.clone()]);
            assert_eq!(truth_table(&joined), both, "{joined}");
            let joined = any_of(&BTreeSet::from([one.clone(), other.clone()]));
            assert_eq!(truth_table(&joined), either, "{joined}");
            let joined = one_of([one.clone(), other.clone()]);
            assert_eq!(truth_table(&joined), either, "{joined}");
            assert_eq!(truth_table(&opposite(&one)), neither, "{one}");
            if contradicts_itself(&one) {
                assert!(!a.contains(&true), "{one}");
            }
        }
    }
}
