//! Display spacing for expression text.
//!
//! The frontend keeps expressions as `proc_macro2` token strings
//! (`vault . authority , authority . key ()`), because every downstream string
//! parser reads that spelling. This module is the one place that turns that
//! spelling into ordinary Rust spacing for people. It is a token joiner over
//! the already-spaced text: deterministic, no parsing, no dependency.

/// Rejoin a `to_token_stream().to_string()` spelling with normal Rust spacing.
///
/// `vault . authority , authority . key ()` becomes
/// `vault.authority, authority.key()`. A `*`, `&`, `-` or `!` is unary (no
/// space after it) when it starts the text or follows an operator, `(`, `[`
/// or `,`; otherwise it is a binary operator and keeps one space on each side.
pub fn rust_spacing(text: &str) -> String {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut out = String::with_capacity(text.len());
    // `prev` is the previous token, `prev_unary` whether it was a unary operator.
    let mut prev: Option<&str> = None;
    let mut prev_unary = false;
    for (i, tok) in tokens.iter().enumerate() {
        let tok = *tok;
        let next = tokens.get(i + 1).copied();
        let is_unary_op = matches!(tok, "*" | "&" | "-" | "!")
            && match prev {
                None => true,
                Some(p) => is_operator(p) || matches!(p, "(" | "[" | "," | "{" | ";" | "=>"),
            };
        let glue_left = matches!(tok, "." | "," | ")" | "]" | ";" | "?" | "::")
            || (matches!(tok, "()" | "[]") && prev.is_some_and(is_callee))
            || (tok == "(" && prev.is_some_and(is_callee))
            || (tok == "[" && prev.is_some_and(is_callee))
            || (tok == "!" && prev.is_some_and(is_ident) && next == Some("("))
            || (tok == ":" && prev.is_some_and(is_ident));
        let glue_after_prev = prev_unary
            || matches!(prev, Some("." | "(" | "[" | "::" | "#"))
            || (prev == Some("!") && macro_bang(&out));
        if prev.is_some() && !glue_left && !glue_after_prev {
            out.push(' ');
        }
        out.push_str(tok);
        prev_unary = is_unary_op;
        prev = Some(tok);
    }
    out
}

fn is_ident(t: &str) -> bool {
    t.chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_')
        && t.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// A token a call or index bracket attaches to: an identifier, a closing
/// bracket, or a macro bang.
fn is_callee(t: &str) -> bool {
    is_ident(t) || matches!(t, ")" | "]" | ">")
}

fn is_operator(t: &str) -> bool {
    matches!(
        t,
        "=" | "=="
            | "!="
            | "<"
            | ">"
            | "<="
            | ">="
            | "&&"
            | "||"
            | "+"
            | "-"
            | "*"
            | "/"
            | "%"
            | "+="
            | "-="
            | "*="
            | "/="
            | "&"
            | "|"
            | "^"
            | "!"
            | "<<"
            | ">>"
            | ".."
            | "..="
    )
}

/// True when the `!` that ends `out` follows an identifier (a macro call).
fn macro_bang(out: &str) -> bool {
    out[..out.len() - 1]
        .chars()
        .next_back()
        .is_some_and(|c| c.is_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::rust_spacing as r;

    #[test]
    fn field_access_and_calls_lose_their_spaces() {
        assert_eq!(
            r("vault . authority , authority . key ()"),
            "vault.authority, authority.key()"
        );
        assert_eq!(r("a . b ( c , d )"), "a.b(c, d)");
        assert_eq!(
            r("position . owner , * ctx . accounts . owner . key"),
            "position.owner, *ctx.accounts.owner.key"
        );
    }

    #[test]
    fn unary_and_binary_operators_are_told_apart() {
        assert_eq!(r("a * b"), "a * b");
        assert_eq!(r("a == * b"), "a == *b");
        assert_eq!(r("! x . is_empty ()"), "!x.is_empty()");
        assert_eq!(r("a && ! b"), "a && !b");
        assert_eq!(r("& mut x"), "&mut x");
        assert_eq!(r("x - 1"), "x - 1");
    }

    #[test]
    fn macros_paths_and_indexing() {
        assert_eq!(
            r("require_keys_eq ! ( a . key () , b )"),
            "require_keys_eq!(a.key(), b)"
        );
        assert_eq!(r("std :: mem :: swap ( a , b )"), "std::mem::swap(a, b)");
        assert_eq!(r("v [ 0 ] . x"), "v[0].x");
        assert_eq!(r("x ?"), "x?");
    }

    #[test]
    fn brackets_glue_only_to_a_callee() {
        assert_eq!(r("f ( a , ( b , c ) )"), "f(a, (b, c))");
        assert_eq!(r("a == [ 1 , 2 ]"), "a == [1, 2]");
        assert_eq!(r("x , ()"), "x, ()");
        assert_eq!(r("x , []"), "x, []");
        assert_eq!(r("f ()"), "f()");
        assert_eq!(r("v []"), "v[]");
        assert_eq!(r("a && ! ( b )"), "a && !(b)");
        assert_eq!(r("a [ 0 ] [ 1 ]"), "a[0][1]");
        assert_eq!(r("f ( x ) ( y )"), "f(x)(y)");
    }

    #[test]
    fn a_macro_bang_follows_an_identifier_only() {
        assert_eq!(r("foo_ ! ( a )"), "foo_!(a)");
        assert_eq!(r("foo9 ! ( a )"), "foo9!(a)");
        assert_eq!(r("a != ! b"), "a != !b");
        assert_eq!(r("( ! x )"), "(!x)");
        assert_eq!(r("a , ! b"), "a, !b");
    }

    #[test]
    fn identifiers_are_told_from_other_tokens() {
        use super::is_ident;
        assert!(is_ident("a") && is_ident("_a") && is_ident("a_1"));
        assert!(!is_ident("") && !is_ident("1a") && !is_ident("a.b") && !is_ident("("));
        assert!(!is_ident("a-b") && !is_ident("=="));
        assert!(super::is_callee(")") && super::is_callee("]") && super::is_callee("_f"));
        assert!(!super::is_callee(",") && !super::is_callee("("));
    }

    #[test]
    fn is_idempotent_on_already_clean_text() {
        let s = "a.b(c, d) == *e";
        assert_eq!(r(s), "a.b(c, d) == *e");
        assert_eq!(r(&r("a . b ( c , d ) == * e")), "a.b(c, d) == *e");
    }
}
