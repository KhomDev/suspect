mod calls;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use syn::Expr;
use syn::spanned::Spanned;

use super::value::{
    Cond, Fact, Facts, Info, Label, Names, Val, add, bytes_of, clip, common, comparison, merge,
    part_of_bytes, under,
};
use super::{
    AccountKind, AccountParam, AttributeItem, Expander, FnDef, Model, Resolve, Returns,
    crate_prefix, fn_key, member_name, resolve_ty_string,
};
use crate::checks::{
    Bond, Check, CheckKind, CheckReport, EnforcedAt, Enforcement, PassedTo, SELECTS_A_BRANCH, Side,
    Unresolved,
};
use crate::frontend::syntax::{macro_name, peel};
use crate::pretty::rust_spacing;
use crate::span::Span;

const LONGEST_CONDITION: usize = 160;
const IN_A_LOOP: &str = "inside a loop that may not run";
const A_ROUND_IS_MADE: &str = "a loop makes at least one round";
const ANY_ELEMENT: &str = "[..]";
const ALL_REMAINING_ACCOUNTS: &str = "remaining_accounts";
const EACH_REMAINING_ACCOUNT: &str = "remaining_accounts[..]";
const MAX_CALL_DEPTH: usize = 16;
const MAX_STEPS: usize = 400_000;
const MAX_UNROLLED: usize = 16;
const MAX_SAME_FUNCTION: usize = 2;

type FunctionKey = (Vec<String>, Option<String>, Vec<String>, String);
type MethodKey = (String, String, String);

pub(super) struct Resolver<'a> {
    model: &'a Model,
    expander: Expander<'a>,
    functions: RefCell<BTreeMap<FunctionKey, Option<usize>>>,
    methods: RefCell<BTreeMap<MethodKey, Option<usize>>>,
    imported: RefCell<BTreeMap<Wanted, Option<Vec<String>>>>,
    modules: BTreeSet<Vec<String>>,
    module_names: Names,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Wanted {
    by: Vec<String>,
    name: String,
    is_module: bool,
}

const FOR_EVERY_ELEMENT: &str = "for every element, and there may be none";
const ALWAYS_FAILS: &str = "this instruction always returns an error";

fn needed_unless_another_branch_passes(
    fact: &Fact,
    ways: &[(Path, Val)],
    selections: &[Fact],
    in_a_loop: bool,
) -> Option<String> {
    let always = |way: &Path, fact: &Fact| {
        way.facts
            .get(fact)
            .is_some_and(|info| info.enforcement.is_always())
    };
    let (with, without): (Vec<&Path>, Vec<&Path>) = ways
        .iter()
        .map(|(way, _)| way)
        .partition(|way| always(way, fact));
    let mut none_of_them_passes = Vec::new();
    let mut cannot_be_told = false;
    for way in without {
        let own_requirements: Vec<&Fact> = way
            .facts
            .keys()
            .filter(|own| {
                always(way, own)
                    && !selections.contains(own)
                    && !with.iter().all(|other| always(other, own))
            })
            .collect();
        let requires_it_of_each = way.facts.iter().any(|(own, info)| {
            let of_each = matches!(&info.enforcement, Enforcement::Sometimes { condition, .. } if condition == FOR_EVERY_ELEMENT);
            of_each && !with.iter().any(|other| other.facts.contains_key(own))
        });
        if own_requirements.is_empty() && !requires_it_of_each {
            return None;
        }
        cannot_be_told |= requires_it_of_each;
        let may_be_about_one_round = |own: &Fact| in_a_loop && own.text().contains(ANY_ELEMENT);
        cannot_be_told |= own_requirements
            .iter()
            .any(|own| matches!(own, Fact::Callee { .. }) || may_be_about_one_round(own));
        let own_requirements: Vec<String> = own_requirements
            .into_iter()
            .map(Fact::text)
            .map(|text| {
                let says_of_how_many = text.contains("any(") || text.contains("all(");
                if text.contains(ANY_ELEMENT) && !says_of_how_many {
                    format!("any({text})")
                } else {
                    text
                }
            })
            .collect();
        none_of_them_passes.push(super::value::opposite(&super::value::all_of(
            &own_requirements,
        )));
    }
    let text = super::value::all_of(&none_of_them_passes);
    Some(
        if !cannot_be_told && text.chars().count() <= LONGEST_CONDITION {
            text
        } else {
            "no other branch passes its own checks".to_string()
        },
    )
}

impl<'a> Resolver<'a> {
    pub(super) fn new(model: &'a Model) -> Self {
        let expander = Expander::new(model);
        let modules = expander.known_modules().clone();
        let mut module_names: Names = modules.iter().flatten().cloned().collect();
        for file in &model.files {
            let root = crate_prefix(file).trim_end_matches("/src/");
            if let Some(name) = root.rsplit('/').next().filter(|n| !n.is_empty()) {
                module_names.insert(name.replace('-', "_"));
            }
        }
        Resolver {
            model,
            expander,
            functions: RefCell::default(),
            methods: RefCell::default(),
            imported: RefCell::default(),
            modules,
            module_names,
        }
    }

    fn method(&self, ty: &str, name: &str, file: &str) -> Option<&'a FnDef> {
        let key = (
            ty.to_string(),
            name.to_string(),
            crate_prefix(file).to_string(),
        );
        let found = *self.methods.borrow_mut().entry(key).or_insert_with(|| {
            match self.expander.resolve_method(ty, name, file) {
                Resolve::One(at) => Some(at),
                Resolve::Ambiguous | Resolve::None => None,
            }
        });
        found.map(|at| &self.model.methods[at])
    }

    fn why_not_entered(&self, called: &str, name: &str) -> String {
        match self.model.bodies.get(name) {
            None => format!("the files read hold no body of {called}"),
            Some(1) => format!(
                "the files read hold a body named `{name}`, but not proof that it is the one that runs here"
            ),
            Some(n) => format!(
                "the files read hold {n} bodies named `{name}`, and which one runs here is not known"
            ),
        }
    }

    fn imported_path(&self, path: &[String], module: &[String]) -> Vec<String> {
        let Some(first) = path.first() else {
            return Vec::new();
        };
        let wanted = Wanted {
            by: module.to_vec(),
            name: first.clone(),
            is_module: path.len() > 1,
        };
        let known = self.imported.borrow().get(&wanted).cloned();
        let imported = known.unwrap_or_else(|| {
            let found = self.import_seen_from(module, &wanted, &mut BTreeSet::new());
            self.imported.borrow_mut().insert(wanted, found.clone());
            found
        });
        match imported {
            Some(mut full) => {
                full.extend(path[1..].iter().cloned());
                full
            }
            None => path.to_vec(),
        }
    }

    fn import_seen_from(
        &self,
        module: &[String],
        wanted: &Wanted,
        seen: &mut BTreeSet<Vec<String>>,
    ) -> Option<Vec<String>> {
        if !seen.insert(module.to_vec()) {
            return None;
        }
        let sees_private = wanted.by.starts_with(module);
        let here = || {
            let visible = |i: &&super::Import| i.module == module && (i.public || sees_private);
            self.model.imports.iter().filter(visible)
        };
        let by_name = here()
            .filter(|i| !i.glob)
            .find(|i| i.alias.as_ref().or(i.name.as_ref()) == Some(&wanted.name));
        if let Some(import) = by_name {
            let mut full = import.target.clone();
            full.extend(import.name.clone().filter(|name| name != "self"));
            return Some(full);
        }
        let declared_here = if wanted.is_module {
            let mut inside = module.to_vec();
            inside.push(wanted.name.clone());
            self.modules.contains(&inside)
        } else {
            let is_it = |f: &FnDef| f.module == module && f.name == wanted.name;
            self.model.free.iter().any(is_it)
        };
        if declared_here {
            return None;
        }
        here().filter(|i| i.glob).find_map(|i| {
            let target = super::resolve_use_target(module, &i.target)?;
            self.import_seen_from(&target, wanted, seen)
        })
    }

    fn function(
        &self,
        path: &[String],
        ctx_type: Option<&str>,
        module: &[String],
        file: &str,
        caller: usize,
    ) -> Option<&'a FnDef> {
        let key = (
            path.to_vec(),
            ctx_type.map(str::to_string),
            module.to_vec(),
            crate_prefix(file).to_string(),
        );
        let found = *self.functions.borrow_mut().entry(key).or_insert_with(|| {
            let full = self.imported_path(path, module);
            let Resolve::One(at) = self.expander.resolve_free(path, ctx_type, module, caller)
            else {
                return None;
            };
            let is_known = |module: &String| {
                matches!(module.as_str(), "crate" | "self" | "super" | "Self")
                    || self.module_names.contains(module)
            };
            full[..full.len() - 1].iter().all(is_known).then_some(at)
        });
        found.map(|at| &self.model.free[at])
    }
}

#[derive(Clone, Debug, Default)]
struct Path {
    vars: BTreeMap<String, Val>,
    store: BTreeMap<(String, String), Val>,
    version: usize,
    facts: Facts,
    label: Option<Label>,
}

struct Exit {
    facts: Facts,
    store: BTreeMap<(String, String), Val>,
    version: usize,
    label: Option<Label>,
    val: Val,
}

struct Frame {
    file: String,
    span: Span,
    module: Vec<String>,
    ctx_type: Option<String>,
    impl_ty: Option<String>,
    key: usize,
    depth: usize,
    declared_on: Option<String>,
    answers: bool,
    exits: Vec<Exit>,
    failed: Option<Facts>,
    loops: Vec<LoopEnds>,
}

#[derive(Default)]
struct LoopEnds {
    name: Option<String>,
    is_a_block: bool,
    flags: BTreeMap<String, Flag>,
    stopped: Vec<(Path, Val)>,
    went_on: Vec<Path>,
}

struct Flag {
    starts_as: bool,
    is_flipped: bool,
    when_flipped: Facts,
}

impl Flag {
    fn new(starts_as: bool) -> Flag {
        Flag {
            starts_as,
            is_flipped: false,
            when_flipped: Facts::new(),
        }
    }

    fn assigned(&mut self, name: &str, val: &Val, facts: &Facts) {
        if as_constant(val) == Some(self.starts_as) {
            return;
        }
        let was_flipped_before = if self.starts_as {
            format!("!{name}")
        } else {
            name.to_string()
        };
        let answer = match val {
            Val::Bool(cond) if self.starts_as => cond.no.clone(),
            Val::Bool(cond) => cond.yes.clone(),
            _ => None,
        };
        let answer = answer.unwrap_or_default().into_iter();
        let answer = answer.map(|(fact, info)| (fact.unless(&was_flipped_before), info));
        let here = super::value::both(facts.clone(), answer.collect());
        self.when_flipped = if self.is_flipped {
            super::value::either(std::mem::take(&mut self.when_flipped), here)
        } else {
            here
        };
        self.is_flipped = true;
    }
}

#[derive(Default)]
struct Asked {
    known_before_the_answer: Option<Facts>,
    known_when_done: Facts,
}

struct Rounds<'e> {
    span: Span,
    name: Option<String>,
    endless: bool,
    body: &'e syn::Block,
}

#[derive(Clone)]
struct Left {
    exits: usize,
    loops: Vec<(usize, usize)>,
}

impl Frame {
    fn left(&self) -> Left {
        Left {
            exits: self.exits.len(),
            loops: self
                .loops
                .iter()
                .map(|ends| (ends.stopped.len(), ends.went_on.len()))
                .collect(),
        }
    }

    fn has_left_since(&mut self, before: &Left) -> bool {
        self.left_since(before).next().is_some()
    }

    fn left_since(
        &mut self,
        before: &Left,
    ) -> impl Iterator<Item = (&mut Facts, &mut Option<Label>)> {
        let exits = self.exits.iter_mut().skip(before.exits);
        let of_loops =
            self.loops
                .iter_mut()
                .zip(&before.loops)
                .flat_map(|(ends, &(stopped, went_on))| {
                    let stopped = ends.stopped.iter_mut().skip(stopped).map(|(way, _)| way);
                    stopped.chain(ends.went_on.iter_mut().skip(went_on))
                });
        exits
            .map(|exit| (&mut exit.facts, &mut exit.label))
            .chain(of_loops.map(|way| (&mut way.facts, &mut way.label)))
    }

    fn assigned(&mut self, name: &str, val: &Val, facts: &Facts) {
        for ends in &mut self.loops {
            if let Some(flag) = ends.flags.get_mut(name) {
                flag.assigned(name, val, facts);
            }
        }
    }

    fn target(&mut self, name: Option<&syn::Lifetime>) -> Option<&mut LoopEnds> {
        self.loops.iter_mut().rev().find(|ends| match name {
            Some(name) => ends.name.as_ref() == Some(&name.ident.to_string()),
            None => !ends.is_a_block,
        })
    }

    fn of(def: &FnDef, depth: usize) -> Frame {
        Frame {
            file: def.file.clone(),
            span: def.span.clone(),
            module: def.module.clone(),
            ctx_type: def.ctx_type.clone(),
            impl_ty: def.impl_ty.clone(),
            key: fn_key(def),
            depth,
            declared_on: None,
            answers: def.returns == Returns::Bool,
            exits: Vec::new(),
            failed: None,
            loops: Vec::new(),
        }
    }

    fn fails_with(&mut self, facts: &Facts) {
        let failed = self.failed.take();
        self.failed = Some(common(failed, facts));
    }
}

#[derive(Clone)]
struct Outcome {
    always: Facts,
    val: Option<Val>,
}

type CallKey = (usize, Vec<Val>, usize);

pub(super) struct Machine<'r, 'a> {
    resolver: &'r Resolver<'a>,
    accounts: BTreeMap<String, AccountParam>,
    nested: BTreeMap<String, String>,
    unresolved: BTreeSet<Unresolved>,
    passed_to: BTreeSet<PassedTo>,
    calls: BTreeMap<Span, HandedOver>,
    examined: BTreeSet<Span>,
    closures: Vec<(syn::ExprClosure, BTreeMap<String, Val>)>,
    memo: BTreeMap<CallKey, Outcome>,
    running: Vec<usize>,
    steps: usize,
    versions: usize,
}

pub(super) fn report(
    resolver: &Resolver<'_>,
    def: &FnDef,
    accounts: &[AccountParam],
) -> CheckReport {
    let mut machine = Machine {
        resolver,
        accounts: accounts
            .iter()
            .map(|a| (a.name.clone(), a.clone()))
            .collect(),
        nested: BTreeMap::new(),
        unresolved: BTreeSet::new(),
        passed_to: BTreeSet::new(),
        calls: BTreeMap::new(),
        examined: BTreeSet::new(),
        closures: Vec::new(),
        memo: BTreeMap::new(),
        running: Vec::new(),
        steps: 0,
        versions: 0,
    };
    machine.run(def)
}

fn lines(span: proc_macro2::Span) -> (u32, u32) {
    (span.start().line as u32, span.end().line as u32)
}

fn facts_inside(val: &Val) -> Vec<&Fact> {
    match val {
        Val::Bool(cond) => [&cond.yes, &cond.no]
            .into_iter()
            .flatten()
            .flat_map(BTreeMap::keys)
            .collect(),
        Val::Items(items) => items.iter().flat_map(facts_inside).collect(),
        Val::Struct { fields, .. } => fields.values().flat_map(facts_inside).collect(),
        Val::Success { value, .. } => facts_inside(value),
        _ => Vec::new(),
    }
}

fn name_of_place(account: &str, at: &str) -> String {
    let dot = if at.is_empty() || at.starts_with('[') {
        ""
    } else {
        "."
    };
    format!("{account}{dot}{at}")
}

fn is_inside(place: &str, outer: &str) -> bool {
    outer.is_empty()
        || place
            .strip_prefix(outer)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '[']))
}

fn steps_of(place: &str) -> Vec<&str> {
    let mut steps = Vec::new();
    let (mut start, mut depth) = (0, 0);
    for (at, c) in place.char_indices() {
        if depth == 0 && matches!(c, '.' | '[') {
            steps.push(&place[start..at]);
            start = at;
        }
        match c {
            '[' => depth += 1,
            ']' => depth -= 1,
            _ => {}
        }
    }
    steps.push(&place[start..]);
    steps
}

fn may_be_the_same_element(one: &str, other: &str) -> bool {
    if one == other {
        return false;
    }
    let is_an_index = |step: &str| step.starts_with('[');
    let is_a_number = |step: &str| step[1..].trim_end_matches(']').parse::<usize>().is_ok();
    let may_be_equal = |(x, y): (&&str, &&str)| {
        x == y || is_an_index(x) && is_an_index(y) && !(is_a_number(x) && is_a_number(y))
    };
    let (a, b) = (steps_of(one), steps_of(other));
    a.len() == b.len() && a.iter().zip(&b).all(may_be_equal)
}

fn starts_with_undeclared_accounts(text: &str) -> bool {
    text.starts_with(ALL_REMAINING_ACCOUNTS) && holds_an_undeclared_account(text)
}

fn shorter_name(text: &str, name: &str) -> String {
    if starts_with_undeclared_accounts(text) {
        EACH_REMAINING_ACCOUNT.to_string()
    } else {
        name.to_string()
    }
}

fn is_an_undeclared_account(text: &str) -> bool {
    text.strip_prefix(ALL_REMAINING_ACCOUNTS)
        .is_some_and(|rest| rest.starts_with('[') && rest.ends_with(']') && !rest.contains("]."))
}

fn holds_an_undeclared_account(text: &str) -> bool {
    let owner_only = super::value::owning_program(ALL_REMAINING_ACCOUNTS);
    let without_owners = text.replace(&owner_only, "");
    without_owners
        .split(ALL_REMAINING_ACCOUNTS)
        .skip(1)
        .any(|after| {
            let mut rest = after;
            while let Some(inside) = rest.strip_prefix('[') {
                let Some(end) = inside.find(']') else {
                    return true;
                };
                rest = &inside[end + 1..];
            }
            let reads_one_part = [
                ".data",
                ".try_borrow",
                ".key",
                ".owner",
                ".lamports",
                ".len()",
                ".is_empty()",
                ".is_writable",
                ".executable",
            ];
            !reads_one_part.iter().any(|part| rest.starts_with(part))
        })
}

fn hides_a_signature(val: &Val) -> bool {
    matches!(
        inner_value(val),
        Val::Opaque {
            may_need_a_signature: true,
            ..
        }
    )
}

fn hidden_in(val: &Val) -> Names {
    match inner_value(val) {
        Val::Opaque { carries, .. } => carries.clone(),
        _ => Names::new(),
    }
}

fn deriving_program(program: Option<&Val>) -> String {
    let named: Vec<String> = program
        .into_iter()
        .flat_map(mentions)
        .map(|account| format!(" of program {account}.key()"))
        .collect();
    named.concat()
}

type HandedOver = Option<Vec<String>>;

fn is_checked_read_only(account: &str, facts: &Facts) -> bool {
    let read_only = format!("!{account}.is_writable");
    facts.iter().any(|(fact, info)| {
        let says_so = matches!(fact, Fact::Holds { text, .. } if *text == read_only);
        let on_every_success = match &info.enforcement {
            Enforcement::Always => true,
            Enforcement::Sometimes { condition, .. } => {
                account == EACH_REMAINING_ACCOUNT && condition == IN_A_LOOP
            }
            Enforcement::Unknown { .. } => false,
        };
        says_so && on_every_success
    })
}

fn tokens_text(node: &impl quote::ToTokens) -> String {
    clip(rust_spacing(&node.to_token_stream().to_string()))
}

fn path_segments(path: &syn::Path) -> Vec<String> {
    path.segments.iter().map(|s| s.ident.to_string()).collect()
}

fn mentions(val: &Val) -> Names {
    match val {
        Val::Account { name, .. }
        | Val::Key(name)
        | Val::Owner(name)
        | Val::Bytes { account: name, .. } => Names::from([name.clone()]),
        Val::Data { account, .. } => Names::from([account.clone()]),
        Val::Derived { accounts, .. } => accounts.clone(),
        Val::Struct { fields, .. } => fields.values().flat_map(mentions).collect(),
        Val::Items(items) => items.iter().flat_map(mentions).collect(),
        Val::Success { value, .. } => mentions(value),
        Val::Opaque {
            mentions, carries, ..
        } => mentions.union(carries).cloned().collect(),
        Val::Bool(cond) => cond
            .yes
            .iter()
            .chain(cond.no.iter())
            .flat_map(|facts| facts.keys())
            .flat_map(Fact::mentions)
            .collect(),
        Val::Context | Val::Accounts { .. } | Val::Failure | Val::Closure(_) => Names::new(),
    }
}

fn is_key_type(ty: Option<&str>) -> Option<bool> {
    let ty = ty?;
    if ty.contains("Pubkey") || ty == "Address" {
        return Some(true);
    }
    let base = ty.trim_start_matches('&').trim_start_matches("mut");
    let number = base.len() <= 5
        && base.starts_with(['u', 'i', 'f'])
        && base[1..].chars().all(|c| c.is_ascii_digit());
    (number || matches!(base, "bool" | "String" | "usize" | "isize" | "str" | "char"))
        .then_some(false)
}

pub(super) fn key_type_of(val: &Val) -> Option<bool> {
    match val {
        Val::Data { ty, .. } => is_key_type(ty.as_deref()),
        Val::Key(_) | Val::Account { .. } | Val::Owner(_) | Val::Derived { .. } => Some(true),
        _ => None,
    }
}

fn known_field_type(ty: &str, field: &str) -> Option<&'static str> {
    let token = ty.ends_with("TokenAccount");
    let mint = ty.ends_with("Mint");
    match field {
        "mint" | "owner" | "delegate" | "close_authority" if token => Some("Pubkey"),
        "amount" | "delegated_amount" if token => Some("u64"),
        "mint_authority" | "freeze_authority" if mint => Some("Pubkey"),
        "decimals" if mint => Some("u8"),
        "supply" if mint => Some("u64"),
        _ => None,
    }
}

fn always_holds(fact: &Fact, facts: &Facts) -> bool {
    let known = facts.get(fact);
    known.is_some_and(|info| info.enforcement.is_always())
}

fn is_learned_since(before: &Facts, fact: &Fact, info: &Info) -> bool {
    before
        .get(fact)
        .is_none_or(|known| !known.enforcement.is_always() && known.enforcement != info.enforcement)
}

fn is_an_unknown_wrapper(kind: &AccountKind) -> bool {
    matches!(kind, AccountKind::Other { .. })
}

fn is_raw_kind(kind: &AccountKind) -> bool {
    matches!(
        kind,
        AccountKind::AccountInfo
            | AccountKind::UncheckedAccount
            | AccountKind::Signer
            | AccountKind::SystemAccount
            | AccountKind::Program { .. }
            | AccountKind::Interface { .. }
            | AccountKind::Other { .. }
    )
}

fn is_type_name(segment: &str) -> bool {
    segment.chars().next().is_some_and(char::is_uppercase)
}

impl<'a> Machine<'_, 'a> {
    fn run(&mut self, def: &FnDef) -> CheckReport {
        let mut path = Path::default();
        let mut frame = Frame::of(def, 0);
        let top = def.ctx_type.clone().unwrap_or_default();
        self.collect_nested("", &top, &def.file, 0);
        self.examined.insert(def.span.clone());
        if def.ctx_type.is_none() {
            self.note(
                "it takes no `Context<..>` this tool can read; who must sign is not known",
                def.span.clone(),
                Names::new(),
                true,
            );
        }
        self.attributes("", &top, &def.file, &mut path, 0);
        let declared: Facts = path.facts.clone();

        for (i, name) in def.inputs.iter().enumerate() {
            let val = if i == 0 && def.ctx_type.is_some() {
                Val::Context
            } else {
                Val::opaque(name.clone())
            };
            path.vars.insert(name.clone(), val);
        }
        self.running.push(fn_key(def));
        let live = self.access_control(def, &mut path, &mut frame);
        if live.is_some() {
            let start_label = path.label.clone();
            if let Some(val) = self.block(&def.block, &mut path, &mut frame) {
                self.leave(val, &path, &mut frame);
            }
            path.label = start_label;
        }
        let ended = self.finish(def.returns, &mut path, frame);
        let mut facts = ended.always;
        match ended.val {
            Some(Val::Success { when_ok, .. }) => {
                facts = super::value::both(facts, when_ok);
            }
            Some(Val::Failure) | None => {
                self.note_all(ALWAYS_FAILS, &def.span);
            }
            Some(_) => {}
        }
        let facts = super::value::both(declared, facts);
        self.report(facts)
    }

    fn report(&mut self, facts: Facts) -> CheckReport {
        let calls = std::mem::take(&mut self.calls);
        let all_are_read_only = calls.values().all(|handed_over| {
            handed_over
                .as_ref()
                .is_some_and(|accounts| accounts.iter().all(|a| is_checked_read_only(a, &facts)))
        });
        let calls_with_only_read_only_accounts = if all_are_read_only { calls.len() } else { 0 };
        let mut checks = Vec::new();
        for (fact, info) in facts {
            let hidden = fact.hidden_identities();
            let hides_a_signature = fact.hides_a_signature();
            let hides_something = !hidden.is_empty() || hides_a_signature;
            if hides_something && !super::value::selects(&info.enforcement) {
                self.unresolved.insert(Unresolved {
                    reason: crate::checks::not_followed(&fact.text()),
                    span: info.span.clone(),
                    accounts: hidden,
                    may_check_signer: hides_a_signature,
                });
            }
            let only_with = info
                .declared_on
                .clone()
                .filter(|a| self.accounts.get(a).is_some_and(|p| p.optional));
            checks.push(Check {
                kind: info.kind.unwrap_or_else(|| fact.kind()),
                text: fact.text(),
                span: info.span,
                at: info.at,
                enforcement: info.enforcement,
                declared_on: info.declared_on,
                also_at: info.also_at,
                only_with,
                accounts: fact.mentions(),
                identifies: fact.identifies(),
                identifies_in_some: fact.identifies_in_some_alternative(),
                compares_the_key_of: fact.compares_the_key_of(),
                signer: fact.required_signer(),
                bonds: fact
                    .bonds()
                    .into_iter()
                    .map(|(accounts, via)| Bond { accounts, via })
                    .collect(),
                one_of: fact.statements_in_alternatives(),
                statement: fact.statement(),
            });
        }
        checks.sort_by(|a, b| (&a.span, &a.text, a).cmp(&(&b.span, &b.text, b)));
        CheckReport {
            checks,
            unresolved: std::mem::take(&mut self.unresolved).into_iter().collect(),
            passed_to: std::mem::take(&mut self.passed_to).into_iter().collect(),
            examined: std::mem::take(&mut self.examined).into_iter().collect(),
            calls_with_only_read_only_accounts,
        }
    }

    fn collect_nested(&mut self, prefix: &str, ty: &str, file: &str, depth: usize) {
        self.nested.insert(prefix.to_string(), ty.to_string());
        let Some(raw) = self.resolver.model.account_for(ty, file) else {
            return;
        };
        if depth > super::MAX_COMPOSITE_DEPTH {
            let reason = "it is nested too deep to be read; it may hold the signer";
            self.note(
                format!("`{prefix}{ty}`: {reason}"),
                raw.span.clone(),
                Names::new(),
                true,
            );
            return;
        }
        self.examined.insert(raw.span.clone());
        for field in &raw.params {
            if let AccountKind::Other { ty } = &field.kind
                && self.resolver.model.accounts.contains_key(ty)
            {
                let inner = format!("{prefix}{}.", field.name);
                self.collect_nested(&inner, ty, &raw.span.file, depth + 1);
            }
        }
    }

    fn note(&mut self, reason: impl Into<String>, span: Span, accounts: Names, signer: bool) {
        if accounts.is_empty() && !signer {
            return;
        }
        self.unresolved.insert(Unresolved {
            reason: reason.into(),
            span,
            accounts,
            may_check_signer: signer,
        });
    }

    fn note_all(&mut self, reason: &str, span: &Span) {
        let all = self.accounts.keys().cloned().collect();
        self.note(reason, span.clone(), all, true);
    }

    fn note_values(&mut self, reason: String, span: Span, vals: &[Val]) {
        let conditions: Vec<&Fact> = vals.iter().flat_map(facts_inside).collect();
        let mut accounts: Names = vals.iter().flat_map(|v| self.carries(v)).collect();
        accounts.extend(
            conditions
                .iter()
                .flat_map(|fact| fact.identities_it_could_settle()),
        );
        let signer = vals.iter().any(|v| self.carries_account_info(v))
            || conditions.iter().any(|fact| fact.is_about_a_signature());
        if accounts.is_empty() && !signer {
            return;
        }
        for val in vals {
            if let Val::Data { ty, .. } = val
                && is_key_type(ty.as_deref()) != Some(false)
            {
                accounts.extend(mentions(val));
            }
        }
        self.note(reason, span, accounts, signer);
    }

    fn carries_account_info(&self, val: &Val) -> bool {
        match val {
            Val::Context | Val::Accounts { .. } | Val::Account { .. } | Val::Closure(_) => true,
            Val::Struct { fields, .. } => fields.values().any(|v| self.carries_account_info(v)),
            Val::Items(items) => items.iter().any(|v| self.carries_account_info(v)),
            Val::Success { value, .. } => self.carries_account_info(value),
            Val::Opaque { text, .. } => holds_an_undeclared_account(text),
            _ => false,
        }
    }

    fn carries(&self, val: &Val) -> Names {
        match val {
            Val::Context => self.accounts.keys().cloned().collect(),
            Val::Accounts { prefix, .. } => self
                .accounts
                .keys()
                .filter(|name| name.starts_with(prefix.as_str()))
                .cloned()
                .collect(),
            Val::Account { name, .. }
            | Val::Key(name)
            | Val::Owner(name)
            | Val::Bytes { account: name, .. } => Names::from([name.clone()]),
            Val::Data { account, path, .. } if path.is_empty() => Names::from([account.clone()]),
            Val::Struct { fields, .. } => fields.values().flat_map(|v| self.carries(v)).collect(),
            Val::Items(items) => items.iter().flat_map(|v| self.carries(v)).collect(),
            Val::Success { value, .. } => self.carries(value),
            Val::Opaque { carries, .. } => carries.clone(),
            Val::Closure(at) => {
                let (closure, vars) = &self.closures[*at];
                let mut seen = Names::new();
                IdentUse::of(&closure.body, &mut seen);
                vars.iter()
                    .filter(|(name, val)| seen.contains(*name) && !matches!(val, Val::Closure(_)))
                    .flat_map(|(_, val)| self.carries(val))
                    .collect()
            }
            Val::Data { .. } | Val::Derived { .. } | Val::Bool(_) | Val::Failure => Names::new(),
        }
    }

    fn tied_if_equal(&self, side: &Val) -> Names {
        match side {
            Val::Derived { accounts, .. } => accounts.clone(),
            Val::Data { .. } if key_type_of(side) != Some(false) => mentions(side),
            other => self.carries(other),
        }
    }

    fn blend(&self, text: impl Into<String>, vals: &[&Val]) -> Val {
        let whole = text.into();
        let text = clip(whole.clone());
        let still_named = |val: &Val| matches!(val, Val::Opaque { text, may_need_a_signature: false, .. } if whole.contains(text.as_str()));
        let others: Vec<&Val> = vals.iter().copied().filter(|v| !still_named(v)).collect();
        let was_cut = holds_an_undeclared_account(&whole) && !holds_an_undeclared_account(&text);
        Val::Opaque {
            text,
            mentions: vals.iter().flat_map(|v| mentions(v)).collect(),
            carries: vals.iter().flat_map(|v| self.carries(v)).collect(),
            may_need_a_signature: was_cut || self.may_need_a_signature(&others),
            is_read_as_a_type: false,
        }
    }

    fn may_need_a_signature(&self, vals: &[&Val]) -> bool {
        vals.iter().any(|val| {
            self.carries_account_info(val)
                || hides_a_signature(val)
                || facts_inside(val)
                    .into_iter()
                    .any(Fact::is_about_a_signature)
        })
    }

    fn attributes(&mut self, prefix: &str, ty: &str, file: &str, path: &mut Path, depth: usize) {
        let Some(raw) = self.resolver.model.account_for(ty, file) else {
            return;
        };
        if depth > super::MAX_COMPOSITE_DEPTH {
            return;
        }
        let here = Val::Accounts {
            prefix: prefix.to_string(),
            ty: ty.to_string(),
        };
        let mut frame = Frame {
            file: raw.span.file.clone(),
            span: raw.span.clone(),
            module: raw.module.clone(),
            ctx_type: Some(ty.to_string()),
            impl_ty: Some(ty.to_string()),
            key: 0,
            depth: 0,
            declared_on: None,
            answers: false,
            exits: Vec::new(),
            failed: None,
            loops: Vec::new(),
        };
        let mut scope = path.clone();
        if depth == 0 {
            scope.vars.insert("ctx".to_string(), Val::Context);
        }
        for field in &raw.params {
            let val = self.field(&here, &field.name, &scope, &frame);
            scope.vars.insert(field.name.clone(), val);
        }
        for (field, items) in raw.params.iter().zip(&raw.attributes) {
            let name = format!("{prefix}{}", field.name);
            if let AccountKind::Other { ty } = &field.kind
                && self.resolver.model.accounts.contains_key(ty)
            {
                self.attributes(
                    &format!("{name}."),
                    ty,
                    &raw.span.file,
                    &mut scope,
                    depth + 1,
                );
            } else {
                self.type_facts(&name, field, &mut scope);
            }
            frame.declared_on = Some(name.clone());
            for item in items {
                if let Some(cfg) = &item.cfg {
                    let mut inside = scope.clone();
                    inside.label = Some(
                        Label {
                            text: cfg.clone(),
                            span: item.span.clone(),
                        }
                        .inside(&scope.label),
                    );
                    self.attribute(&name, prefix, item, items, &mut inside, &mut frame);
                    let mut without = scope.clone();
                    without.label = Some(
                        Label {
                            text: format!("!({cfg})"),
                            span: item.span.clone(),
                        }
                        .inside(&scope.label),
                    );
                    let unit = Val::Items(Vec::new());
                    self.join(vec![(without, unit.clone()), (inside, unit)], &mut scope);
                } else {
                    self.attribute(&name, prefix, item, items, &mut scope, &mut frame);
                }
            }
            frame.declared_on = None;
        }
        path.facts = scope.facts;
    }

    fn declare(&self, facts: &mut Facts, fact: Fact, kind: CheckKind, on: &str, span: Span) {
        add(
            facts,
            fact,
            Info {
                kind: Some(kind),
                span,
                at: EnforcedAt::Attribute,
                declared_on: Some(on.to_string()),
                enforcement: Enforcement::Always,
                also_at: BTreeSet::new(),
            },
        );
    }

    fn type_facts(&mut self, name: &str, field: &AccountParam, path: &mut Path) {
        let (kind, text) = match &field.kind {
            AccountKind::Typed { ty } | AccountKind::Loader { ty } => (
                CheckKind::Type,
                format!("owned by the program that declares `{ty}`, with its discriminator"),
            ),
            AccountKind::InterfaceAccount { ty } => (
                CheckKind::Type,
                format!("owned by a program that `{ty}` allows, and deserialises as `{ty}`"),
            ),
            AccountKind::TokenAccount { ty, .. } if ty == "TokenInterface" => (
                CheckKind::Address,
                "address is a token program (SPL Token or Token-2022)".to_string(),
            ),
            AccountKind::TokenAccount { ty, .. } => (
                CheckKind::Type,
                format!("owned by a token program, and deserialises as `{ty}`"),
            ),
            AccountKind::Program { program: Some(p) } => (
                CheckKind::Address,
                format!("address is the `{p}` program, and it is executable"),
            ),
            AccountKind::Program { program: None } => {
                (CheckKind::Other, "it is executable".to_string())
            }
            AccountKind::Interface { ty } => (
                CheckKind::Address,
                format!("address is one of the programs that `{ty}` allows"),
            ),
            AccountKind::Sysvar { ty } => {
                (CheckKind::Address, format!("address is the `{ty}` sysvar"))
            }
            AccountKind::SystemAccount => {
                (CheckKind::Owner, "owned by the system program".to_string())
            }
            AccountKind::Signer => {
                self.declare(
                    &mut path.facts,
                    Fact::Signer(name.to_string()),
                    CheckKind::Signer,
                    name,
                    field.span.clone(),
                );
                return;
            }
            AccountKind::Other { ty } => {
                self.note(
                    format!("`{ty}` is a type this tool does not know; it may check the account"),
                    field.span.clone(),
                    Names::from([name.to_string()]),
                    true,
                );
                return;
            }
            AccountKind::UncheckedAccount | AccountKind::AccountInfo => return,
        };
        let fact = Fact::Property {
            account: name.to_string(),
            kind,
            text,
        };
        self.declare(&mut path.facts, fact, kind, name, field.span.clone());
    }

    fn attribute(
        &mut self,
        name: &str,
        prefix: &str,
        item: &AttributeItem,
        siblings: &[AttributeItem],
        path: &mut Path,
        frame: &mut Frame,
    ) {
        let span = item.span.clone();
        let key = Side::Key {
            account: name.to_string(),
        };
        let evaluated = match &item.value {
            Some(expr) => match self.eval(expr, path, frame) {
                Some(val) => Some(settled(val)),
                None => return,
            },
            None => None,
        };
        let property = |kind: CheckKind, text: String| Fact::Property {
            account: name.to_string(),
            kind,
            text,
        };
        match (item.key.as_str(), evaluated) {
            ("signer", _) => {
                let fact = Fact::Signer(name.to_string());
                self.declare(&mut path.facts, fact, CheckKind::Signer, name, span);
            }
            ("init", _) => {
                let text = if item.may_exist_already {
                    super::value::CREATED_IF_NEEDED
                } else {
                    super::value::CREATED
                };
                let fact = property(CheckKind::Init, text.to_string());
                self.declare(&mut path.facts, fact, CheckKind::Init, name, span);
            }
            ("zero", _) => {
                let fact = property(
                    CheckKind::Type,
                    "not initialised yet (its discriminator is zero)".to_string(),
                );
                self.declare(&mut path.facts, fact, CheckKind::Type, name, span);
            }
            ("executable", _) => {
                let fact = property(CheckKind::Other, format!("{name}.executable"));
                self.declare(&mut path.facts, fact, CheckKind::Other, name, span);
            }
            ("has_one", _) => {
                let Some(target) = &item.target else { return };
                let stored = Val::Account {
                    name: name.to_string(),
                    raw: false,
                };
                let left = self.side(&self.field(&stored, target, path, frame));
                let right = Side::Key {
                    account: format!("{prefix}{target}"),
                };
                let fact = comparison(left, true, right, true);
                self.declare(&mut path.facts, fact, CheckKind::HasOne, name, span);
            }
            ("address", Some(val)) => {
                let fact = self.equality(&Val::Key(name.to_string()), &val, true);
                self.declare(&mut path.facts, fact, CheckKind::Address, name, span);
            }
            ("owner", Some(val)) => {
                let fact = self.equality(&Val::Owner(name.to_string()), &val, true);
                self.declare(&mut path.facts, fact, CheckKind::Owner, name, span);
            }
            ("constraint", Some(val)) => {
                let cond = self.truth(val, &span, frame);
                let Some(facts) = cond.yes else {
                    self.note_all(ALWAYS_FAILS, &span);
                    return;
                };
                for (fact, mut info) in facts {
                    info.at = EnforcedAt::Attribute;
                    info.declared_on = Some(name.to_string());
                    add(&mut path.facts, fact, info);
                }
            }
            ("seeds", val) => {
                let parts = match &val {
                    Some(Val::Items(items)) => items.clone(),
                    Some(other) => vec![other.clone()],
                    None => Vec::new(),
                };
                let program = siblings
                    .iter()
                    .find(|other| other.key == "seeds::program")
                    .and_then(|other| other.value.as_ref())
                    .and_then(|expr| self.eval(expr, path, frame))
                    .map(settled);
                let mut accounts: Names = parts.iter().chain(&program).flat_map(mentions).collect();
                accounts.remove(name);
                let right = Side::Derived {
                    text: clip(format!(
                        "PDA of seeds [{}]{}",
                        parts.iter().map(Val::text).collect::<Vec<_>>().join(", "),
                        deriving_program(program.as_ref())
                    )),
                    accounts,
                };
                let fact = comparison(key, true, right, true);
                self.declare(&mut path.facts, fact, CheckKind::Seeds, name, span);
            }
            (token_key, Some(val)) if token_key.contains("::") => {
                let stored = |path: &str| Side::Field {
                    account: name.to_string(),
                    path: path.to_string(),
                };
                let left = match token_key {
                    "token::mint" | "associated_token::mint" => stored("mint"),
                    "token::authority" | "associated_token::authority" => stored("owner"),
                    "mint::authority" => stored("mint_authority"),
                    "mint::freeze_authority" => stored("freeze_authority"),
                    "token::token_program"
                    | "associated_token::token_program"
                    | "mint::token_program" => Side::OwnerProgram {
                        account: name.to_string(),
                    },
                    "seeds::program" => return,
                    other => {
                        let fact = property(CheckKind::Token, format!("{other} == {}", val.text()));
                        self.declare(&mut path.facts, fact, CheckKind::Token, name, span);
                        return;
                    }
                };
                let right = self.key_side(&val);
                let fact = comparison(left, true, right, true);
                self.declare(&mut path.facts, fact, CheckKind::Token, name, span);
            }
            ("constraint" | "address" | "owner", None) => {
                self.note(
                    format!("`{} = {}` could not be read", item.key, item.text),
                    span,
                    Names::from([name.to_string()]),
                    false,
                );
            }
            _ => {}
        }
    }

    fn access_control(&mut self, def: &FnDef, path: &mut Path, frame: &mut Frame) -> Option<()> {
        for attr in &def.attrs {
            if !attr.path().is_ident("access_control") {
                continue;
            }
            let syn::Meta::List(list) = &attr.meta else {
                continue;
            };
            for part in super::split_top_commas(list.tokens.clone()) {
                match syn::parse2::<Expr>(part) {
                    Ok(expr) => {
                        let val = self.eval(&expr, path, frame)?;
                        self.unwrap_or_fail(val, path, frame, true)?;
                    }
                    Err(_) => {
                        let (start, end) = lines(attr.span());
                        let span = Span::new(def.file.clone(), start, end);
                        self.note_all(
                            "an `#[access_control(..)]` argument could not be read",
                            &span,
                        );
                    }
                }
            }
        }
        Some(())
    }

    fn span(&self, node: &impl Spanned, frame: &Frame) -> Span {
        let (start, end) = lines(node.span());
        Span::new(frame.file.clone(), start, end)
    }

    fn info(&self, span: Span, frame: &Frame) -> Info {
        Info {
            kind: None,
            span,
            at: if frame.declared_on.is_some() {
                EnforcedAt::Attribute
            } else if frame.depth == 0 {
                EnforcedAt::Handler
            } else {
                EnforcedAt::Helper
            },
            declared_on: frame.declared_on.clone(),
            enforcement: Enforcement::Always,
            also_at: BTreeSet::new(),
        }
    }

    fn leave(&mut self, val: Val, path: &Path, frame: &mut Frame) {
        if matches!(val, Val::Failure) {
            frame.fails_with(&path.facts);
            return;
        }
        frame.exits.push(Exit {
            facts: path.facts.clone(),
            store: path.store.clone(),
            version: path.version,
            label: path.label.clone(),
            val,
        });
    }

    fn finish(&mut self, returns: Returns, path: &mut Path, frame: Frame) -> Outcome {
        let Frame {
            exits,
            failed,
            span: whole,
            ..
        } = frame;
        let may_fail = failed.is_some();
        if exits.is_empty() {
            return Outcome {
                always: failed.unwrap_or_default(),
                val: may_fail.then_some(Val::Failure),
            };
        }
        let mut always = failed;
        for exit in &exits {
            always = Some(common(always, &exit.facts));
        }
        let always = always.unwrap_or_default();
        let same_store = exits.iter().all(|e| e.version == exits[0].version);
        if same_store {
            path.store = exits[0].store.clone();
            path.version = exits[0].version;
        } else {
            let stores = exits.iter().map(|e| &e.store).collect();
            path.store = self.join_stores(stores);
            path.version = self.next_version();
        }

        let is_result = may_fail || exits.iter().any(|e| matches!(e.val, Val::Success { .. }));
        if is_result {
            let mut ways = Vec::new();
            let mut vals = Vec::new();
            let mut certain = !may_fail;
            let asked = match exits.as_slice() {
                [only] if !may_fail => question_in(&only.val),
                _ => None,
            };
            for exit in exits {
                let (val, facts) = match exit.val {
                    Val::Success {
                        value,
                        when_ok,
                        certain: sure,
                        ..
                    } => {
                        certain &= sure;
                        (*value, super::value::both(exit.facts, when_ok))
                    }
                    other => {
                        certain = false;
                        (other, exit.facts)
                    }
                };
                ways.push((facts, exit.label));
                vals.push(val);
            }
            let value = self.join_vals("the returned value", vals);
            return Outcome {
                always,
                val: Some(Val::Success {
                    value: Box::new(value),
                    when_ok: merge(ways),
                    certain,
                    asked,
                }),
            };
        }
        if returns == Returns::Bool || exits.iter().all(|e| matches!(e.val, Val::Bool(_))) {
            let mut yes = Vec::new();
            let mut no = Vec::new();
            let mut text = String::new();
            let single = exits.len() == 1;
            for exit in exits {
                let span = always
                    .values()
                    .next()
                    .map_or_else(|| whole.clone(), |i| i.span.clone());
                let cond = match exit.val {
                    Val::Bool(cond) => cond,
                    other => self.opaque_cond(&other, &span),
                };
                if single {
                    text = cond.text.clone();
                }
                if let Some(facts) = cond.yes {
                    yes.push((
                        super::value::both(exit.facts.clone(), facts),
                        exit.label.clone(),
                    ));
                }
                if let Some(facts) = cond.no {
                    no.push((super::value::both(exit.facts, facts), exit.label));
                }
            }
            let side = |ways: Vec<(Facts, Option<Label>)>| {
                let mut ways = ways.into_iter().map(|w| w.0);
                let first = ways.next()?;
                Some(ways.fold(first, super::value::either))
            };
            return Outcome {
                always,
                val: Some(Val::Bool(Cond {
                    yes: side(yes),
                    no: side(no),
                    text,
                })),
            };
        }
        let mut ways = Vec::new();
        let mut vals = Vec::new();
        for exit in exits {
            ways.push((exit.facts, exit.label));
            vals.push(exit.val);
        }
        let val = self.join_vals("the returned value", vals);
        Outcome {
            always: merge(ways),
            val: Some(val),
        }
    }

    fn next_version(&mut self) -> usize {
        self.versions += 1;
        self.versions
    }

    fn join_vals(&self, name: &str, vals: Vec<Val>) -> Val {
        let Some(first) = vals.first() else {
            return Val::opaque(name);
        };
        if vals.iter().all(|v| v == first) {
            return first.clone();
        }
        if vals.iter().all(|v| matches!(v, Val::Items(_))) {
            let rows: Vec<&Vec<Val>> = vals
                .iter()
                .filter_map(|v| match v {
                    Val::Items(items) => Some(items),
                    _ => None,
                })
                .collect();
            if rows.iter().all(|r| r.len() == rows[0].len()) {
                return Val::Items(
                    (0..rows[0].len())
                        .map(|i| self.join_vals(name, rows.iter().map(|r| r[i].clone()).collect()))
                        .collect(),
                );
            }
        }
        if vals
            .iter()
            .all(|v| matches!(v, Val::Success { .. } | Val::Failure))
        {
            let mut inner = Vec::new();
            let mut ways = Vec::new();
            let mut certain = true;
            for val in vals {
                match val {
                    Val::Success {
                        value,
                        when_ok,
                        certain: sure,
                        ..
                    } => {
                        inner.push(*value);
                        ways.push((when_ok, None));
                        certain &= sure;
                    }
                    _ => certain = false,
                }
            }
            return Val::Success {
                value: Box::new(self.join_vals(name, inner)),
                when_ok: merge(ways),
                certain,
                asked: None,
            };
        }
        let texts: BTreeSet<String> = vals.iter().map(Val::text).collect();
        let says_nothing_alone = ["true", "false", name].iter().any(|t| texts.contains(*t));
        let text = if name.is_empty() || texts.len() <= 2 && !says_nothing_alone {
            super::value::one_value_of(texts)
        } else {
            name.to_string()
        };
        self.blend(text, &vals.iter().collect::<Vec<_>>())
    }

    fn join_stores(
        &self,
        stores: Vec<&BTreeMap<(String, String), Val>>,
    ) -> BTreeMap<(String, String), Val> {
        let keys: BTreeSet<&(String, String)> = stores.iter().flat_map(|s| s.keys()).collect();
        let mut out = BTreeMap::new();
        for key in keys {
            let vals: Vec<Val> = stores
                .iter()
                .map(|s| {
                    s.get(key).cloned().unwrap_or_else(|| Val::Data {
                        account: key.0.clone(),
                        path: key.1.clone(),
                        ty: None,
                    })
                })
                .collect();
            out.insert(key.clone(), self.join_vals("", vals));
        }
        out
    }

    fn join(&mut self, ways: Vec<(Path, Val)>, path: &mut Path) -> Option<Val> {
        let label = path.label.clone();
        if ways.len() <= 1 {
            let (only, val) = ways.into_iter().next()?;
            *path = only;
            path.label = label;
            return Some(val);
        }
        let version = ways[0].0.version;
        let same = ways.iter().all(|(w, _)| w.version == version);
        path.store = if same {
            ways[0].0.store.clone()
        } else {
            self.join_stores(ways.iter().map(|(w, _)| &w.store).collect())
        };
        path.version = if same { version } else { self.next_version() };
        let learned: Vec<Facts> = ways
            .iter()
            .map(|(way, _)| {
                way.facts
                    .iter()
                    .filter(|(fact, info)| {
                        info.enforcement.is_always() && !always_holds(fact, &path.facts)
                    })
                    .map(|(fact, info)| (fact.clone(), info.clone()))
                    .collect()
            })
            .collect();
        let decided_by = Choice::made_by(learned.iter().flat_map(Facts::keys));
        let labels = || ways.iter().map(|(way, _)| way.label.as_ref());
        let names: Vec<String> = ways[0]
            .0
            .vars
            .keys()
            .filter(|name| ways.iter().all(|(w, _)| w.vars.contains_key(*name)))
            .cloned()
            .collect();
        path.vars = names
            .into_iter()
            .map(|name| {
                let vals: Vec<Val> = ways.iter().map(|(w, _)| w.vars[&name].clone()).collect();
                if vals.iter().all(|val| *val == vals[0]) {
                    let same = vals[0].clone();
                    return (name, same);
                }
                let val = match answer_of(labels().zip(&vals), &learned) {
                    Some(cond) => Val::Bool(cond),
                    None => chosen_by(self.join_vals(&name, vals), &decided_by),
                };
                (name, val)
            })
            .collect();
        let answer = answer_of(labels().zip(ways.iter().map(|(_, val)| val)), &learned);
        let on_success = ways
            .iter()
            .zip(&learned)
            .filter(|((_, val), _)| !matches!(val, Val::Failure))
            .fold(None, |shared, (_, facts)| {
                Some(super::value::common(shared, facts))
            });
        let mut facts = Vec::new();
        let mut vals = Vec::new();
        for (way, val) in ways {
            facts.push((way.facts, way.label));
            vals.push(val);
        }
        path.facts = merge(facts);
        if let Some(cond) = answer {
            return Some(Val::Bool(cond));
        }
        let differ = vals.iter().any(|val| *val != vals[0]);
        let joined = self.join_vals("", vals);
        if differ && matches!(joined, Val::Opaque { .. }) {
            return Some(chosen_by(joined, &decided_by));
        }
        Some(match joined {
            Val::Success {
                value,
                when_ok,
                certain,
                ..
            } => Val::Success {
                value,
                when_ok: super::value::both(when_ok, on_success.unwrap_or_default()),
                certain,
                asked: None,
            },
            other => other,
        })
    }

    fn block(&mut self, block: &syn::Block, path: &mut Path, frame: &mut Frame) -> Option<Val> {
        let outer = path.vars.clone();
        let mut declared = Names::new();
        let mut last = Val::Items(Vec::new());
        let only_when_built = built_only_with(block);
        if let Some(cfg) = &only_when_built {
            self.unresolved.insert(Unresolved {
                reason: format!("this code exists only in builds with `{cfg}`"),
                span: self.span(block, frame),
                accounts: Names::new(),
                may_check_signer: false,
            });
        }
        for stmt in &block.stmts {
            last = if only_when_built.is_some() {
                self.plain_stmt(stmt, path, frame, &mut declared)?
            } else {
                self.stmt(stmt, path, frame, &mut declared)?
            };
        }
        for name in declared {
            match outer.get(&name) {
                Some(val) => path.vars.insert(name, val.clone()),
                None => path.vars.remove(&name),
            };
        }
        Some(last)
    }

    fn stmt(
        &mut self,
        stmt: &syn::Stmt,
        path: &mut Path,
        frame: &mut Frame,
        declared: &mut Names,
    ) -> Option<Val> {
        let unit = Val::Items(Vec::new());
        if let Some(cfg) = cfg_of(stmt) {
            let span = self.span(stmt, frame);
            let mut inside = path.clone();
            inside.label = Some(
                Label {
                    text: cfg.clone(),
                    span,
                }
                .inside(&path.label),
            );
            let done = self.plain_stmt(stmt, &mut inside, frame, declared);
            let mut without = path.clone();
            without.label = Some(
                Label {
                    text: format!("!({cfg})"),
                    span: self.span(stmt, frame),
                }
                .inside(&path.label),
            );
            let mut ways = vec![(without, unit.clone())];
            if done.is_some() {
                for (name, val) in &inside.vars {
                    ways[0]
                        .0
                        .vars
                        .entry(name.clone())
                        .or_insert_with(|| val.clone());
                }
                ways.push((inside, unit));
            }
            return self.join(ways, path);
        }
        self.plain_stmt(stmt, path, frame, declared)
    }

    fn plain_stmt(
        &mut self,
        stmt: &syn::Stmt,
        path: &mut Path,
        frame: &mut Frame,
        declared: &mut Names,
    ) -> Option<Val> {
        let unit = Val::Items(Vec::new());
        match stmt {
            syn::Stmt::Local(local) => {
                pattern_names(&local.pat, declared);
                let Some(init) = &local.init else {
                    let mut names = Names::new();
                    pattern_names(&local.pat, &mut names);
                    for name in names {
                        path.vars.insert(name.clone(), Val::opaque(name));
                    }
                    return Some(unit);
                };
                let val = self.eval(&init.expr, path, frame)?;
                if matches!(&local.pat, syn::Pat::Wild(_)) {
                    self.dropped(&val, path, frame, &init.expr);
                }
                let val = self.with_annotated_type(val, annotated_type(&local.pat));
                let mut stays_when = None;
                if let Some((_, otherwise)) = &init.diverge {
                    let question = question_of(&local.pat, &val, &init.expr);
                    let label = |text: String| Label {
                        text,
                        span: self.span(local, frame),
                    };
                    let leaves_when = label(super::value::opposite(&question));
                    stays_when = Some(label(question).inside(&path.label));
                    let mut missed = path.clone();
                    missed.label = Some(leaves_when.inside(&path.label));
                    let left_before = frame.left();
                    self.eval(otherwise, &mut missed, frame);
                    stays_when = stays_when.filter(|_| frame.has_left_since(&left_before));
                    if stays_when.is_none() {
                        let question = question_of(&local.pat, &val, &init.expr);
                        let span = self.span(local, frame);
                        let is_so = self.fits(&local.pat, &val, question, &span, frame);
                        path.facts = super::value::both(std::mem::take(&mut path.facts), is_so);
                    }
                }
                let matched = self.bind(&local.pat, val, path, frame)?;
                path.facts = super::value::both(std::mem::take(&mut path.facts), matched);
                path.label = stays_when.or(path.label.take());
                Some(unit)
            }
            syn::Stmt::Expr(expr, semi) => {
                let val = self.eval(expr, path, frame)?;
                if semi.is_some() {
                    self.dropped(&val, path, frame, expr);
                    return Some(unit);
                }
                Some(val)
            }
            syn::Stmt::Macro(m) => {
                let val = self.macro_call(&m.mac, path, frame)?;
                Some(if m.semi_token.is_some() { unit } else { val })
            }
            syn::Stmt::Item(_) => Some(unit),
        }
    }

    fn dropped(&mut self, val: &Val, path: &mut Path, frame: &Frame, expr: &Expr) {
        if let Val::Success { when_ok, .. } = val {
            let span = self.span(expr, frame);
            let ignored = under(when_ok.clone(), "its error is ignored here", &span);
            for (fact, info) in ignored {
                if !fact.identifies().is_empty() {
                    add(&mut path.facts, fact, info);
                }
            }
        }
    }

    fn bind(&mut self, pat: &syn::Pat, val: Val, path: &mut Path, frame: &Frame) -> Option<Facts> {
        use syn::Pat;
        match pat {
            Pat::Ident(p) => {
                let name = p.ident.to_string();
                if name == "None" {
                    return match val {
                        Val::Success { certain: true, .. } => None,
                        _ => Some(Facts::new()),
                    };
                }
                if is_type_name(&name) {
                    return self.is_the_constant(val, name, pat, frame);
                }
                let val = match val {
                    Val::Opaque {
                        text,
                        mentions,
                        carries,
                        may_need_a_signature,
                        is_read_as_a_type,
                    } if text.chars().count() > 40
                        || text.contains(['(', ' '])
                        || text.replace(ANY_ELEMENT, "").contains("..") =>
                    {
                        Val::Opaque {
                            may_need_a_signature: may_need_a_signature
                                || !starts_with_undeclared_accounts(&text)
                                    && holds_an_undeclared_account(&text),
                            text: shorter_name(&text, &name),
                            mentions,
                            carries,
                            is_read_as_a_type,
                        }
                    }
                    other => other,
                };
                path.vars.insert(name, val);
                Some(Facts::new())
            }
            Pat::Type(p) => self.bind(&p.pat, val, path, frame),
            Pat::Reference(p) => self.bind(&p.pat, val, path, frame),
            Pat::Paren(p) => self.bind(&p.pat, val, path, frame),
            Pat::Tuple(p) => self.bind_each(&p.elems, val, path, frame),
            Pat::Slice(p) => self.bind_each(&p.elems, val, path, frame),
            Pat::Struct(p) => {
                let val = settled(val);
                let mut facts = Facts::new();
                for field in &p.fields {
                    let inner = self.field(&val, &member_name(&field.member), path, frame);
                    facts = super::value::both(facts, self.bind(&field.pat, inner, path, frame)?);
                }
                Some(facts)
            }
            Pat::TupleStruct(p) => {
                let name = p
                    .path
                    .segments
                    .last()
                    .map(|s| s.ident.to_string())
                    .unwrap_or_default();
                match (name.as_str(), val) {
                    ("Ok" | "Some", Val::Failure) => None,
                    ("Ok" | "Some", Val::Success { value, when_ok, .. }) => {
                        let inner = self.bind_each(&p.elems, *value, path, frame)?;
                        Some(super::value::both(when_ok, inner))
                    }
                    ("Err", Val::Success { certain: true, .. }) => None,
                    ("Ok" | "Some", val) => self.bind_each(&p.elems, val, path, frame),
                    (_, val) => {
                        let inner = self.blend(val.text(), &[&val]);
                        for elem in &p.elems {
                            self.bind(elem, inner.clone(), path, frame);
                        }
                        Some(Facts::new())
                    }
                }
            }
            Pat::Lit(p) => match (&p.lit, val) {
                (syn::Lit::Bool(b), Val::Bool(cond)) => {
                    if b.value {
                        cond.yes
                    } else {
                        cond.no
                    }
                }
                _ => Some(Facts::new()),
            },
            Pat::Path(p) => {
                let name = path_segments(&p.path).join("::");
                self.is_the_constant(val, name, pat, frame)
            }
            Pat::Or(p) => {
                let mut matched: Option<Facts> = None;
                for case in &p.cases {
                    if let Some(facts) = self.bind(case, val.clone(), path, frame) {
                        matched = Some(match matched {
                            Some(known) => super::value::either(known, facts),
                            None => facts,
                        });
                    }
                }
                matched
            }
            _ => Some(Facts::new()),
        }
    }

    fn fits(
        &self,
        pat: &syn::Pat,
        val: &Val,
        statement: String,
        span: &Span,
        frame: &Frame,
    ) -> Facts {
        let is_read_elsewhere = !matches!(val, Val::Opaque { .. } | Val::Data { .. })
            || key_type_of(val) == Some(true) && is_a_name(pat)
            || matches_everything(pat);
        let mentions = mentions(val);
        if is_read_elsewhere || mentions.is_empty() {
            return Facts::new();
        }
        let fact = Fact::Holds {
            text: clip(statement),
            mentions,
            carries: self.carries(val),
            may_need_a_signature: self.may_need_a_signature(&[val]),
        };
        Facts::from([(fact, self.info(span.clone(), frame))])
    }

    fn cases_let_through(
        &self,
        node: &syn::ExprMatch,
        val: &Val,
        goes_on: &[bool],
        frame: &Frame,
    ) -> Facts {
        let arms = || node.arms.iter().zip(goes_on);
        let through: Vec<&syn::Arm> = arms().filter(|(_, on)| **on).map(|(arm, _)| arm).collect();
        let as_facts = |arm: &syn::Arm, pattern: &str, is_so: bool| {
            let text = format!("{} is `{pattern}`", name_of_value(val, &node.expr));
            let text = if is_so {
                text
            } else {
                super::value::opposite(&text)
            };
            self.fits(&arm.pat, val, text, &self.span(&arm.pat, frame), frame)
        };
        match through.as_slice() {
            [first, ..] if !through.iter().any(|arm| matches_everything(&arm.pat)) => {
                let patterns: Vec<String> =
                    through.iter().map(|arm| tokens_text(&arm.pat)).collect();
                if through.len() == node.arms.len() {
                    Facts::new()
                } else {
                    as_facts(first, &patterns.join(" | "), true)
                }
            }
            _ => arms()
                .filter(|(arm, on)| !**on && arm.guard.is_none())
                .map(|(arm, _)| as_facts(arm, &tokens_text(&arm.pat), false))
                .fold(Facts::new(), super::value::both),
        }
    }

    fn is_the_constant(
        &self,
        val: Val,
        name: String,
        pat: &syn::Pat,
        frame: &Frame,
    ) -> Option<Facts> {
        if is_the_same_variant(&val.text(), &name) == Some(false) {
            return None;
        }
        if key_type_of(inner_value(&val)) != Some(true) {
            return Some(Facts::new());
        }
        let span = self.span(pat, frame);
        self.compare(val, Val::opaque(name), true, &span, frame).yes
    }

    fn bind_each(
        &mut self,
        pats: &Patterns,
        val: Val,
        path: &mut Path,
        frame: &Frame,
    ) -> Option<Facts> {
        let mut facts = Facts::new();
        if let Some(pairs) = side_by_side(pats, &val) {
            for (pat, inner) in pairs {
                facts = super::value::both(facts, self.bind(pat, inner.clone(), path, frame)?);
            }
            return Some(facts);
        }
        for (i, pat) in pats.iter().enumerate() {
            let inner = if pats.len() == 1 {
                val.clone()
            } else {
                self.blend(format!("{}.{i}", val.text()), &[&val])
            };
            facts = super::value::both(facts, self.bind(pat, inner, path, frame)?);
        }
        Some(facts)
    }

    fn unwrap_or_fail(
        &mut self,
        val: Val,
        path: &mut Path,
        frame: &mut Frame,
        returns_error: bool,
    ) -> Option<Val> {
        match val {
            Val::Success {
                value,
                when_ok,
                certain,
                ..
            } => {
                if !certain && returns_error {
                    frame.fails_with(&path.facts);
                }
                path.facts = super::value::both(std::mem::take(&mut path.facts), when_ok);
                Some(*value)
            }
            Val::Failure => {
                if returns_error {
                    frame.fails_with(&path.facts);
                }
                None
            }
            other => {
                if returns_error {
                    frame.fails_with(&path.facts);
                }
                Some(other)
            }
        }
    }

    fn side(&self, val: &Val) -> Side {
        match val {
            Val::Key(account) => Side::Key {
                account: account.clone(),
            },
            Val::Account { name, .. } => Side::Key {
                account: name.clone(),
            },
            Val::Owner(account) => Side::OwnerProgram {
                account: account.clone(),
            },
            Val::Data { account, path, .. } => Side::Field {
                account: account.clone(),
                path: path.clone(),
            },
            Val::Derived { text, accounts } => Side::Derived {
                text: text.clone(),
                accounts: accounts.clone(),
            },
            Val::Success { value, .. } => self.side(value),
            other => Side::Value { text: other.text() },
        }
    }

    fn key_side(&self, val: &Val) -> Side {
        self.side(val)
    }

    fn equality(&self, left: &Val, right: &Val, equal: bool) -> Fact {
        self.compared(left, right, equal, true)
    }

    fn compared(&self, left: &Val, right: &Val, equal: bool, known_keys: bool) -> Fact {
        let hidden = |v: &Val| match v {
            Val::Opaque { carries, .. } => !carries.is_empty(),
            Val::Items(_) | Val::Struct { .. } | Val::Bytes { .. } | Val::Bool(_) => true,
            _ => false,
        };
        let (left, right) = (inner_value(left), inner_value(right));
        let op = if equal { "==" } else { "!=" };
        if hidden(left) || hidden(right) {
            return Fact::Holds {
                text: clip(format!("{} {op} {}", left.text(), right.text())),
                mentions: mentions(left).union(&mentions(right)).cloned().collect(),
                carries: [left, right]
                    .into_iter()
                    .flat_map(|side| self.tied_if_equal(side))
                    .collect(),
                may_need_a_signature: self.may_need_a_signature(&[left, right]),
            };
        }
        let both_stored = matches!(left, Val::Data { .. }) && matches!(right, Val::Data { .. });
        let (a, b) = (key_type_of(left), key_type_of(right));
        let identity = known_keys
            || a == Some(true)
            || b == Some(true)
            || (both_stored && a != Some(false) && b != Some(false));
        let known: Names = mentions(left).union(&mentions(right)).cloned().collect();
        let compared = comparison(self.side(left), equal, self.side(right), identity);
        if identity || known.is_subset(&compared.mentions()) {
            return compared;
        }
        Fact::Holds {
            text: compared.text(),
            mentions: known,
            carries: Names::new(),
            may_need_a_signature: false,
        }
    }

    fn compare(&self, left: Val, right: Val, keys: bool, span: &Span, frame: &Frame) -> Cond {
        match (&left, &right) {
            (Val::Bool(a), Val::Bool(b)) => {
                for (constant, other) in [(a, b), (b, a)] {
                    match (&constant.yes, &constant.no) {
                        (Some(_), None) => return other.clone(),
                        (None, Some(_)) => return other.clone().negated(),
                        _ => {}
                    }
                }
            }
            _ if left == right && left.is_simple() => {
                return Cond::unknown(format!("{} == {}", left.text(), right.text()));
            }
            _ => {}
        }
        let info = self.info(span.clone(), frame);
        let yes = self.compared(&left, &right, true, keys);
        let no = self.compared(&left, &right, false, keys);
        let text = yes.text();
        let mut both_sides = mentions(&left);
        both_sides.extend(mentions(&right));
        let behind_a_name: Names = both_sides.difference(&yes.mentions()).cloned().collect();
        let mut holds = Facts::from([(yes, info.clone())]);
        if !behind_a_name.is_empty() {
            let fact = Fact::Holds {
                text: text.clone(),
                mentions: behind_a_name.clone(),
                carries: behind_a_name,
                may_need_a_signature: self.may_need_a_signature(&[&left, &right]),
            };
            holds.insert(fact, info.clone());
        }
        Cond {
            text,
            yes: Some(holds),
            no: Some(Facts::from([(no, info)])),
        }
    }

    fn opaque_cond(&self, val: &Val, span: &Span) -> Cond {
        let text = val.text();
        let holds = |text: String| Fact::Holds {
            text,
            mentions: mentions(val),
            carries: self.carries(val),
            may_need_a_signature: self.may_need_a_signature(&[val]),
        };
        let info = Info {
            kind: None,
            span: span.clone(),
            at: EnforcedAt::Handler,
            declared_on: None,
            enforcement: Enforcement::Always,
            also_at: BTreeSet::new(),
        };
        Cond {
            yes: Some(Facts::from([(holds(text.clone()), info.clone())])),
            no: Some(Facts::from([(holds(super::value::opposite(&text)), info)])),
            text,
        }
    }

    fn truth(&self, val: Val, span: &Span, frame: &Frame) -> Cond {
        match val {
            Val::Bool(cond) => cond,
            Val::Success { value, .. } => self.truth(*value, span, frame),
            other => {
                let mut cond = self.opaque_cond(&other, span);
                let at = self.info(span.clone(), frame);
                for facts in [&mut cond.yes, &mut cond.no].into_iter().flatten() {
                    for info in facts.values_mut() {
                        *info = at.clone();
                    }
                }
                cond
            }
        }
    }

    fn with_facts(&self, path: &Path, facts: Option<Facts>, label: Label) -> Option<Path> {
        let facts = facts?;
        let mut out = path.clone();
        out.facts = super::value::both(out.facts, facts);
        out.label = Some(label.inside(&path.label));
        Some(out)
    }

    fn test(
        &mut self,
        cond: &Expr,
        path: &mut Path,
        frame: &mut Frame,
    ) -> Option<(Option<Path>, Option<Path>)> {
        let span = self.span(cond, frame);
        match cond {
            Expr::Let(e) => {
                let val = self.eval(&e.expr, path, frame)?;
                let text = question_of(&e.pat, &val, &e.expr);
                let certain = matches!(
                    (&val, &*e.pat),
                    (Val::Success { certain: true, .. }, syn::Pat::TupleStruct(_))
                );
                let holds_otherwise = match &val {
                    Val::Success { when_ok, .. } if is_any_error(&e.pat) => when_ok.clone(),
                    val => when_not_matched(&e.pat, val, &self.info(span.clone(), frame)),
                };
                let mut inside = path.clone();
                let is_so = self.fits(&e.pat, &val, text.clone(), &span, frame);
                let is_not = self.fits(&e.pat, &val, super::value::opposite(&text), &span, frame);
                let holds_otherwise = super::value::both(holds_otherwise, is_not);
                let matched = self
                    .bind(&e.pat, val, &mut inside, frame)
                    .map(|facts| super::value::both(facts, is_so));
                let yes = self.with_facts(
                    &inside,
                    matched,
                    Label {
                        text: text.clone(),
                        span: span.clone(),
                    },
                );
                let no = self.with_facts(
                    path,
                    (!certain).then_some(holds_otherwise),
                    Label {
                        text: super::value::opposite(&text),
                        span,
                    },
                );
                return Some((yes, no));
            }
            Expr::Binary(e) if matches!(e.op, syn::BinOp::And(_)) && has_let(cond) => {
                let (yes, _) = self.test(&e.left, path, frame)?;
                let yes = match yes {
                    Some(mut yes) => {
                        let known = yes.facts.clone();
                        let both = self.test(&e.right, &mut yes, frame).and_then(|(y, _)| y);
                        let learned: Facts = yes
                            .facts
                            .into_iter()
                            .filter(|(fact, info)| is_learned_since(&known, fact, info))
                            .collect();
                        for (fact, info) in under(learned, &tokens_text(&e.left), &span) {
                            add(&mut path.facts, fact, info);
                        }
                        both
                    }
                    None => None,
                };
                let mut no = path.clone();
                no.label = Some(
                    Label {
                        text: format!("!({})", tokens_text(cond)),
                        span,
                    }
                    .inside(&path.label),
                );
                return Some((yes, Some(no)));
            }
            _ => {}
        }
        let val = self.eval(cond, path, frame)?;
        let cond = self.truth(val, &span, frame);
        let label = |text: String| Label {
            text,
            span: span.clone(),
        };
        let yes = self.with_facts(path, cond.yes, label(cond.text.clone()));
        let no = self.with_facts(path, cond.no, label(super::value::opposite(&cond.text)));
        Some((yes, no))
    }

    fn choose(
        &mut self,
        branches: Branches,
        ways: Vec<(Path, Val)>,
        path: &mut Path,
        frame: &mut Frame,
    ) -> Option<Val> {
        let Branches {
            before,
            assumed,
            asked,
            alive,
            left_before,
        } = branches;
        if alive == 1 {
            for (_, label) in frame.left_since(&left_before) {
                *label = label
                    .take()
                    .and_then(|label| label.without(&asked, &path.label));
            }
        }
        let survivors = ways.len();
        let selections: Vec<Fact> = if alive > 1 && !frame.answers {
            assumed
                .into_iter()
                .flatten()
                .map(|(fact, _)| fact)
                .filter(|fact| !always_holds(fact, &before))
                .collect()
        } else {
            Vec::new()
        };
        let dropped: BTreeSet<&Fact> = selections
            .iter()
            .filter(|fact| !self.is_worth_showing_as_a_branch(fact))
            .collect();
        for (facts, _) in frame.left_since(&left_before) {
            facts.retain(|fact, _| !dropped.contains(fact));
        }
        let needed_when: Vec<String> = selections
            .iter()
            .map(|fact| {
                let every_branch_goes_on = survivors == alive;
                Some(fact)
                    .filter(|fact| every_branch_goes_on && fact.says_what_an_account_is())
                    .and_then(|fact| {
                        let in_a_loop = frame.loops.iter().any(|one| !one.is_a_block);
                        needed_unless_another_branch_passes(fact, &ways, &selections, in_a_loop)
                    })
                    .unwrap_or_else(|| SELECTS_A_BRANCH.to_string())
            })
            .collect();
        let another_way_left = frame.has_left_since(&left_before);
        let stays_when = Label::of_any(ways.iter().map(|(way, _)| way.label.as_ref()), &path.label);
        let val = self.join(ways, path)?;
        if another_way_left {
            path.label = stays_when;
        }
        path.facts
            .retain(|fact, _| !dropped.contains(fact) || before.contains_key(fact));
        for (fact, needed_when) in selections.iter().zip(needed_when) {
            if let Some(known) = before.get(fact) {
                path.facts.insert(fact.clone(), known.clone());
                continue;
            }
            if let Some(info) = path.facts.get_mut(fact)
                && let Enforcement::Sometimes { condition, .. } = &mut info.enforcement
            {
                *condition = needed_when;
            }
        }
        Some(val)
    }

    fn if_expr(&mut self, node: &syn::ExprIf, path: &mut Path, frame: &mut Frame) -> Option<Val> {
        let (yes, no) = self.test(&node.cond, path, frame)?;
        let before = path.facts.clone();
        let new_facts = |way: &Option<Path>| -> Facts {
            way.iter()
                .flat_map(|w| w.facts.iter())
                .filter(|(fact, info)| is_learned_since(&before, fact, info))
                .map(|(fact, info)| (fact.clone(), info.clone()))
                .collect()
        };
        let assumed = vec![new_facts(&yes), new_facts(&no)];
        let asked = [&yes, &no]
            .into_iter()
            .filter_map(|way| Some(way.as_ref()?.label.as_ref()?.text.clone()))
            .collect();
        let left_before = frame.left();
        let mut alive = 0;
        let mut ways = Vec::new();
        if let Some(mut yes) = yes {
            if let Some(val) = self.block(&node.then_branch, &mut yes, frame) {
                ways.push((yes, val));
            }
            alive += usize::from(!ways.is_empty() || frame.has_left_since(&left_before));
        }
        let (ways_then, left_then) = (ways.len(), frame.left());
        if let Some(mut no) = no {
            match &node.else_branch {
                Some((_, otherwise)) => {
                    if let Some(val) = self.eval(otherwise, &mut no, frame) {
                        ways.push((no, val));
                    }
                }
                None => ways.push((no, Val::Items(Vec::new()))),
            }
        }
        alive += usize::from(ways.len() > ways_then || frame.has_left_since(&left_then));
        let branches = Branches {
            before,
            assumed,
            asked,
            alive,
            left_before,
        };
        self.choose(branches, ways, path, frame)
    }

    fn match_expr(
        &mut self,
        node: &syn::ExprMatch,
        path: &mut Path,
        frame: &mut Frame,
    ) -> Option<Val> {
        let val = self.eval(&node.expr, path, frame)?;
        let before = path.facts.clone();
        let subject = name_of_value(&val, &node.expr);
        let left_before = frame.left();
        let mut alive = 0;
        let mut assumed = Vec::new();
        let mut ways = Vec::new();
        let mut earlier: Vec<String> = Vec::new();
        let mut no_earlier_matched = Facts::new();
        let mut is_settled = false;
        let mut arms_that_go_on = vec![false; node.arms.len()];
        for (arm, arm_goes_on) in node.arms.iter().zip(&mut arms_that_go_on) {
            if is_settled {
                break;
            }
            is_settled = arm.guard.is_none()
                && is_the_same_variant(&subject, &path_text(&arm.pat)) == Some(true);
            let mut inside = path.clone();
            let (matched, mut text) = match (&val, bool_pattern(&arm.pat)) {
                (Val::Bool(cond), Some(expected)) => {
                    let answer = if expected {
                        cond.clone()
                    } else {
                        cond.clone().negated()
                    };
                    let Some(facts) = answer.yes else { continue };
                    (facts, answer.text)
                }
                _ => {
                    let Some(matched) = self.bind(&arm.pat, val.clone(), &mut inside, frame) else {
                        continue;
                    };
                    let named = matched.keys().next().filter(|_| is_a_name(&arm.pat));
                    let text = match named {
                        Some(fact) => fact.text(),
                        None if matches_everything(&arm.pat) && !earlier.is_empty() => {
                            none_of(&earlier, &subject)
                        }
                        None => question_of(&arm.pat, &val, &node.expr),
                    };
                    (matched, text)
                }
            };
            let span = self.span(&arm.pat, frame);
            let mut own = matched;
            let info = self.info(span.clone(), frame);
            let mut refused = when_not_matched(&arm.pat, &val, &info);
            if let Some((_, guard)) = &arm.guard {
                let Some(answer) = self.eval(guard, &mut inside, frame) else {
                    continue;
                };
                let cond = self.truth(answer, &span, frame);
                text = clip(super::value::all_of(&[text, cond.text.clone()]));
                let Some(facts) = cond.yes else { continue };
                own = super::value::both(own, facts);
                let guard_failed = cond.no.unwrap_or_default();
                refused = if matches_everything(&arm.pat) {
                    guard_failed
                } else {
                    super::value::either(refused, guard_failed)
                };
            }
            let nothing_is_known_of_the_rest = refused.is_empty();
            let facts = super::value::both(own.clone(), no_earlier_matched.clone());
            no_earlier_matched = super::value::both(no_earlier_matched, refused);
            earlier.push(text.clone());
            assumed.push(facts.clone());
            let case = Label {
                text: text.clone(),
                span: span.clone(),
            };
            let Some(mut inside) = self.with_facts(&inside, Some(facts), Label { text, span })
            else {
                continue;
            };
            let left_here = frame.left();
            let ended = self.eval(&arm.body, &mut inside, frame);
            let goes_on = ended.is_some() || frame.has_left_since(&left_here);
            alive += usize::from(goes_on);
            *arm_goes_on = goes_on;
            if !goes_on && nothing_is_known_of_the_rest {
                self.note_refused(&own, &case);
            }
            if let Some(val) = ended {
                for name in inside.vars.keys().cloned().collect::<Vec<_>>() {
                    if !path.vars.contains_key(&name) {
                        inside.vars.remove(&name);
                    }
                }
                ways.push((inside, val));
            }
        }
        let branches = Branches {
            before,
            assumed,
            asked: earlier,
            alive,
            left_before: left_before.clone(),
        };
        let chosen = self.choose(branches, ways, path, frame);
        let required = self.cases_let_through(node, &val, &arms_that_go_on, frame);
        let ways_left = frame.left_since(&left_before).map(|(facts, _)| facts);
        for facts in ways_left.chain([&mut path.facts]) {
            *facts = super::value::both(std::mem::take(facts), required.clone());
        }
        chosen
    }

    fn note_refused(&mut self, facts: &Facts, case: &Label) {
        let refused = || facts.keys().filter(|fact| fact.is_a_difference());
        self.note(
            format!(
                "a `match` refuses the case `{}`; what that requires is not followed",
                case.text
            ),
            case.span.clone(),
            refused()
                .flat_map(Fact::identities_it_could_settle)
                .collect(),
            refused().any(Fact::says_who_did_not_sign),
        );
    }

    fn repeat(
        &mut self,
        rounds: Rounds,
        path: &mut Path,
        frame: &mut Frame,
        enter: impl FnOnce(&mut Self, &mut Path, &mut Frame) -> Option<Asked>,
    ) -> Option<Val> {
        let mut assigned = Names::new();
        AssignedIn::of(rounds.body, &mut assigned);
        let mut flags: BTreeMap<String, Flag> = BTreeMap::new();
        for name in &assigned {
            if let Some(val) = path.vars.get(name).cloned() {
                let starts_as = as_constant(&val).filter(|_| only_assigned(name, rounds.body));
                flags.extend(starts_as.map(|starts_as| (name.clone(), Flag::new(starts_as))));
                let val = self.blend(name.clone(), &[&val]);
                path.vars.insert(name.clone(), val);
            }
        }
        let outer = path.label.take();
        let before = path.clone();
        let known_before = before.facts.clone();
        let is_new = |fact: &Fact, info: &Info| is_learned_since(&known_before, fact, info);
        let left_before = frame.left();
        frame.loops.push(LoopEnds {
            name: rounds.name,
            flags,
            ..LoopEnds::default()
        });
        let mut inside = path.clone();
        let mut asked_to_go_on: Vec<Fact> = Vec::new();
        let mut ended = Vec::new();
        let mut when_done = Facts::new();
        if let Some(asked) = enter(self, &mut inside, frame) {
            when_done = asked.known_when_done;
            inside.label = None;
            let already = asked
                .known_before_the_answer
                .as_ref()
                .unwrap_or(&known_before);
            let asked = inside
                .facts
                .iter()
                .filter(|(fact, info)| is_learned_since(already, fact, info));
            asked_to_go_on.extend(asked.map(|(fact, _)| fact.clone()));
            if self.block(rounds.body, &mut inside, frame).is_some() {
                ended.push(inside);
            }
        }
        let LoopEnds {
            stopped,
            went_on,
            flags,
            ..
        } = frame.loops.pop().unwrap_or_default();
        path.label.clone_from(&outer);
        let mut left_when = Some(BTreeSet::new());
        for (_, label) in frame.left_since(&left_before) {
            let in_a_round = label.take().map(|label| label.text);
            let text = match in_a_round {
                Some(text) => Some(format!("any({text})")),
                None => (!rounds.endless).then(|| A_ROUND_IS_MADE.to_string()),
            };
            left_when = left_when.zip(text.clone()).map(|(mut all, text)| {
                all.insert(text);
                all
            });
            *label = text
                .map(|text| {
                    let span = rounds.span.clone();
                    Label { text, span }.inside(&outer)
                })
                .or_else(|| outer.clone());
        }
        let stays_when = match left_when {
            Some(left_when) if !left_when.is_empty() => {
                let text = super::value::opposite(&super::value::any_of(&left_when));
                let span = rounds.span.clone();
                Some(Label { text, span }.inside(&outer))
            }
            _ => outer.clone(),
        };
        ended.extend(went_on);
        let checked_in = |ways: Vec<(Facts, Option<Label>)>| -> Facts {
            let mut facts = merge(ways);
            facts.retain(|fact, info| is_new(fact, info));
            for fact in &asked_to_go_on {
                if !self.is_worth_showing_as_a_branch(fact) {
                    facts.remove(fact);
                } else if let Some(info) = facts.get_mut(fact) {
                    info.enforcement = Enforcement::Sometimes {
                        condition: SELECTS_A_BRANCH.to_string(),
                        span: rounds.span.clone(),
                    };
                }
            }
            under(facts, IN_A_LOOP, &rounds.span)
        };
        let ends = |way: &Path| (way.facts.clone(), way.label.clone());
        if rounds.endless {
            let on_other_turns = checked_in(ended.iter().map(ends).collect());
            let result = self.join(stopped, path)?;
            for (fact, info) in on_other_turns {
                path.facts.entry(fact).or_insert(info);
            }
            path.label = stays_when;
            return Some(result);
        }
        when_done.retain(|fact, info| {
            is_new(fact, info)
                && (!fact.identifies().is_empty() || fact.required_signer().is_some())
        });
        if !stopped.is_empty() || ended.iter().any(|way| way.version != before.version) {
            when_done.clear();
        }
        ended.extend(stopped.into_iter().map(|(way, _)| way));
        let checked = checked_in(ended.iter().map(ends).collect());
        let facts = super::value::both(known_before.clone(), checked);
        let facts = super::value::both(facts, when_done);
        ended.push(before);
        let ways = ended
            .into_iter()
            .map(|mut way| {
                way.facts = facts.clone();
                way.label = None;
                (way, Val::Items(Vec::new()))
            })
            .collect();
        let result = self.join(ways, path);
        for (name, mut flag) in flags {
            flag.when_flipped.retain(|fact, info| is_new(fact, info));
            if let Some(val) = path.vars.get(&name).cloned()
                && !flag.when_flipped.is_empty()
            {
                let mut cond = self.truth(val, &rounds.span, frame);
                let flipped = if flag.starts_as {
                    &mut cond.no
                } else {
                    &mut cond.yes
                };
                *flipped = Some(flag.when_flipped);
                path.vars.insert(name, Val::Bool(cond));
            }
        }
        path.label = stays_when;
        result
    }

    fn for_loop(
        &mut self,
        node: &syn::ExprForLoop,
        path: &mut Path,
        frame: &mut Frame,
    ) -> Option<Val> {
        let over = self.eval(&node.expr, path, frame)?;
        let span = self.span(node, frame);
        if let Val::Items(items) = &over
            && items.len() <= MAX_UNROLLED
            && !leaves_early(&node.body)
        {
            for item in items.clone() {
                let facts = self.bind(&node.pat, item, path, frame)?;
                path.facts = super::value::both(std::mem::take(&mut path.facts), facts);
                self.block(&node.body, path, frame)?;
            }
            return Some(Val::Items(Vec::new()));
        }
        let item = match self.element(&over) {
            Val::Data {
                account,
                path: at,
                ty,
            } => self.data(&account, at, ty, path),
            other => other,
        };
        let rounds = Rounds {
            span,
            name: name_of(node.label.as_ref()),
            endless: false,
            body: &node.body,
        };
        self.repeat(rounds, path, frame, |me, inside, frame| {
            me.bind(&node.pat, item, inside, frame)
                .map(|_| Asked::default())
        })
    }

    fn element(&self, over: &Val) -> Val {
        match over {
            Val::Data { account, path, ty } => Val::Data {
                account: account.clone(),
                path: format!("{path}[..]"),
                ty: ty.as_deref().map(element_type),
            },
            Val::Items(items) => self.join_vals("an element", items.clone()),
            Val::Success { value, .. } => (**value).clone(),
            _ if let Some(item) = calls::iterated(over) => item.clone(),
            other => self.blend(format!("{}[..]", other.text()), &[other]),
        }
    }

    fn eval(&mut self, expr: &Expr, path: &mut Path, frame: &mut Frame) -> Option<Val> {
        self.steps += 1;
        if self.steps == MAX_STEPS {
            let span = self.span(expr, frame);
            self.note_all(
                "the instruction is too large; the rest was not examined",
                &span,
            );
        }
        if self.steps >= MAX_STEPS {
            return Some(Val::opaque("a value that was not examined"));
        }
        match expr {
            Expr::Paren(e) => self.eval(&e.expr, path, frame),
            Expr::Group(e) => self.eval(&e.expr, path, frame),
            Expr::Reference(e) => self.eval(&e.expr, path, frame),
            Expr::Unary(e) => {
                let val = self.eval(&e.expr, path, frame)?;
                match e.op {
                    syn::UnOp::Deref(_) => Some(val),
                    syn::UnOp::Not(_) => {
                        let span = self.span(expr, frame);
                        Some(Val::Bool(self.truth(val, &span, frame).negated()))
                    }
                    _ => Some(self.blend(format!("-{}", val.text()), &[&val])),
                }
            }
            Expr::Lit(e) => Some(match &e.lit {
                syn::Lit::Bool(b) => Val::Bool(Cond::constant(b.value)),
                _ => Val::opaque(tokens_text(e)),
            }),
            Expr::Path(e) => Some(self.named(&e.path, path, frame)),
            Expr::Field(e) => {
                let base = self.eval(&e.base, path, frame)?;
                let val = self.field(&base, &member_name(&e.member), path, frame);
                if member_name(&e.member) == "is_signer" {
                    let span = self.span(e, frame);
                    return Some(self.stamped(val, &span, frame));
                }
                Some(val)
            }
            Expr::Index(e) => {
                let base = self.eval(&e.expr, path, frame)?;
                let at = self.eval(&e.index, path, frame)?;
                Some(self.indexed(base, &at, peel(&e.index), path))
            }
            Expr::Array(e) => self.items(&e.elems, path, frame),
            Expr::Tuple(e) => self.items(&e.elems, path, frame),
            Expr::Cast(e) => {
                let val = self.eval(&e.expr, path, frame)?;
                Some(self.blend(val.text(), &[&val]))
            }
            Expr::Binary(e) => self.binary(e, path, frame),
            Expr::Assign(e) => {
                let val = self.eval(&e.right, path, frame)?;
                self.assign(&e.left, val, path, frame)?;
                Some(Val::Items(Vec::new()))
            }
            Expr::If(e) => self.if_expr(e, path, frame),
            Expr::Match(e) => self.match_expr(e, path, frame),
            Expr::Block(e) => {
                frame.loops.push(LoopEnds {
                    name: name_of(e.label.as_ref()),
                    is_a_block: true,
                    ..LoopEnds::default()
                });
                let mut inside = path.clone();
                let last = self.block(&e.block, &mut inside, frame);
                let mut ways = frame.loops.pop().unwrap_or_default().stopped;
                ways.extend(last.map(|val| (inside, val)));
                if ways.len() == 1 {
                    let (only, val) = ways.remove(0);
                    *path = only;
                    return Some(val);
                }
                self.join(ways, path)
            }
            Expr::Unsafe(e) => self.block(&e.block, path, frame),
            Expr::Return(e) => {
                let val = match &e.expr {
                    Some(value) => self.eval(value, path, frame)?,
                    None => Val::Items(Vec::new()),
                };
                self.leave(val, path, frame);
                None
            }
            Expr::Try(e) => {
                let val = self.eval(&e.expr, path, frame)?;
                self.unwrap_or_fail(val, path, frame, true)
            }
            Expr::Macro(e) => self.macro_call(&e.mac, path, frame),
            Expr::Closure(e) => {
                self.closures.push((e.clone(), path.vars.clone()));
                let closure = Val::Closure(self.closures.len() - 1);
                let mut assigned = Names::new();
                syn::visit::Visit::visit_expr(&mut AssignedIn(&mut assigned), &e.body);
                for name in assigned {
                    if let Some(val) = path.vars.get(&name) {
                        let val = self.blend(name.clone(), &[val, &closure]);
                        frame.assigned(&name, &val, &path.facts);
                        path.vars.insert(name, val);
                    }
                }
                Some(closure)
            }
            Expr::Struct(e) => {
                let name = e.path.segments.last().map(|s| s.ident.to_string());
                let mut fields = BTreeMap::new();
                for field in &e.fields {
                    let val = self.eval(&field.expr, path, frame)?;
                    fields.insert(member_name(&field.member), val);
                }
                if let Some(rest) = &e.rest {
                    self.eval(rest, path, frame)?;
                }
                Some(Val::Struct {
                    name: name.unwrap_or_default(),
                    fields,
                })
            }
            Expr::Call(e) => self.call(e, path, frame),
            Expr::MethodCall(e) => self.method_call(e, path, frame),
            Expr::ForLoop(e) => self.for_loop(e, path, frame),
            Expr::While(e) => {
                let rounds = Rounds {
                    span: self.span(e, frame),
                    name: name_of(e.label.as_ref()),
                    endless: false,
                    body: &e.body,
                };
                self.repeat(rounds, path, frame, |me, inside, frame| {
                    let (yes, no) = me.test(&e.cond, inside, frame)?;
                    let known_before_the_answer = Some(std::mem::take(&mut inside.facts));
                    *inside = yes?;
                    Some(Asked {
                        known_before_the_answer,
                        known_when_done: no.map(|no| no.facts).unwrap_or_default(),
                    })
                })
            }
            Expr::Loop(e) => {
                let rounds = Rounds {
                    span: self.span(e, frame),
                    name: name_of(e.label.as_ref()),
                    endless: true,
                    body: &e.body,
                };
                self.repeat(rounds, path, frame, |_, _, _| Some(Asked::default()))
            }
            Expr::Break(e) => {
                let val = match &e.expr {
                    Some(value) => self.eval(value, path, frame)?,
                    None => Val::Items(Vec::new()),
                };
                if let Some(ends) = frame.target(e.label.as_ref()) {
                    ends.stopped.push((path.clone(), val));
                }
                None
            }
            Expr::Continue(e) => {
                if let Some(ends) = frame.target(e.label.as_ref()) {
                    ends.went_on.push(path.clone());
                }
                None
            }
            Expr::Let(_) => {
                let (yes, no) = self.test(expr, path, frame)?;
                let facts = |way: Option<Path>| way.map(|_| Facts::new());
                Some(Val::Bool(Cond {
                    yes: facts(yes),
                    no: facts(no),
                    text: tokens_text(expr),
                }))
            }
            Expr::Range(e) => {
                for end in [&e.start, &e.end].into_iter().flatten() {
                    self.eval(end, path, frame)?;
                }
                let end = |end: &Option<Box<Expr>>| {
                    end.as_ref().map_or(String::new(), |e| tokens_text(&**e))
                };
                let dots = match e.limits {
                    syn::RangeLimits::HalfOpen(_) => "..",
                    syn::RangeLimits::Closed(_) => "..=",
                };
                let text = format!("{}{dots}{}", end(&e.start), end(&e.end));
                Some(Val::opaque(text))
            }
            Expr::Repeat(e) => {
                let val = self.eval(&e.expr, path, frame)?;
                Some(self.blend(tokens_text(expr), &[&val]))
            }
            Expr::Await(e) => self.eval(&e.base, path, frame),
            other => {
                let val = self.scanned(other, path);
                let span = self.span(other, frame);
                self.note_values(
                    format!("`{}` was not examined", tokens_text(other)),
                    span,
                    std::slice::from_ref(&val),
                );
                Some(val)
            }
        }
    }

    fn scanned(&self, node: &Expr, path: &Path) -> Val {
        let mut seen = Names::new();
        IdentUse::of(node, &mut seen);
        let vals: Vec<&Val> = path
            .vars
            .iter()
            .filter(|(name, _)| seen.contains(*name))
            .map(|(_, val)| val)
            .collect();
        self.blend(tokens_text(node), &vals)
    }

    fn items(
        &mut self,
        elems: &syn::punctuated::Punctuated<Expr, syn::Token![,]>,
        path: &mut Path,
        frame: &mut Frame,
    ) -> Option<Val> {
        let mut out = Vec::new();
        for elem in elems {
            out.push(self.eval(elem, path, frame)?);
        }
        Some(Val::Items(out))
    }

    fn named(&self, name: &syn::Path, path: &Path, frame: &Frame) -> Val {
        if let Some(ident) = name.get_ident() {
            let ident = ident.to_string();
            if let Some(val) = path.vars.get(&ident) {
                return val.clone();
            }
            if ident == "None" {
                return Val::Failure;
            }
            return Val::opaque(ident);
        }
        if name.segments.last().is_some_and(|s| s.ident == "None") {
            return Val::Failure;
        }
        let mut segments = path_segments(name);
        if segments[0] == "Self"
            && let Some(ty) = &frame.impl_ty
        {
            segments[0] = ty.clone();
        }
        Val::opaque(segments.join("::"))
    }

    fn data(&self, account: &str, at: String, ty: Option<String>, path: &Path) -> Val {
        let written = path.store.get(&(account.to_string(), at.clone()));
        let maybe_the_same = path
            .store
            .iter()
            .filter(|((a, p), _)| a == account && may_be_the_same_element(p, &at))
            .map(|(_, val)| val.clone());
        let unwritten = || Val::Data {
            account: account.to_string(),
            path: at.clone(),
            ty: ty.clone(),
        };
        let mut vals = vec![written.cloned().unwrap_or_else(unwritten)];
        vals.extend(maybe_the_same);
        self.join_vals(&name_of_place(account, &at), vals)
    }

    fn is_worth_showing_as_a_branch(&self, fact: &Fact) -> bool {
        let has_no_type = |account: &String| {
            self.accounts
                .get(account)
                .is_some_and(|param| param.kind.says_nothing_about_the_account())
        };
        !fact.identifies().is_empty()
            || fact.required_signer().is_some()
            || !fact.is_a_difference()
                && (!fact.compares_the_key_of().is_empty()
                    || fact.mentions().iter().any(has_no_type))
    }

    fn state_type(&self, account: &str) -> Option<String> {
        let kind = &self.accounts.get(account)?.kind;
        match kind {
            AccountKind::Typed { ty }
            | AccountKind::Loader { ty }
            | AccountKind::InterfaceAccount { ty }
            | AccountKind::TokenAccount { ty, .. }
            | AccountKind::Sysvar { ty } => Some(ty.clone()),
            _ => None,
        }
    }

    fn field_type(&self, ty: Option<&str>, field: &str, file: &str) -> Option<String> {
        let ty = resolve_ty_string(ty?);
        if let Some(known) = known_field_type(&ty, field) {
            return Some(known.to_string());
        }
        let structs = self.resolver.model.structs.get(&ty)?;
        let prefix = crate_prefix(file);
        let found = structs
            .iter()
            .find(|s| crate_prefix(&s.0) == prefix)
            .or_else(|| structs.first())?;
        found.1.get(field).cloned()
    }

    fn field(&self, base: &Val, member: &str, path: &Path, frame: &Frame) -> Val {
        match base {
            Val::Context => match member {
                "accounts" => Val::Accounts {
                    prefix: String::new(),
                    ty: self.nested.get("").cloned().unwrap_or_default(),
                },
                other => Val::opaque(other),
            },
            Val::Accounts { prefix, ty } => {
                let full = format!("{prefix}{member}");
                if self.accounts.contains_key(&full) {
                    return Val::Account {
                        name: full,
                        raw: false,
                    };
                }
                if let Some(inner) = self.nested.get(&format!("{full}.")) {
                    return Val::Accounts {
                        prefix: format!("{full}."),
                        ty: inner.clone(),
                    };
                }
                if let Some(target) = self.deref_target(ty, frame) {
                    let inner = Val::Accounts {
                        prefix: format!("{prefix}{target}."),
                        ty: self
                            .nested
                            .get(&format!("{prefix}{target}."))
                            .cloned()
                            .unwrap_or_default(),
                    };
                    if inner != *base && self.nested.contains_key(&format!("{prefix}{target}.")) {
                        return self.field(&inner, member, path, frame);
                    }
                }
                Val::opaque(full)
            }
            Val::Account { name, raw } => {
                let raw = *raw
                    || self.accounts.get(name).is_none_or(|param| {
                        is_raw_kind(&param.kind)
                            && !(member == "owner" && is_an_unknown_wrapper(&param.kind))
                    });
                match member {
                    "key" => return Val::Key(name.clone()),
                    "is_signer" if raw => return self.signer_value(name, frame),
                    "owner" if raw => return Val::Owner(name.clone()),
                    "data" if raw => return bytes_of(name),
                    "lamports" | "is_writable" | "executable" | "rent_epoch" if raw => {
                        return Val::Opaque {
                            text: format!("{name}.{member}"),
                            mentions: Names::from([name.clone()]),
                            carries: Names::new(),
                            may_need_a_signature: false,
                            is_read_as_a_type: false,
                        };
                    }
                    _ => {}
                }
                if let Some(stored) = path.store.get(&(name.clone(), String::new())) {
                    return self.field(&stored.clone(), member, path, frame);
                }
                let state = self.state_type(name);
                let ty = self.field_type(state.as_deref(), member, &frame.file);
                self.data(name, member.to_string(), ty, path)
            }
            Val::Data {
                account,
                path: at,
                ty,
            } => {
                let ty = self.field_type(ty.as_deref(), member, &frame.file);
                let full = if at.is_empty() {
                    member.to_string()
                } else {
                    format!("{at}.{member}")
                };
                self.data(account, full, ty, path)
            }
            Val::Struct { fields, name } => fields
                .get(member)
                .cloned()
                .unwrap_or_else(|| Val::opaque(format!("{name}.{member}"))),
            Val::Items(items) => member
                .parse::<usize>()
                .ok()
                .and_then(|i| items.get(i).cloned())
                .unwrap_or_else(|| Val::opaque(format!("{}.{member}", base.text()))),
            Val::Success { value, .. } => self.field(value, member, path, frame),
            Val::Opaque {
                text,
                is_read_as_a_type: false,
                ..
            } if member == "owner" && is_an_undeclared_account(text) => {
                self.blend(super::value::owning_program(text), &[base])
            }
            Val::Opaque { .. } if member == "is_signer" => {
                let info = self.info(Span::new(frame.file.clone(), 1, 1), frame);
                let fact = Fact::Signer(base.text());
                Val::Bool(Cond {
                    text: fact.text(),
                    yes: Some(Facts::from([(fact, info)])),
                    no: Some(Facts::new()),
                })
            }
            other => self.blend(format!("{}.{member}", other.text()), &[other]),
        }
    }

    fn signer_value(&self, account: &str, frame: &Frame) -> Val {
        let fact = Fact::Signer(account.to_string());
        let info = self.info(Span::new(frame.file.clone(), 0, 0), frame);
        let text = fact.text();
        Val::Bool(Cond {
            no: Some(Facts::from([(
                Fact::Holds {
                    text: format!("!{text}"),
                    mentions: Names::from([account.to_string()]),
                    carries: Names::new(),
                    may_need_a_signature: false,
                },
                info.clone(),
            )])),
            yes: Some(Facts::from([(fact, info)])),
            text,
        })
    }

    fn deref_target(&self, ty: &str, frame: &Frame) -> Option<String> {
        let def = self.resolver.method(ty, "deref", &frame.file)?;
        let [syn::Stmt::Expr(tail, None)] = def.block.stmts.as_slice() else {
            return None;
        };
        match peel_reference(tail) {
            Expr::Field(f) if matches!(&*f.base, Expr::Path(p) if p.path.is_ident("self")) => {
                Some(member_name(&f.member))
            }
            _ => None,
        }
    }

    fn with_annotated_type(&self, val: Val, ty: Option<String>) -> Val {
        if let Some(ref ty) = ty
            && !preserves_key_type(ty)
            && key_type_of(inner_value(&val)) == Some(true)
        {
            return self.blend(format!("{} as {ty}", val.text()), &[&val]);
        }
        with_type(val, ty)
    }

    fn indexed(&self, base: Val, at: &Val, index: &Expr, path: &Path) -> Val {
        if let Expr::Range(range) = index {
            return match base {
                Val::Bytes { .. } => part_of_bytes(&base, &format!("[{}]", at.text())),
                Val::Items(_) => self.blend(format!("{}[..]", base.text()), &[&base]),
                other if is_whole_range(range, &other) => other,
                other => self.blend(format!("{}[{}]", other.text(), at.text()), &[&other]),
            };
        }
        match &base {
            Val::Items(items) => at
                .text()
                .parse::<usize>()
                .ok()
                .and_then(|i| items.get(i).cloned())
                .unwrap_or_else(|| self.element(&base)),
            Val::Data {
                account,
                path: list,
                ty,
            } => self.data(
                account,
                format!("{list}[{}]", at.text()),
                ty.as_deref().map(element_type),
                path,
            ),
            Val::Bytes { .. } => part_of_bytes(&base, &format!("[{}]", at.text())),
            other => self.blend(format!("{}[{}]", other.text(), at.text()), &[other]),
        }
    }

    fn binary(
        &mut self,
        node: &syn::ExprBinary,
        path: &mut Path,
        frame: &mut Frame,
    ) -> Option<Val> {
        use syn::BinOp;
        let span = self.span(node, frame);
        if let Some(name) = changed_in_place(node)
            && !matches!(
                path.vars.get(&name),
                Some(Val::Account { .. } | Val::Data { .. })
            )
        {
            let left = self.eval(&node.left, path, frame)?;
            let right = self.eval(&node.right, path, frame)?;
            let is_an_answer = [&left, &right].iter().any(|v| matches!(v, Val::Bool(_)));
            let val = match (&node.op, left, right) {
                (BinOp::BitOrAssign(_), a, b) if is_an_answer => {
                    let a = self.truth(a, &span, frame);
                    Val::Bool(a.or(self.truth(b, &span, frame)))
                }
                (BinOp::BitAndAssign(_), a, b) if is_an_answer => {
                    let a = self.truth(a, &span, frame);
                    Val::Bool(a.and(self.truth(b, &span, frame)))
                }
                (op, left, right) => {
                    let op = quote::ToTokens::to_token_stream(op).to_string();
                    let op = op.trim_end_matches('=');
                    self.blend(
                        format!("{} {op} {}", left.text(), right.text()),
                        &[&left, &right],
                    )
                }
            };
            frame.assigned(&name, &val, &path.facts);
            path.vars.insert(name, val);
            return Some(Val::Items(Vec::new()));
        }
        if matches!(node.op, BinOp::And(_) | BinOp::Or(_)) {
            let left = self.eval(&node.left, path, frame)?;
            let left = self.truth(left, &span, frame);
            let mut inside = path.clone();
            let right = self.eval(&node.right, &mut inside, frame);
            let new: Facts = inside
                .facts
                .into_iter()
                .filter(|(fact, info)| is_learned_since(&path.facts, fact, info))
                .collect();
            let is_reached = match node.op {
                BinOp::And(_) => left.text.clone(),
                _ => super::value::opposite(&left.text),
            };
            for (fact, info) in under(new, &is_reached, &span) {
                add(&mut path.facts, fact, info);
            }
            let Some(right) = right else {
                return Some(Val::Bool(left));
            };
            let right = self.truth(right, &span, frame);
            return Some(Val::Bool(if matches!(node.op, BinOp::And(_)) {
                left.and(right)
            } else {
                left.or(right)
            }));
        }
        let left = self.eval(&node.left, path, frame)?;
        let right = self.eval(&node.right, path, frame)?;
        let ordered = |op: &str, reverse: &str| {
            let holds = |text: String| Fact::Holds {
                text: clip(text),
                mentions: mentions(&left).union(&mentions(&right)).cloned().collect(),
                carries: hidden_in(&left)
                    .union(&hidden_in(&right))
                    .cloned()
                    .collect(),
                may_need_a_signature: hides_a_signature(&left) || hides_a_signature(&right),
            };
            let info = self.info(span.clone(), frame);
            let text = clip(format!("{} {op} {}", left.text(), right.text()));
            Val::Bool(Cond {
                yes: Some(Facts::from([(holds(text.clone()), info.clone())])),
                no: Some(Facts::from([(
                    holds(format!("{} {reverse} {}", left.text(), right.text())),
                    info,
                )])),
                text,
            })
        };
        Some(match node.op {
            BinOp::Eq(_) | BinOp::Ne(_)
                if let Some(is_the_same) = is_the_same_variant(&left.text(), &right.text()) =>
            {
                Val::Bool(Cond::constant(
                    is_the_same == matches!(node.op, BinOp::Eq(_)),
                ))
            }
            BinOp::Eq(_) => Val::Bool(self.compare(left, right, false, &span, frame)),
            BinOp::Ne(_) => Val::Bool(self.compare(left, right, false, &span, frame).negated()),
            BinOp::Lt(_) => ordered("<", ">="),
            BinOp::Le(_) => ordered("<=", ">"),
            BinOp::Gt(_) => ordered(">", "<="),
            BinOp::Ge(_) => ordered(">=", "<"),
            _ => {
                let op = quote::ToTokens::to_token_stream(&node.op).to_string();
                self.blend(
                    format!("{} {op} {}", left.text(), right.text()),
                    &[&left, &right],
                )
            }
        })
    }

    fn assign(&mut self, place: &Expr, val: Val, path: &mut Path, frame: &mut Frame) -> Option<()> {
        let target = peel_reference(place);
        if let Expr::Path(p) = target
            && let Some(ident) = p.path.get_ident()
        {
            let name = ident.to_string();
            match path.vars.get(&name) {
                Some(Val::Account { .. } | Val::Data { .. }) if !std::ptr::eq(target, place) => {}
                _ => {
                    frame.assigned(&name, &val, &path.facts);
                    path.vars.insert(name, val);
                    return Some(());
                }
            }
        }
        if let Expr::Tuple(t) = target {
            if let Val::Items(items) = &val
                && items.len() == t.elems.len()
            {
                for (elem, item) in t.elems.iter().zip(items.clone()) {
                    self.assign(elem, item, path, frame)?;
                }
            }
            return Some(());
        }
        if let Expr::Field(field) = target
            && let Expr::Path(p) = peel_reference(&field.base)
            && let Some(ident) = p.path.get_ident()
            && let Some(Val::Struct { fields, .. }) = path.vars.get_mut(&ident.to_string())
        {
            fields.insert(member_name(&field.member), val);
            return Some(());
        }
        if let Some((account, at)) = self.place(target, path, frame)? {
            self.write(account, at, val, path);
        }
        Some(())
    }

    fn place(
        &mut self,
        expr: &Expr,
        path: &mut Path,
        frame: &mut Frame,
    ) -> Option<Option<(String, String)>> {
        let expr = peel_reference(expr);
        if let Expr::Field(field) = expr
            && let Some((account, at)) = self.place(&field.base, path, frame)?
        {
            let member = member_name(&field.member);
            let dot = if at.is_empty() { "" } else { "." };
            return Some(Some((account, format!("{at}{dot}{member}"))));
        }
        if let Expr::Index(index) = expr
            && let Some((account, list)) = self.place(&index.expr, path, frame)?
        {
            let at = self.eval(&index.index, path, frame)?;
            if matches!(peel(&index.index), Expr::Range(_)) {
                return Some(Some((account, list)));
            }
            return Some(Some((account, format!("{list}[{}]", at.text()))));
        }
        Some(match self.eval(expr, path, frame)? {
            Val::Account { name, .. } => Some((name, String::new())),
            Val::Data { account, path, .. } => Some((account, path)),
            _ => None,
        })
    }

    fn write(&mut self, account: String, at: String, val: Val, path: &mut Path) {
        let val = if at.contains(ANY_ELEMENT) {
            let old = self.data(&account, at.clone(), None, path);
            self.join_vals(&name_of_place(&account, &at), vec![old, val])
        } else {
            val
        };
        path.store
            .retain(|(a, p), _| *a != account || p.is_empty() || !is_inside(p, &at));
        let holder = path
            .store
            .iter_mut()
            .filter(|((a, p), _)| *a == account && *p != at && is_inside(&at, p))
            .max_by_key(|((_, p), _)| p.len());
        match holder {
            Some(((_, outer), stored)) => {
                let steps = at[outer.len()..].trim_start_matches('.');
                *stored = self.with_part(stored, steps, val);
            }
            None => {
                path.store.insert((account, at), val);
            }
        }
        path.version = self.next_version();
    }

    fn with_part(&self, whole: &Val, steps: &str, val: Val) -> Val {
        let (first, rest) = steps.split_once('.').unwrap_or((steps, ""));
        match whole {
            Val::Struct { name, fields } if !first.contains('[') => {
                let mut fields = fields.clone();
                let new = match fields.get(first) {
                    Some(part) if !rest.is_empty() => self.with_part(part, rest, val),
                    _ => val,
                };
                fields.insert(first.to_string(), new);
                Val::Struct {
                    name: name.clone(),
                    fields,
                }
            }
            other => self.blend(other.text(), &[other, &val]),
        }
    }

    fn assume(&mut self, facts: Option<Facts>, path: &mut Path) -> Option<()> {
        path.facts = super::value::both(std::mem::take(&mut path.facts), facts?);
        Some(())
    }

    fn macro_call(&mut self, mac: &syn::Macro, path: &mut Path, frame: &mut Frame) -> Option<Val> {
        let name = macro_name(mac);
        let span = self.span(mac, frame);
        let unit = Val::Items(Vec::new());
        if super::is_macro_shadowed(mac, &self.resolver.model.shadowed_macros) {
            let reason =
                format!("macro `{name}!` is declared or imported in this source and not expanded");
            return match crate::frontend::syntax::macro_arguments(mac.tokens.clone()) {
                Some(args) => {
                    let mut inside = path.clone();
                    let mut vals = Vec::new();
                    for arg in &args {
                        vals.extend(self.eval(arg, &mut inside, frame));
                    }
                    self.note_values(reason, span, &vals);
                    let refs: Vec<&Val> = vals.iter().collect();
                    Some(self.blend(format!("{name}!(..)"), &refs))
                }
                None => {
                    self.note_tokens(mac, path, span);
                    Some(Val::opaque(format!("{name}!(..)")))
                }
            };
        }
        let returns_error = name.starts_with("require") || name.starts_with("assert_keys");
        match name.as_str() {
            "require" | "assert" | "invariant" => {
                let Some(cond) = first_argument(mac) else {
                    self.note_tokens(mac, path, span);
                    return Some(unit);
                };
                let val = self.eval(&cond, path, frame)?;
                let cond = self.truth(val, &span, frame);
                if returns_error {
                    frame.fails_with(&path.facts);
                }
                self.assume(cond.yes, path)?;
                Some(unit)
            }
            "require_keys_eq" | "assert_keys_eq" | "require_eq" | "assert_eq"
            | "require_keys_neq" | "assert_keys_neq" | "require_neq" | "assert_ne"
            | "require_gt" | "require_gte" => {
                let Some((left, right)) = crate::frontend::syntax::macro_pair(mac.tokens.clone())
                else {
                    self.note_tokens(mac, path, span);
                    return Some(unit);
                };
                let left = self.eval(&left, path, frame)?;
                let right = self.eval(&right, path, frame)?;
                if returns_error {
                    frame.fails_with(&path.facts);
                }
                let facts = if name.starts_with("require_gt") {
                    let op = if name == "require_gt" { ">" } else { ">=" };
                    let fact = Fact::Holds {
                        text: clip(format!("{} {op} {}", left.text(), right.text())),
                        mentions: mentions(&left).union(&mentions(&right)).cloned().collect(),
                        carries: hidden_in(&left)
                            .union(&hidden_in(&right))
                            .cloned()
                            .collect(),
                        may_need_a_signature: hides_a_signature(&left) || hides_a_signature(&right),
                    };
                    Some(Facts::from([(fact, self.info(span, frame))]))
                } else {
                    let keys = name.contains("_keys_");
                    let cond = self.compare(left, right, keys, &span, frame);
                    if name.contains("ne") {
                        cond.no
                    } else {
                        cond.yes
                    }
                };
                self.assume(facts, path)?;
                Some(unit)
            }
            "err" => Some(Val::Failure),
            "bail" => {
                frame.fails_with(&path.facts);
                None
            }
            "panic" | "unreachable" | "todo" | "unimplemented" => None,
            "matches" => {
                let text = clip(rust_spacing(&mac.tokens.to_string()));
                let Some(subject) = first_argument_loosely(mac) else {
                    return Some(Val::opaque(text));
                };
                let val = self.eval(&subject, path, frame)?;
                let info = self.info(span, frame);
                let holds = |text: String| Fact::Holds {
                    text,
                    mentions: mentions(&val),
                    carries: self.carries(&val),
                    may_need_a_signature: self.may_need_a_signature(&[&val]),
                };
                let text = format!("matches!({text})");
                Some(Val::Bool(Cond {
                    yes: Some(Facts::from([(holds(text.clone()), info.clone())])),
                    no: Some(Facts::from([(holds(format!("!{text}")), info)])),
                    text,
                }))
            }
            "vec" => {
                use syn::parse::Parser;
                let parser = syn::punctuated::Punctuated::<Expr, syn::Token![,]>::parse_terminated;
                match parser.parse2(mac.tokens.clone()) {
                    Ok(elems) => self.items(&elems, path, frame),
                    Err(_) => Some(Val::opaque("vec![..]")),
                }
            }
            "cfg" => {
                let build_setting = Val::opaque(tokens_text(mac).replacen("cfg !(", "cfg!(", 1));
                Some(Val::Bool(self.truth(build_setting, &span, frame)))
            }
            other if super::is_effect_free_macro(other) || other == "error" => {
                Some(Val::opaque(format!("{other}!(..)")))
            }
            _ => {
                let reason = format!("macro `{name}!` is not expanded");
                match crate::frontend::syntax::macro_arguments(mac.tokens.clone()) {
                    Some(args) => {
                        let mut inside = path.clone();
                        let mut vals = Vec::new();
                        for arg in &args {
                            vals.extend(self.eval(arg, &mut inside, frame));
                        }
                        self.note_values(reason, span, &vals);
                        let refs: Vec<&Val> = vals.iter().collect();
                        Some(self.blend(format!("{name}!(..)"), &refs))
                    }
                    None => {
                        self.note_tokens(mac, path, span);
                        Some(Val::opaque(format!("{name}!(..)")))
                    }
                }
            }
        }
    }

    fn note_tokens(&mut self, mac: &syn::Macro, path: &Path, span: Span) {
        let mut seen = Names::new();
        idents_in(mac.tokens.clone(), &mut seen);
        let vals: Vec<Val> = path
            .vars
            .iter()
            .filter(|(name, _)| seen.contains(*name))
            .map(|(_, val)| val.clone())
            .collect();
        self.note_values(
            format!("macro `{}!` is not expanded", macro_name(mac)),
            span,
            &vals,
        );
    }

    fn enter(
        &mut self,
        def: &FnDef,
        args: Vec<Val>,
        path: &mut Path,
        frame: &Frame,
        span: &Span,
    ) -> Option<Val> {
        let key = fn_key(def);
        let nested_too_far = frame.depth >= MAX_CALL_DEPTH
            || self.running.iter().filter(|k| **k == key).count() >= MAX_SAME_FUNCTION;
        if nested_too_far || args.len() != def.inputs.len() {
            let reason = if nested_too_far {
                format!(
                    "the call to `{}` is nested too deeply; it was not examined",
                    def.name
                )
            } else {
                format!(
                    "the arguments of `{}` do not match its parameters",
                    def.name
                )
            };
            self.note_values(reason, span.clone(), &args);
            return Some(self.returned(def, &args));
        }
        let memo_key = (key, args.clone(), path.version);
        if let Some(known) = self.memo.get(&memo_key) {
            let known = known.clone();
            path.facts = super::value::both(std::mem::take(&mut path.facts), known.always);
            return known.val;
        }
        self.examined.insert(def.span.clone());
        let mut inner = Path {
            store: path.store.clone(),
            version: path.version,
            ..Path::default()
        };
        for (i, (name, val)) in def.inputs.iter().zip(args).enumerate() {
            let val = with_type(val, def.input_types.get(i).cloned().flatten());
            let val = match val {
                Val::Opaque {
                    text,
                    mentions,
                    carries,
                    may_need_a_signature,
                    is_read_as_a_type,
                } if text.chars().count() > 40 => Val::Opaque {
                    may_need_a_signature: may_need_a_signature
                        || !starts_with_undeclared_accounts(&text)
                            && holds_an_undeclared_account(&text),
                    text: shorter_name(&text, name),
                    mentions,
                    carries,
                    is_read_as_a_type,
                },
                other => other,
            };
            inner.vars.insert(name.clone(), val);
        }
        self.running.push(key);
        let mut callee = Frame::of(def, frame.depth + 1);
        callee.declared_on = frame.declared_on.clone();
        if self.access_control(def, &mut inner, &mut callee).is_some()
            && let Some(val) = self.block(&def.block, &mut inner, &mut callee)
        {
            self.leave(val, &inner, &mut callee);
        }
        self.running.pop();
        let mut outcome = self.finish(def.returns, &mut inner, callee);
        outcome.val = outcome
            .val
            .map(|val| with_type(val, def.output.clone()))
            .map(|val| asked_as(&format!("{}(..)", def.name), val));
        if inner.version == path.version {
            self.memo.insert(memo_key, outcome.clone());
        }
        path.store = inner.store;
        path.version = inner.version;
        path.facts = super::value::both(std::mem::take(&mut path.facts), outcome.always);
        outcome.val
    }

    fn returned(&self, def: &FnDef, args: &[Val]) -> Val {
        let refs: Vec<&Val> = args.iter().collect();
        self.blend(format!("{}(..)", def.name), &refs)
    }

    fn apply(
        &mut self,
        closure: usize,
        args: Vec<Val>,
        path: &mut Path,
        frame: &Frame,
    ) -> Option<Val> {
        let (node, vars) = self.closures[closure].clone();
        if frame.depth >= MAX_CALL_DEPTH {
            return Some(Val::opaque("a closure result"));
        }
        let mut inner = Path {
            vars,
            store: path.store.clone(),
            version: path.version,
            ..Path::default()
        };
        let mut body = Frame {
            file: frame.file.clone(),
            span: self.span(&node, frame),
            module: frame.module.clone(),
            ctx_type: frame.ctx_type.clone(),
            impl_ty: frame.impl_ty.clone(),
            key: frame.key,
            depth: frame.depth + 1,
            declared_on: frame.declared_on.clone(),
            answers: true,
            exits: Vec::new(),
            failed: None,
            loops: Vec::new(),
        };
        for (i, pat) in node.inputs.iter().enumerate() {
            let arg = args
                .get(i)
                .cloned()
                .unwrap_or_else(|| Val::opaque("an argument"));
            self.bind(pat, arg, &mut inner, &body)?;
        }
        if let Some(val) = self.eval(&node.body, &mut inner, &mut body) {
            self.leave(val, &inner, &mut body);
        }
        let outcome = self.finish(Returns::Nothing, &mut inner, body);
        path.store = inner.store;
        path.version = inner.version;
        path.facts = super::value::both(std::mem::take(&mut path.facts), outcome.always);
        outcome
            .val
            .map(|val| asked_as("the answer of a closure", val))
    }
}

struct Branches {
    before: Facts,
    assumed: Vec<Facts>,
    asked: Vec<String>,
    alive: usize,
    left_before: Left,
}

struct Choice {
    accounts: Names,
    is_about_a_signature: bool,
}

impl Choice {
    fn made_by<'f>(facts: impl Iterator<Item = &'f Fact>) -> Choice {
        let facts: Vec<&Fact> = facts.collect();
        Choice {
            accounts: facts
                .iter()
                .flat_map(|fact| fact.identities_it_could_settle())
                .collect(),
            is_about_a_signature: facts.iter().any(|fact| fact.is_about_a_signature()),
        }
    }
}

fn chosen_by(val: Val, choice: &Choice) -> Val {
    match val {
        Val::Opaque {
            text,
            mentions,
            carries,
            may_need_a_signature,
            is_read_as_a_type,
        } => Val::Opaque {
            text,
            mentions,
            is_read_as_a_type,
            carries: carries.union(&choice.accounts).cloned().collect(),
            may_need_a_signature: may_need_a_signature || choice.is_about_a_signature,
        },
        other => other,
    }
}

fn name_of(label: Option<&syn::Label>) -> Option<String> {
    label.map(|label| label.name.ident.to_string())
}

fn as_constant(val: &Val) -> Option<bool> {
    let Val::Bool(cond) = val else { return None };
    match (&cond.yes, &cond.no) {
        (Some(_), None) => Some(true),
        (None, Some(_)) => Some(false),
        _ => None,
    }
}

fn answer_of<'l, 'v>(
    ways: impl Iterator<Item = (Option<&'l Label>, &'v Val)>,
    learned: &[Facts],
) -> Option<Cond> {
    let mut answer = Cond {
        yes: None,
        no: None,
        text: String::new(),
    };
    let mut yes_when = BTreeSet::new();
    for ((label, val), facts) in ways.zip(learned) {
        let Val::Bool(cond) = val else { return None };
        for (total, here) in [(&mut answer.yes, &cond.yes), (&mut answer.no, &cond.no)] {
            if let Some(here) = here {
                let here = super::value::both(here.clone(), facts.clone());
                *total = Some(match total.take() {
                    Some(known) => super::value::either(known, here),
                    None => here,
                });
            }
        }
        if cond.yes.is_some() {
            let label = label.map_or("", |l| l.text.as_str());
            yes_when.insert(match (label, cond.no.is_some()) {
                ("", _) => cond.text.clone(),
                (label, false) => label.to_string(),
                (label, true) => super::value::all_of(&[label.to_string(), cond.text.clone()]),
            });
        }
    }
    answer.text = clip(yes_when.into_iter().collect::<Vec<_>>().join(" || "));
    Some(answer)
}

fn asked_as(name: &str, val: Val) -> Val {
    match val {
        Val::Bool(cond) if cond.text.is_empty() => Val::Bool(Cond {
            text: name.to_string(),
            ..cond
        }),
        other => other,
    }
}

fn settled(val: Val) -> Val {
    match val {
        Val::Success { value, .. } => *value,
        other => other,
    }
}

fn inner_value(val: &Val) -> &Val {
    match val {
        Val::Success { value, .. } => inner_value(value),
        other => other,
    }
}

fn element_type(ty: &str) -> String {
    let inner = ty
        .split_once('<')
        .and_then(|(_, rest)| rest.strip_suffix('>'))
        .or_else(|| {
            ty.trim_start_matches('&')
                .strip_prefix('[')
                .and_then(|rest| rest.split([';', ']']).next())
        });
    inner.unwrap_or(ty).to_string()
}

fn literal_usize(expr: &Expr) -> Option<usize> {
    match peel(expr) {
        Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Int(lit),
            ..
        }) => lit.base10_parse::<usize>().ok(),
        _ => None,
    }
}

fn is_u8_array_of_len(ty: &str, len: usize) -> bool {
    let compact: String = ty.chars().filter(|c| !c.is_whitespace()).collect();
    let compact = compact.trim_start_matches('&').trim_start_matches("mut");
    compact == format!("[u8;{len}]")
}

fn is_32_byte_value(val: &Val) -> bool {
    match inner_value(val) {
        v if key_type_of(v) == Some(true) => true,
        Val::Data { ty: Some(ty), .. } => is_u8_array_of_len(ty, 32),
        _ => false,
    }
}

fn is_whole_range(range: &syn::ExprRange, base: &Val) -> bool {
    let start_ok = range
        .start
        .as_deref()
        .is_none_or(|e| literal_usize(e) == Some(0));
    if !start_ok {
        return false;
    }
    let Some(end) = range.end.as_deref() else {
        return true;
    };
    let Some(end) = literal_usize(end) else {
        return false;
    };
    if !is_32_byte_value(base) {
        return false;
    }
    match range.limits {
        syn::RangeLimits::HalfOpen(_) => end == 32,
        syn::RangeLimits::Closed(_) => end == 31,
    }
}

pub(super) fn preserves_key_type(ty: &str) -> bool {
    let compact: String = ty.chars().filter(|c| !c.is_whitespace()).collect();
    let inner = ["Result<", "Option<"]
        .iter()
        .find_map(|head| compact.strip_prefix(head)?.strip_suffix('>'))
        .map(|rest| rest.split(',').next().unwrap_or(rest))
        .unwrap_or(&compact);
    let base = inner.trim_start_matches('&').trim_start_matches("mut");
    if base == "_" || base == "[u8]" || base == "[u8;32]" || base == "Vec<u8>" {
        return true;
    }
    if is_key_type(Some(base)) == Some(true) {
        return true;
    }
    let head = base.split('<').next().unwrap_or(base);
    let head = head.rsplit("::").next().unwrap_or(head);
    matches!(
        head,
        "Account"
            | "InterfaceAccount"
            | "AccountLoader"
            | "AccountInfo"
            | "Signer"
            | "UncheckedAccount"
            | "Program"
            | "Interface"
            | "Sysvar"
            | "SystemAccount"
            | "Box"
            | "Cow"
            | "Ref"
            | "RefMut"
    )
}

pub(super) fn turbofish_preserves_key(tf: &syn::AngleBracketedGenericArguments) -> bool {
    tf.args.iter().all(|arg| match arg {
        syn::GenericArgument::Type(ty) => preserves_key_type(&super::type_to_string(ty)),
        _ => true,
    })
}

fn with_type(val: Val, ty: Option<String>) -> Val {
    let Some(ty) = ty else { return val };
    match val {
        Val::Data {
            account,
            path,
            ty: None,
        } => Val::Data {
            account,
            path,
            ty: Some(ty),
        },
        Val::Success {
            value,
            when_ok,
            certain,
            asked,
        } => {
            let inner = ["Result<", "Option<"]
                .iter()
                .find_map(|head| ty.strip_prefix(head)?.strip_suffix('>'))
                .map(|inner| inner.split(',').next().unwrap_or(inner).to_string());
            Val::Success {
                value: Box::new(with_type(*value, inner)),
                when_ok,
                certain,
                asked,
            }
        }
        other => other,
    }
}

fn annotated_type(pat: &syn::Pat) -> Option<String> {
    match pat {
        syn::Pat::Type(t) if !matches!(&*t.ty, syn::Type::Infer(_)) => {
            Some(super::type_to_string(&t.ty))
        }
        _ => None,
    }
}

fn peel_reference(mut expr: &Expr) -> &Expr {
    loop {
        expr = match expr {
            Expr::Paren(e) => &e.expr,
            Expr::Reference(e) => &e.expr,
            Expr::Unary(e) => &e.expr,
            _ => return expr,
        };
    }
}

fn changed_in_place(node: &syn::ExprBinary) -> Option<String> {
    use syn::BinOp;
    let changes = matches!(
        node.op,
        BinOp::AddAssign(_)
            | BinOp::SubAssign(_)
            | BinOp::MulAssign(_)
            | BinOp::DivAssign(_)
            | BinOp::RemAssign(_)
            | BinOp::BitXorAssign(_)
            | BinOp::BitAndAssign(_)
            | BinOp::BitOrAssign(_)
            | BinOp::ShlAssign(_)
            | BinOp::ShrAssign(_)
    );
    match peel_reference(&node.left) {
        Expr::Path(p) if changes => p.path.get_ident().map(ToString::to_string),
        _ => None,
    }
}

fn has_let(expr: &Expr) -> bool {
    match expr {
        Expr::Let(_) => true,
        Expr::Binary(e) => has_let(&e.left) || has_let(&e.right),
        _ => false,
    }
}

fn built_only_with(block: &syn::Block) -> Option<String> {
    let mut found: Option<String> = None;
    for stmt in &block.stmts {
        match cfg_of(stmt) {
            Some(cfg) if found.as_ref().is_none_or(|known| *known == cfg) => found = Some(cfg),
            Some(_) => return None,
            None => match stmt {
                syn::Stmt::Expr(Expr::Call(call), None) if matches!(&*call.func, Expr::Path(p) if p.path.is_ident("Ok")) =>
                    {}
                _ => return None,
            },
        }
    }
    found
}

fn cfg_of(stmt: &syn::Stmt) -> Option<String> {
    let attrs: &[syn::Attribute] = match stmt {
        syn::Stmt::Local(l) => &l.attrs,
        syn::Stmt::Macro(m) => &m.attrs,
        syn::Stmt::Expr(e, _) => match e {
            Expr::Macro(e) => &e.attrs,
            Expr::If(e) => &e.attrs,
            Expr::Call(e) => &e.attrs,
            Expr::MethodCall(e) => &e.attrs,
            Expr::Block(e) => &e.attrs,
            Expr::Match(e) => &e.attrs,
            Expr::Try(e) => &e.attrs,
            Expr::ForLoop(e) => &e.attrs,
            Expr::Return(e) => &e.attrs,
            _ => &[],
        },
        syn::Stmt::Item(_) => &[],
    };
    attrs
        .iter()
        .find(|a| a.path().is_ident("cfg"))
        .map(|a| match &a.meta {
            syn::Meta::List(list) => {
                format!("cfg({})", rust_spacing(&list.tokens.to_string()))
            }
            _ => "cfg".to_string(),
        })
}

fn bool_pattern(pat: &syn::Pat) -> Option<bool> {
    match pat {
        syn::Pat::Lit(syn::ExprLit {
            lit: syn::Lit::Bool(literal),
            ..
        }) => Some(literal.value),
        syn::Pat::Paren(inner) => bool_pattern(&inner.pat),
        _ => None,
    }
}

fn name_of_value(val: &Val, from: &Expr) -> String {
    match inner_value(val) {
        Val::Items(items) if items.is_empty() => rust_spacing(&tokens_text(from)),
        _ => val.text(),
    }
}

fn question_of(pat: &syn::Pat, val: &Val, from: &Expr) -> String {
    match val {
        Val::Success {
            asked: Some(question),
            ..
        } if is_any_success(pat) => question.clone(),
        Val::Success {
            asked: Some(question),
            ..
        } if is_any_error(pat) || is_none(pat) => super::value::opposite(question),
        _ => clip(format!(
            "{} is `{}`",
            name_of_value(val, from),
            tokens_text(pat)
        )),
    }
}

fn question_in(val: &Val) -> Option<String> {
    match val {
        Val::Success { asked, .. } => asked.clone(),
        _ => None,
    }
}

fn is_the_same_variant(one: &str, other: &str) -> Option<bool> {
    fn variant(text: &str) -> Option<(&str, &str)> {
        let is_camel_case = |name: &str| {
            name.starts_with(|c: char| c.is_ascii_uppercase())
                && name.contains(|c: char| c.is_ascii_lowercase())
                && name.chars().all(|c| c.is_ascii_alphanumeric())
        };
        let (path, name) = text.rsplit_once("::")?;
        let of = path.rsplit("::").next()?;
        (is_camel_case(of) && is_camel_case(name)).then_some((of, name))
    }
    let ((of, one), (of_other, other)) = (variant(one)?, variant(other)?);
    (of == of_other).then_some(one == other)
}

fn is_a_name(pat: &syn::Pat) -> bool {
    matches!(pat, syn::Pat::Path(_) | syn::Pat::Ident(_))
}

fn path_text(pat: &syn::Pat) -> String {
    match pat {
        syn::Pat::Path(p) => path_segments(&p.path).join("::"),
        _ => String::new(),
    }
}

fn matches_everything(pat: &syn::Pat) -> bool {
    match pat {
        syn::Pat::Wild(_) => true,
        syn::Pat::Ident(p) => p.subpat.is_none() && !is_type_name(&p.ident.to_string()),
        syn::Pat::Paren(inner) => matches_everything(&inner.pat),
        syn::Pat::Tuple(p) => p.elems.iter().all(matches_everything),
        _ => false,
    }
}

fn none_of(patterns: &[String], subject: &str) -> String {
    let refused: Vec<String> = patterns
        .iter()
        .map(|text| super::value::opposite(text))
        .collect();
    let text = super::value::all_of(&refused);
    if text.chars().count() <= LONGEST_CONDITION {
        text
    } else {
        clip(format!("no earlier pattern matches {subject}"))
    }
}

type Patterns = syn::punctuated::Punctuated<syn::Pat, syn::Token![,]>;

fn side_by_side<'p, 'v>(pats: &'p Patterns, val: &'v Val) -> Option<Vec<(&'p syn::Pat, &'v Val)>> {
    let Val::Items(items) = val else { return None };
    let Some(rest) = pats.iter().position(|p| matches!(p, syn::Pat::Rest(_))) else {
        return (pats.len() == items.len()).then(|| pats.iter().zip(items).collect());
    };
    let after_the_rest = pats.len() - rest - 1;
    let last_items = items.get(rest..)?.len().checked_sub(after_the_rest)?;
    let first = pats.iter().zip(items).take(rest);
    let last = pats
        .iter()
        .skip(rest + 1)
        .zip(items[rest..].iter().skip(last_items));
    Some(first.chain(last).collect())
}

fn refusal(asked: &str, when_it_holds: &Facts, info: Info) -> Facts {
    if when_it_holds.is_empty() {
        return Facts::new();
    }
    let fact = Fact::Holds {
        text: super::value::opposite(asked),
        mentions: when_it_holds.keys().flat_map(Fact::mentions).collect(),
        carries: Names::new(),
        may_need_a_signature: false,
    };
    Facts::from([(fact, info)])
}

fn when_not_matched(pat: &syn::Pat, val: &Val, info: &Info) -> Facts {
    match (pat, val) {
        (syn::Pat::Paren(inner), _) => when_not_matched(&inner.pat, val, info),
        (syn::Pat::Tuple(p), Val::Items(_)) => side_by_side(&p.elems, val)
            .unwrap_or_default()
            .into_iter()
            .filter(|(pat, _)| !matches_everything(pat))
            .map(|(pat, val)| when_not_matched(pat, val, info))
            .reduce(super::value::either)
            .unwrap_or_default(),
        (_, Val::Bool(cond)) => {
            let refused = match bool_pattern(pat) {
                Some(true) => cond.no.clone(),
                Some(false) => cond.yes.clone(),
                None => None,
            };
            refused.unwrap_or_default()
        }
        (_, Val::Success { when_ok, .. }) if is_none(pat) => when_ok.clone(),
        (
            _,
            Val::Success {
                asked: Some(question),
                when_ok,
                ..
            },
        ) if is_any_success(pat) => refusal(question, when_ok, info.clone()),
        _ => Facts::new(),
    }
}

fn is_none(pat: &syn::Pat) -> bool {
    matches!(pat, syn::Pat::Ident(p) if p.ident == "None")
}

fn is_any_success(pat: &syn::Pat) -> bool {
    match pat {
        syn::Pat::TupleStruct(p) => {
            let names_success = p.path.is_ident("Some") || p.path.is_ident("Ok");
            names_success && p.elems.iter().all(matches_everything)
        }
        _ => false,
    }
}

fn is_any_error(pat: &syn::Pat) -> bool {
    match pat {
        syn::Pat::TupleStruct(p) => {
            p.path.segments.last().is_some_and(|s| s.ident == "Err")
                && p.elems.iter().all(|inner| match inner {
                    syn::Pat::Wild(_) | syn::Pat::Rest(_) => true,
                    syn::Pat::Ident(p) => p.subpat.is_none() && !is_type_name(&p.ident.to_string()),
                    _ => false,
                })
        }
        _ => false,
    }
}

fn pattern_names(pat: &syn::Pat, out: &mut Names) {
    struct Idents<'n>(&'n mut Names);
    impl<'ast> syn::visit::Visit<'ast> for Idents<'_> {
        fn visit_pat_ident(&mut self, node: &'ast syn::PatIdent) {
            self.0.insert(node.ident.to_string());
            syn::visit::visit_pat_ident(self, node);
        }
    }
    syn::visit::Visit::visit_pat(&mut Idents(out), pat);
}

struct IdentUse<'n>(&'n mut Names);

impl IdentUse<'_> {
    fn of(expr: &Expr, out: &mut Names) {
        syn::visit::Visit::visit_expr(&mut IdentUse(out), expr);
    }
}

impl<'ast> syn::visit::Visit<'ast> for IdentUse<'_> {
    fn visit_ident(&mut self, node: &'ast proc_macro2::Ident) {
        self.0.insert(node.to_string());
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        idents_in(node.tokens.clone(), self.0);
    }
}

fn idents_in(tokens: proc_macro2::TokenStream, out: &mut Names) {
    for token in tokens {
        match token {
            proc_macro2::TokenTree::Ident(i) => {
                out.insert(i.to_string());
            }
            proc_macro2::TokenTree::Group(g) => idents_in(g.stream(), out),
            _ => {}
        }
    }
}

struct AssignedIn<'n>(&'n mut Names);

impl AssignedIn<'_> {
    fn of(block: &syn::Block, out: &mut Names) {
        syn::visit::Visit::visit_block(&mut AssignedIn(out), block);
    }
}

impl<'ast> syn::visit::Visit<'ast> for AssignedIn<'_> {
    fn visit_expr_assign(&mut self, node: &'ast syn::ExprAssign) {
        if let Expr::Path(p) = peel_reference(&node.left)
            && let Some(ident) = p.path.get_ident()
        {
            self.0.insert(ident.to_string());
        }
        syn::visit::visit_expr_assign(self, node);
    }

    fn visit_expr_binary(&mut self, node: &'ast syn::ExprBinary) {
        self.0.extend(changed_in_place(node));
        syn::visit::visit_expr_binary(self, node);
    }
}

fn only_assigned(name: &str, block: &syn::Block) -> bool {
    struct Others<'n> {
        name: &'n str,
        found: bool,
    }
    impl<'ast> syn::visit::Visit<'ast> for Others<'_> {
        fn visit_pat_ident(&mut self, node: &'ast syn::PatIdent) {
            self.found |= node.ident == self.name;
        }
    }
    let mut others = Others { name, found: false };
    syn::visit::Visit::visit_block(&mut others, block);
    !others.found
}

fn leaves_early(block: &syn::Block) -> bool {
    struct Leaves(bool);
    impl<'ast> syn::visit::Visit<'ast> for Leaves {
        fn visit_expr_break(&mut self, _: &'ast syn::ExprBreak) {
            self.0 = true;
        }
        fn visit_expr_continue(&mut self, _: &'ast syn::ExprContinue) {
            self.0 = true;
        }
    }
    let mut leaves = Leaves(false);
    syn::visit::Visit::visit_block(&mut leaves, block);
    leaves.0
}

fn first_argument(mac: &syn::Macro) -> Option<Expr> {
    crate::frontend::syntax::macro_condition(mac.tokens.clone())
}

fn first_argument_loosely(mac: &syn::Macro) -> Option<Expr> {
    let first = super::split_top_commas(mac.tokens.clone())
        .into_iter()
        .next()?;
    syn::parse2(first).ok()
}
