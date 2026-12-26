mod support;
use support::{VAULT_AND_AUTHORITY, account, accounts, anchor, anchor_go, map_of, unknown_reasons};

fn assert_one_reason_names(source: &str, words: &str) {
    let reasons = unknown_reasons(source);
    assert!(
        reasons.iter().any(|r| r.contains(words)),
        "{words}: {reasons:?}"
    );
}

#[test]
fn a_custom_error_does_not_hide_mut_or_signer() {
    let m = map_of(&anchor_go(
        "",
        "#[account(mut @ E::X)] pub vault: Account<'info, Vault>,
         #[account(signer @ E::X)] pub authority: AccountInfo<'info>,",
    ));
    assert_eq!(account(&m, "go", "vault")["writable"], true);
    assert_eq!(account(&m, "go", "authority")["signer"], true);
}

#[test]
fn a_zero_account_is_writable() {
    let m = map_of(&anchor_go(
        "",
        "#[account(zero)] pub vault: AccountLoader<'info, Vault>, pub authority: Signer<'info>,",
    ));
    assert_eq!(account(&m, "go", "vault")["writable"], true);
}

#[test]
fn accounts_nested_too_deep_are_an_unknown() {
    let nested: String = (0..6)
        .map(|i| {
            let next = i + 1;
            accounts(&format!("L{i}"), &format!("pub l{next}: L{next}<'info>,"))
        })
        .collect();
    let source = anchor(
        "pub fn go(ctx: Context<L0>) -> Result<()> { Ok(()) }",
        &(nested + &accounts("L6", "#[account(mut)] pub vault: Account<'info, Vault>,")),
    );
    assert_one_reason_names(&source, "nested more than");
}

#[test]
fn a_constraint_on_a_nested_accounts_field_is_an_unknown() {
    let source = anchor(
        "pub fn go(ctx: Context<Go>) -> Result<()> { Ok(()) }",
        &(accounts(
            "Go",
            "#[account(constraint = inner.vault.authority == authority.key())] pub inner: Inner<'info>,
             pub authority: Signer<'info>,",
        ) + &accounts("Inner", "#[account(mut)] pub vault: Account<'info, Vault>,")),
    );
    assert_one_reason_names(&source, "nested accounts field `inner`");
}

#[test]
fn a_second_declaration_of_an_account_is_an_unknown() {
    let source = anchor_go(
        "",
        "#[cfg(feature = \"a\")] #[account(has_one = authority)] pub vault: Account<'info, Vault>,
         #[cfg(not(feature = \"a\"))] pub vault: Account<'info, Config>,
         pub authority: Signer<'info>,",
    );
    assert_one_reason_names(&source, "`vault` is declared more than once");
}

#[test]
fn an_instruction_without_a_readable_context_is_an_unknown() {
    let source = anchor(
        "pub fn go(ctx: GoCtx) -> Result<()> { ctx.accounts.vault.total = 1; Ok(()) }",
        &(accounts("Go", VAULT_AND_AUTHORITY)
            + "type GoCtx<'a, 'b, 'c, 'info> = Context<'a, 'b, 'c, 'info, Go<'info>>;"),
    );
    assert_one_reason_names(&source, "instruction go does not take a `Context<..>`");
}
