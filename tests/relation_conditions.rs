mod support;
use support::{anchor_go, bound_to, map_of};

const AUTHORITY: &str = "pub authority: Signer<'info>,";

fn go_with(constraint: &str, others: &str) -> serde_json::Value {
    map_of(&anchor_go(
        "",
        &format!(
            "#[account(mut, constraint = {constraint})] pub vault: Account<'info, Vault>, {others}"
        ),
    ))
}

#[test]
fn an_equality_in_one_side_of_an_or_binds_nothing() {
    let m = go_with(
        "vault.authority == authority.key() || vault.total == 0",
        AUTHORITY,
    );
    assert_eq!(bound_to(&m, "go", "vault"), Vec::<String>::new());
}

#[test]
fn a_negated_equality_is_not_an_equality() {
    let m = go_with("!(vault.authority == authority.key())", AUTHORITY);
    assert!(
        !bound_to(&m, "go", "vault")
            .iter()
            .any(|b| b.contains("field equality")),
        "{m}"
    );
}

#[test]
fn both_sides_of_an_and_bind() {
    let m = go_with(
        "vault.authority == authority.key() && vault.admin == admin.key()",
        "pub authority: Signer<'info>, pub admin: Signer<'info>,",
    );
    assert_eq!(
        bound_to(&m, "go", "vault"),
        ["admin via field equality", "authority via field equality"]
    );
}

#[test]
fn a_name_that_contains_the_letters_if_is_read_whole() {
    let m = map_of(&anchor_go(
        "",
        "#[account(mut, constraint = config.verifier == verifier.key())] pub config: Account<'info, Config>,
         pub verifier: Signer<'info>,",
    ));
    assert_eq!(
        bound_to(&m, "go", "config"),
        ["verifier via field equality"]
    );
}
