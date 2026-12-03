//! Shared syntax helpers over `syn` expressions.
//!
//! SX07 asks one question of an arithmetic site: is the *value* of this
//! expression a truncated quotient, so that multiplying it afterwards scales a
//! rounded number? "Contains a division somewhere" is not that question — in
//! `price * (1 + bps / 10_000)` the division is inside an added term, and the
//! product is not scaling a quotient. The helpers below answer the precise
//! question, for an AST (a frontend) and for recorded token text (a generator).

/// A method that divides (and therefore truncates).
pub(crate) fn is_div_method(name: &str) -> bool {
    matches!(
        name,
        "checked_div" | "saturating_div" | "wrapping_div" | "div_euclid" | "checked_rem"
    )
}

/// A method that multiplies, for the divide-before-multiply shape.
pub(crate) fn is_mul_method(name: &str) -> bool {
    matches!(name, "checked_mul" | "saturating_mul" | "wrapping_mul")
}

/// A method that passes its receiver's value through unchanged: `x.checked_div(d)
/// .ok_or(E)?.checked_mul(m)` still scales the quotient, and the `?`/`ok_or`
/// wrapper must not hide it.
pub(crate) fn is_wrapper_method(name: &str) -> bool {
    matches!(
        name,
        "ok_or" | "ok_or_else" | "unwrap" | "expect" | "unwrap_or" | "unwrap_or_else"
    )
}

/// Whether the *value* of `e` is a quotient: a `/` or `%` at the top of the
/// expression, a division method call, or either behind a transparent wrapper
/// (`?`, parentheses, `ok_or(..)`, a reference).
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

/// [`is_quotient`] over recorded token text. Text that does not parse is not a
/// quotient: the answer is never a guess.
pub(crate) fn quotient_in_text(text: &str) -> bool {
    syn::parse_str::<syn::Expr>(text)
        .map(|e| is_quotient(&e))
        .unwrap_or(false)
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
