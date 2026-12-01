//! Property tests from §10 that fit the implemented generators.
//!
//! - renaming identifiers changes no hypothesis except its id text (the score
//!   multiset is unchanged);
//! - SX06 rule confidence is monotone in support, and the deviation disappears
//!   at full support.

use std::path::PathBuf;

use suspect::facts::Facts;
use suspect::generators;
use suspect::ir::{
    AccountKind, AccountParam, EntryPoint, Framework, Program, StateField, StateRef, StateType,
};
use suspect::scan::{FrameworkChoice, scan_with};
use suspect::span::Span;

fn fixture_source() -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("examples/vault-anchor/programs/vault/src/lib.rs");
    std::fs::read_to_string(p).unwrap()
}

fn score_multiset(run: &suspect::run::Run) -> Vec<(String, i64)> {
    let mut v: Vec<(String, i64)> = run
        .hypotheses
        .iter()
        .map(|h| (h.mechanism.clone(), (h.rank_score * 1000.0).round() as i64))
        .collect();
    v.sort();
    v
}

#[test]
fn renaming_identifiers_preserves_the_score_multiset() {
    let (base, _p, _w) = scan_with(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/vault-anchor"),
        FrameworkChoice::Auto,
        25,
        true,
    )
    .unwrap();

    let renamed = fixture_source()
        .replace("total_shares", "shares_total")
        .replace("skim", "skim_two")
        .replace("Skim", "SkimTwo");
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("programs/vault/src");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("lib.rs"), renamed).unwrap();

    let (after, _p, _w) = scan_with(dir.path(), FrameworkChoice::Auto, 25, true).unwrap();

    assert_eq!(base.hypotheses.len(), after.hypotheses.len());
    assert_eq!(score_multiset(&base), score_multiset(&after));
}

fn ep_writing(name: &str, fields: &[&str]) -> EntryPoint {
    let span = Span::new("src/lib.rs", 1, 1);
    let account = AccountParam {
        name: "vault".into(),
        kind: AccountKind::Typed { ty: "Vault".into() },
        writable: true,
        optional: false,
        constraints: Vec::new(),
        span: span.clone(),
    };
    EntryPoint {
        name: name.into(),
        handler: name.into(),
        body_resolved: true,
        span: span.clone(),
        accounts_type: None,
        params: Vec::new(),
        accounts: vec![account],
        writes: fields
            .iter()
            .map(|f| StateRef {
                account: "vault".into(),
                field: (*f).into(),
                span: span.clone(),
            })
            .collect(),
        reads: Vec::new(),
        sinks: Vec::new(),
        arith: Vec::new(),
        guards: Vec::new(),
        uses_remaining_accounts: false,
        handler_spans: Vec::new(),
        unknowns: Vec::new(),
    }
}

fn program_with_co_updates(both: usize, total: usize) -> Program {
    let mut p = Program::empty(Framework::Anchor);
    p.state_types.push(StateType {
        name: "Vault".into(),
        span: Span::new("src/lib.rs", 1, 1),
        fields: vec![
            StateField {
                name: "a".into(),
                ty: "u64".into(),
            },
            StateField {
                name: "b".into(),
                ty: "u64".into(),
            },
        ],
    });
    for i in 0..total {
        if i < both {
            p.entry_points
                .push(ep_writing(&format!("both_{i}"), &["a", "b"]));
        } else {
            p.entry_points
                .push(ep_writing(&format!("only_a_{i}"), &["a"]));
        }
    }
    p
}

#[test]
fn sx06_confidence_is_monotone_in_support() {
    let facts3 = Facts::build(&program_with_co_updates(3, 4));
    let h3 = generators::sx06::generate(&program_with_co_updates(3, 4), &facts3);
    let c3 = h3
        .iter()
        .map(|h| {
            h.rank_features
                .get("co_update_confidence")
                .copied()
                .unwrap_or(0.0)
        })
        .fold(0.0_f64, f64::max);
    assert!((c3 - 0.75).abs() < 1e-9, "confidence at 3/4 was {c3}");
    assert!(!h3.is_empty(), "a deviation must exist at 3/4");

    let facts4 = Facts::build(&program_with_co_updates(4, 4));
    let h4 = generators::sx06::generate(&program_with_co_updates(4, 4), &facts4);
    // At full support there is no deviant entry point, so no hypothesis.
    assert!(h4.is_empty(), "unexpected deviation at 4/4: {}", h4.len());
}

#[test]
fn adding_an_unrelated_instruction_removes_no_hypothesis() {
    let mut p = program_with_co_updates(3, 4);
    let before = generators::sx06::generate(&p, &Facts::build(&p)).len();
    // An instruction that writes neither a nor b must not change the rules.
    let mut unrelated = ep_writing("unrelated", &[]);
    unrelated.writes.clear();
    p.entry_points.push(unrelated);
    let after = generators::sx06::generate(&p, &Facts::build(&p)).len();
    assert_eq!(before, after);
}
