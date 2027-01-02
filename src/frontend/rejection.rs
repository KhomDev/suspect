use std::collections::{BTreeMap, BTreeSet};

use syn::visit::Visit;
use syn::{Block, Expr, ExprIf, Pat, Stmt};

use super::syntax::{macro_name, peel};
use crate::ir::Unknown;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Needed {
    Condition(bool),
    Unproven,
    Nothing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Exit {
    Rejects,
    Succeeds,
    Unproven,
    Continues,
}

pub(crate) type NodeId = usize;

pub(crate) fn id<T>(node: &T) -> NodeId {
    std::ptr::from_ref(node) as NodeId
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Returns {
    Nothing,
    Bool,
    ExitCode,
    Value,
}

impl Returns {
    pub(crate) fn of(sig: &syn::Signature) -> Returns {
        match &sig.output {
            syn::ReturnType::Default => Returns::Nothing,
            syn::ReturnType::Type(_, ty) => match &**ty {
                syn::Type::Tuple(t) if t.elems.is_empty() => Returns::Nothing,
                syn::Type::Path(p) if p.path.is_ident("bool") => Returns::Bool,
                _ => Returns::Value,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Demand {
    NoError,
    Answer(bool),
    Nothing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Terms {
    an_error_rejects: bool,
    rejecting_answer: Option<bool>,
    returns_exit_code: bool,
}

impl Terms {
    const ERRORS: Terms = Terms {
        an_error_rejects: true,
        rejecting_answer: None,
        returns_exit_code: false,
    };
    const ONLY_PANICS: Terms = Terms {
        an_error_rejects: false,
        rejecting_answer: None,
        returns_exit_code: false,
    };
}

pub(crate) struct Outcomes {
    terms: Terms,
    inline_ifs: BTreeSet<NodeId>,
    inline_macros: BTreeSet<NodeId>,
    returned_ifs: BTreeSet<NodeId>,
    propagated_calls: BTreeSet<NodeId>,
    bool_calls: BTreeMap<NodeId, bool>,
}

impl Outcomes {
    pub(crate) fn of_function(block: &Block, returns: Returns, demand: Demand) -> Outcomes {
        let mut terms = Terms {
            an_error_rejects: returns != Returns::Value || demand == Demand::NoError,
            returns_exit_code: returns == Returns::ExitCode,
            ..Terms::ERRORS
        };
        let mut required_answer = None;
        if let (Returns::Bool, Demand::Answer(want)) = (returns, demand)
            && every_early_answer_is(block, !want)
        {
            terms.rejecting_answer = Some(!want);
            required_answer = Some(want);
        }
        let mut found = Collector::new(terms, &block.stmts);
        if let Some(Stmt::Expr(tail, None)) = block.stmts.last() {
            match (returns, required_answer) {
                (Returns::Value | Returns::ExitCode, _) if terms.an_error_rejects => {
                    found.propagate(tail, true);
                }
                (Returns::Bool, Some(want)) => found.require(tail, want),
                _ => {}
            }
        }
        for stmt in &block.stmts {
            found.visit_stmt(stmt);
        }
        found.outcomes
    }

    pub(crate) fn of_propagated(value: &Expr) -> Outcomes {
        let mut found = Collector::new(Terms::ERRORS, &[]);
        found.propagate(value, false);
        found.visit_expr(value);
        found.outcomes
    }

    pub(crate) fn include(&mut self, other: Outcomes) {
        self.inline_ifs.extend(other.inline_ifs);
        self.inline_macros.extend(other.inline_macros);
        self.returned_ifs.extend(other.returned_ifs);
        self.propagated_calls.extend(other.propagated_calls);
        self.bool_calls.extend(other.bool_calls);
    }

    pub(crate) fn demand_on<T>(&self, call: &T) -> Demand {
        self.demand_on_node(id(call))
    }

    pub(crate) fn demand_on_node(&self, call: NodeId) -> Demand {
        if let Some(want) = self.bool_calls.get(&call) {
            Demand::Answer(*want)
        } else if self.propagated_calls.contains(&call) {
            Demand::NoError
        } else {
            Demand::Nothing
        }
    }

    pub(crate) fn macro_rejects(&self, node: &syn::Macro) -> bool {
        matches!(
            macro_name(node).as_str(),
            "assert" | "assert_eq" | "assert_ne"
        ) || (self.terms.an_error_rejects && self.inline_macros.contains(&id(node)))
    }

    pub(crate) fn rejecting_answer(&self) -> Option<bool> {
        self.terms.rejecting_answer
    }

    pub(crate) fn needed(&self, node: &ExprIf) -> Needed {
        if self.inline_ifs.contains(&id(node)) {
            needed_to_pass(node, self.returned_ifs.contains(&id(node)), self.terms)
        } else {
            needed_to_pass(node, false, Terms::ONLY_PANICS)
        }
    }
}

fn needed_to_pass(node: &ExprIf, value_is_returned: bool, terms: Terms) -> Needed {
    let then = block_exit(&node.then_branch, value_is_returned, terms);
    let other = node.else_branch.as_ref().map_or(Exit::Continues, |(_, e)| {
        expr_exit(e, value_is_returned, terms)
    });
    match (then, other) {
        (Exit::Rejects, Exit::Rejects) => Needed::Nothing,
        (Exit::Rejects, _) => Needed::Condition(false),
        (_, Exit::Rejects) => Needed::Condition(true),
        (Exit::Unproven, _) | (_, Exit::Unproven) => Needed::Unproven,
        _ => Needed::Nothing,
    }
}

#[cfg(test)]
#[cfg(feature = "experimental")]
pub(crate) fn condition_needed(node: &ExprIf) -> Option<bool> {
    match needed_to_pass(node, false, Terms::ERRORS) {
        Needed::Condition(want) => Some(want),
        Needed::Unproven | Needed::Nothing => None,
    }
}

fn diverges(m: &syn::Macro) -> bool {
    matches!(
        macro_name(m).as_str(),
        "panic" | "unreachable" | "unimplemented" | "todo"
    )
}

fn calls(e: &Expr, name: &str) -> bool {
    matches!(peel(e), Expr::Call(c) if matches!(&*c.func, Expr::Path(p)
        if p.path.segments.last().is_some_and(|s| s.ident == name)))
}

fn is_error_macro(m: &syn::Macro) -> bool {
    matches!(macro_name(m).as_str(), "err" | "error" | "bail")
}

fn is_error(e: &Expr) -> bool {
    match peel(e) {
        Expr::Macro(m) => is_error_macro(&m.mac),
        Expr::MethodCall(m) if m.method == "into" || m.method == "map_err" => is_error(&m.receiver),
        other => calls(other, "Err"),
    }
}

fn bool_literal(e: &Expr) -> Option<bool> {
    match peel(e) {
        Expr::Lit(l) => match &l.lit {
            syn::Lit::Bool(b) => Some(b.value),
            _ => None,
        },
        _ => None,
    }
}

impl Terms {
    fn on_error(self) -> Exit {
        if self.an_error_rejects {
            Exit::Rejects
        } else {
            Exit::Unproven
        }
    }
}

fn exit_code(value: &Expr) -> Exit {
    match value {
        Expr::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == "SUCCESS") => {
            Exit::Succeeds
        }
        Expr::Lit(l) => match &l.lit {
            syn::Lit::Int(code) if code.base10_digits() == "0" => Exit::Succeeds,
            syn::Lit::Int(_) => Exit::Rejects,
            _ => Exit::Unproven,
        },
        Expr::MethodCall(m) if m.method == "into" && m.args.is_empty() => Exit::Rejects,
        _ if calls(value, "from") => Exit::Rejects,
        _ => Exit::Unproven,
    }
}

fn returned_value_exit(value: Option<&Expr>, terms: Terms) -> Exit {
    let Some(value) = value.map(peel) else {
        return Exit::Succeeds;
    };
    match value {
        Expr::Tuple(t) if t.elems.is_empty() => Exit::Succeeds,
        Expr::Macro(m) if diverges(&m.mac) => Exit::Rejects,
        Expr::Try(t) if is_error(&t.expr) => terms.on_error(),
        _ if is_error(value) => terms.on_error(),
        _ if calls(value, "Ok") => Exit::Succeeds,
        _ if terms.returns_exit_code => exit_code(value),
        _ if terms.rejecting_answer.is_some() && bool_literal(value) == terms.rejecting_answer => {
            Exit::Rejects
        }
        _ => Exit::Unproven,
    }
}

fn expr_exit(e: &Expr, is_returned: bool, terms: Terms) -> Exit {
    let e = peel(e);
    match e {
        Expr::Return(r) => return returned_value_exit(r.expr.as_deref(), terms),
        Expr::Block(b) => return block_exit(&b.block, is_returned, terms),
        Expr::Unsafe(b) => return block_exit(&b.block, is_returned, terms),
        Expr::Macro(m) if diverges(&m.mac) => return Exit::Rejects,
        Expr::Macro(m) if macro_name(&m.mac) == "bail" => return terms.on_error(),
        Expr::Try(t) if is_error(&t.expr) => return terms.on_error(),
        Expr::If(i) => {
            if let Some((_, other)) = &i.else_branch
                && block_exit(&i.then_branch, is_returned, terms) == Exit::Rejects
                && expr_exit(other, is_returned, terms) == Exit::Rejects
            {
                return Exit::Rejects;
            }
        }
        Expr::Match(m)
            if !m.arms.is_empty()
                && m.arms
                    .iter()
                    .all(|arm| expr_exit(&arm.body, is_returned, terms) == Exit::Rejects) =>
        {
            return Exit::Rejects;
        }
        Expr::Match(_) => {}
        _ if is_returned => return returned_value_exit(Some(e), terms),
        _ => {}
    }
    if ways_out(e, terms).unproven {
        Exit::Unproven
    } else {
        Exit::Continues
    }
}

fn block_exit(block: &Block, is_returned: bool, terms: Terms) -> Exit {
    let mut may_leave_earlier = false;
    let mut unproven = false;
    let last = block.stmts.len().saturating_sub(1);
    for (at, stmt) in block.stmts.iter().enumerate() {
        let (exit, ways) = match stmt {
            Stmt::Expr(e, semi) => (
                expr_exit(e, is_returned && semi.is_none() && at == last, terms),
                ways_out(e, terms),
            ),
            Stmt::Macro(m) if diverges(&m.mac) => (Exit::Rejects, WaysOut::new(terms)),
            Stmt::Macro(m) if macro_name(&m.mac) == "bail" => {
                (terms.on_error(), WaysOut::new(terms))
            }
            Stmt::Macro(m)
                if is_returned
                    && at == last
                    && m.semi_token.is_none()
                    && is_error_macro(&m.mac) =>
            {
                (terms.on_error(), WaysOut::new(terms))
            }
            Stmt::Local(local) => {
                let mut ways = WaysOut::new(terms);
                ways.visit_local(local);
                (Exit::Continues, ways)
            }
            Stmt::Macro(_) | Stmt::Item(_) => (Exit::Continues, WaysOut::new(terms)),
        };
        match exit {
            Exit::Rejects if may_leave_earlier => return Exit::Unproven,
            Exit::Rejects => return Exit::Rejects,
            Exit::Succeeds if unproven => return Exit::Unproven,
            Exit::Succeeds => return Exit::Succeeds,
            Exit::Unproven | Exit::Continues => {
                may_leave_earlier |= ways.any;
                unproven |= ways.unproven || exit == Exit::Unproven;
            }
        }
    }
    if unproven {
        Exit::Unproven
    } else {
        Exit::Continues
    }
}

struct WaysOut {
    any: bool,
    unproven: bool,
    loops: usize,
    terms: Terms,
}

impl WaysOut {
    fn new(terms: Terms) -> WaysOut {
        WaysOut {
            any: false,
            unproven: false,
            loops: 0,
            terms,
        }
    }
}

fn ways_out(e: &Expr, terms: Terms) -> WaysOut {
    let mut ways = WaysOut::new(terms);
    ways.visit_expr(e);
    ways
}

impl<'ast> Visit<'ast> for WaysOut {
    fn visit_expr_return(&mut self, node: &'ast syn::ExprReturn) {
        match returned_value_exit(node.expr.as_deref(), self.terms) {
            Exit::Rejects => {}
            Exit::Unproven => {
                self.any = true;
                self.unproven = true;
            }
            Exit::Succeeds | Exit::Continues => self.any = true,
        }
    }
    fn visit_expr_try(&mut self, node: &'ast syn::ExprTry) {
        self.any |= !self.terms.an_error_rejects;
        syn::visit::visit_expr_try(self, node);
    }
    fn visit_expr_for_loop(&mut self, node: &'ast syn::ExprForLoop) {
        self.loops += 1;
        syn::visit::visit_expr_for_loop(self, node);
        self.loops -= 1;
    }
    fn visit_expr_while(&mut self, node: &'ast syn::ExprWhile) {
        self.loops += 1;
        syn::visit::visit_expr_while(self, node);
        self.loops -= 1;
    }
    fn visit_expr_loop(&mut self, node: &'ast syn::ExprLoop) {
        self.loops += 1;
        syn::visit::visit_expr_loop(self, node);
        self.loops -= 1;
    }
    fn visit_expr_break(&mut self, node: &'ast syn::ExprBreak) {
        self.any |= self.loops == 0 || node.label.is_some();
    }
    fn visit_expr_continue(&mut self, node: &'ast syn::ExprContinue) {
        self.any |= self.loops == 0 || node.label.is_some();
    }
    fn visit_expr_closure(&mut self, _: &'ast syn::ExprClosure) {}
    fn visit_expr_async(&mut self, _: &'ast syn::ExprAsync) {}
    fn visit_item(&mut self, _: &'ast syn::Item) {}
}

fn every_early_answer_is(block: &Block, answer: bool) -> bool {
    let mut ways = WaysOut::new(Terms {
        rejecting_answer: Some(answer),
        ..Terms::ERRORS
    });
    ways.visit_block(block);
    !ways.any
}

struct Collector<'e> {
    outcomes: Outcomes,
    locals: BTreeMap<String, Option<&'e Expr>>,
    nested: usize,
}

impl<'e> Collector<'e> {
    fn new(terms: Terms, top_level: &'e [Stmt]) -> Collector<'e> {
        let mut locals: BTreeMap<String, Option<&'e Expr>> = BTreeMap::new();
        for stmt in top_level {
            if let Stmt::Local(local) = stmt {
                let (pat, init) = (&local.pat, local.init.as_ref());
                let pat = match pat {
                    Pat::Type(t) => &*t.pat,
                    other => other,
                };
                if let Pat::Ident(name) = pat {
                    let value = init
                        .filter(|_| name.mutability.is_none())
                        .map(|init| &*init.expr);
                    locals
                        .entry(name.ident.to_string())
                        .and_modify(|seen| *seen = None)
                        .or_insert(value);
                }
            }
        }
        Collector {
            outcomes: Outcomes {
                terms,
                inline_ifs: BTreeSet::new(),
                inline_macros: BTreeSet::new(),
                returned_ifs: BTreeSet::new(),
                propagated_calls: BTreeSet::new(),
                bool_calls: BTreeMap::new(),
            },
            locals,
            nested: 0,
        }
    }

    fn propagate(&mut self, value: &'e Expr, may_be_a_local: bool) {
        match peel(value) {
            Expr::Call(c) => {
                self.outcomes.propagated_calls.insert(id(c));
            }
            Expr::MethodCall(m) => {
                self.outcomes.propagated_calls.insert(id(m));
                let keeps_the_error = [
                    "map",
                    "map_err",
                    "and",
                    "and_then",
                    "inspect",
                    "inspect_err",
                ];
                if keeps_the_error.iter().any(|name| m.method == name) {
                    self.propagate(&m.receiver, may_be_a_local);
                }
            }
            Expr::If(i) => {
                self.outcomes.returned_ifs.insert(id(i));
                self.propagate_block(&i.then_branch);
                if let Some((_, other)) = &i.else_branch {
                    self.propagate(other, false);
                }
            }
            Expr::Match(m) => {
                for arm in &m.arms {
                    self.propagate(&arm.body, false);
                }
                self.passes_error_through(m, true);
            }
            Expr::Block(b) => self.propagate_block(&b.block),
            Expr::Unsafe(b) => self.propagate_block(&b.block),
            Expr::Path(p) if may_be_a_local => {
                let local = p
                    .path
                    .get_ident()
                    .and_then(|name| self.locals.remove(&name.to_string()));
                if let Some(Some(init)) = local {
                    self.propagate(init, false);
                }
            }
            _ => {}
        }
    }

    fn propagate_block(&mut self, block: &'e Block) {
        if let Some(Stmt::Expr(tail, None)) = block.stmts.last() {
            self.propagate(tail, false);
        }
    }

    fn passes_error_through(&mut self, node: &'e syn::ExprMatch, is_returned: bool) {
        let mut errors = node.arms.iter().filter(|arm| !is_pattern(&arm.pat, "Ok"));
        let terms = self.outcomes.terms;
        let all_reject = errors.clone().next().is_some()
            && errors.all(|arm| expr_exit(&arm.body, is_returned, terms) == Exit::Rejects);
        if all_reject {
            self.propagate(&node.expr, self.nested == 0);
        }
    }

    fn require(&mut self, condition: &'e Expr, want: bool) {
        match peel(condition) {
            Expr::Unary(u) if matches!(u.op, syn::UnOp::Not(_)) => self.require(&u.expr, !want),
            Expr::Binary(b)
                if matches!(
                    (&b.op, want),
                    (syn::BinOp::And(_), true) | (syn::BinOp::Or(_), false)
                ) =>
            {
                self.require(&b.left, want);
                self.require(&b.right, want);
            }
            Expr::Call(c) => {
                self.outcomes.bool_calls.insert(id(c), want);
            }
            Expr::If(i) => {
                self.outcomes.returned_ifs.insert(id(i));
            }
            Expr::Path(p) if self.nested == 0 => {
                let Some(name) = p.path.get_ident().map(ToString::to_string) else {
                    return;
                };
                if let Some(Some(init)) = self.locals.remove(&name) {
                    if !matches!(peel(init), Expr::If(_)) {
                        self.require(init, want);
                    }
                    self.locals.insert(name, Some(init));
                }
            }
            Expr::MethodCall(m)
                if (m.method == "is_err" && !want) || (m.method == "is_ok" && want) =>
            {
                self.propagate(&m.receiver, self.nested == 0);
            }
            Expr::Let(l) if is_pattern(&l.pat, if want { "Ok" } else { "Err" }) => {
                let catches_every_error = want || takes_anything(&l.pat);
                if catches_every_error {
                    self.propagate(&l.expr, self.nested == 0);
                }
            }
            _ => {}
        }
    }
}

fn is_pattern(pat: &Pat, name: &str) -> bool {
    matches!(pat, Pat::TupleStruct(t)
        if t.path.segments.last().is_some_and(|s| s.ident == name))
}

fn takes_anything(pat: &Pat) -> bool {
    matches!(pat, Pat::TupleStruct(t) if t.elems.iter().all(|inner| {
        matches!(inner, Pat::Wild(_)) || matches!(inner, Pat::Ident(i) if i.subpat.is_none())
    }))
}

impl<'e> Visit<'e> for Collector<'e> {
    fn visit_block(&mut self, node: &'e Block) {
        self.nested += 1;
        syn::visit::visit_block(self, node);
        self.nested -= 1;
    }

    fn visit_arm(&mut self, node: &'e syn::Arm) {
        self.nested += 1;
        syn::visit::visit_arm(self, node);
        self.nested -= 1;
    }

    fn visit_expr_try(&mut self, node: &'e syn::ExprTry) {
        if self.outcomes.terms.an_error_rejects {
            self.propagate(&node.expr, self.nested == 0);
        }
        syn::visit::visit_expr_try(self, node);
    }

    fn visit_expr_return(&mut self, node: &'e syn::ExprReturn) {
        if let Some(value) = &node.expr
            && self.outcomes.terms.an_error_rejects
        {
            self.propagate(value, self.nested == 0);
        }
        syn::visit::visit_expr_return(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'e syn::ExprMethodCall) {
        if node.method == "unwrap" || node.method == "expect" {
            self.propagate(&node.receiver, self.nested == 0);
        }
        syn::visit::visit_expr_method_call(self, node);
    }

    fn visit_expr_if(&mut self, node: &'e ExprIf) {
        self.outcomes.inline_ifs.insert(id(node));
        if let Needed::Condition(want) = self.outcomes.needed(node) {
            self.require(&node.cond, want);
        }
        syn::visit::visit_expr_if(self, node);
    }

    fn visit_expr_match(&mut self, node: &'e syn::ExprMatch) {
        self.passes_error_through(node, false);
        syn::visit::visit_expr_match(self, node);
    }

    fn visit_local(&mut self, node: &'e syn::Local) {
        if let Some(init) = &node.init
            && let Some((_, diverge)) = &init.diverge
            && is_pattern(&node.pat, "Ok")
            && expr_exit(diverge, false, self.outcomes.terms) == Exit::Rejects
        {
            self.propagate(&init.expr, self.nested == 0);
        }
        syn::visit::visit_local(self, node);
    }

    fn visit_macro(&mut self, node: &'e syn::Macro) {
        self.outcomes.inline_macros.insert(id(node));
    }

    fn visit_expr_closure(&mut self, _: &'e syn::ExprClosure) {}
    fn visit_expr_async(&mut self, _: &'e syn::ExprAsync) {}
    fn visit_item(&mut self, _: &'e syn::Item) {}
}

pub(crate) fn unproven_reason(check: &str) -> String {
    format!(
        "a failed `{check}` is not proven to reject the instruction; it is not listed as a check"
    )
}

pub(crate) fn drop_repeated(unknowns: &mut Vec<Unknown>, known: usize) {
    let added = unknowns.split_off(known);
    for unknown in added {
        if !unknowns.contains(&unknown) {
            unknowns.push(unknown);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn needed_in(function: &str, returns: Returns, demand: Demand) -> Vec<Needed> {
        struct Ifs<'o>(&'o Outcomes, Vec<Needed>);
        impl<'ast> Visit<'ast> for Ifs<'_> {
            fn visit_expr_if(&mut self, node: &'ast ExprIf) {
                self.1.push(self.0.needed(node));
                syn::visit::visit_expr_if(self, node);
            }
        }
        let block: Block = syn::parse_str(function).unwrap();
        let outcomes = Outcomes::of_function(&block, returns, demand);
        let mut ifs = Ifs(&outcomes, Vec::new());
        ifs.visit_block(&block);
        ifs.1
    }

    fn demands_in(function: &str) -> Vec<Demand> {
        demands_when(function, Demand::NoError)
    }

    fn demands_when(function: &str, demand: Demand) -> Vec<Demand> {
        struct Calls<'o>(&'o Outcomes, Vec<Demand>);
        impl<'ast> Visit<'ast> for Calls<'_> {
            fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
                if calls(&Expr::Call(node.clone()), "chk") {
                    self.1.push(self.0.demand_on(node));
                }
                syn::visit::visit_expr_call(self, node);
            }
        }
        let block: Block = syn::parse_str(function).unwrap();
        let outcomes = Outcomes::of_function(&block, Returns::Value, demand);
        let mut found = Calls(&outcomes, Vec::new());
        found.visit_block(&block);
        found.1
    }

    const REJECTED: Needed = Needed::Condition(false);

    #[test]
    fn an_exit_code_rejects_only_when_it_is_known_to_be_an_error() {
        for (value, needed) in [
            ("1", REJECTED),
            ("e.into()", REJECTED),
            ("u64::from(e)", REJECTED),
            ("0", Needed::Nothing),
            ("SUCCESS", Needed::Nothing),
            ("CODE", Needed::Unproven),
            ("run(x)", Needed::Unproven),
        ] {
            let body = format!("{{ if a != b {{ return {value}; }} 0 }}");
            assert_eq!(
                needed_in(&body, Returns::ExitCode, Demand::NoError),
                [needed],
                "{value}"
            );
        }
    }

    #[test]
    fn an_error_inside_a_closure_does_not_reject_the_function() {
        let body = "{ let f = || { if a != b { return Err(E); } Ok(()) }; Ok(()) }";
        assert_eq!(
            needed_in(body, Returns::Value, Demand::NoError),
            [Needed::Unproven]
        );
        let body = "{ let f = || { if a != b { panic!(); } }; Ok(()) }";
        assert_eq!(needed_in(body, Returns::Value, Demand::NoError), [REJECTED]);
    }

    #[test]
    fn a_question_mark_before_a_panic_leaves_when_errors_are_dropped() {
        let body = "{ if a != b { read()?; panic!(); } Ok(()) }";
        assert_eq!(needed_in(body, Returns::Value, Demand::NoError), [REJECTED]);
        assert_eq!(
            needed_in(body, Returns::Value, Demand::Nothing),
            [Needed::Unproven]
        );
    }

    #[test]
    fn an_error_value_rejects_only_where_the_function_returns_it() {
        let returned = "{ if a != b { Err(E) } else { Ok(()) } }";
        assert_eq!(
            needed_in(returned, Returns::Value, Demand::NoError),
            [REJECTED]
        );
        let kept = "{ let r = if a != b { Err(E) } else { Ok(()) }; use_it(r); Ok(()) }";
        assert_eq!(
            needed_in(kept, Returns::Value, Demand::NoError),
            [Needed::Nothing]
        );
    }

    #[test]
    fn a_result_kept_in_a_local_is_followed_only_when_the_local_is_certain() {
        for (body, demand) in [
            ("{ let r = chk(a); r?; Ok(()) }", Demand::NoError),
            ("{ let r = chk(a); r }", Demand::NoError),
            ("{ let r = chk(a); let r = other(a); r }", Demand::Nothing),
            ("{ let mut r = chk(a); r = Ok(()); r }", Demand::Nothing),
            (
                "{ let r = chk(a); if late { r?; } Ok(()) }",
                Demand::Nothing,
            ),
            (
                "{ let r = chk(a); if late { return r; } Ok(()) }",
                Demand::Nothing,
            ),
            (
                "{ let a = b; let b = a; if !a { return Err(E); } chk(a) }",
                Demand::NoError,
            ),
        ] {
            assert_eq!(demands_in(body), [demand], "{body}");
        }
    }

    #[test]
    fn every_error_arm_must_reject() {
        for (arms, demand) in [
            ("Ok(v) => v, Err(e) => return Err(e)", Demand::NoError),
            (
                "Ok(v) => v, Err(X) => 0, Err(e) => return Err(e)",
                Demand::Nothing,
            ),
            ("Ok(v) => v, _ => 0", Demand::Nothing),
        ] {
            let body = format!("{{ let v = match chk(a) {{ {arms} }}; Ok(v) }}");
            assert_eq!(demands_in(&body), [demand], "{arms}");
        }
    }

    #[test]
    fn a_condition_that_only_partly_requires_an_answer_does_not_count() {
        for (condition, demand) in [
            ("!chk(a)", Demand::Answer(true)),
            ("chk(a)", Demand::Answer(false)),
            ("!chk(a) || late", Demand::Answer(true)),
            ("!chk(a) && late", Demand::Nothing),
            ("!(chk(a) && late)", Demand::Answer(true)),
        ] {
            let body = format!("{{ if {condition} {{ return Err(E); }} Ok(()) }}");
            assert_eq!(demands_in(&body), [demand], "{condition}");
        }
    }

    fn assert_needed(cases: &[(&str, &[Needed])]) {
        for (branch, needed) in cases {
            let body = format!("{{ if a != b {{ {branch} }} Ok(()) }}");
            assert_eq!(
                needed_in(&body, Returns::Value, Demand::NoError),
                *needed,
                "{branch}"
            );
        }
    }

    #[test]
    fn a_return_type_is_nothing_only_when_it_is_the_empty_tuple() {
        for (signature, returns) in [
            ("fn f()", Returns::Nothing),
            ("fn f() -> ()", Returns::Nothing),
            ("fn f() -> (u8, u8)", Returns::Value),
            ("fn f() -> bool", Returns::Bool),
            ("fn f() -> u64", Returns::Value),
        ] {
            let signature: syn::Signature = syn::parse_str(signature).unwrap();
            assert_eq!(Returns::of(&signature), returns);
        }
    }

    #[test]
    fn an_exit_code_method_other_than_into_proves_nothing() {
        let body = "{ if a != b { return e.code(); } 0 }";
        assert_eq!(
            needed_in(body, Returns::ExitCode, Demand::NoError),
            [Needed::Unproven]
        );
    }

    #[test]
    fn a_returned_value_rejects_only_when_it_is_known_to_be_an_error() {
        assert_needed(&[
            ("return ();", &[Needed::Nothing]),
            ("return Ok(());", &[Needed::Nothing]),
            ("return (x, y);", &[Needed::Unproven]),
            ("return format!(\"x\");", &[Needed::Unproven]),
            ("return Err(E).unwrap_or(0);", &[Needed::Unproven]),
            ("return read()?;", &[Needed::Unproven]),
            ("return Err(E)?;", &[REJECTED]),
            ("return panic!();", &[REJECTED]),
        ]);
    }

    #[test]
    fn a_branch_rejects_through_every_kind_of_expression() {
        assert_needed(&[
            ("unsafe { return Err(E); }", &[REJECTED]),
            ("bail!(E);", &[REJECTED]),
            ("match c { _ => bail!(E) }", &[REJECTED]),
            ("match c { _ => panic!() }", &[REJECTED]),
            ("match c { _ => msg!(x) }", &[Needed::Nothing]),
            ("read()?;", &[Needed::Nothing]),
            (
                "if c { return Err(E); } else { return Err(F); }",
                &[REJECTED, Needed::Nothing],
            ),
            (
                "match c { X => return Err(E), Y => return Err(F) }",
                &[REJECTED],
            ),
            (
                "match c { X => return Err(E), Y => () }",
                &[Needed::Nothing],
            ),
        ]);
    }

    #[test]
    fn an_error_macro_with_braces_rejects_only_as_the_returned_value() {
        let body = "{ if a != b { err! { E } } else { Ok(()) } }";
        assert_eq!(needed_in(body, Returns::Value, Demand::NoError), [REJECTED]);
        assert_needed(&[("err! { E }", &[Needed::Nothing])]);
    }

    #[test]
    fn a_returned_match_that_errors_in_some_arms_is_like_a_nested_if() {
        for (branch, needed) in [
            (
                "match c { X => Err(E), Y => Ok(()) }",
                vec![Needed::Nothing],
            ),
            (
                "if c { Err(E) } else { Ok(()) }",
                vec![Needed::Nothing, REJECTED],
            ),
        ] {
            let body = format!("{{ if a != b {{ {branch} }} else {{ Ok(()) }} }}");
            assert_eq!(
                needed_in(&body, Returns::Value, Demand::NoError)[0],
                needed[0],
                "{branch}"
            );
        }
    }

    #[test]
    fn a_way_out_before_the_end_of_a_branch_is_not_forgotten() {
        for branch in [
            "if c { return other(); } return Ok(());",
            "if c { return other(); } return Err(E);",
            "let x = if c { return other(); } else { 1 };",
            "for i in x { return other(); } return Err(E);",
            "while c { return other(); } return Err(E);",
            "loop { return other(); } return Err(E);",
            "if c { break; } return Err(E);",
            "if c { continue; } return Err(E);",
            "if c { for i in x {} break; } return Err(E);",
            "if c { while d {} break; } return Err(E);",
            "if c { loop {} break; } return Err(E);",
            "while c { break 'outer; } return Err(E);",
            "while c { continue 'outer; } return Err(E);",
        ] {
            let body = format!("{{ 'outer: loop {{ if a != b {{ {branch} }} }} }}");
            assert_eq!(
                needed_in(&body, Returns::Value, Demand::NoError)[0],
                Needed::Unproven,
                "{branch}"
            );
        }
        for looped in ["for i in x", "while c", "loop"] {
            for leave in ["break", "continue"] {
                assert_needed(&[(
                    &format!("{looped} {{ {leave}; }} return Err(E);"),
                    &[REJECTED],
                )]);
            }
        }
    }

    #[test]
    fn a_tail_call_must_succeed_only_when_the_caller_needs_it() {
        assert_eq!(
            demands_when("{ chk(a) }", Demand::NoError),
            [Demand::NoError]
        );
        assert_eq!(
            demands_when("{ chk(a) }", Demand::Nothing),
            [Demand::Nothing]
        );
    }

    #[test]
    fn an_error_is_followed_through_what_passes_it_on() {
        for (body, demand) in [
            ("{ chk(a).map_err(f)?; Ok(()) }", Demand::NoError),
            ("{ chk(a).or(other)?; Ok(()) }", Demand::Nothing),
            ("{ match c { X => chk(a), Y => Ok(()) } }", Demand::NoError),
            ("{ unsafe { chk(a) } }", Demand::NoError),
            (
                "{ match c { X => { chk(a)?; } Y => {} } Ok(()) }",
                Demand::NoError,
            ),
        ] {
            assert_eq!(demands_in(body), [demand], "{body}");
        }
    }

    #[test]
    fn a_local_result_is_followed_to_every_top_level_use() {
        for user in [
            "match r { Ok(v) => v, Err(e) => return Err(e) };",
            "if r.is_err() { return Err(E); }",
            "if let Err(e) = r { return Err(e); }",
            "let Ok(v) = r else { return Err(E); };",
            "r.unwrap();",
            "{ other(); } r?;",
            "match c { X => 1, _ => 2 }; r?;",
        ] {
            let body = format!("{{ let r = chk(a); {user} Ok(()) }}");
            assert_eq!(demands_in(&body), [Demand::NoError], "{user}");
        }
        let nested = "{ let r = chk(a); if late { if !r { return Err(E); } } Ok(()) }";
        assert_eq!(demands_in(nested), [Demand::Nothing]);
    }

    #[test]
    fn a_test_of_a_result_requires_success_only_when_failure_rejects() {
        for (condition, demand) in [
            ("chk(a).is_err()", Demand::NoError),
            ("!chk(a).is_ok()", Demand::NoError),
            ("chk(a).is_ok()", Demand::Nothing),
            ("!chk(a).is_err()", Demand::Nothing),
            ("chk(a).is_late()", Demand::Nothing),
            ("*chk(a)", Demand::Nothing),
            ("let Err(e) = chk(a)", Demand::NoError),
            ("let Some(x) = chk(a)", Demand::Nothing),
        ] {
            let body = format!("{{ if {condition} {{ return Err(E); }} Ok(()) }}");
            assert_eq!(demands_in(&body), [demand], "{condition}");
        }
    }
}
