#![cfg(feature = "experimental")]

mod support;

use support::{accounts, anchor, native};
use suspect::map::{self, Map};
use suspect::scan::{FrameworkChoice, load_program};

const GOLDEN: &str = "tests/map_lines.txt";
const VAULT: &str = "#[account(mut)] pub vault: Account<'info, Vault>,";
const WHO: &str = "pub who: UncheckedAccount<'info>,";

fn map_of(source: &str) -> Map {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), source).unwrap();
    let (program, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    map::build(&program)
}

fn go(body: &str, fields: &[&str]) -> String {
    program(&[("go", body, &fields.join("\n"))])
}

fn program(instructions: &[(&str, &str, &str)]) -> String {
    let functions: Vec<String> = instructions
        .iter()
        .map(|(name, body, _)| {
            format!(
                "pub fn {name}(ctx: Context<{name}_>, n: u64) -> Result<()> {{\n{body}\nOk(())\n}}"
            )
        })
        .collect();
    let structs: String = instructions
        .iter()
        .map(|(name, _, fields)| accounts(&format!("{name}_"), &format!("\n{fields}\n")))
        .collect();
    anchor(&functions.join("\n"), &structs)
}

fn only_in_json(map: &Map) -> String {
    let mut out = String::new();
    for ins in &map.instructions {
        let statuses: Vec<String> = ins
            .accounts
            .iter()
            .map(|a| format!("{} {:?}", a.name, a.status))
            .collect();
        out += &format!("json {}: {}\n", ins.name, statuses.join(", "));
        for gap in &ins.unresolved {
            out += &format!(
                "json {}: gap about [{}], leaves a question: {}\n",
                ins.name,
                gap.accounts.join(", "),
                gap.leaves_a_question
            );
        }
    }
    out
}

fn many_accounts(count: usize) -> String {
    (0..count)
        .map(|i| format!("pub a{i}: UncheckedAccount<'info>,"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn many_writers(count: usize) -> String {
    let own = "#[account(mut, has_one = authority)] pub vault: Account<'info, Vault>, pub authority: Signer<'info>,";
    let open =
        "#[account(mut)] pub vault: Account<'info, Vault>, pub authority: UncheckedAccount<'info>,";
    let names: Vec<String> = (0..count).map(|i| format!("w{i}")).collect();
    let mut all: Vec<(&str, &str, &str)> = names.iter().map(|n| (n.as_str(), "", open)).collect();
    let kept: Vec<String> = (0..count).map(|i| format!("k{i}")).collect();
    all.extend(kept.iter().map(|n| (n.as_str(), "", own)));
    program(&all)
}

#[test]
fn the_whole_map_is_as_pinned() {
    let mut all = String::new();
    let mut show = |title: &str, source: &str, view: fn(&Map) -> String| {
        let map = map_of(source);
        all += &format!("== {title}\n{}{}\n", view(&map), only_in_json(&map));
    };
    show(
        "checks that need an optional account",
        &go(
            "",
            &[
                "#[account(mut)] pub vault: Account<'info, Vault>,",
                "#[account(constraint = vault.owner == ADMIN, address = vault.admin)] pub who: Option<UncheckedAccount<'info>>,",
                "pub boss: Option<Signer<'info>>,",
                "pub payer: Signer<'info>,",
            ],
        ),
        map::text,
    );
    show(
        "token fields",
        &go(
            "",
            &[
                "#[account(token::mint = mint, token::authority = who)] pub token: Account<'info, TokenAccount>,",
                "#[account(mint::authority = who, mint::freeze_authority = other)] pub mint: Account<'info, Mint>,",
                "#[account(constraint = token.mint == third.mint)] pub third: Account<'info, TokenAccount>,",
                WHO,
                "pub other: UncheckedAccount<'info>,",
            ],
        ),
        map::text,
    );
    show(
        "the same relation in several places",
        &go(
            "if n == 1 { require_keys_eq!(ctx.accounts.vault.owner, ctx.accounts.who.key()); }
if n == 2 { require_keys_eq!(ctx.accounts.vault.admin, ctx.accounts.who.key()); }
if n == 3 { require_keys_eq!(ctx.accounts.vault.owner, ctx.accounts.other.key()); }
require_keys_eq!(ctx.accounts.vault.owner, ctx.accounts.other.key());
require_keys_eq!(ctx.accounts.vault.admin, ctx.accounts.other.key());",
            &[VAULT, WHO, "pub other: UncheckedAccount<'info>,"],
        ),
        map::text,
    );
    show(
        "one helper called twice",
        &(go(
            "if n == 1 { same(&ctx.accounts.vault, &ctx.accounts.who)?; } else { same(&ctx.accounts.vault, &ctx.accounts.who)?; }",
            &[VAULT, WHO],
        ) + "fn same(v: &Account<Vault>, w: &AccountInfo) -> Result<()> { require_keys_eq!(v.owner, w.key()); Ok(()) }"),
        map::text,
    );
    show(
        "accounts that only pick a branch",
        &go(
            "if ctx.accounts.who.key() == ADMIN { msg!(\"a\"); }
if ctx.accounts.vault.owner == ctx.accounts.other.key() { msg!(\"b\"); }
if ctx.accounts.vault.total == 5 { msg!(\"c\"); }
if ctx.accounts.data.data_is_empty() { msg!(\"d\"); }
if ctx.accounts.boss.key() == ADMIN { msg!(\"e\"); }
require!(!ctx.accounts.boss.data_is_empty(), E);",
            &[
                VAULT,
                WHO,
                "pub other: UncheckedAccount<'info>, pub data: UncheckedAccount<'info>, pub boss: UncheckedAccount<'info>,",
            ],
        ),
        map::text,
    );
    show(
        "accounts that only pick a branch, in short",
        &go(
            "if ctx.accounts.who.key() == ADMIN { msg!(\"a\"); }
require!(!ctx.accounts.other.data_is_empty(), E);
require!(ctx.accounts.vault.total > 0, E);",
            &[VAULT, WHO, "pub other: UncheckedAccount<'info>,"],
        ),
        map::summary,
    );
    show(
        "gaps that leave a question and gaps that do not",
        &go(
            "other::check(&ctx.accounts.payer)?;
other::check(&ctx.accounts.who)?;
other::check(&ctx.accounts.tied)?;
other::check(n)?;",
            &[
                VAULT,
                WHO,
                "pub payer: Signer<'info>, #[account(address = ADMIN)] pub tied: UncheckedAccount<'info>,",
            ],
        ),
        map::text,
    );
    show(
        "a gap about a tied account when nobody is known to sign",
        &go(
            "other::check(&ctx.accounts.tied)?;",
            &[
                VAULT,
                "#[account(address = ADMIN)] pub tied: UncheckedAccount<'info>,",
            ],
        ),
        map::text,
    );
    show(
        "a gap that cannot hide a signer check",
        &go(
            "require!(mix(ctx.accounts.tied.key()) == n, E);",
            &["#[account(address = ADMIN)] pub tied: UncheckedAccount<'info>,"],
        ),
        map::text,
    );
    show(
        "eight rows and six names",
        &go("", &[VAULT, &many_accounts(8)]),
        map::summary,
    );
    show(
        "nine rows",
        &go("", &[VAULT, &many_accounts(9)]),
        map::summary,
    );
    for count in [8, 10] {
        let names: Vec<String> = (0..count).map(|i| format!("i{i}")).collect();
        let all: Vec<(&str, &str, &str)> = names.iter().map(|n| (n.as_str(), "", WHO)).collect();
        show(
            &format!("{count} instructions with an unchecked account"),
            &program(&all),
            map::summary,
        );
    }
    show(
        "accounts named by an address derived from both",
        &go(
            "",
            &[
                VAULT,
                "pub other: UncheckedAccount<'info>, #[account(seeds = [vault.key().as_ref(), other.key().as_ref()], bump)] pub who: UncheckedAccount<'info>,",
            ],
        ),
        map::text,
    );
    show(
        "two relations of one pair on one line, sometimes",
        &go(
            "if n == 1 { require!(ctx.accounts.vault.owner == ctx.accounts.who.key() && ctx.accounts.vault.admin == ctx.accounts.who.key(), E); }",
            &[VAULT, WHO],
        ),
        map::text,
    );
    show(
        "typed accounts that only pick a branch",
        &go(
            "if ctx.accounts.vault.key() == ADMIN { msg!(\"a\"); }
if ctx.accounts.config.key() == ADMIN || n == 1 { msg!(\"b\"); }
if ctx.accounts.config.admin == ctx.accounts.payer.key() || n == 2 { msg!(\"c\"); }
if ctx.accounts.config.verifier == ctx.accounts.vault.owner { msg!(\"d\"); }",
            &[
                VAULT,
                "pub config: Account<'info, Config>, pub payer: Signer<'info>,",
            ],
        ),
        map::text,
    );
    show(
        "a tied account that also picks a branch, in short",
        &go(
            "if ctx.accounts.who.key() == ADMIN { msg!(\"a\"); }",
            &[
                VAULT,
                "#[account(address = vault.owner)] pub who: UncheckedAccount<'info>,",
            ],
        ),
        map::summary,
    );
    show(
        "an optional account that is created if needed",
        &go(
            "",
            &[
                "#[account(init_if_needed, payer = who, space = 8)] pub item: Option<Account<'info, Vault>>, #[account(mut)] pub who: UncheckedAccount<'info>, pub system_program: Program<'info, System>,",
            ],
        ),
        map::text,
    );
    let compared_with_itself = |check: &str| {
        let fields = "#[account(mut)] pub vault: Account<'info, Vault>,";
        program(&[
            ("one", check, fields),
            ("two", check, fields),
            ("three", "", fields),
        ])
    };
    show(
        "a field compared with the key of its own account",
        &compared_with_itself("require!(ctx.accounts.vault.owner == ctx.accounts.vault.key(), E);"),
        map::text,
    );
    show(
        "a field compared with a field of its own account",
        &compared_with_itself("require!(ctx.accounts.vault.owner == ctx.accounts.vault.admin, E);"),
        map::text,
    );
    show(
        "a native helper with an account that nothing checks",
        &native(
            "let it = &mut accounts.iter();
let vault = next_account_info(it)?;
let who = next_account_info(it)?;
if !who.is_signer { return Err(ProgramError::MissingRequiredSignature); }
helper(vault)?;
Ok(())",
            "fn helper(a: &AccountInfo) -> ProgramResult { msg!(\"a\"); Ok(()) }",
        ),
        map::text,
    );
    show(
        "a macro and a file that were not read, in short",
        &(go("", &[VAULT]) + "\nmod missing;\nmake_checks! { Accounts, b }\n"),
        map::summary,
    );
    show(
        "six writers without a check",
        &many_writers(6),
        map::summary,
    );
    show(
        "seven writers without a check",
        &many_writers(7),
        map::summary,
    );
    let compared_with_a_field = |other: &str| {
        let ok = "require!(ctx.accounts.vault.owner == ctx.accounts.config.admin, E);";
        let fields =
            "#[account(mut)] pub vault: Account<'info, Vault>, pub config: Account<'info, Config>,";
        program(&[
            ("one", ok, fields),
            ("two", ok, fields),
            ("three", other, fields),
        ])
    };
    show(
        "a field compared with a field, and one that is not",
        &compared_with_a_field(""),
        map::text,
    );
    show(
        "another field of the writer has the partner",
        &compared_with_a_field(
            "require!(ctx.accounts.vault.admin == ctx.accounts.config.admin, E);",
        ),
        map::text,
    );
    show(
        "another field of the writer has the partner, turned",
        &compared_with_a_field(
            "require!(ctx.accounts.config.admin == ctx.accounts.vault.admin, E);",
        ),
        map::text,
    );
    show(
        "another field of the writer has another field of the partner",
        &compared_with_a_field(
            "require!(ctx.accounts.config.verifier == ctx.accounts.vault.admin, E);",
        ),
        map::text,
    );
    show(
        "two fields of one account are compared",
        &compared_with_a_field(
            "require!(ctx.accounts.vault.admin == ctx.accounts.vault.owner, E);",
        ),
        map::text,
    );
    let compared_with_a_key = |other: &str| {
        let ok = "require!(ctx.accounts.vault.owner == ctx.accounts.owner.key(), E);";
        let fields = "#[account(mut)] pub vault: Account<'info, Vault>, pub owner: Signer<'info>,";
        program(&[
            ("one", ok, fields),
            ("two", ok, fields),
            ("three", other, fields),
        ])
    };
    show(
        "the partner is tied to another field",
        &compared_with_a_key("require!(ctx.accounts.vault.admin == ctx.accounts.owner.key(), E);"),
        map::text,
    );
    show(
        "the partner is a signer of a call only",
        &compared_with_a_key("require!(ctx.accounts.vault.key() == ctx.accounts.vault.owner, E);"),
        map::text,
    );
    let writer = "#[account(mut)] pub vault: Account<'info, Vault>, pub payer: Signer<'info>,";
    let owner = "require!(ctx.accounts.vault.owner == ctx.accounts.owner.key(), E);";
    let owned = "#[account(mut)] pub vault: Account<'info, Vault>, pub owner: Signer<'info>,";
    let sends = "anchor_lang::system_program::transfer(CpiContext::new(ctx.accounts.system.to_account_info(), Transfer { from: ctx.accounts.payer.to_account_info(), to: ctx.accounts.vault.to_account_info() }), n)?;";
    show(
        "another signer that only pays",
        &program(&[
            ("one", owner, owned),
            ("two", owner, owned),
            (
                "three",
                sends,
                &format!("{writer} pub system: Program<'info, System>,"),
            ),
            ("four", "", writer),
        ]),
        map::text,
    );
    show(
        "a native program",
        &native(
            "let it = &mut accounts.iter();
let vault = next_account_info(it)?;
let who = next_account_info(it)?;
let admin = next_account_info(it)?;
if !who.is_signer { return Err(ProgramError::MissingRequiredSignature); }
other::check(admin)?;
if vault.owner != program_id { return Err(ProgramError::IllegalOwner); }
helper(vault, admin)?;
Ok(())",
            "fn helper(a: &AccountInfo, b: &AccountInfo) -> ProgramResult { if a.key != b.key { return Err(ProgramError::InvalidArgument); } Ok(()) }",
        ),
        map::text,
    );
    let unread = go("", &[VAULT, WHO]).replace("{\n\nOk(())\n}", "{ other::handler(ctx, n) }");
    show("a body that was not read", &unread, map::text);
    show(
        "a body that was not read, gaps only",
        &unread,
        map::unresolved,
    );
    show(
        "a macro and a file that were not read",
        &(go("", &[VAULT]) + "\nmod missing;\nmake_checks! { Accounts, b }\n"),
        map::text,
    );
    if std::env::var("UPDATE_GOLDEN").is_ok() {
        std::fs::write(GOLDEN, all).unwrap();
        return;
    }
    let pinned = std::fs::read_to_string(GOLDEN).unwrap().replace('\r', "");
    assert_eq!(all, pinned, "read the drift, then run UPDATE_GOLDEN=1");
}

#[test]
fn an_instruction_is_found_by_its_full_name_or_its_last_part() {
    let map = |name: &str| {
        let mut map = map_of(&go("", &[VAULT]));
        map.instructions[0].name = name.to_string();
        map
    };
    for (name, asked) in [("go", "go"), ("pool::go", "go"), ("pool::go", "pool::go")] {
        assert!(map::one_instruction(&map(name), asked).is_ok(), "{asked}");
    }
    for (name, asked) in [("pool::go", "pool"), ("go", "pool::go"), ("going", "go")] {
        assert!(map::one_instruction(&map(name), asked).is_err(), "{asked}");
    }
}
