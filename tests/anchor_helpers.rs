mod support;
use support::{
    VAULT_AND_AUTHORITY, accounts, anchor, bound_to, guard_lines, instruction, map_of,
    unknown_reasons,
};

const TWO_VAULTS: &str = "#[account(mut)] pub vault_a: Account<'info, Vault>,
    #[account(mut)] pub vault_b: Account<'info, Vault>,
    pub alice: Signer<'info>, pub bob: Signer<'info>,";

#[test]
fn a_helper_called_twice_checks_both_sets_of_accounts() {
    let m = map_of(&anchor(
        "pub fn go(ctx: Context<Go>) -> Result<()> {
            chk(&ctx.accounts.vault_a, &ctx.accounts.alice)?;
            chk(&ctx.accounts.vault_b, &ctx.accounts.bob)?; Ok(()) }",
        &(accounts("Go", TWO_VAULTS)
            + "fn chk(v: &Vault, s: &Signer) -> Result<()> { require_keys_eq!(v.authority, s.key()); Ok(()) }"),
    ));
    assert_eq!(
        guard_lines(&m, "go", "vault_a"),
        ["key-eq vault_a.authority, alice.key()"]
    );
    assert_eq!(
        guard_lines(&m, "go", "vault_b"),
        ["key-eq vault_b.authority, bob.key()"]
    );
}

#[test]
fn a_field_with_the_name_of_a_parameter_keeps_its_name() {
    let m = map_of(&anchor(
        "pub fn go(ctx: Context<Go>) -> Result<()> { chk(&ctx.accounts.vault, &ctx.accounts.authority) }",
        &(accounts("Go", VAULT_AND_AUTHORITY)
            + "fn chk(state: &Vault, owner: &Signer) -> Result<()> { require_keys_eq!(state.owner, owner.key()); Ok(()) }"),
    ));
    assert_eq!(
        guard_lines(&m, "go", "vault"),
        ["key-eq vault.owner, authority.key()"]
    );
}

#[test]
fn swapped_parameter_names_are_substituted_at_once() {
    let m = map_of(&anchor(
        "pub fn go(ctx: Context<Go>) -> Result<()> { chk(&ctx.accounts.vault_b, &ctx.accounts.vault_a) }",
        &(accounts("Go", TWO_VAULTS)
            + "fn chk(vault_a: &Vault, vault_b: &Vault) -> Result<()> { require!(vault_a.owner == crate::ID && vault_b.admin == crate::ID, E::X); Ok(()) }"),
    ));
    assert_eq!(
        guard_lines(&m, "go", "vault_a"),
        ["require vault_b.owner == crate::ID && vault_a.admin == crate::ID, E::X"]
    );
}

#[test]
fn an_access_control_function_is_followed_with_its_arguments() {
    let m = map_of(&anchor(
        "#[access_control(only_admin(&ctx.accounts.vault, &ctx.accounts.authority))]
         pub fn go(ctx: Context<Go>) -> Result<()> { ctx.accounts.vault.total = 1; Ok(()) }",
        &(accounts("Go", VAULT_AND_AUTHORITY)
            + "fn only_admin<'a>(vault: &Account<'a, Vault>, s: &Signer<'a>) -> Result<()> { require_keys_eq!(vault.admin, s.key()); Ok(()) }"),
    ));
    assert_eq!(
        bound_to(&m, "go", "vault"),
        [
            "authority via field equality",
            "authority via guard `key-eq`"
        ]
    );
}

#[test]
fn an_access_control_function_that_is_not_in_the_tree_is_an_unknown() {
    let reasons = unknown_reasons(&anchor(
        "#[access_control(ext::only_admin(&ctx))]
         pub fn go(ctx: Context<Go>) -> Result<()> { ctx.accounts.vault.total = 1; Ok(()) }",
        &accounts("Go", VAULT_AND_AUTHORITY),
    ));
    assert!(
        reasons.iter().any(|r| r.contains("ext::only_admin")),
        "{reasons:?}"
    );
}

#[test]
fn a_body_that_only_hands_its_context_to_unseen_code_is_not_read() {
    let m = map_of(&anchor(
        "pub fn go(ctx: Context<Go>) -> Result<()> { ext_crate::withdraw::run(ctx) }",
        &accounts("Go", VAULT_AND_AUTHORITY),
    ));
    assert_eq!(instruction(&m, "go")["body_resolved"], false);
}

#[test]
fn more_helper_calls_than_the_cap_are_an_unknown_and_not_a_hang() {
    const NAMES: usize = 24;
    const MOST_HELPER_CALLS: usize = 511;
    let fields: String = (0..NAMES)
        .map(|i| format!("pub a{i}: Signer<'info>, pub b{i}: Signer<'info>,\n"))
        .collect();
    for (helper_calls, cut) in [
        (MOST_HELPER_CALLS, false),
        (MOST_HELPER_CALLS + 1, true),
        (NAMES * NAMES, true),
    ] {
        let calls: String = (0..helper_calls)
            .map(|n| {
                format!(
                    "chk(&ctx.accounts.a{}, &ctx.accounts.b{})?;\n",
                    n / NAMES,
                    n % NAMES
                )
            })
            .collect();
        let reasons = unknown_reasons(&anchor(
            &format!("pub fn go(ctx: Context<Go>) -> Result<()> {{ {calls} Ok(()) }}"),
            &(accounts("Go", &fields)
                + "fn chk(a: &Signer, b: &Signer) -> Result<()> { require_keys_neq!(a.key(), b.key()); Ok(()) }"),
        ));
        assert_eq!(
            reasons
                .iter()
                .any(|r| r.contains("the rest were not examined")),
            cut,
            "{helper_calls}: {reasons:?}"
        );
    }
}

#[test]
fn a_body_that_checks_before_it_hands_its_context_on_was_read() {
    let m = map_of(&anchor(
        "pub fn go(ctx: Context<Go>) -> Result<()> {
            require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key());
            ext_crate::withdraw::run(ctx) }",
        &accounts("Go", VAULT_AND_AUTHORITY),
    ));
    assert_eq!(instruction(&m, "go")["body_resolved"], true);
}
