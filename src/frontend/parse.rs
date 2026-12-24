use crate::ir::{Program, Unknown};

pub(crate) const MAX_NESTING: usize = 256;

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
    false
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
}
