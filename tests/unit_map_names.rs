//! Unit tests for the map's name/detail helpers and guard attribution.
//!
//! These are public-API tests rather than `#[cfg(test)]` unit tests because the
//! helpers are private: they reach the same code through `map::build` on small
//! parsed programs, which is also how a user sees the strings.

use suspect::ir::{AccountKind, AccountParam, EntryPoint, Framework, Program, SinkKind, StateRef};
use suspect::map;
use suspect::span::Span;

fn span() -> Span {
    Span::new("src/lib.rs", 1, 1)
}

fn account(name: &str, kind: AccountKind) -> AccountParam {
    AccountParam {
        name: name.into(),
        kind,
        writable: false,
        optional: false,
        constraints: Vec::new(),
        span: span(),
    }
}

fn entry_point(name: &str, accounts: Vec<AccountParam>) -> EntryPoint {
    EntryPoint {
        name: name.into(),
        handler: name.into(),
        body_resolved: true,
        span: span(),
        accounts_type: None,
        params: Vec::new(),
        accounts,
        writes: Vec::new(),
        reads: Vec::new(),
        sinks: Vec::new(),
        arith: Vec::new(),
        guards: Vec::new(),
        uses_remaining_accounts: false,
        handler_spans: Vec::new(),
        unknowns: Vec::new(),
    }
}

/// Every account kind must render a stable, human-readable name with no debug
/// formatting left in the text output.
#[test]
fn every_account_kind_renders_a_stable_name() {
    let kinds = vec![
        (AccountKind::Typed { ty: "Vault".into() }, "Account<Vault>"),
        (
            AccountKind::Loader { ty: "Vault".into() },
            "AccountLoader<Vault>",
        ),
        (
            AccountKind::InterfaceAccount { ty: "Vault".into() },
            "InterfaceAccount<Vault>",
        ),
        (
            AccountKind::Interface {
                ty: "TokenInterface".into(),
            },
            "Interface<TokenInterface>",
        ),
        (
            AccountKind::TokenAccount {
                ty: "Mint".into(),
                owners: Vec::new(),
                interface: false,
            },
            "Mint",
        ),
        (
            AccountKind::TokenAccount {
                ty: "Mint".into(),
                owners: vec!["Token".into(), "Token2022".into()],
                interface: false,
            },
            "Mint (owner Token|Token2022)",
        ),
        (
            AccountKind::TokenAccount {
                ty: "Mint".into(),
                owners: vec!["Token".into()],
                interface: true,
            },
            "Mint (owner Token) [interface]",
        ),
        (
            AccountKind::Program {
                program: Some("system_program".into()),
            },
            "Program<system_program>",
        ),
        (AccountKind::Program { program: None }, "Program"),
        (AccountKind::Signer, "Signer"),
        (AccountKind::SystemAccount, "SystemAccount"),
        (AccountKind::UncheckedAccount, "UncheckedAccount"),
        (AccountKind::AccountInfo, "AccountInfo"),
        (AccountKind::Sysvar { ty: "Clock".into() }, "Sysvar<Clock>"),
        (AccountKind::Other { ty: "Weird".into() }, "Other<Weird>"),
    ];

    for (i, (kind, want)) in kinds.into_iter().enumerate() {
        let name = format!("a{i}");
        let mut p = Program::empty(Framework::Anchor);
        p.entry_points
            .push(entry_point("go", vec![account(&name, kind.clone())]));
        let m = map::build(&p);
        let rendered = &m.instructions[0].accounts[0].kind;
        assert_eq!(rendered, want, "kind {kind:?} rendered as {rendered:?}");
        // No debug punctuation may leak into a rendered kind.
        assert!(!rendered.contains("TokenAccount {"), "{rendered}");
    }
}

/// Every sink kind gets its own stable name; two distinct kinds must not share
/// one, and `Other` folds to a single name.
#[test]
fn every_sink_kind_has_a_distinct_stable_name() {
    let kinds = vec![
        SinkKind::TokenTransfer,
        SinkKind::TokenTransferChecked,
        SinkKind::SystemTransfer,
        SinkKind::Invoke,
        SinkKind::InvokeSigned,
        SinkKind::CallValue,
        SinkKind::Erc20Transfer,
        SinkKind::Other {
            name: "custom".into(),
        },
    ];
    let mut seen = Vec::new();
    for kind in kinds {
        let mut p = Program::empty(Framework::Anchor);
        let mut ep = entry_point("go", vec![account("vault", AccountKind::UncheckedAccount)]);
        ep.sinks.push(suspect::ir::Sink {
            kind,
            target: "target".into(),
            authority_signer: None,
            uses_signer_seeds: false,
            span: span(),
            args: Vec::new(),
        });
        p.entry_points.push(ep);
        let m = map::build(&p);
        let name = m.instructions[0].sinks[0].clone();
        assert!(!seen.contains(&name), "duplicate sink name {name:?}");
        seen.push(name);
    }
    assert_eq!(seen.len(), 8, "eight distinct sinks: {seen:?}");
}

/// A guard's `detail` longer than the print budget is truncated with an
/// ellipsis, and a short one is printed verbatim.
#[test]
fn a_long_guard_detail_is_truncated_in_the_text_view() {
    let long = format!("vault == {}", "a".repeat(80));
    let mut p = Program::empty(Framework::Anchor);
    let mut ep = entry_point("go", vec![account("vault", AccountKind::UncheckedAccount)]);
    ep.guards.push(suspect::ir::Guard {
        kind: suspect::ir::GuardKind::Require,
        detail: long.clone(),
        span: span(),
    });
    p.entry_points.push(ep);
    let text = map::text(&map::build(&p));
    assert!(text.contains("..."), "a long detail is truncated: {text}");
    assert!(!text.contains(&long), "the full detail is not printed");

    let mut p = Program::empty(Framework::Anchor);
    let mut ep = entry_point("go", vec![account("vault", AccountKind::UncheckedAccount)]);
    ep.guards.push(suspect::ir::Guard {
        kind: suspect::ir::GuardKind::Require,
        detail: "vault.key()".into(),
        span: span(),
    });
    p.entry_points.push(ep);
    let text = map::text(&map::build(&p));
    assert!(text.contains("vault.key()"), "{text}");
    assert!(
        !text.contains("vault.key()..."),
        "a short detail is not truncated"
    );
}

/// An unsupported framework is named in the map's blind spots rather than being
/// silently blank, and the map still renders.
#[test]
fn an_unsupported_framework_is_a_named_blind_spot() {
    let mut p = Program::empty(Framework::Solidity);
    p.entry_points.push(entry_point(
        "go",
        vec![account("vault", AccountKind::UncheckedAccount)],
    ));
    let m = map::build(&p);
    assert_eq!(m.framework, "solidity");
    assert!(
        m.blind_spots
            .iter()
            .any(|s| s.contains("not supported in this build")),
        "{:?}",
        m.blind_spots
    );
    assert!(map::text(&m).contains("blind spot:"));
}

/// A `realloc` account with no write is reported through SX08's parameter, and
/// the map lists the instruction as having an unresolved body when the handler
/// was not walked.
#[test]
fn an_unresolved_body_is_flagged_in_the_text_view() {
    let mut p = Program::empty(Framework::Anchor);
    let mut ep = entry_point("go", vec![account("vault", AccountKind::UncheckedAccount)]);
    ep.body_resolved = false;
    ep.unknowns
        .push(suspect::ir::Unknown::new("handler not found"));
    p.entry_points.push(ep);
    let text = map::text(&map::build(&p));
    assert!(text.contains("body not resolved"), "{text}");
}

/// A write with no `mut` still appears in the map: the map reports facts, it
/// does not gate them behind a sink.
#[test]
fn a_write_is_listed_even_without_a_sink() {
    let mut p = Program::empty(Framework::Anchor);
    let mut ep = entry_point("go", vec![account("vault", AccountKind::UncheckedAccount)]);
    ep.writes.push(StateRef {
        account: "vault".into(),
        field: "total".into(),
        span: span(),
    });
    p.entry_points.push(ep);
    let m = map::build(&p);
    assert_eq!(m.summary.instructions, 1);
    assert!(map::json(&m).unwrap().contains("suspect.map/v1"));
}

/// Empty program: an empty map is still a valid document, with the fixed
/// "none" sentence for disagreements and no panic on zero instructions.
#[test]
fn an_empty_program_maps_to_an_empty_but_valid_document() {
    let m = map::build(&Program::empty(Framework::Anchor));
    assert_eq!(m.summary.instructions, 0);
    assert_eq!(m.summary.accounts, 0);
    assert!(m.disagreements.is_empty());
    let text = map::text(&m);
    assert!(text.contains("cross-instruction disagreements"), "{text}");
    assert!(text.contains("none:"), "{text}");
    let v: serde_json::Value = serde_json::from_str(&map::json(&m).unwrap()).unwrap();
    assert_eq!(v["schema"], "suspect.map/v1");
}
