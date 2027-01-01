mod support;
use support::{
    VAULT_AND_AUTHORITY, anchor_go, bound_to, entry_guards, guard_lines, map_of, unknown_reasons,
};

const SAME: &str = "ctx.accounts.vault.authority == ctx.accounts.authority.key()";
const DIFFERENT: &str = "ctx.accounts.vault.authority != ctx.accounts.authority.key()";

const EQUAL: &str = "authority via field equality";

fn vault_bindings(body: &str) -> Vec<String> {
    let m = map_of(&anchor_go(body, VAULT_AND_AUTHORITY));
    bound_to(&m, "go", "vault")
}

#[test]
fn an_if_that_rejects_a_difference_enforces_equality() {
    for body in [
        format!("if {DIFFERENT} {{ return Err(E::X.into()); }}"),
        format!("if !({SAME}) {{ return Err(E::X.into()); }}"),
        format!("if {SAME} {{ msg!(\"ok\"); }} else {{ return err!(E::X); }}"),
        format!("if {DIFFERENT} || ctx.accounts.vault.total == 0 {{ return err!(E::X); }}"),
        format!("let same = {SAME}; if !same {{ return err!(E::X); }}"),
        format!("let same = {SAME}; require!(same, E::X);"),
        format!("require!({SAME}, E::X);"),
        format!("require!(!({DIFFERENT}), E::X);"),
        "assert_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key());".to_string(),
    ] {
        let bindings = vault_bindings(&body);
        assert!(
            bindings.contains(&EQUAL.to_string()),
            "{body}: {bindings:?}"
        );
        assert!(
            !bindings.iter().any(|b| b.contains("inequality")),
            "{body}: {bindings:?}"
        );
    }
}

#[test]
fn an_if_that_rejects_equality_enforces_a_difference() {
    for body in [
        format!("if {SAME} {{ return Err(E::X.into()); }}"),
        format!("require!(!({SAME}), E::X);"),
        format!("require!({DIFFERENT}, E::X);"),
    ] {
        let map = map_of(&anchor_go(&body, VAULT_AND_AUTHORITY));
        assert_eq!(
            guard_lines(&map, "go", "vault"),
            ["key-neq vault.authority != authority.key()"],
            "{body}"
        );
        assert_eq!(vault_bindings(&body), Vec::<String>::new(), "{body}");
    }
}

#[test]
fn an_if_that_does_not_reject_checks_nothing() {
    for body in [
        format!("if {SAME} {{ msg!(\"same\"); }}"),
        format!("if {DIFFERENT} {{ msg!(\"different\"); }}"),
        format!("if {SAME} {{ return Ok(()); }}"),
        format!("let same = {SAME}; msg!(\"{{}}\", same);"),
    ] {
        assert_eq!(vault_bindings(&body), Vec::<String>::new(), "{body}");
    }
}

#[test]
fn a_condition_that_only_sometimes_rejects_is_shown_but_claims_no_equality() {
    for body in [
        format!("require!({SAME} || ctx.accounts.vault.total == 0, E::X);"),
        format!("if {DIFFERENT} && ctx.accounts.vault.total == 0 {{ return err!(E::X); }}"),
    ] {
        let m = map_of(&anchor_go(&body, VAULT_AND_AUTHORITY));
        let guards = guard_lines(&m, "go", "vault");
        assert_eq!(guards.len(), 1, "{guards:?}");
        assert!(guards[0].starts_with("one-of "), "{guards:?}");
        assert!(
            !bound_to(&m, "go", "vault")
                .iter()
                .any(|b| b.contains("equality")),
            "{m}"
        );
    }
}

#[test]
fn a_flag_that_can_change_after_the_comparison_is_not_that_comparison() {
    for body in [
        format!("let mut same = {SAME}; same = true; if !same {{ return err!(E::X); }}"),
        format!("let same = {SAME}; let same = allowed(); if !same {{ return err!(E::X); }}"),
    ] {
        assert_eq!(vault_bindings(&body), Vec::<String>::new(), "{body}");
    }
}

#[test]
fn a_macro_of_the_program_is_an_unknown() {
    let reasons = unknown_reasons(&anchor_go(
        "check_auth!(ctx.accounts.vault, ctx.accounts.authority);",
        VAULT_AND_AUTHORITY,
    ));
    assert!(
        reasons.iter().any(|r| r.contains("`check_auth!`")),
        "{reasons:?}"
    );
    let reasons = unknown_reasons(&anchor_go(
        "msg!(\"x\"); ctx.accounts.vault.total = 1;",
        VAULT_AND_AUTHORITY,
    ));
    assert_eq!(reasons, Vec::<String>::new());
}

#[test]
fn a_condition_that_is_not_fully_required_is_kept_whole() {
    for (check, guard) in [
        (
            "require!(!(ctx.accounts.vault.owner == a.key() && late), E::X);",
            "require !(vault.owner==a.key()&&late)",
        ),
        (
            "if !(ctx.accounts.vault.owner == a.key() || late) { return err!(E::X); }",
            "require (vault.owner==a.key()||late)",
        ),
        (
            "if ctx.accounts.vault.owner == a.key() && late { return err!(E::X); }",
            "require !(vault.owner==a.key()&&late)",
        ),
        (
            "if *ctx.accounts.vault.owner_is_frozen { return err!(E::X); }",
            "require !(*vault.owner_is_frozen)",
        ),
        (
            "require_eq!(ctx.accounts.vault.total, 5, E::X);",
            "require vault.total,5,E::X",
        ),
        (
            "require_gt!(ctx.accounts.vault.key(), a.key(), E::X);",
            "require vault.key(),a.key(),E::X",
        ),
    ] {
        let recorded: Vec<String> = entry_guards(&anchor_go(check, VAULT_AND_AUTHORITY), "go")
            .iter()
            .map(|g| {
                let (kind, detail) = g.split_once(' ').unwrap();
                let detail = detail.replace(' ', "").replace("ctx.accounts.", "");
                format!("{kind} {detail}")
            })
            .collect();
        assert_eq!(recorded, [guard], "{check}");
    }
}
