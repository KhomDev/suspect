//! One guarded entry to `syn`'s recursive-descent parser.
//!
//! `syn::parse_file` recurses on expression nesting, so a small input with a
//! few hundred nested parentheses exhausts the default 8 MiB main-thread stack
//! and aborts the process (`0xC00000FD` on Windows, `SIGSEGV` elsewhere). The
//! scan target is third-party source, so an abort is a robustness defect, not
//! an acceptable failure mode: a frontend must degrade to an `Unknown` and keep
//! scanning the rest of the tree.
//!
//! Two bounds do that, and they are deliberately independent:
//!
//! - [`nesting_too_deep`] is a cheap lexical check on the untrusted text. It is
//!   the boundary validation: a file past [`MAX_NESTING`] is refused before it
//!   reaches the recursive parser.
//! - [`on_big_stack`] runs the parse on a large stack, so nesting under the
//!   lexical cap has generous headroom in a debug build (CI runs `cargo test`
//!   unoptimised, where frames are larger).
//!
//! Both are conservative in the honest direction: a file that trips them is
//! reported as an `Unknown`, never silently skipped.

use crate::ir::{Program, Unknown};

/// Deepest bracket nesting a source file may have before it is refused.
///
/// Ordinary Rust sits well under 20 levels; macro output (a builder chain, a
/// `vec![]` of `vec![]`) under 40. 256 is far past anything a real program
/// writes and far below what overflows a large stack, so the two never meet.
pub(crate) const MAX_NESTING: usize = 256;

/// The stack a parse gets when it runs on its own thread.
const PARSE_STACK_BYTES: usize = 64 * 1024 * 1024;

/// Whether `src` nests brackets deeper than [`MAX_NESTING`].
///
/// The count is lexical: it tracks `(`, `[`, `{` up and their closers down and
/// records the maximum depth reached, ignoring the difference between bracket
/// kinds. A string or comment that makes the count *look* deeper than the code
/// is a false refusal (an `Unknown`, which is honest); an under-count is not
/// possible for the expression nesting `syn` recurses on, because every level it
/// descends through is a bracket pair or an operator chain inside one.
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

/// The program a frontend returns when the parse could not run at all: no entry
/// point, and one `Unknown` that says why.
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

/// Run `f` on a thread with a large stack and return its result.
///
/// `None` means the thread could not be spawned. The result type never crosses
/// the boundary as a `syn` tree: the closure builds and owns it inside the
/// bigger frame and returns plain data, so nothing non-`Send` has to travel.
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
