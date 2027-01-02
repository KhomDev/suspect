#![cfg(feature = "experimental")]

mod support;

use support::{accounts, anchor, native};
use suspect::diff::{self, Change, Source};
use suspect::scan::{FrameworkChoice, load_program};
use suspect::span::Span;

const BODY: &str = "Ok(())";
const PAY: &str = "**ctx.accounts.vault.to_account_info().try_borrow_mut_lamports()? -= 1;\nOk(())";
const PAY_ONLY: &str = "**ctx.accounts.vault.to_account_info().try_borrow_mut_lamports()? -= 1;";
const ALWAYS: &str = "require_keys_eq!(ctx.accounts.vault.owner, ctx.accounts.who.key());";
const SOMETIMES: &str =
    "if n == 0 { require_keys_eq!(ctx.accounts.vault.owner, ctx.accounts.who.key()); }";
const VAULT: &str = "#[account(mut)] pub vault: Account<'info, Vault>,";
const WHO: &str = "pub who: UncheckedAccount<'info>,";

fn go(body: &str, fields: &[&str]) -> String {
    anchor(
        &format!("pub fn go(ctx: Context<Go>, n: u64) -> Result<()> {{\n{body}\n}}"),
        &accounts("Go", &format!("\n{}\n", fields.join("\n"))),
    )
}

fn two(first: (&str, &str, &str), second: (&str, &str, &str)) -> String {
    let of = |(name, body, _): (&str, &str, &str)| {
        format!(
            "pub fn {name}(ctx: Context<{name}Accounts>, n: u64) -> Result<()> {{\n{body}\nOk(())\n}}"
        )
    };
    let fields = |(name, _, fields): (&str, &str, &str)| {
        accounts(&format!("{name}Accounts"), &format!("\n{fields}\n"))
    };
    anchor(
        &format!("{}\n{}", of(first), of(second)),
        &format!("{}{}", fields(first), fields(second)),
    )
}

fn line(change: &Change) -> String {
    let kind = serde_json::to_value(change.kind).unwrap();
    let at = |span: &Option<Span>| {
        span.as_ref()
            .map_or("-".to_string(), |s| s.start.to_string())
    };
    let mut out = format!(
        "{} {} {}>{}",
        kind.as_str().unwrap(),
        change.instructions.join("+"),
        at(&change.old_span),
        at(&change.new_span)
    );
    for (name, value) in [
        ("on", &change.account),
        ("was", &change.was),
        ("now", &change.now),
        ("why", &change.reason),
    ] {
        if let Some(value) = value {
            out += &format!(" | {name} {value}");
        }
    }
    out
}

fn diff_lines(old: &str, new: &str) -> Vec<String> {
    let load = |source: &str| {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("src/lib.rs"), source).unwrap();
        load_program(dir.path(), FrameworkChoice::Auto).unwrap().0
    };
    let (old, new) = (load(old), load(new));
    let diff = diff::build(
        &Source {
            label: "old",
            program: &old,
        },
        &Source {
            label: "new",
            program: &new,
        },
    )
    .unwrap();
    let renames = diff.matched_as_renames.iter().map(|r| {
        format!(
            "renamed {} in {}: {} > {}",
            r.what, r.instruction, r.old, r.new
        )
    });
    diff.changes.iter().map(line).chain(renames).collect()
}

const GOLDEN: &str = "tests/diff_lines.txt";

#[test]
fn every_change_is_reported_as_pinned_in_both_directions() {
    let mut all = String::new();
    let mut show = |title: &str, old: String, new: String| {
        for (direction, from, to) in [("there", &old, &new), ("back", &new, &old)] {
            all += &format!("== {title}, {direction}\n");
            for l in diff_lines(from, to) {
                all += &format!("{l}\n");
            }
        }
    };
    let signer = "pub who: Signer<'info>,";
    let maybe = "pub who: Option<Signer<'info>>,";
    let owned = "require!(ctx.accounts.vault.owner == ctx.accounts.who.key(), E);\nOk(())";
    let addr = |a: &str| format!("#[account(address = {a})] pub who: UncheckedAccount<'info>,");
    show(
        "optional signer",
        go(PAY, &[VAULT, signer]),
        go(PAY, &[VAULT, maybe]),
    );
    show(
        "sysvar",
        go(BODY, &["pub who: Sysvar<'info, Rent>,"]),
        go(BODY, &["pub who: Sysvar<'info, Clock>,"]),
    );
    show(
        "own constant",
        go(BODY, &[VAULT, &addr("ADMIN")]) + "const ADMIN: Pubkey = A;",
        go(BODY, &[VAULT, &addr("TREASURY")]) + "const TREASURY: Pubkey = A;",
    );
    show(
        "signer or",
        go(PAY, &[VAULT, signer]),
        go(
            &format!("require!(ctx.accounts.who.is_signer || n == 0, E);\n{PAY}"),
            &[VAULT, WHO],
        ),
    );
    show(
        "one of several",
        go(owned, &[VAULT, WHO]),
        go(
            "require!(ctx.accounts.vault.owner == ctx.accounts.who.key() || n == 0, E);\nOk(())",
            &[VAULT, WHO],
        ),
    );
    show(
        "pair",
        go(
            "require!(ctx.accounts.vault.owner == ctx.accounts.who.key(), E);\nrequire!(ctx.accounts.who.is_signer, E);\nOk(())",
            &[VAULT, WHO],
        ),
        go(
            "require!((ctx.accounts.vault.owner == ctx.accounts.who.key() && ctx.accounts.who.is_signer) || n == 0, E);\nOk(())",
            &[VAULT, WHO],
        ),
    );
    show(
        "renamed and one of",
        go(owned, &[VAULT, WHO]),
        go(
            "require!(ctx.accounts.vault.owner == ctx.accounts.boss.key() || n == 0, E);\nOk(())",
            &[VAULT, "pub boss: UncheckedAccount<'info>,"],
        ),
    );
    show(
        "renamed field",
        go(owned, &[VAULT, WHO]),
        go(owned, &[VAULT, WHO])
            .replace("vault.owner", "vault.keeper")
            .replace("pub owner: Pubkey", "pub keeper: Pubkey"),
    );
    let who_must_sign = (
        "pay",
        PAY_ONLY,
        "#[account(mut)] pub vault: Account<'info, Vault>, pub who: Signer<'info>,",
    );
    let open = (
        "open",
        "",
        "#[account(mut)] pub vault: Account<'info, Vault>, pub any: UncheckedAccount<'info>,",
    );
    let open_pay = ("open", PAY_ONLY, open.2);
    let settle = |name: &'static str| {
        (
            name,
            "require_keys_eq!(ctx.accounts.vault.owner, ctx.accounts.who.key());",
            who_must_sign.2,
        )
    };
    show(
        "an instruction without a signer is new",
        go(BODY, &[VAULT, signer]),
        two(who_must_sign, open_pay),
    );
    show(
        "an instruction has a new name",
        two(who_must_sign, settle("settle")),
        two(who_must_sign, settle("finish")),
    );
    show(
        "two instructions swap to names with other rules",
        two(settle("settle"), open),
        two(settle("finish"), ("close", "", open.2)),
    );
    show(
        "an instruction with a new name and one more account",
        two(who_must_sign, settle("settle")),
        two(
            who_must_sign,
            (
                "finish",
                settle("settle").1,
                "#[account(mut)] pub vault: Account<'info, Vault>, pub who: Signer<'info>, pub any: UncheckedAccount<'info>,",
            ),
        ),
    );
    let of = |constraint: &str, account: &str| {
        go(
            BODY,
            &[VAULT, &format!("{constraint}\npub item: {account},")],
        )
    };
    show(
        "the type of an account",
        of("", "Account<'info, Vault>"),
        of("", "Account<'info, Config>"),
    );
    show(
        "a token account becomes a mint",
        of(
            "#[account(token::mint = vault)]",
            "Account<'info, TokenAccount>",
        ),
        of(
            "#[account(mint::authority = vault)]",
            "Account<'info, Mint>",
        ),
    );
    show(
        "init becomes init_if_needed",
        of(
            "#[account(init, payer = who, space = 8)]",
            "Account<'info, Vault>",
        ),
        of(
            "#[account(init_if_needed, payer = who, space = 8)]",
            "Account<'info, Vault>",
        ),
    );
    show(
        "init is gone",
        of(
            "#[account(init, payer = who, space = 8)]",
            "Account<'info, Vault>",
        ),
        of("", "Account<'info, Vault>"),
    );
    show(
        "not equal to another account",
        go(
            "require_keys_neq!(ctx.accounts.vault.key(), ctx.accounts.who.key());\nOk(())",
            &[VAULT, WHO],
        ),
        go(BODY, &[VAULT, WHO]),
    );
    show(
        "equal turns into not equal",
        go(
            "require_keys_eq!(ctx.accounts.vault.owner, ctx.accounts.who.key());\nOk(())",
            &[VAULT, WHO],
        ),
        go(
            "require_keys_neq!(ctx.accounts.vault.owner, ctx.accounts.who.key());\nOk(())",
            &[VAULT, WHO],
        ),
    );
    show(
        "a check of an optional account",
        go(
            BODY,
            &[
                VAULT,
                "#[account(address = vault.owner)] pub who: UncheckedAccount<'info>,",
            ],
        ),
        go(
            BODY,
            &[
                VAULT,
                "#[account(address = vault.owner)] pub who: Option<UncheckedAccount<'info>>,",
            ],
        ),
    );
    show(
        "a check of another account that needs the optional one",
        go(
            BODY,
            &[
                "#[account(mut, constraint = vault.owner == ADMIN)] pub vault: Account<'info, Vault>,",
                WHO,
            ],
        ),
        go(
            BODY,
            &[
                VAULT,
                "#[account(constraint = vault.owner == ADMIN)] pub who: Option<UncheckedAccount<'info>>,",
            ],
        ),
    );
    show(
        "the same check twice, once only sometimes",
        go(&format!("{SOMETIMES}\n{ALWAYS}\nOk(())"), &[VAULT, WHO]),
        go(&format!("{SOMETIMES}\nOk(())"), &[VAULT, WHO]),
    );
    show(
        "the same check twice, first always",
        go(&format!("{ALWAYS}\n{SOMETIMES}\nOk(())"), &[VAULT, WHO]),
        go(&format!("{SOMETIMES}\n{SOMETIMES}\nOk(())"), &[VAULT, WHO]),
    );
    show(
        "the checked field is another one",
        go(&format!("{ALWAYS}\nOk(())"), &[VAULT, WHO]),
        go(
            &format!("{ALWAYS}\nOk(())").replace("vault.owner", "vault.admin"),
            &[VAULT, WHO],
        ),
    );
    show(
        "two checks can take the place of one",
        go(&format!("{ALWAYS}\nOk(())"), &[VAULT, WHO]),
        go(
            &format!("{ALWAYS}\n{ALWAYS}\nOk(())")
                .replacen("vault.owner", "vault.admin", 1)
                .replacen("vault.owner", "vault.authority", 1),
            &[VAULT, WHO],
        ),
    );
    show(
        "the check now needs an unread call",
        go(&format!("{ALWAYS}\nOk(())"), &[VAULT, WHO]),
        go(
            "other::check(&ctx.accounts.who, &ctx.accounts.vault)?;\nOk(())",
            &[VAULT, WHO],
        ),
    );
    show(
        "the signer check now needs an unread call",
        go(
            "require!(ctx.accounts.who.is_signer, E);\nOk(())",
            &[VAULT, WHO],
        ),
        go("other::check(&ctx.accounts.who)?;\nOk(())", &[VAULT, WHO]),
    );
    show(
        "an unread call takes another account",
        go(
            &format!("{ALWAYS}\nOk(())"),
            &[VAULT, WHO, "pub any: UncheckedAccount<'info>,"],
        ),
        go(
            "other::check(&ctx.accounts.any)?;\nOk(())",
            &[VAULT, WHO, "pub any: UncheckedAccount<'info>,"],
        ),
    );
    show(
        "an account and its checks are gone",
        go(
            &format!("{ALWAYS}\nOk(())"),
            &[VAULT, WHO, "pub payer: Signer<'info>,"],
        ),
        go(BODY, &[VAULT, "pub payer: Signer<'info>,"]),
    );
    show(
        "two accounts and the check between them are gone",
        go(
            "require_keys_eq!(ctx.accounts.one.key(), ctx.accounts.two.key());\nOk(())",
            &[
                VAULT,
                "pub one: UncheckedAccount<'info>, pub two: UncheckedAccount<'info>,",
            ],
        ),
        go(BODY, &[VAULT]),
    );
    show(
        "a check that is always there turns undecided",
        go(
            "require_keys_eq!(ctx.accounts.who.key(), ADMIN);\nOk(())",
            &[WHO],
        ),
        go(
            "let ok = other::check();\nif ok { require_keys_eq!(ctx.accounts.who.key(), ADMIN); }\nOk(())",
            &[WHO],
        ),
    );
    show(
        "an account is only tested to pick a branch",
        go(
            "require_keys_eq!(ctx.accounts.who.key(), ADMIN);\nOk(())",
            &[WHO],
        ),
        go(
            "if ctx.accounts.who.key() == ADMIN { msg!(\"a\"); }\nOk(())",
            &[WHO],
        ),
    );
    show(
        "an account is only checked for its data",
        go(
            "require_keys_eq!(ctx.accounts.who.key(), ADMIN);\nOk(())",
            &[WHO],
        ),
        go(
            "require!(!ctx.accounts.who.data_is_empty(), E);\nOk(())",
            &[WHO],
        ),
    );
    show(
        "an account loses its partner",
        go(&format!("{ALWAYS}\nOk(())"), &[VAULT, WHO]),
        go(BODY, &[VAULT, WHO]),
    );
    show(
        "an account of a type loses its partner",
        go(
            BODY,
            &[
                VAULT,
                "#[account(has_one = vault)] pub item: Account<'info, Item>,",
            ],
        ) + "#[account] pub struct Item { pub vault: Pubkey }",
        go(BODY, &[VAULT, "pub item: Account<'info, Item>,"])
            + "#[account] pub struct Item { pub vault: Pubkey }",
    );
    show(
        "a new account has no check",
        go(BODY, &[VAULT]),
        go(BODY, &[VAULT, WHO]),
    );
    show(
        "the body cannot be read any more",
        go(PAY, &[VAULT, signer]),
        go(PAY, &[VAULT, signer]).replace(&format!("{{\n{PAY}\n}}"), "{ other::handler(ctx, n) }"),
    );
    show(
        "accounts move into a group",
        go(&format!("{ALWAYS}\nOk(())"), &[VAULT, WHO]),
        go(
            &format!("{ALWAYS}\nOk(())").replace("accounts.", "accounts.base."),
            &["pub base: Base<'info>,"],
        ) + &accounts("Base", &format!("\n{VAULT}\n{WHO}\n")),
    );
    show(
        "two accounts get new names and swap types",
        go(
            BODY,
            &[
                VAULT,
                "pub one: Account<'info, Config>, pub two: Signer<'info>,",
            ],
        ),
        go(
            BODY,
            &[
                VAULT,
                "pub left: Account<'info, Config>, pub right: Signer<'info>,",
            ],
        ),
    );
    show(
        "a read-only account gets a new name and becomes writable",
        go(BODY, &[VAULT, "pub one: Account<'info, Config>,"]),
        go(
            BODY,
            &[VAULT, "#[account(mut)] pub left: Account<'info, Config>,"],
        ),
    );
    show(
        "a renamed field is only compared with another field of its own account",
        go(
            "require!(ctx.accounts.vault.admin == ctx.accounts.vault.owner, E);\nOk(())",
            &[VAULT],
        ),
        go(
            "require!(ctx.accounts.vault.zone == ctx.accounts.vault.owner, E);\nOk(())",
            &[VAULT],
        )
        .replace("pub admin: Pubkey", "pub zone: Pubkey"),
    );
    show(
        "an account of another type has the same check",
        go(&format!("{ALWAYS}\nOk(())"), &[VAULT, WHO]),
        go(
            &format!("{ALWAYS}\nOk(())").replace("accounts.who", "accounts.boss"),
            &[VAULT, "pub boss: AccountInfo<'info>,"],
        ),
    );
    show(
        "a writable account has the same check",
        go(&format!("{ALWAYS}\nOk(())"), &[VAULT, WHO]),
        go(
            &format!("{ALWAYS}\nOk(())").replace("accounts.who", "accounts.boss"),
            &[VAULT, "#[account(mut)] pub boss: UncheckedAccount<'info>,"],
        ),
    );
    show(
        "one of two accounts that nothing checks has another name",
        go(BODY, &[VAULT, WHO]),
        go(BODY, &[VAULT, "pub boss: UncheckedAccount<'info>,"]),
    );
    show(
        "a renamed account with a check that is now made sometimes",
        go(&format!("{ALWAYS}\nOk(())"), &[VAULT, WHO]),
        go(
            &format!("{SOMETIMES}\nOk(())").replace("accounts.who", "accounts.whoever"),
            &[VAULT, "pub whoever: UncheckedAccount<'info>,"],
        ),
    );
    show(
        "a renamed signer that must sign sometimes",
        go(
            &format!("require!(ctx.accounts.who.is_signer, E);\n{ALWAYS}\nOk(())"),
            &[VAULT, WHO],
        ),
        go(
            &format!("if n == 1 {{ require!(ctx.accounts.who.is_signer, E); }}\n{ALWAYS}\nOk(())")
                .replace("accounts.who", "accounts.boss"),
            &[VAULT, "pub boss: UncheckedAccount<'info>,"],
        ),
    );
    show(
        "one account goes and another of its kind comes with another check",
        go(&format!("{ALWAYS}\nOk(())"), &[VAULT, WHO]),
        go(
            "require_keys_eq!(ctx.accounts.boss.key(), ADMIN);\nOk(())",
            &[
                VAULT,
                "pub boss: UncheckedAccount<'info>, pub who_else: Signer<'info>,",
            ],
        ),
    );
    show(
        "a renamed signer need not sign any more",
        go(&format!("{ALWAYS}\nOk(())"), &[VAULT, signer]),
        go(
            &format!("{ALWAYS}\nOk(())").replace("accounts.who", "accounts.boss"),
            &[VAULT, "pub boss: UncheckedAccount<'info>,"],
        ),
    );
    show(
        "a renamed account loses one of two checks",
        go(
            &format!("{ALWAYS}\nrequire_keys_neq!(ctx.accounts.who.key(), ADMIN);\nOk(())"),
            &[VAULT, WHO],
        ),
        go(
            &format!("{ALWAYS}\nOk(())").replace("accounts.who", "accounts.boss"),
            &[VAULT, "pub boss: UncheckedAccount<'info>,"],
        ),
    );
    let native_go = |checks: &str| {
        native(
            &format!(
                "let it = &mut accounts.iter();\nlet vault = next_account_info(it)?;\nlet who = next_account_info(it)?;\n{checks}\nOk(())"
            ),
            "",
        )
    };
    show(
        "a native program loses its checks",
        native_go(
            "if !who.is_signer { return Err(ProgramError::MissingRequiredSignature); }\nif vault.owner != program_id { return Err(ProgramError::IllegalOwner); }",
        ),
        native_go("if vault.owner != program_id { return Err(ProgramError::IllegalOwner); }"),
    );
    if std::env::var("UPDATE_GOLDEN").is_ok() {
        std::fs::write(GOLDEN, all).unwrap();
        return;
    }
    let pinned = std::fs::read_to_string(GOLDEN).unwrap().replace('\r', "");
    assert_eq!(all, pinned, "read the drift, then run UPDATE_GOLDEN=1");
}
