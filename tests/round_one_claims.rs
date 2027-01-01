mod support;

use serde_json::Value;
use support::{account, accounts, anchor, anchor_go, map_of, summary_of};

const NOTHING_FOUND: &str = "no check found for these accounts";
const NOT_AN_IDENTITY: &str = "a check was found, but none says which account this must be";
const TYPE_ONLY: &str = "only the type of these accounts is checked";

fn section_of(summary: &str, account_name: &str) -> Option<String> {
    let mut title = "";
    for line in summary.lines() {
        if !line.starts_with(' ') {
            title = line;
        } else if line.contains(account_name) {
            return Some(title.to_string());
        }
    }
    None
}

fn new_admin(attribute: &str, body: &str) -> String {
    anchor_go(
        body,
        &format!(
            "#[account(mut, has_one = authority)] pub vault: Account<'info, Vault>,
             pub authority: Signer<'info>,
             {attribute} pub new_admin: UncheckedAccount<'info>,"
        ),
    )
}

#[test]
fn an_account_that_only_must_not_be_the_default_key_is_not_called_unchecked() {
    let set = "ctx.accounts.vault.admin = ctx.accounts.new_admin.key();";
    let in_attribute = new_admin(
        "#[account(constraint = new_admin.key() != Pubkey::default())]",
        set,
    );
    let in_handler = new_admin(
        "",
        &format!(
            "require!(ctx.accounts.new_admin.key() != Pubkey::default(), ErrorCode::Bad); {set}"
        ),
    );
    for source in [in_attribute, in_handler] {
        assert_eq!(
            account(&map_of(&source), "go", "new_admin")["unbound"],
            true
        );
        let summary = summary_of(&source);
        assert_eq!(
            section_of(&summary, "new_admin").as_deref(),
            Some(NOT_AN_IDENTITY),
            "{summary}"
        );
        assert!(summary.contains("Pubkey::default()"), "{summary}");
    }
    let summary = summary_of(&new_admin("", set));
    assert_eq!(
        section_of(&summary, "new_admin").as_deref(),
        Some(NOTHING_FOUND),
        "{summary}"
    );
}

#[test]
fn a_typed_account_with_a_state_check_is_not_called_only_typed() {
    let with = |attribute: &str| {
        summary_of(&anchor_go(
            "ctx.accounts.vault.total += 1;",
            &format!(
                "#[account(mut{attribute})] pub vault: Account<'info, Vault>, pub payer: Signer<'info>,"
            ),
        ))
    };
    let checked = with(", constraint = vault.total > 5");
    assert_eq!(
        section_of(&checked, "vault").as_deref(),
        Some(NOT_AN_IDENTITY),
        "{checked}"
    );
    let bare = with("");
    assert_eq!(
        section_of(&bare, "vault").as_deref(),
        Some(TYPE_ONLY),
        "{bare}"
    );
}

fn transfers(first: &str, second: &str) -> Value {
    let transfer = |to: &str| {
        format!(
            "token::transfer(CpiContext::new(ctx.accounts.token_program.to_account_info(), Transfer {{
                from: ctx.accounts.from.to_account_info(),
                to: ctx.accounts.{to}.to_account_info(),
                authority: ctx.accounts.taker.to_account_info() }}), 1)?;"
        )
    };
    let body = format!(
        "let vault = &ctx.accounts.vault;
         let is_wrapped = vault.admin == wrapped_native_mint::ID || vault.owner == wrapped_native_mint::ID;
         if {first} {{ {} }}
         if {second} {{ {} }}",
        transfer("seller"),
        transfer("royalty")
    );
    map_of(&anchor(
        &format!("pub fn go(ctx: Context<Go>) -> Result<()> {{ {body} Ok(()) }}"),
        &accounts(
            "Go",
            "pub vault: Account<'info, Vault>,
             #[account(mut)] pub from: Account<'info, TokenAccount>,
             #[account(mut)] pub seller: Account<'info, TokenAccount>,
             #[account(mut)] pub royalty: Account<'info, TokenAccount>,
             pub taker: Signer<'info>,
             pub token_program: Program<'info, Token>,",
        ),
    ))
}

fn ties(map: &Value, to: &str) -> Vec<(String, usize)> {
    account(map, "go", "from")["bound_to"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|b| b["account"] == to)
        .map(|b| {
            (
                b["enforcement"]["condition"]
                    .as_str()
                    .unwrap_or("always")
                    .to_string(),
                1 + b["also_at"].as_array().map_or(0, Vec::len),
            )
        })
        .collect()
}

#[test]
fn a_condition_is_never_cut_in_the_middle() {
    let map = transfers(
        "vault.total == 0 || !is_wrapped",
        "vault.total > 1_000_000_000_000",
    );
    for (condition, _) in ties(&map, "taker") {
        assert!(!condition.contains("..."), "{condition}");
        assert_eq!(
            condition.matches('(').count(),
            condition.matches(')').count(),
            "{condition}"
        );
    }
}

#[test]
fn a_check_made_in_two_places_names_both() {
    let map = transfers("vault.total == 0", "vault.total > 7");
    assert_eq!(
        ties(&map, "taker"),
        [("vault.total == 0 || vault.total > 7".to_string(), 2)]
    );
    assert_eq!(ties(&map, "royalty"), [("vault.total > 7".to_string(), 1)]);
}

#[test]
fn a_flag_that_picks_one_of_two_checking_places_is_not_the_condition_of_the_check() {
    let map = transfers("vault.total == 0 || !is_wrapped", "vault.total != 0");
    let [(condition, places)] = &ties(&map, "taker")[..] else {
        panic!("{map}");
    };
    assert_eq!(*places, 2);
    assert_eq!(
        condition,
        "`vault.total != 0` decides which of these places runs it"
    );
}

#[test]
fn an_instruction_that_only_marks_the_state_mut_is_not_said_to_write_it() {
    let source = anchor(
        "pub fn set(ctx: Context<Set>) -> Result<()> { ctx.accounts.vault.total = 1; Ok(()) }
         pub fn put(ctx: Context<Set>) -> Result<()> { ctx.accounts.vault.total = 2; Ok(()) }
         pub fn read(ctx: Context<Read>) -> Result<()> { msg!(\"{}\", ctx.accounts.vault.total); Ok(()) }",
        &(accounts(
            "Set",
            "#[account(mut, has_one = authority)] pub vault: Account<'info, Vault>, pub authority: Signer<'info>,",
        ) + &accounts(
            "Read",
            "#[account(mut)] pub vault: Account<'info, Vault>, pub authority: Signer<'info>,",
        )),
    );
    let map = map_of(&source);
    let rule = &map["disagreements"][0];
    assert_eq!(rule["missing_in"][0]["instruction"], "read", "{rule}");
    let note = rule["note"].as_str().unwrap();
    assert!(note.contains("take this state type as writable"), "{note}");
    assert!(!note.contains("write this state type"), "{note}");
}

#[test]
fn a_value_with_two_origins_is_read_as_one_operand() {
    let map = map_of(&anchor_go(
        "let mut fee = 0;
         if ctx.accounts.vault.total > 5 { fee = ctx.accounts.vault.total; }
         if fee != 0 { require_keys_eq!(ctx.accounts.vault.admin, ctx.accounts.who.key()); }",
        "pub vault: Account<'info, Vault>, pub who: UncheckedAccount<'info>,",
    ));
    let condition = account(&map, "go", "who")["bound_to"][0]["enforcement"]["condition"]
        .as_str()
        .unwrap();
    assert_eq!(condition, "(0 or vault.total) != 0");
}

#[test]
fn a_constraint_without_a_value_is_quoted_as_written() {
    let summary = summary_of(&anchor_go(
        "ctx.accounts.vault.total = 1;",
        "#[account(zero)] pub vault: Account<'info, Vault>, pub payer: Signer<'info>,",
    ));
    assert!(summary.contains("has only `zero`"), "{summary}");
}
