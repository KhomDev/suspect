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

pub(crate) fn signers_required_by_if(node: &syn::ExprIf) -> Vec<&syn::Expr> {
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

pub(crate) fn macro_condition(tokens: proc_macro2::TokenStream) -> Option<syn::Expr> {
    use syn::parse::Parser;
    let parser = syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated;
    let args = parser.parse2(tokens).ok()?;
    args.into_iter().next()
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
}
