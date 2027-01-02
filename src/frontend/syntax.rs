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

#[cfg(feature = "experimental")]
pub(crate) fn quotient_in_text(text: &str) -> bool {
    syn::parse_str::<syn::Expr>(text)
        .map(|e| is_quotient(&e))
        .unwrap_or(false)
}

pub(crate) fn peel(mut e: &syn::Expr) -> &syn::Expr {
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

#[cfg(feature = "experimental")]
fn mentions_error(tokens: &str) -> bool {
    tokens.contains("Err")
        || tokens.contains("err!")
        || tokens.contains("error!")
        || tokens.contains("bail!")
        || tokens.contains("panic!")
}

#[cfg(feature = "experimental")]
fn stmt_rejects(stmt: &syn::Stmt) -> bool {
    use quote::ToTokens;
    match stmt {
        syn::Stmt::Expr(e, _) => expr_rejects(e),
        syn::Stmt::Macro(m) => mentions_error(&m.mac.path.to_token_stream().to_string()),
        _ => false,
    }
}

#[cfg(feature = "experimental")]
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

#[cfg(feature = "experimental")]
pub(crate) fn block_rejects(b: &syn::Block) -> bool {
    b.stmts.iter().any(stmt_rejects)
}

#[cfg(feature = "experimental")]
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

pub(crate) fn macro_name(m: &syn::Macro) -> String {
    m.path
        .segments
        .last()
        .map(|s| s.ident.to_string())
        .unwrap_or_default()
}

pub(crate) fn macro_arguments(tokens: proc_macro2::TokenStream) -> Option<Vec<syn::Expr>> {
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

    #[cfg(feature = "experimental")]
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

    #[cfg(feature = "experimental")]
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

    #[cfg(feature = "experimental")]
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

    #[cfg(feature = "experimental")]
    fn if_required(src: &str) -> Vec<String> {
        let node: syn::ExprIf = syn::parse_str(src).unwrap();
        crate::frontend::rejection::condition_needed(&node)
            .map(|want| signers_required_when(&node.cond, want))
            .unwrap_or_default()
            .iter()
            .map(|x| quote::quote!(#x).to_string().replace(' ', ""))
            .collect()
    }

    #[cfg(feature = "experimental")]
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

    #[cfg(feature = "experimental")]
    #[test]
    fn a_macro_statement_rejects_only_when_its_path_names_an_error() {
        assert!(stmt_rejects(&stmt("Err!(E);")));
        assert!(stmt_rejects(&stmt("return_Err!(E);")));
        assert!(!stmt_rejects(&stmt("msg!(x);")));
        assert!(expr_rejects(&e("Err!(E)")));
        assert!(!expr_rejects(&e("msg!(x)")));
    }

    #[cfg(feature = "experimental")]
    #[test]
    fn a_question_mark_rejects_when_either_side_names_an_error() {
        assert!(expr_rejects(&e("Err(E)?")));
        assert!(expr_rejects(&e("wrap(Err(E))?")));
        assert!(!expr_rejects(&e("maybe(x)?")));
    }

    #[cfg(feature = "experimental")]
    #[test]
    fn an_error_path_without_a_call_is_still_a_rejection() {
        assert!(expr_rejects(&e("Err")));
        assert!(expr_rejects(&e("Err::<E>(x)")));
        assert!(!expr_rejects(&e("Ok")));
    }

    fn required_with(condition: &str, locals: &[(&str, &str)]) -> Vec<String> {
        let condition = e(condition);
        let values: Vec<(String, syn::Expr)> = locals
            .iter()
            .map(|(name, value)| (name.to_string(), e(value)))
            .collect();
        let locals = values.iter().map(|(n, v)| (n.clone(), v)).collect();
        comparisons_required_when(&condition, true, &locals)
            .iter()
            .map(|c| {
                let op = if c.required_equal { "==" } else { "!=" };
                format!(
                    "{}{op}{}",
                    quote::ToTokens::to_token_stream(c.left),
                    quote::ToTokens::to_token_stream(c.right)
                )
            })
            .collect()
    }

    fn nested(times: usize, wrap: impl Fn(&str) -> String) -> String {
        (0..times).fold("a == b".to_string(), |inner, _| wrap(&inner))
    }

    #[test]
    fn a_condition_is_followed_to_the_depth_cap_and_no_further() {
        const DEEPEST: usize = 64;
        let wraps: [fn(&str) -> String; 6] = [
            |inner| format!("({inner}) && c"),
            |inner| format!("c && ({inner})"),
            |inner| format!("({inner}) || a == b"),
            |inner| format!("a == b || ({inner})"),
            |inner| format!("!!({inner})"),
            |inner| format!("{{ {inner} }}"),
        ];
        for (at, wrap) in wraps.iter().enumerate() {
            let levels = if at == 4 { DEEPEST / 2 } else { DEEPEST };
            assert_eq!(required_with(&nested(levels, wrap), &[]), ["a==b"], "{at}");
            assert!(
                required_with(&nested(levels + 1, wrap), &[]).is_empty(),
                "{at}"
            );
        }
    }

    #[test]
    fn a_chain_of_locals_is_followed_to_the_depth_cap_and_no_further() {
        let chain = |length: usize| -> Vec<String> {
            let mut values: Vec<(String, String)> = (1..length)
                .map(|i| (format!("c{i}"), format!("c{}", i + 1)))
                .collect();
            values.push((format!("c{length}"), "a == b".to_string()));
            let values: Vec<(&str, &str)> = values
                .iter()
                .map(|(n, v)| (n.as_str(), v.as_str()))
                .collect();
            required_with("c1", &values)
        };
        assert_eq!(chain(64), ["a==b"]);
        assert!(chain(65).is_empty());
    }

    #[test]
    fn only_a_logical_not_reverses_a_condition() {
        assert_eq!(required_with("!(a == b)", &[]), ["a!=b"]);
        assert!(required_with("-(a == b)", &[]).is_empty());
    }

    #[test]
    fn an_or_requires_only_what_both_sides_require() {
        assert_eq!(required_with("(a == b && c == d) || a == b", &[]), ["a==b"]);
        assert!(required_with("a == b || c == d", &[]).is_empty());
    }

    #[test]
    fn only_a_local_that_holds_a_comparison_is_a_condition() {
        let block: syn::Block = syn::parse_str("{ let x = a.max(b); let y = a.ne(b); }").unwrap();
        assert_eq!(
            collect_conditions(&block).into_keys().collect::<Vec<_>>(),
            ["y"]
        );
    }

    #[test]
    fn a_macro_pair_is_its_first_two_arguments() {
        let (left, right) = macro_pair("a, b, E".parse().unwrap()).unwrap();
        assert_eq!(left, e("a"));
        assert_eq!(right, e("b"));
        assert!(macro_pair("a".parse().unwrap()).is_none());
    }
}
