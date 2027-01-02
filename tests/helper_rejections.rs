#[cfg(feature = "experimental")]
use support::native;
mod support;
use serde_json::Value;
use support::{
    VAULT_AND_AUTHORITY, accounts, anchor, anchor_go, bound_to, guard_lines, map_of,
    unknown_reasons,
};

const DIFFERENT: &str = "v.authority != s.key()";
const FIELD_EQUALITY: &str = "authority via field equality";
const NOT_PROVEN: &str = "is not proven to reject the instruction";

fn anchor_source(call: &str, helpers: &str) -> String {
    let source = anchor_go(call, VAULT_AND_AUTHORITY);
    format!("{source}\n{helpers}")
}

const ARGS: &str = "(&mut ctx.accounts.vault, &ctx.accounts.authority)";

fn helper(returns: &str, body: &str) -> String {
    format!("fn chk(v: &mut Vault, s: &Signer) {returns} {{ {body} }}")
}

fn unproven(source: &str) -> usize {
    unknown_reasons(source)
        .iter()
        .filter(|r| r.contains(NOT_PROVEN))
        .count()
}

fn checks(map: &Value) -> Vec<String> {
    let mut all = guard_lines(map, "go", "vault");
    all.extend(guard_lines(map, "go", "authority"));
    all
}

fn assert_not_enforced(source: &str) {
    let map = map_of(source);
    assert_eq!(
        bound_to(&map, "go", "vault"),
        Vec::<String>::new(),
        "{source}"
    );
    assert_eq!(checks(&map), Vec::<String>::new(), "{source}");
}

fn assert_enforced(source: &str) {
    let map = map_of(source);
    assert!(
        bound_to(&map, "go", "vault").contains(&FIELD_EQUALITY.to_string()),
        "{source}: {map}"
    );
    assert_eq!(unproven(source), 0, "{source}");
}

#[test]
fn a_helper_that_leaves_quietly_enforces_nothing() {
    for (returns, body, reported) in [
        (
            "",
            format!("if {DIFFERENT} {{ return; }} v.total = 1;"),
            false,
        ),
        (
            "-> bool",
            format!("if {DIFFERENT} {{ return false; }} true"),
            true,
        ),
        ("-> bool", "v.authority == s.key()".to_string(), true),
        ("-> u64", format!("if {DIFFERENT} {{ return 0; }} 1"), true),
        (
            "-> Option<u64>",
            format!("if {DIFFERENT} {{ return None; }} Some(1)"),
            true,
        ),
    ] {
        let source = anchor_source(&format!("chk{ARGS};"), &helper(returns, &body));
        assert_not_enforced(&source);
        assert_eq!(unproven(&source) > 0, reported, "{source}");
    }
}

#[test]
fn a_returned_value_that_cannot_be_classified_is_an_unknown() {
    for leave in ["return other(v);", "return result;", "return E::X.into();"] {
        let source = anchor_source(
            &format!("chk{ARGS}?;"),
            &(helper(
                "-> Result<()>",
                &format!("let result = other(v); if {DIFFERENT} {{ {leave} }} Ok(())"),
            ) + "fn other(_v: &Vault) -> Result<()> { Ok(()) }"),
        );
        assert_not_enforced(&source);
        assert_eq!(unproven(&source), 1, "{source}");
    }
}

#[test]
fn a_branch_that_may_leave_before_its_error_is_an_unknown() {
    let source = anchor_go(
        "if ctx.accounts.vault.authority != ctx.accounts.authority.key() {
             if ctx.accounts.vault.total == 0 { return Ok(()); }
             return err!(E::X);
         }",
        VAULT_AND_AUTHORITY,
    );
    assert_not_enforced(&source);
    assert_eq!(unproven(&source), 1);
}

#[test]
fn a_helper_that_rejects_is_enforced() {
    for reject in [
        "return Err(E::X.into());",
        "return err!(E::X);",
        "Err(E::X)?;",
        "return Err(E::X).into();",
        "return Err(E::X).map_err(Into::into);",
        "msg!(\"no\"); return Err(E::X.into());",
        "for i in 0..3 { if i == 1 { break; } } return err!(E::X);",
        "panic!(\"no\");",
        "unreachable!()",
    ] {
        assert_enforced(&anchor_source(
            &format!("chk{ARGS}?;"),
            &helper(
                "-> Result<()>",
                &format!("if {DIFFERENT} {{ {reject} }} Ok(())"),
            ),
        ));
    }
    assert_enforced(&anchor_source(
        &format!("chk{ARGS}?;"),
        &helper(
            "-> Result<()>",
            &format!("if {DIFFERENT} {{ err!(E::X) }} else {{ Ok(()) }}"),
        ),
    ));
}

const REJECTING: &str = "if v.authority != s.key() { return err!(E::X); } Ok(())";
const REQUIRING: &str = "require_keys_eq!(v.authority, s.key(), E::X); Ok(())";

#[test]
fn an_error_the_caller_discards_enforces_nothing() {
    for body in [
        REJECTING,
        REQUIRING,
        "assert_keys_eq!(v.authority, s.key()); Ok(())",
    ] {
        for call in [
            format!("let _ = chk{ARGS};"),
            format!("chk{ARGS}.ok();"),
            format!("if chk{ARGS}.is_err() {{ msg!(\"no\"); }}"),
            format!("if let Err(e) = chk{ARGS} {{ msg!(\"no\"); }}"),
            format!("let _checked = chk{ARGS};"),
            format!("match chk{ARGS} {{ Ok(_) => {{}}, Err(_) => {{}} }}"),
            format!("chk{ARGS}.unwrap_or_default();"),
            format!("let quiet = || -> Result<()> {{ chk{ARGS}?; Ok(()) }}; let _ = quiet();"),
        ] {
            let source = anchor_source(&call, &helper("-> Result<()>", body));
            assert_not_enforced(&source);
            assert_eq!(unproven(&source), 1, "{source}");
        }
    }
}

#[test]
fn an_error_the_caller_passes_on_is_enforced() {
    for body in [REJECTING, REQUIRING] {
        for call in [
            format!("chk{ARGS}?;"),
            format!("chk{ARGS}.map_err(|e| e)?;"),
            format!("chk{ARGS}.unwrap();"),
            format!("chk{ARGS}.expect(\"checked\");"),
            format!("let checked = chk{ARGS}; msg!(\"x\"); checked?;"),
            format!("if chk{ARGS}.is_err() {{ return err!(E::X); }}"),
            format!("if let Err(e) = chk{ARGS} {{ return Err(e); }}"),
            format!("match chk{ARGS} {{ Ok(_) => {{}}, Err(e) => return Err(e) }}"),
            format!("let Ok(_) = chk{ARGS} else {{ return err!(E::X); }};"),
            format!("return chk{ARGS};"),
        ] {
            assert_enforced(&anchor_source(&call, &helper("-> Result<()>", body)));
        }
    }
}

#[test]
fn an_error_type_the_caller_matches_partly_is_not_enforced() {
    let source = anchor_source(
        &format!("if let Err(E::X) = chk{ARGS} {{ return err!(E::X); }}"),
        &helper(
            "-> std::result::Result<(), E>",
            "if v.authority != s.key() { return Err(E::X); } Ok(())",
        ),
    );
    assert_not_enforced(&source);
    assert_eq!(unproven(&source), 1);
}

#[test]
fn a_nested_helper_is_enforced_only_when_every_caller_passes_the_error_on() {
    let nested = helper("-> Result<()>", "inner(v, s)?; Ok(())")
        + "fn inner(v: &mut Vault, s: &Signer) -> Result<()> { require_keys_eq!(v.authority, s.key()); Ok(()) }";
    assert_enforced(&anchor_source(&format!("chk{ARGS}?;"), &nested));
    let dropped = anchor_source(&format!("let _ = chk{ARGS};"), &nested);
    assert_not_enforced(&dropped);
    assert_eq!(unproven(&dropped), 1);
}

#[test]
fn a_panic_is_enforced_even_when_the_result_is_discarded() {
    for body in [
        "assert_eq!(v.authority, s.key()); Ok(())",
        "if v.authority != s.key() { panic!(\"no\"); } Ok(())",
    ] {
        assert_enforced(&anchor_source(
            &format!("let _ = chk{ARGS};"),
            &helper("-> Result<()>", body),
        ));
    }
}

#[test]
fn a_helper_called_both_ways_keeps_the_enforced_check_and_repeats_nothing() {
    let body = "v.total = 1; assert!(v.total > 0); unseen::call(v); require_keys_eq!(v.authority, s.key(), E::X); Ok(())";
    let of = |call: String| anchor_source(&call, &helper("-> Result<()>", body));
    let once = of(format!("chk{ARGS}?;"));
    for both in [
        of(format!("let _ = chk{ARGS}; chk{ARGS}?;")),
        of(format!("chk{ARGS}?; let _ = chk{ARGS};")),
    ] {
        let (one, two) = (map_of(&once), map_of(&both));
        assert!(bound_to(&two, "go", "vault").contains(&FIELD_EQUALITY.to_string()));
        assert_eq!(checks(&one).len(), checks(&two).len(), "{two}");
        assert_eq!(
            unknown_reasons(&once).len() + 1,
            unknown_reasons(&both).len()
        );
        assert_eq!(unproven(&both), 1);
    }
}

#[cfg(feature = "experimental")]
#[test]
fn a_native_helper_called_both_ways_keeps_the_enforced_check_and_repeats_nothing() {
    let helpers = native_helper(
        "-> ProgramResult",
        "assert!(v.key != a.key); if !v.is_signer { return Err(ProgramError::MissingRequiredSignature); } Ok(())",
    );
    for call in [
        "let _ = chk(vault, authority); chk(vault, authority)?;",
        "chk(vault, authority)?; let _ = chk(vault, authority);",
    ] {
        let source = native_source(call, &helpers);
        let mut guards = native_guards(&source);
        guards.sort();
        assert_eq!(
            guards,
            [
                "key-neq vault.key != authority.key",
                "signer vault.is_signer"
            ]
        );
        assert_eq!(unproven(&source), 1);
    }
}

#[test]
fn a_bool_helper_is_enforced_only_when_the_caller_rejects_its_answer() {
    for body in [
        "if v.authority != s.key() { return false; } true",
        "v.authority == s.key()",
        "if v.authority != s.key() { false } else { true }",
    ] {
        for call in [
            format!("if !chk{ARGS} {{ return err!(E::X); }}"),
            format!("let ok = chk{ARGS}; if !ok {{ return err!(E::X); }}"),
        ] {
            assert_enforced(&anchor_source(&call, &helper("-> bool", body)));
        }
        for call in [
            format!("if !chk{ARGS} {{ msg!(\"no\"); }}"),
            format!("if chk{ARGS} {{ return err!(E::X); }}"),
            format!("if !chk{ARGS} && ctx.accounts.vault.total == 0 {{ return err!(E::X); }}"),
        ] {
            let map = map_of(&anchor_source(&call, &helper("-> bool", body)));
            assert!(
                !bound_to(&map, "go", "vault").contains(&FIELD_EQUALITY.to_string()),
                "{call} {body}: {map}"
            );
        }
    }
}

#[test]
fn a_bool_helper_with_a_second_way_to_pass_is_an_unknown() {
    let source = anchor_source(
        &format!("if !chk{ARGS} {{ return err!(E::X); }}"),
        &helper(
            "-> bool",
            "if v.total == 0 { return true; } v.authority == s.key()",
        ),
    );
    let map = map_of(&source);
    assert_eq!(bound_to(&map, "go", "vault"), Vec::<String>::new());
    assert!(
        checks(&map).iter().all(|c| c.starts_with("one-of ")),
        "{map}"
    );
    assert_eq!(unproven(&source), 1);
}

#[test]
fn an_accounts_method_follows_the_same_rule() {
    let source = |call: &str| {
        anchor(
            &format!("pub fn go(ctx: Context<Go>) -> Result<()> {{ {call} Ok(()) }}"),
            &(accounts("Go", VAULT_AND_AUTHORITY)
                + "impl<'info> Go<'info> { fn chk(&self) -> Result<()> {
                     require_keys_eq!(self.vault.authority, self.authority.key()); Ok(()) } }"),
        )
    };
    assert_enforced(&source("ctx.accounts.chk()?;"));
    let dropped = source("let _ = ctx.accounts.chk();");
    assert_not_enforced(&dropped);
    assert_eq!(unproven(&dropped), 1);
}

#[cfg(feature = "experimental")]
const READ_TWO: &str = "let it = &mut accounts.iter();
let vault = next_account_info(it)?;
let authority = next_account_info(it)?;
";

#[cfg(feature = "experimental")]
fn native_source(call: &str, helpers: &str) -> String {
    native(&format!("{READ_TWO}{call}\nOk(())"), helpers)
}

#[cfg(feature = "experimental")]
fn native_guards(source: &str) -> Vec<String> {
    guard_lines(&map_of(source), "process_instruction", "vault")
}

#[cfg(feature = "experimental")]
fn native_helper(returns: &str, body: &str) -> String {
    format!("fn chk(v: &AccountInfo, a: &AccountInfo) {returns} {{ {body} }}")
}

#[cfg(feature = "experimental")]
#[test]
fn a_native_helper_that_leaves_quietly_enforces_nothing() {
    for (returns, body, reported) in [
        ("", "if v.key != a.key { return; } msg!(\"x\");", false),
        ("-> bool", "if v.key != a.key { return false; } true", true),
        ("-> bool", "v.key == a.key", true),
        ("-> u64", "if v.key != a.key { return 0; } 1", true),
        ("", "if !v.is_signer { return; } msg!(\"x\");", false),
        ("-> bool", "if !v.is_signer { return false; } true", true),
    ] {
        let source = native_source("chk(vault, authority);", &native_helper(returns, body));
        assert_eq!(native_guards(&source), Vec::<String>::new(), "{source}");
        assert_eq!(unproven(&source) > 0, reported, "{source}");
    }
}

#[cfg(feature = "experimental")]
#[test]
fn a_native_signer_check_that_returns_success_enforces_nothing() {
    let source = native_source("if !vault.is_signer { return Ok(()); }", "");
    assert_eq!(native_guards(&source), Vec::<String>::new());
    let source = native_source(
        "if !vault.is_signer { return other(vault); }",
        "fn other(_v: &AccountInfo) -> ProgramResult { Ok(()) }",
    );
    assert_eq!(native_guards(&source), Vec::<String>::new());
    assert_eq!(unproven(&source), 1);
}

#[cfg(feature = "experimental")]
#[test]
fn a_native_error_counts_only_when_the_caller_passes_it_on() {
    for (body, guard) in [
        (
            "if v.key != a.key { return Err(ProgramError::InvalidArgument); } Ok(())",
            "key-eq vault.key == authority.key",
        ),
        (
            "if !v.is_signer { return Err(ProgramError::MissingRequiredSignature); } Ok(())",
            "signer vault.is_signer",
        ),
    ] {
        let helpers = native_helper("-> ProgramResult", body);
        for call in [
            "chk(vault, authority)?;",
            "chk(vault, authority).unwrap();",
            "if let Err(e) = chk(vault, authority) { return Err(e); }",
        ] {
            let source = native_source(call, &helpers);
            assert_eq!(native_guards(&source), [guard], "{source}");
            assert_eq!(unproven(&source), 0, "{source}");
        }
        for call in [
            "let _ = chk(vault, authority);",
            "chk(vault, authority).ok();",
            "if chk(vault, authority).is_err() { msg!(\"no\"); }",
        ] {
            let source = native_source(call, &helpers);
            assert_eq!(native_guards(&source), Vec::<String>::new(), "{source}");
            assert_eq!(unproven(&source), 1, "{source}");
        }
    }
}

#[cfg(feature = "experimental")]
#[test]
fn a_native_bool_helper_is_enforced_when_the_caller_rejects_its_answer() {
    let source = native_source(
        "if !chk(vault, authority) { return Err(ProgramError::InvalidArgument); }",
        &native_helper("-> bool", "v.key == a.key"),
    );
    assert_eq!(
        native_guards(&source),
        ["key-eq vault.key == authority.key"]
    );
    assert_eq!(unproven(&source), 0);
}

#[cfg(feature = "experimental")]
#[test]
fn a_dispatch_arm_that_discards_the_handler_error_enforces_nothing() {
    let guards = |arm: &str| {
        let source = native(
            &format!("match data[0] {{ 0 => {arm}, _ => Err(ProgramError::InvalidArgument) }}"),
            &format!(
                "fn run(accounts: &[AccountInfo]) -> ProgramResult {{ {READ_TWO}
                 if vault.key != authority.key {{ return Err(ProgramError::InvalidArgument); }} Ok(()) }}"
            ),
        );
        guard_lines(&map_of(&source), "run", "vault")
    };
    assert_eq!(
        guards("run(accounts)"),
        ["key-eq vault.key == authority.key"]
    );
    assert_eq!(
        guards("{ run(accounts)?; Ok(()) }"),
        ["key-eq vault.key == authority.key"]
    );
    assert_eq!(
        guards("{ let _ = run(accounts); Ok(()) }"),
        Vec::<String>::new()
    );
}

#[test]
fn a_bool_helper_inside_require_is_printed_as_the_check_it_makes() {
    let map = map_of(&anchor_source(
        &format!("require!(chk{ARGS}, E::X);"),
        &helper("-> bool", "v.authority == s.key()"),
    ));
    assert_eq!(bound_to(&map, "go", "vault"), [FIELD_EQUALITY]);
    assert_eq!(
        guard_lines(&map, "go", "vault"),
        ["key-eq vault.authority == authority.key()"]
    );
}

#[test]
fn an_option_turned_into_an_error_is_enforced() {
    let source = anchor_source(
        &format!("chk{ARGS}.ok_or(E::X)?;"),
        &helper(
            "-> Option<u64>",
            &format!("if {DIFFERENT} {{ return None; }} Some(1)"),
        ),
    );
    assert_eq!(bound_to(&map_of(&source), "go", "vault"), [FIELD_EQUALITY]);
    let dropped = source.replace(".ok_or(E::X)?", ".ok_or(E::X).ok()");
    assert_ne!(dropped, source);
    assert_not_enforced(&dropped);
}

#[test]
fn a_check_inside_a_closure_counts_only_when_it_panics() {
    let source = |check: &str| {
        anchor_go(
            &format!(
                "let quiet = || -> Result<()> {{ {check}(ctx.accounts.vault.authority, ctx.accounts.authority.key()); Ok(()) }};
                 let _ = quiet();"
            ),
            VAULT_AND_AUTHORITY,
        )
    };
    let dropped = source("require_keys_eq!");
    assert_not_enforced(&dropped);
    assert_eq!(unproven(&dropped), 1);
    assert_enforced(&source("assert_eq!"));
}

#[cfg(feature = "experimental")]
#[test]
fn a_native_require_counts_only_when_the_caller_passes_its_error_on() {
    let helpers = native_helper(
        "-> ProgramResult",
        "require!(v.key == a.key, ProgramError::InvalidArgument); Ok(())",
    );
    let kept = native_source("chk(vault, authority)?;", &helpers);
    assert_eq!(native_guards(&kept), ["key-eq vault.key == authority.key"]);
    let dropped = native_source("let _ = chk(vault, authority);", &helpers);
    assert_eq!(native_guards(&dropped), Vec::<String>::new());
    assert_eq!(unproven(&dropped), 1);
}
