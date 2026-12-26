pub(crate) fn is_div_method(name: &str) -> bool {
    matches!(
        name,
        "checked_div" | "saturating_div" | "wrapping_div" | "div_euclid" | "checked_rem"
    )
}

pub(crate) fn is_mul_method(name: &str) -> bool {
    matches!(name, "checked_mul" | "saturating_mul" | "wrapping_mul")
}

pub(crate) fn is_wrapper_method(name: &str) -> bool {
    matches!(
        name,
        "ok_or" | "ok_or_else" | "unwrap" | "expect" | "unwrap_or" | "unwrap_or_else"
    )
}

pub(crate) fn is_quotient(e: &syn::Expr) -> bool {
    use syn::Expr;
    match e {
        Expr::Binary(b) => {
            matches!(b.op, syn::BinOp::Div(_) | syn::BinOp::Rem(_))
        }
        Expr::Paren(p) => is_quotient(&p.expr),
        Expr::Group(g) => is_quotient(&g.expr),
        Expr::Try(t) => is_quotient(&t.expr),
        Expr::Reference(r) => is_quotient(&r.expr),
        Expr::Unary(u) => is_quotient(&u.expr),
        Expr::MethodCall(m) => {
            let name = m.method.to_string();
            is_div_method(&name) || (is_wrapper_method(&name) && is_quotient(&m.receiver))
        }
        _ => false,
    }
}

pub(crate) fn quotient_in_text(text: &str) -> bool {
    syn::parse_str::<syn::Expr>(text)
        .map(|e| is_quotient(&e))
        .unwrap_or(false)
}

fn peel(mut e: &syn::Expr) -> &syn::Expr {
    loop {
        e = match e {
            syn::Expr::Paren(p) => &p.expr,
            syn::Expr::Group(g) => &g.expr,
            _ => return e,
        };
    }
}

fn is_signer_read(e: &syn::Expr) -> Option<&syn::Expr> {
    match peel(e) {
        syn::Expr::Field(f) if matches!(&f.member, syn::Member::Named(i) if i == "is_signer") => {
            Some(&f.base)
        }
        syn::Expr::MethodCall(m) if m.method == "is_signer" && m.args.is_empty() => {
            Some(&m.receiver)
        }
        _ => None,
    }
}

fn bool_lit(e: &syn::Expr) -> Option<bool> {
    match peel(e) {
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Bool(b),
            ..
        }) => Some(b.value),
        _ => None,
    }
}

fn truth_of_signer_read(e: &syn::Expr) -> Option<(&syn::Expr, bool)> {
    let e = peel(e);
    if let Some(a) = is_signer_read(e) {
        return Some((a, true));
    }
    if let syn::Expr::Unary(u) = e
        && matches!(u.op, syn::UnOp::Not(_))
        && let Some(a) = is_signer_read(&u.expr)
    {
        return Some((a, false));
    }
    if let syn::Expr::Binary(b) = e {
        let eq = matches!(b.op, syn::BinOp::Eq(_));
        let ne = matches!(b.op, syn::BinOp::Ne(_));
        if eq || ne {
            let pair = is_signer_read(&b.left)
                .and_then(|a| bool_lit(&b.right).map(|v| (a, v)))
                .or_else(|| {
                    is_signer_read(&b.right).and_then(|a| bool_lit(&b.left).map(|v| (a, v)))
                });
            if let Some((a, v)) = pair {
                return Some((a, if eq { v } else { !v }));
            }
        }
    }
    None
}

fn collect_required<'e>(e: &'e syn::Expr, want: bool, out: &mut Vec<&'e syn::Expr>) {
    let e = peel(e);
    if let Some((a, positive)) = truth_of_signer_read(e) {
        if positive == want && !out.contains(&a) {
            out.push(a);
        }
        return;
    }
    if let syn::Expr::Unary(u) = e
        && matches!(u.op, syn::UnOp::Not(_))
    {
        collect_required(&u.expr, !want, out);
        return;
    }
    if let syn::Expr::Binary(b) = e {
        match (&b.op, want) {
            (syn::BinOp::And(_), true) | (syn::BinOp::Or(_), false) => {
                collect_required(&b.left, want, out);
                collect_required(&b.right, want, out);
            }
            (syn::BinOp::Or(_), true) | (syn::BinOp::And(_), false) => {
                let mut l = Vec::new();
                let mut r = Vec::new();
                collect_required(&b.left, want, &mut l);
                collect_required(&b.right, want, &mut r);
                for a in l {
                    if r.contains(&a) && !out.contains(&a) {
                        out.push(a);
                    }
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn signers_required_when(cond: &syn::Expr, want: bool) -> Vec<&syn::Expr> {
    let mut out = Vec::new();
    collect_required(cond, want, &mut out);
    out
}

fn mentions_error(tokens: &str) -> bool {
    tokens.contains("Err")
        || tokens.contains("err!")
        || tokens.contains("error!")
        || tokens.contains("bail!")
        || tokens.contains("panic!")
}

fn stmt_rejects(stmt: &syn::Stmt) -> bool {
    use quote::ToTokens;
    match stmt {
        syn::Stmt::Expr(e, _) => expr_rejects(e),
        syn::Stmt::Macro(m) => mentions_error(&m.mac.path.to_token_stream().to_string()),
        _ => false,
    }
}

fn expr_rejects(e: &syn::Expr) -> bool {
    use quote::ToTokens;
    match peel(e) {
        syn::Expr::Return(_) => true,
        syn::Expr::Block(b) => block_rejects(&b.block),
        syn::Expr::Macro(m) => mentions_error(&m.mac.path.to_token_stream().to_string()),
        syn::Expr::Try(t) => {
            expr_rejects(&t.expr) || mentions_error(&t.expr.to_token_stream().to_string())
        }
        other => {
            let t = other.to_token_stream().to_string();
            t.starts_with("Err") || t.starts_with("Err (")
        }
    }
}

pub(crate) fn block_rejects(b: &syn::Block) -> bool {
    b.stmts.iter().any(stmt_rejects)
}

pub(crate) fn branch_rejects(e: &syn::Expr) -> bool {
    match peel(e) {
        syn::Expr::Block(b) => block_rejects(&b.block),
        other => expr_rejects(other),
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Comparison<'e> {
    pub left: &'e syn::Expr,
    pub right: &'e syn::Expr,
    pub required_equal: bool,
    pub written_equal: bool,
}

pub(crate) type LocalConditions<'e> = std::collections::BTreeMap<String, &'e syn::Expr>;

pub(crate) fn collect_conditions(block: &syn::Block) -> LocalConditions<'_> {
    let mut out = LocalConditions::new();
    let mut declared = std::collections::BTreeSet::new();
    for stmt in &block.stmts {
        let syn::Stmt::Local(local) = stmt else {
            continue;
        };
        let (syn::Pat::Ident(name), Some(init)) = (&local.pat, &local.init) else {
            continue;
        };
        let id = name.ident.to_string();
        let first = declared.insert(id.clone());
        if first && name.mutability.is_none() && count_comparisons(&init.expr) > 0 {
            out.insert(id, &*init.expr);
        } else {
            out.remove(&id);
        }
    }
    out
}

fn written_comparison(e: &syn::Expr) -> Option<(&syn::Expr, &syn::Expr, bool)> {
    match e {
        syn::Expr::Binary(b) => match b.op {
            syn::BinOp::Eq(_) => Some((&b.left, &b.right, true)),
            syn::BinOp::Ne(_) => Some((&b.left, &b.right, false)),
            _ => None,
        },
        syn::Expr::MethodCall(m) if m.args.len() == 1 && m.method == "eq" => {
            Some((&m.receiver, &m.args[0], true))
        }
        syn::Expr::MethodCall(m) if m.args.len() == 1 && m.method == "ne" => {
            Some((&m.receiver, &m.args[0], false))
        }
        _ => None,
    }
}

fn block_value(b: &syn::Block) -> Option<&syn::Expr> {
    match b.stmts.last()? {
        syn::Stmt::Expr(e, None) => Some(e),
        _ => None,
    }
}

fn collect_comparisons<'e>(
    e: &'e syn::Expr,
    want: bool,
    locals: &LocalConditions<'e>,
    depth: usize,
    out: &mut Vec<Comparison<'e>>,
) {
    const MAX_CONDITION_DEPTH: usize = 64;
    if depth > MAX_CONDITION_DEPTH {
        return;
    }
    let e = peel(e);
    if let Some((left, right, written_equal)) = written_comparison(e) {
        let found = Comparison {
            left,
            right,
            required_equal: written_equal == want,
            written_equal,
        };
        if !out.contains(&found) {
            out.push(found);
        }
        return;
    }
    let mut both = |a: &'e syn::Expr, b: &'e syn::Expr| {
        collect_comparisons(a, want, locals, depth + 1, out);
        collect_comparisons(b, want, locals, depth + 1, out);
    };
    match e {
        syn::Expr::Unary(u) if matches!(u.op, syn::UnOp::Not(_)) => {
            collect_comparisons(&u.expr, !want, locals, depth + 1, out);
        }
        syn::Expr::Binary(b) => match (&b.op, want) {
            (syn::BinOp::And(_), true) | (syn::BinOp::Or(_), false) => both(&b.left, &b.right),
            (syn::BinOp::Or(_), true) | (syn::BinOp::And(_), false) => {
                let (mut l, mut r) = (Vec::new(), Vec::new());
                collect_comparisons(&b.left, want, locals, depth + 1, &mut l);
                collect_comparisons(&b.right, want, locals, depth + 1, &mut r);
                for c in l {
                    if r.contains(&c) && !out.contains(&c) {
                        out.push(c);
                    }
                }
            }
            _ => {}
        },
        // A direction-dependent `if zero_for_one { a == x } else { a == y }`
        // keeps the comparisons of both branches, as the map documents.
        syn::Expr::If(i) => {
            if let (Some(then), Some((_, other))) = (block_value(&i.then_branch), &i.else_branch) {
                both(then, other);
            }
        }
        syn::Expr::Block(b) => {
            if let Some(v) = block_value(&b.block) {
                collect_comparisons(v, want, locals, depth + 1, out);
            }
        }
        syn::Expr::Path(p) => {
            if let Some(local) = p.path.get_ident().and_then(|i| locals.get(&i.to_string())) {
                collect_comparisons(local, want, locals, depth + 1, out);
            }
        }
        _ => {}
    }
}

pub(crate) fn comparisons_required_when<'e>(
    cond: &'e syn::Expr,
    want: bool,
    locals: &LocalConditions<'e>,
) -> Vec<Comparison<'e>> {
    let mut out = Vec::new();
    collect_comparisons(cond, want, locals, 0, &mut out);
    out
}

pub(crate) fn count_comparisons(e: &syn::Expr) -> usize {
    struct Counter(usize);
    impl<'ast> syn::visit::Visit<'ast> for Counter {
        fn visit_expr(&mut self, e: &'ast syn::Expr) {
            if written_comparison(e).is_some() {
                self.0 += 1;
            }
            if let syn::Expr::If(i) = e {
                self.visit_block(&i.then_branch);
                if let Some((_, other)) = &i.else_branch {
                    self.visit_expr(other);
                }
                return;
            }
            syn::visit::visit_expr(self, e);
        }
    }
    let mut c = Counter(0);
    syn::visit::Visit::visit_expr(&mut c, e);
    c.0
}

fn macro_name(m: &syn::Macro) -> String {
    m.path
        .segments
        .last()
        .map(|s| s.ident.to_string())
        .unwrap_or_default()
}

fn is_diverging_macro(m: &syn::Macro) -> bool {
    matches!(
        macro_name(m).as_str(),
        "panic" | "unreachable" | "unimplemented" | "todo" | "bail"
    )
}

fn is_error_value_macro(m: &syn::Macro) -> bool {
    matches!(macro_name(m).as_str(), "err" | "error")
}

fn is_call_to(e: &syn::Expr, name: &str) -> bool {
    match peel(e) {
        syn::Expr::Call(c) => {
            matches!(&*c.func, syn::Expr::Path(p)
                if p.path.segments.last().is_some_and(|s| s.ident == name))
        }
        syn::Expr::MethodCall(m) => is_call_to(&m.receiver, name),
        _ => false,
    }
}

fn is_error_value(e: &syn::Expr) -> bool {
    match peel(e) {
        syn::Expr::Macro(m) => is_error_value_macro(&m.mac),
        other => is_call_to(other, "Err"),
    }
}

fn expr_aborts(e: &syn::Expr, is_value: bool) -> bool {
    match peel(e) {
        syn::Expr::Return(r) => !r.expr.as_ref().is_some_and(|v| is_call_to(v, "Ok")),
        syn::Expr::Block(b) => block_aborts(&b.block),
        syn::Expr::Macro(m) => {
            is_diverging_macro(&m.mac) || (is_value && is_error_value_macro(&m.mac))
        }
        syn::Expr::Try(t) => is_error_value(&t.expr) || expr_aborts(&t.expr, false),
        syn::Expr::If(i) => {
            block_aborts(&i.then_branch)
                && i.else_branch
                    .as_ref()
                    .is_some_and(|(_, other)| expr_aborts(other, is_value))
        }
        other => is_value && is_error_value(other),
    }
}

pub(crate) fn block_aborts(b: &syn::Block) -> bool {
    b.stmts.iter().any(|stmt| match stmt {
        syn::Stmt::Expr(e, semi) => expr_aborts(e, semi.is_none()),
        syn::Stmt::Macro(m) => {
            is_diverging_macro(&m.mac) || (m.semi_token.is_none() && is_error_value_macro(&m.mac))
        }
        _ => false,
    })
}

pub(crate) fn condition_needed_to_pass(node: &syn::ExprIf) -> Option<bool> {
    let then_aborts = block_aborts(&node.then_branch);
    let else_aborts = node
        .else_branch
        .as_ref()
        .is_some_and(|(_, e)| expr_aborts(e, true));
    match (then_aborts, else_aborts) {
        (true, false) => Some(false),
        (false, true) => Some(true),
        _ => None,
    }
}

pub(crate) fn signers_required_by_if(node: &syn::ExprIf) -> Vec<&syn::Expr> {
    if let Some(want) = condition_needed_to_pass(node) {
        return signers_required_when(&node.cond, want);
    }
    let then_rejects = block_rejects(&node.then_branch);
    let else_rejects = match &node.else_branch {
        Some((_, e)) => branch_rejects(e),
        None => false,
    };
    if then_rejects && !else_rejects {
        signers_required_when(&node.cond, false)
    } else if else_rejects && !then_rejects {
        signers_required_when(&node.cond, true)
    } else {
        Vec::new()
    }
}

fn macro_arguments(tokens: proc_macro2::TokenStream) -> Option<Vec<syn::Expr>> {
    use syn::parse::Parser;
    let parser = syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated;
    Some(parser.parse2(tokens).ok()?.into_iter().collect())
}

pub(crate) fn macro_condition(tokens: proc_macro2::TokenStream) -> Option<syn::Expr> {
    macro_arguments(tokens)?.into_iter().next()
}

pub(crate) fn macro_pair(tokens: proc_macro2::TokenStream) -> Option<(syn::Expr, syn::Expr)> {
    let mut args = macro_arguments(tokens)?.into_iter();
    Some((args.next()?, args.next()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(s: &str) -> syn::Expr {
        syn::parse_str(s).unwrap()
    }

    // R5 §3.2: the Group and Unary arms were deletable without a failing test.
    #[test]
    fn a_quotient_behind_a_negation_or_a_group_is_still_a_quotient() {
        assert!(is_quotient(&e("-(a / b)")), "unary negation is transparent");
        assert!(is_quotient(&e("!(a % b)")), "unary not is transparent");
        assert!(!is_quotient(&e("-a")), "no quotient inside");
        let group = syn::Expr::Group(syn::ExprGroup {
            attrs: Vec::new(),
            group_token: syn::token::Group::default(),
            expr: Box::new(e("a / b")),
        });
        assert!(
            is_quotient(&group),
            "an invisible group (macro substitution) is transparent"
        );
        let plain = syn::Expr::Group(syn::ExprGroup {
            attrs: Vec::new(),
            group_token: syn::token::Group::default(),
            expr: Box::new(e("a + b")),
        });
        assert!(!is_quotient(&plain));
    }

    #[test]
    fn a_top_level_division_is_a_quotient() {
        assert!(is_quotient(&e("a / b")));
        assert!(is_quotient(&e("(a / b)")));
        assert!(is_quotient(&e("a % b")));
        assert!(is_quotient(&e("(a as u128).checked_div(b as u128)")));
        assert!(is_quotient(&e("(a as u128).div_euclid(b)")));
    }

    #[test]
    fn a_division_inside_an_added_term_is_not() {
        // `price * (1 + bps / 10_000)` scales a sum, not a rounded quotient.
        assert!(!is_quotient(&e("price * (one + bps / 10_000)")));
        assert!(!is_quotient(&e("a / b + c")));
        assert!(!is_quotient(&e("a + b")));
        assert!(!is_quotient(&e("a")));
        assert!(!is_quotient(&e("(x % y > z) as u8")));
    }

    #[test]
    fn the_multiply_first_form_is_a_quotient_but_never_a_factor() {
        // `(a * b) / c` is the safe order: the multiplication happens first, so
        // the value is a quotient, but no multiplication scales that quotient.
        assert!(is_quotient(&e("a * b / c")));
        assert!(!is_quotient(&e("a * b")));
    }

    #[test]
    fn a_transparent_wrapper_keeps_the_quotient() {
        assert!(is_quotient(&e("(a / b).ok_or(E)?")));
        assert!(is_quotient(&e("(a / b).unwrap()")));
        assert!(is_quotient(&e("&(a / b)")));
        assert!(
            !is_quotient(&e("(a * b).ok_or(E)?")),
            "a product behind a wrapper is still a product"
        );
    }

    #[test]
    fn the_text_form_matches_the_ast_form_and_never_guesses() {
        assert!(quotient_in_text("(a as u128) / (b as u128)"));
        assert!(!quotient_in_text("x % y > U256 :: default ()"));
        assert!(!quotient_in_text("not rust at all ("));
    }

    #[test]
    fn the_method_lists_are_closed() {
        assert!(is_div_method("checked_div"));
        assert!(!is_div_method("checked_mul"));
        assert!(is_mul_method("saturating_mul"));
        assert!(!is_mul_method("saturating_div"));
        assert!(is_wrapper_method("ok_or"));
        assert!(!is_wrapper_method("checked_add"));
    }

    fn group(inner: syn::Expr) -> syn::Expr {
        syn::Expr::Group(syn::ExprGroup {
            attrs: Vec::new(),
            group_token: syn::token::Group::default(),
            expr: Box::new(inner),
        })
    }

    fn required(cond: &str, want: bool) -> Vec<String> {
        signers_required_when(&e(cond), want)
            .iter()
            .map(|x| quote::quote!(#x).to_string().replace(' ', ""))
            .collect()
    }

    fn stmt(src: &str) -> syn::Stmt {
        syn::parse_str(src).unwrap()
    }

    #[test]
    fn signer_reads_are_seen_through_parentheses_and_groups() {
        let paren = e("(a.is_signer)");
        assert!(is_signer_read(&paren).is_some());
        let grouped = group(e("a.is_signer"));
        assert!(is_signer_read(&grouped).is_some());
        let grouped_call = group(e("a.is_signer()"));
        assert!(is_signer_read(&grouped_call).is_some());
        assert_eq!(bool_lit(&e("(true)")), Some(true));
        assert_eq!(bool_lit(&group(e("false"))), Some(false));
    }

    #[test]
    fn only_is_signer_fields_and_zero_argument_is_signer_calls_are_signer_reads() {
        assert!(is_signer_read(&e("a.is_signer")).is_some());
        assert!(is_signer_read(&e("a.is_signer()")).is_some());
        assert!(is_signer_read(&e("a.is_writable")).is_none());
        assert!(is_signer_read(&e("a.lamports")).is_none());
        assert!(is_signer_read(&e("a.is_writable()")).is_none());
        assert!(is_signer_read(&e("a.is_signer(x)")).is_none());
        assert!(is_signer_read(&e("a.key()")).is_none());
        assert!(is_signer_read(&e("a")).is_none());
    }

    #[test]
    fn bool_lit_reads_only_boolean_literals() {
        assert_eq!(bool_lit(&e("true")), Some(true));
        assert_eq!(bool_lit(&e("false")), Some(false));
        assert_eq!(bool_lit(&e("1")), None);
        assert_eq!(bool_lit(&e("flag")), None);
    }

    #[test]
    fn signer_comparisons_with_bool_literals_carry_their_polarity() {
        let t = |src: &str| truth_of_signer_read(&e(src)).map(|(_, v)| v);
        assert_eq!(t("a.is_signer"), Some(true));
        assert_eq!(t("!a.is_signer"), Some(false));
        assert_eq!(t("a.is_signer == true"), Some(true));
        assert_eq!(t("a.is_signer == false"), Some(false));
        assert_eq!(t("a.is_signer != false"), Some(true));
        assert_eq!(t("a.is_signer != true"), Some(false));
        assert_eq!(t("true == a.is_signer"), Some(true));
        assert_eq!(t("false != a.is_signer()"), Some(true));
        assert_eq!(t("a.is_signer < true"), None);
        assert_eq!(t("a.is_signer == flag"), None);
    }

    #[test]
    fn required_signers_follow_conjunction_disjunction_and_negation() {
        assert_eq!(required("a.is_signer", true), ["a"]);
        assert_eq!(required("a.is_signer", false), Vec::<String>::new());
        assert_eq!(required("!a.is_signer", false), ["a"]);
        assert_eq!(required("!(a.is_signer)", false), ["a"]);
        assert_eq!(required("!!a.is_signer", true), ["a"]);
        assert_eq!(required("a.is_signer && b.is_signer", true), ["a", "b"]);
        assert_eq!(required("!a.is_signer && !a.is_signer", false), ["a"]);
        assert_eq!(
            required("!a.is_signer && !b.is_signer", false),
            Vec::<String>::new()
        );
        assert_eq!(
            required("a.is_signer || b.is_signer", true),
            Vec::<String>::new()
        );
        assert_eq!(
            required("a.is_signer || (a.is_signer && b.is_signer)", true),
            ["a"]
        );
        assert_eq!(
            required("(!a.is_signer || b.is_signer) && !a.is_signer", false),
            ["a"]
        );
        assert_eq!(required("a.is_signer || a.is_signer", true), ["a"]);
        assert_eq!(required("a.key() == b.key()", true), Vec::<String>::new());
    }

    #[test]
    fn every_error_form_counts_as_a_rejection() {
        assert!(mentions_error("return Err (E)"));
        assert!(mentions_error("err!(E)"));
        assert!(mentions_error("error!(E)"));
        assert!(mentions_error("bail!(E)"));
        assert!(mentions_error("panic!(E)"));
        assert!(!mentions_error("Ok (())"));
        assert!(!mentions_error("msg ! (x)"));

        assert!(!stmt_rejects(&stmt("err!(E);")));
        assert!(!stmt_rejects(&stmt("panic!(\"x\");")));
        assert!(stmt_rejects(&stmt("return Err(E.into());")));
        assert!(!stmt_rejects(&stmt("bail!(E);")));
        assert!(!stmt_rejects(&stmt("msg!(\"x\");")));
        assert!(!stmt_rejects(&stmt("let x = 1;")));

        assert!(expr_rejects(&e("return Err(E)")));
        assert!(expr_rejects(&e("{ return Err(E); }")));
        assert!(expr_rejects(&e("Err(E)")));
        assert!(expr_rejects(&e("Err(E)?")));
        assert!(expr_rejects(&e("convert(Err(E))?")));
        assert!(!expr_rejects(&e("check(a)?")));
        assert!(!expr_rejects(&e("Ok(())")));
        assert!(!expr_rejects(&e("{ x += 1; }")));

        assert!(block_rejects(
            &syn::parse_str("{ let x = 1; return Err(E); }").unwrap()
        ));
        assert!(!block_rejects(
            &syn::parse_str("{ let x = 1; x += 1; }").unwrap()
        ));
        assert!(branch_rejects(&e("{ return Err(E); }")));
        assert!(branch_rejects(&e("return Err(E)")));
        assert!(!branch_rejects(&e("{ x += 1; }")));
        assert!(!branch_rejects(&e("x += 1")));
    }

    fn if_required(src: &str) -> Vec<String> {
        let node: syn::ExprIf = syn::parse_str(src).unwrap();
        signers_required_by_if(&node)
            .iter()
            .map(|x| quote::quote!(#x).to_string().replace(' ', ""))
            .collect()
    }

    #[test]
    fn an_if_requires_a_signer_only_when_exactly_one_branch_rejects() {
        assert_eq!(if_required("if !a.is_signer { return Err(E); }"), ["a"]);
        assert_eq!(
            if_required("if a.is_signer { x += 1; } else { return Err(E); }"),
            ["a"]
        );
        assert_eq!(
            if_required("if a.is_signer { return Err(E); }"),
            Vec::<String>::new()
        );
        assert_eq!(
            if_required("if !a.is_signer { return Err(E); } else { return Err(E); }"),
            Vec::<String>::new()
        );
        assert_eq!(
            if_required("if !a.is_signer { x += 1; }"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_macro_statement_rejects_only_when_its_path_names_an_error() {
        assert!(stmt_rejects(&stmt("Err!(E);")));
        assert!(stmt_rejects(&stmt("return_Err!(E);")));
        assert!(!stmt_rejects(&stmt("msg!(x);")));
        assert!(expr_rejects(&e("Err!(E)")));
        assert!(!expr_rejects(&e("msg!(x)")));
    }

    #[test]
    fn a_question_mark_rejects_when_either_side_names_an_error() {
        assert!(expr_rejects(&e("Err(E)?")));
        assert!(expr_rejects(&e("wrap(Err(E))?")));
        assert!(!expr_rejects(&e("maybe(x)?")));
    }

    #[test]
    fn an_error_path_without_a_call_is_still_a_rejection() {
        assert!(expr_rejects(&e("Err")));
        assert!(expr_rejects(&e("Err::<E>(x)")));
        assert!(!expr_rejects(&e("Ok")));
    }
}
