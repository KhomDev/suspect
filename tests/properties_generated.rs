#![cfg(feature = "experimental")]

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
    #[test]
    fn stable_id_is_invariant_under_reordering((g, m, mut eps, mut spans, mut evs) in ids()) {
        let a = stable_id(&g, &m, &eps, &spans, &evs);
        eps.reverse();
        spans.reverse();
        evs.reverse();
        let b = stable_id(&g, &m, &eps, &spans, &evs);
        prop_assert_eq!(a, b);
    }

    #[test]
    fn stable_id_is_deterministic_and_prefixed((g, m, eps, spans, evs) in ids()) {
        let a = stable_id(&g, &m, &eps, &spans, &evs);
        let b = stable_id(&g, &m, &eps, &spans, &evs);
        prop_assert_eq!(&a, &b);
        prop_assert!(a.starts_with(&format!("{g}-")), "{a}");
        // `PREFIX-` + 16 hex digits.
        prop_assert_eq!(a.len(), g.len() + 1 + 16);
    }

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
    #[test]
    fn sha256_hex_is_always_64_lowercase_hex(bytes in prop::collection::vec(any::<u8>(), 0..512)) {
        let h = sha256::hex(&bytes);
        prop_assert_eq!(h.len(), 64);
        prop_assert!(h.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()), "{h}");
    }

    #[test]
    fn sha256_hex_matches_digest(bytes in prop::collection::vec(any::<u8>(), 0..512)) {
        let d = sha256::digest(&bytes);
        let mut manual = String::new();
        for b in d {
            manual.push_str(&format!("{b:02x}"));
        }
        prop_assert_eq!(sha256::hex(&bytes), manual);
    }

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
    #[test]
    fn rust_spacing_is_total_and_lossless(text in "[ .&*!\\[\\](),;?:#a-zA-Z0-9_]{0,120}") {
        let out = rust_spacing(&text);
        prop_assert!(!out.starts_with(' '), "{out:?}");
        prop_assert!(!out.ends_with(' '), "{out:?}");
        let kept: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let got: String = out.chars().filter(|c| !c.is_whitespace()).collect();
        prop_assert_eq!(got, kept);
    }

    #[test]
    fn rust_spacing_is_idempotent(text in "[ .&*!\\[\\](),;?:#a-zA-Z0-9_]{0,120}") {
        let once = rust_spacing(&text);
        let twice = rust_spacing(&once);
        prop_assert_eq!(once, twice);
    }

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

    #[test]
    fn anchor_frontend_never_panics(source in "[ -~\n\t]{0,400}") {
        let files = vec![("src/lib.rs".to_string(), source)];
        let _ = suspect::frontend::anchor::parse_files(&files, None);
    }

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
