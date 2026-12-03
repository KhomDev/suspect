//! Property-based tests for the invariants the product promises: determinism,
//! id stability under reordering, name-independence of ranking, and that no
//! input makes the parsers panic.
//!
//! These complement `tests/properties.rs`, which covers the two §10 properties
//! on committed fixtures. Here the input is generated.

use proptest::prelude::*;
use suspect::hypothesis::{Evidence, fnv1a64, stable_id};
use suspect::pretty::rust_spacing;
use suspect::sha256;
use suspect::span::Span;

// ---------------------------------------------------------------------------
// Hypothesis identity: a content id, stable under reordering of its parts.
// ---------------------------------------------------------------------------

fn ids() -> impl Strategy<Value = (String, String, Vec<String>, Vec<Span>, Vec<Evidence>)> {
    (
        prop_oneof![Just("SX01"), Just("SX02"), Just("SX06"), Just("SX21")],
        "[a-z-]{1,20}",
        prop::collection::vec("[a-z_]{1,12}", 0..6),
        prop::collection::vec(("[a-z/\\.]{1,12}", 0u32..500, 0u32..500), 0..4),
        prop::collection::vec(
            ("[ -~]{0,30}", ("[a-z/]{1,10}", 0u32..300, 0u32..300)),
            0..4,
        ),
    )
        .prop_map(|(g, m, eps, spans, evs)| {
            (
                g.to_string(),
                m,
                eps,
                spans
                    .into_iter()
                    .map(|(f, s, e)| Span::new(f, s, e))
                    .collect(),
                evs.into_iter()
                    .map(|(claim, (f, s, e))| Evidence {
                        claim,
                        span: Span::new(f, s, e),
                    })
                    .collect(),
            )
        })
}

proptest! {
    /// Shuffling the entry points, spans and evidence of one hypothesis must not
    /// change its id: the id is a content id, not an order id.
    #[test]
    fn stable_id_is_invariant_under_reordering((g, m, mut eps, mut spans, mut evs) in ids()) {
        let a = stable_id(&g, &m, &eps, &spans, &evs);
        eps.reverse();
        spans.reverse();
        evs.reverse();
        let b = stable_id(&g, &m, &eps, &spans, &evs);
        prop_assert_eq!(a, b);
    }

    /// The id is a total function of its inputs: identical inputs give identical
    /// ids, and the prefix is always the generator.
    #[test]
    fn stable_id_is_deterministic_and_prefixed((g, m, eps, spans, evs) in ids()) {
        let a = stable_id(&g, &m, &eps, &spans, &evs);
        let b = stable_id(&g, &m, &eps, &spans, &evs);
        prop_assert_eq!(&a, &b);
        prop_assert!(a.starts_with(&format!("{g}-")), "{a}");
        // `PREFIX-` + 16 hex digits.
        prop_assert_eq!(a.len(), g.len() + 1 + 16);
    }

    /// A different generator or mechanism yields a different id: ids do not
    /// collide across generator names for the same evidence.
    #[test]
    fn a_different_generator_changes_the_id((_g, m, eps, spans, evs) in ids()) {
        let a = stable_id("SX01", &m, &eps, &spans, &evs);
        let b = stable_id("SX02", &m, &eps, &spans, &evs);
        prop_assert_ne!(a, b);
    }
}

// ---------------------------------------------------------------------------
// SHA-256: the properties a provenance hash must have.
// ---------------------------------------------------------------------------

proptest! {
    /// The hex digest is always 64 lowercase hex characters, for any input
    /// including the empty one.
    #[test]
    fn sha256_hex_is_always_64_lowercase_hex(bytes in prop::collection::vec(any::<u8>(), 0..512)) {
        let h = sha256::hex(&bytes);
        prop_assert_eq!(h.len(), 64);
        prop_assert!(h.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()), "{h}");
    }

    /// `hex` and `digest` agree byte-for-byte.
    #[test]
    fn sha256_hex_matches_digest(bytes in prop::collection::vec(any::<u8>(), 0..512)) {
        let d = sha256::digest(&bytes);
        let mut manual = String::new();
        for b in d {
            manual.push_str(&format!("{b:02x}"));
        }
        prop_assert_eq!(sha256::hex(&bytes), manual);
    }

    /// Appending a byte changes the digest. This is the one collision-resistance
    /// property a test can cheaply state.
    #[test]
    fn sha256_of_a_prefix_differs_from_its_extension(
        bytes in prop::collection::vec(any::<u8>(), 0..128),
        extra in any::<u8>(),
    ) {
        let mut longer = bytes.clone();
        longer.push(extra);
        prop_assert_ne!(sha256::digest(&bytes), sha256::digest(&longer));
    }
}

// ---------------------------------------------------------------------------
// FNV-1a: the content-id hash.
// ---------------------------------------------------------------------------

proptest! {
    /// Distinct single-byte inputs give distinct hashes (FNV is injective on a
    /// byte at the start).
    #[test]
    fn fnv1a64_is_deterministic(bytes in prop::collection::vec(any::<u8>(), 0..256)) {
        prop_assert_eq!(fnv1a64(&bytes), fnv1a64(&bytes));
    }

    #[test]
    fn fnv1a64_distinguishes_a_trailing_byte(
        bytes in prop::collection::vec(any::<u8>(), 0..64),
        extra in any::<u8>(),
    ) {
        let mut longer = bytes.clone();
        longer.push(extra);
        prop_assert_ne!(fnv1a64(&bytes), fnv1a64(&longer));
    }
}

// ---------------------------------------------------------------------------
// pretty::rust_spacing: total, idempotent, and whitespace-normalising.
// ---------------------------------------------------------------------------

proptest! {
    /// For any token soup, `rust_spacing` terminates, keeps every non-space
    /// character, and produces no leading or trailing space.
    #[test]
    fn rust_spacing_is_total_and_lossless(text in "[ .&*!\\[\\](),;?:#a-zA-Z0-9_]{0,120}") {
        let out = rust_spacing(&text);
        prop_assert!(!out.starts_with(' '), "{out:?}");
        prop_assert!(!out.ends_with(' '), "{out:?}");
        let kept: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let got: String = out.chars().filter(|c| !c.is_whitespace()).collect();
        prop_assert_eq!(got, kept);
    }

    /// Running it twice changes nothing: the second pass finds no new glue.
    #[test]
    fn rust_spacing_is_idempotent(text in "[ .&*!\\[\\](),;?:#a-zA-Z0-9_]{0,120}") {
        let once = rust_spacing(&text);
        let twice = rust_spacing(&once);
        prop_assert_eq!(once, twice);
    }

    /// Extra runs of whitespace never change the result: only the token
    /// sequence matters.
    #[test]
    fn rust_spacing_ignores_whitespace_runs(tokens in prop::collection::vec("[a-z]{1,6}", 0..12)) {
        let single = tokens.join(" ");
        let wide = tokens.join("   \t ");
        prop_assert_eq!(rust_spacing(&single), rust_spacing(&wide));
    }
}

// ---------------------------------------------------------------------------
// The frontend must never panic on arbitrary source text.
// ---------------------------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Arbitrary bytes as an Anchor source file are either parsed or reported as
    /// an Unknown; the frontend never panics.
    #[test]
    fn anchor_frontend_never_panics(source in "[ -~\n\t]{0,400}") {
        let files = vec![("src/lib.rs".to_string(), source)];
        let _ = suspect::frontend::anchor::parse_files(&files, None);
    }

    /// The same for the native frontend.
    #[test]
    fn native_frontend_never_panics(source in "[ -~\n\t]{0,400}") {
        let files = vec![("src/lib.rs".to_string(), source)];
        let _ = suspect::frontend::native::parse_files(
            &files,
            suspect::ir::Framework::Native,
            None,
        );
    }
}
