use proc_macro2::{Delimiter, TokenStream, TokenTree};

use crate::ir::{Program, Unknown};

pub(crate) const MAX_NESTING: usize = 256;

const MAX_POSTFIX_CHAIN: usize = 256;

const MAX_OPERATOR_RUN: usize = 1000;

const PARSE_STACK_BYTES: usize = 64 * 1024 * 1024;

pub(crate) fn nesting_too_deep(src: &str) -> bool {
    let mut depth = 0usize;
    for b in src.bytes() {
        match b {
            b'(' | b'[' | b'{' => {
                depth += 1;
                if depth > MAX_NESTING {
                    return true;
                }
            }
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    src.parse::<TokenStream>().is_ok_and(has_a_run_too_long)
}

fn has_a_run_too_long(tokens: TokenStream) -> bool {
    let mut angles = 0usize;
    let mut operators = 0usize;
    let mut chain = 0usize;
    let mut previous = ' ';
    let mut tokens = tokens.into_iter().peekable();
    while let Some(token) = tokens.next() {
        let mut current = ' ';
        match token {
            TokenTree::Group(group) => {
                let ends_a_statement = group.delimiter() == Delimiter::Brace
                    && !continues_an_expression(tokens.peek());
                if has_a_run_too_long(group.stream()) {
                    return true;
                }
                if ends_a_statement {
                    (angles, operators, chain) = (0, 0, 0);
                }
            }
            TokenTree::Punct(punct) => {
                current = punct.as_char();
                match current {
                    ';' => (angles, operators, chain) = (0, 0, 0),
                    ',' => (operators, chain) = (0, 0),
                    '.' | '?' => chain += 1,
                    ':' | '#' | '$' | '\'' => {}
                    '<' => {
                        angles += 1;
                        operators += 1;
                    }
                    '>' if matches!(previous, '-' | '=') => {}
                    '>' => {
                        angles = angles.saturating_sub(1);
                        operators += 1;
                    }
                    _ => {
                        operators += 1;
                        chain = 0;
                    }
                }
            }
            TokenTree::Ident(word) => {
                if word == "else" || word == "return" || word == "break" || word == "as" {
                    operators += 1;
                }
            }
            TokenTree::Literal(_) => {}
        }
        previous = current;
        if angles > MAX_NESTING || operators > MAX_OPERATOR_RUN || chain > MAX_POSTFIX_CHAIN {
            return true;
        }
    }
    false
}

fn continues_an_expression(next: Option<&TokenTree>) -> bool {
    match next {
        Some(TokenTree::Punct(punct)) => !matches!(punct.as_char(), '#' | ';' | ','),
        Some(TokenTree::Ident(word)) => word == "else" || word == "as",
        _ => false,
    }
}

pub(crate) fn aborted_program(
    framework: crate::ir::Framework,
    files: &[(String, String)],
    reason: &str,
) -> Program {
    let mut program = Program::empty(framework);
    program.files = files.iter().map(|(p, _)| p.clone()).collect();
    program.sources = files.to_vec();
    program.loc = files.iter().map(|(_, src)| src.lines().count()).sum();
    program.unknowns.push(Unknown::new(reason.to_string()));
    program
}

pub(crate) fn on_big_stack<T, F>(f: F) -> Option<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("suspect-parse".into())
        .stack_size(PARSE_STACK_BYTES)
        .spawn(move || {
            let _ = tx.send(f());
        })
        .ok()?;
    rx.recv().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_nesting_is_accepted() {
        assert!(!nesting_too_deep("fn f() { let x = (1 + (2 * 3)); }"));
        assert!(!nesting_too_deep(""));
    }

    #[test]
    fn long_runs_without_brackets_are_refused() {
        let over = MAX_NESTING + 1;
        for (what, src) in [
            (
                "generics",
                format!("let x: {}u8{};", "Vec<".repeat(over), ">".repeat(over)),
            ),
            (
                "generics after a comma",
                format!("let x: {}u8{};", "R<u8, ".repeat(over), ">".repeat(over)),
            ),
            (
                "references",
                format!("let x: {}u8 = y;", "&".repeat(MAX_OPERATOR_RUN + 1)),
            ),
            (
                "operators",
                format!("let x = {}a;", "a + ".repeat(MAX_OPERATOR_RUN + 1)),
            ),
            (
                "calls",
                format!("let x = a{};", ".b()".repeat(MAX_POSTFIX_CHAIN + 1)),
            ),
            (
                "fields",
                format!(
                    "fn f() {{ let x = a{}; }}",
                    ".b".repeat(MAX_POSTFIX_CHAIN + 1)
                ),
            ),
            (
                "else if",
                format!("if a {{}} {}", "else if a {} ".repeat(MAX_OPERATOR_RUN + 1)),
            ),
        ] {
            assert!(nesting_too_deep(&src), "{what}");
        }
    }

    #[test]
    fn long_files_of_short_statements_are_accepted() {
        let repeat = MAX_OPERATOR_RUN * 2;
        for src in [
            "let a: Vec<u8> = b.c.d(e)? + 1;".repeat(repeat),
            "if a.b == c { d(); }\n".repeat(repeat),
            "#[x] pub fn f() -> R<u8> { a }\n".repeat(repeat),
            "// -------- a + b < c.d\n".repeat(repeat),
            format!("[{}]", "a.b + 1, ".repeat(repeat)),
        ] {
            assert!(!nesting_too_deep(&src), "{}", &src[..30]);
        }
    }

    #[test]
    fn deeply_nested_parentheses_are_refused() {
        let src = format!(
            "let x = {}1{};",
            "(".repeat(MAX_NESTING + 1),
            ")".repeat(MAX_NESTING + 1)
        );
        assert!(nesting_too_deep(&src));
    }

    #[test]
    fn the_cap_is_exclusive_at_the_boundary() {
        // Exactly MAX_NESTING is allowed; one more is not.
        let at_cap = format!("{}1{}", "(".repeat(MAX_NESTING), ")".repeat(MAX_NESTING));
        assert!(!nesting_too_deep(&at_cap));
        let over = format!(
            "{}1{}",
            "(".repeat(MAX_NESTING + 1),
            ")".repeat(MAX_NESTING + 1)
        );
        assert!(nesting_too_deep(&over));
    }

    #[test]
    fn mixed_bracket_kinds_accumulate() {
        let src = format!(
            "{}x{}",
            "([{".repeat(MAX_NESTING),
            "}])".repeat(MAX_NESTING)
        );
        assert!(nesting_too_deep(&src));
    }

    #[test]
    fn unbalanced_closers_do_not_underflow() {
        assert!(!nesting_too_deep("))))))))"));
    }

    #[test]
    fn closers_bring_the_depth_back_down() {
        // Kills "delete match arm b')' | b']' | b'}'": without the closer arm the
        // depth only ever climbs, so this balanced sequence would be refused.
        let src = "()".repeat(MAX_NESTING * 4);
        assert!(
            !nesting_too_deep(&src),
            "a long balanced sequence nests only one level deep"
        );
        // The same holds for the other two kinds, and for a mixed sequence.
        assert!(!nesting_too_deep(&"[]".repeat(MAX_NESTING * 4)));
        assert!(!nesting_too_deep(&"{}".repeat(MAX_NESTING * 4)));
        assert!(!nesting_too_deep(&"([{()}])([{()}])".repeat(MAX_NESTING)));
    }

    #[test]
    fn a_balanced_sequence_still_refuses_real_depth() {
        // The converse: closers do not hide a genuinely deep run.
        let deep = format!(
            "{}{}",
            "(".repeat(MAX_NESTING + 1),
            ")".repeat(MAX_NESTING + 1)
        );
        assert!(nesting_too_deep(&deep));
    }

    #[test]
    fn the_parse_stack_is_large_enough_to_be_the_guard_it_claims() {
        // The whole point of the thread is headroom. If the arithmetic that
        // builds PARSE_STACK_BYTES is ever wrong (`*` becoming `+` yields ~2 KiB),
        // the guard silently stops guarding, so pin the magnitude rather than
        // only exercising the recursion below the limit.
        //
        // A `const` block, not `assert!`, so this is checked at compile time and
        // clippy does not read it as a runtime assertion on a constant.
        const _: () = assert!(
            PARSE_STACK_BYTES >= 32 * 1024 * 1024,
            "PARSE_STACK_BYTES is too small; the parse guard needs at least 32 MiB"
        );
    }

    #[test]
    fn a_deep_recursion_succeeds_on_the_big_stack() {
        fn depth(n: u32) -> u32 {
            if n == 0 { 0 } else { 1 + depth(n - 1) }
        }
        assert_eq!(on_big_stack(|| depth(20_000)), Some(20_000));
    }

    #[test]
    fn every_run_cap_is_exclusive_at_its_boundary() {
        for (what, piece, cap) in [
            ("generics", "V<", MAX_NESTING),
            ("function types in generics", "V<fn()->", MAX_NESTING),
            ("operators", "&", MAX_OPERATOR_RUN),
            ("else", "else ", MAX_OPERATOR_RUN),
            ("return", "return ", MAX_OPERATOR_RUN),
            ("break", "break ", MAX_OPERATOR_RUN),
            ("as", "as ", MAX_OPERATOR_RUN),
            ("fields", ".b", MAX_POSTFIX_CHAIN),
            ("fields with a type", ".b:", MAX_POSTFIX_CHAIN),
            ("fields of a block", "{}.b", MAX_POSTFIX_CHAIN),
            ("comparisons", "a<b>", MAX_OPERATOR_RUN / 2),
        ] {
            assert!(!nesting_too_deep(&piece.repeat(cap)), "{what} at the cap");
            assert!(nesting_too_deep(&piece.repeat(cap + 1)), "{what} over it");
        }
    }

    #[test]
    fn tokens_that_nest_nothing_are_not_counted() {
        for piece in ["a ", "a::"] {
            assert!(!nesting_too_deep(&piece.repeat(MAX_OPERATOR_RUN * 2)));
        }
        assert!(!nesting_too_deep(&"V<a> ".repeat(MAX_NESTING + 1)));
    }
}
