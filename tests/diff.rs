mod support;

use std::collections::BTreeSet;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;
use support::{accounts, anchor, validate};
use suspect::checks::{CheckKind, Enforcement};
use suspect::diff::{self, ChangeKind, Diff, Source};
use suspect::scan::{FrameworkChoice, load_program};

const VAULT: &str = "#[account(mut, has_one = authority)] pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,";
const VAULT_WITHOUT_LINK: &str = "#[account(mut)] pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,";
const PAY: &str = "**ctx.accounts.vault.to_account_info().try_borrow_mut_lamports()? -= 1;";

fn program(body: &str, fields: &str) -> String {
    anchor(
        &format!("pub fn withdraw(ctx: Context<Withdraw>) -> Result<()> {{ {body} Ok(()) }}"),
        &accounts("Withdraw", fields),
    )
}

fn write(dir: &Path, files: &[(&str, &str)]) {
    for (name, source) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }
}

fn diff_trees(old: &[(&str, &str)], new: &[(&str, &str)]) -> Diff {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write(a.path(), old);
    write(b.path(), new);
    let (old, _) = load_program(a.path(), FrameworkChoice::Auto).unwrap();
    let (new, _) = load_program(b.path(), FrameworkChoice::Auto).unwrap();
    diff::build(
        &Source {
            label: "old",
            program: &old,
        },
        &Source {
            label: "new",
            program: &new,
        },
    )
    .unwrap()
}

fn diff_of(old: &str, new: &str) -> Diff {
    diff_trees(&[("src/lib.rs", old)], &[("src/lib.rs", new)])
}

fn was(diff: &Diff, kind: ChangeKind) -> Vec<&str> {
    diff.changes
        .iter()
        .filter(|c| c.kind == kind)
        .map(|c| c.was.as_deref().or(c.account.as_deref()).unwrap_or(""))
        .collect()
}

fn now(diff: &Diff, kind: ChangeKind) -> Vec<&str> {
    diff.changes
        .iter()
        .filter(|c| c.kind == kind)
        .map(|c| c.now.as_deref().unwrap_or(""))
        .collect()
}

#[test]
fn a_program_compared_with_itself_has_no_change() {
    let source = program(PAY, VAULT);
    let diff = diff_of(&source, &source);
    assert!(diff.changes.is_empty(), "{:#?}", diff.changes);
    assert!(diff.matched_as_renames.is_empty());
}

#[test]
fn a_removed_has_one_is_reported_with_both_places() {
    let diff = diff_of(&program(PAY, VAULT), &program(PAY, VAULT_WITHOUT_LINK));
    assert_eq!(
        was(&diff, ChangeKind::Removed),
        ["vault.authority == authority.key()"]
    );
    let change = &diff.changes[0];
    assert_eq!(change.instructions, ["withdraw"]);
    assert!(change.old_span.is_some() && change.new_span.is_some());
    assert_eq!(was(&diff, ChangeKind::Unbound), ["bound to authority"]);
}

#[test]
fn a_restored_has_one_is_an_added_check_and_nothing_is_removed() {
    let diff = diff_of(&program(PAY, VAULT_WITHOUT_LINK), &program(PAY, VAULT));
    assert_eq!(
        now(&diff, ChangeKind::Added),
        ["vault.authority == authority.key()"]
    );
    assert!(!diff.has_any(&[ChangeKind::Removed, ChangeKind::Unbound]));
}

#[test]
fn a_signer_turned_into_a_plain_account_is_a_removed_signature() {
    let plain = VAULT.replace("Signer<'info>", "UncheckedAccount<'info>");
    let diff = diff_of(&program(PAY, VAULT), &program(PAY, &plain));
    assert!(was(&diff, ChangeKind::Removed).contains(&"authority must sign"));
    assert_eq!(
        diff.changes
            .iter()
            .filter(|c| c.kind == ChangeKind::NoSigner)
            .count(),
        1
    );
}

#[test]
fn a_check_moved_from_the_attribute_to_the_handler_is_not_a_change() {
    let body = format!(
        "require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key()); {PAY}"
    );
    let diff = diff_of(&program(PAY, VAULT), &program(&body, VAULT_WITHOUT_LINK));
    assert!(diff.changes.is_empty(), "{:#?}", diff.changes);
}

#[test]
fn a_check_put_behind_a_condition_is_weakened() {
    let always = format!(
        "require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key()); {PAY}"
    );
    let sometimes = format!(
        "if ctx.accounts.vault.total > 5 {{ require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key()); }} {PAY}"
    );
    let diff = diff_of(
        &program(&always, VAULT_WITHOUT_LINK),
        &program(&sometimes, VAULT_WITHOUT_LINK),
    );
    assert_eq!(
        was(&diff, ChangeKind::Weakened),
        ["vault.authority == authority.key()"]
    );
    let back = diff_of(
        &program(&sometimes, VAULT_WITHOUT_LINK),
        &program(&always, VAULT_WITHOUT_LINK),
    );
    assert_eq!(back.changes.len(), 1, "{:#?}", back.changes);
    assert_eq!(back.changes[0].kind, ChangeKind::Strengthened);
}

#[test]
fn a_check_against_another_field_is_a_replaced_check() {
    let other = "#[account(mut, constraint = vault.admin == authority.key())] pub vault: Account<'info, Vault>,
        pub authority: Signer<'info>,";
    let diff = diff_of(&program(PAY, VAULT), &program(PAY, other));
    assert_eq!(
        was(&diff, ChangeKind::Changed),
        ["vault.authority == authority.key()"]
    );
    assert_eq!(
        now(&diff, ChangeKind::Changed),
        ["vault.admin == authority.key()"]
    );
}

#[test]
fn a_renamed_account_is_not_a_change_and_the_rename_is_listed() {
    let renamed = VAULT.replace("pub vault:", "pub treasury_vault:");
    let body = PAY.replace("accounts.vault", "accounts.treasury_vault");
    let diff = diff_of(&program(PAY, VAULT), &program(&body, &renamed));
    assert!(diff.changes.is_empty(), "{:#?}", diff.changes);
    assert_eq!(diff.matched_as_renames.len(), 1);
    assert_eq!(diff.matched_as_renames[0].old, "vault");
    assert_eq!(diff.matched_as_renames[0].new, "treasury_vault");
}

#[test]
fn a_renamed_state_field_is_not_a_change() {
    let old = program(PAY, VAULT).replace("admin", "unused");
    let new = old.replace("authority", "controller");
    let diff = diff_of(&old, &new);
    assert!(diff.changes.is_empty(), "{:#?}", diff.changes);
}

#[test]
fn a_renamed_instruction_is_not_a_change() {
    let old = program(PAY, VAULT);
    let new = old
        .replace("fn withdraw", "fn pay_out")
        .replace("Withdraw", "PayOut");
    let diff = diff_of(&old, &new);
    assert!(diff.changes.is_empty(), "{:#?}", diff.changes);
    assert_eq!(diff.matched_as_renames[0].what, "instruction");
}

#[test]
fn a_renamed_account_that_also_lost_its_check_is_still_reported() {
    let renamed = VAULT_WITHOUT_LINK.replace("pub vault:", "pub treasury_vault:");
    let body = PAY.replace("accounts.vault", "accounts.treasury_vault");
    let diff = diff_of(&program(PAY, VAULT), &program(&body, &renamed));
    assert!(diff.has_any(&[ChangeKind::Removed]), "{:#?}", diff.changes);
}

#[test]
fn moved_and_reformatted_files_are_not_a_change() {
    let body = "use anchor_lang::prelude::*;\npub mod accounts;\nuse accounts::*;
        #[program] pub mod p { use super::*;
          pub fn withdraw(ctx: Context<Withdraw>) -> Result<()> { **ctx.accounts.vault.to_account_info().try_borrow_mut_lamports()? -= 1; Ok(()) } }";
    let fields = format!(
        "use anchor_lang::prelude::*;\n\n{}\n#[account] pub struct Vault {{ pub authority: Pubkey, pub admin: Pubkey, pub owner: Pubkey, pub total: u64 }}",
        accounts(
            "Withdraw",
            &VAULT.replace(
                ", has_one = authority",
                ",\n   // the owner\n   has_one =\n   authority"
            )
        )
    );
    let diff = diff_trees(
        &[("src/lib.rs", &program(PAY, VAULT))],
        &[
            ("programs/p/src/lib.rs", body),
            ("programs/p/src/accounts.rs", &fields),
        ],
    );
    assert!(diff.changes.is_empty(), "{:#?}", diff.changes);
}

#[test]
fn instructions_of_one_name_in_two_programs_are_compared_each_with_its_own() {
    let one_and_pay = |pay: &str| {
        anchor(
            &format!(
                "pub fn withdraw(ctx: Context<Withdraw>) -> Result<()> {{ {PAY} Ok(()) }}
                 pub fn pay(ctx: Context<Pay>) -> Result<()> {{ {PAY} Ok(()) }}"
            ),
            &[accounts("Withdraw", VAULT), accounts("Pay", pay)].concat(),
        )
    };
    let (linked, open) = (one_and_pay(VAULT), one_and_pay(VAULT_WITHOUT_LINK));
    let (a, b) = ("programs/a/src/lib.rs", "programs/b/src/lib.rs");
    let same = [(a, linked.as_str()), (b, open.as_str())];
    assert!(diff_trees(&same, &same).changes.is_empty());
    let diff = diff_trees(&same, &[(a, &open), (b, &open)]);
    assert_eq!(was(&diff, ChangeKind::Removed).len(), 1);
    let place = diff.changes[0]
        .new_span
        .as_ref()
        .or(diff.changes[0].old_span.as_ref());
    assert!(
        place.unwrap().file.starts_with("programs/a"),
        "{:#?}",
        diff.changes
    );
}

fn twice(first: &str, second: &str) -> String {
    let go = "pub fn go(ctx: Context<GO>) -> Result<()> { BODY Ok(()) }";
    let variant = |cfg: &str, accounts: &str| {
        format!(
            "#[cfg({cfg})] {}",
            go.replace("GO", accounts).replace("BODY", PAY)
        )
    };
    anchor(
        &(variant("feature = \"dev\"", "Dev") + &variant("not(feature = \"dev\")", "Main")),
        &(accounts("Dev", first) + &accounts("Main", second)),
    )
}

const MINE: &str =
    "#[account(mut)] pub vault: Account<'info, Vault>, pub config: Account<'info, Config>,
    pub operator: Signer<'info>,";

#[test]
fn a_program_with_two_instructions_of_one_name_does_not_differ_from_itself() {
    let source = twice(VAULT, VAULT_WITHOUT_LINK);
    assert_eq!(diff_of(&source, &source).changes, []);
    let same = twice(VAULT, VAULT);
    assert_eq!(diff_of(&same, &same).changes, []);
}

#[test]
fn two_instructions_of_one_name_may_change_places() {
    let (one, other) = (twice(VAULT, MINE), twice(MINE, VAULT));
    assert_eq!(diff_of(&one, &other).changes, []);
}

#[test]
fn a_check_lost_in_one_of_two_instructions_of_one_name_is_the_only_change() {
    let whole = twice(VAULT, MINE);
    for (weaker, comment) in [
        (twice(VAULT_WITHOUT_LINK, MINE), "in place"),
        (twice(MINE, VAULT_WITHOUT_LINK), "moved"),
    ] {
        let diff = diff_of(&whole, &weaker);
        assert_eq!(
            was(&diff, ChangeKind::Removed),
            ["vault.authority == authority.key()"],
            "{comment}: {:?}",
            diff.changes
        );
        let of_instructions = [ChangeKind::InstructionRemoved, ChangeKind::InstructionAdded];
        assert!(
            !diff
                .changes
                .iter()
                .any(|c| of_instructions.contains(&c.kind)),
            "{comment}: {:?}",
            diff.changes
        );
    }
}

#[test]
fn when_one_of_two_instructions_of_one_name_goes_the_other_is_not_compared_with_it() {
    let (both, one) = (
        twice(VAULT, MINE),
        program(PAY, MINE).replace("withdraw", "go"),
    );
    let removed = diff_of(&both, &one);
    assert_eq!(was(&removed, ChangeKind::Removed), Vec::<&str>::new());
    assert_eq!(was(&removed, ChangeKind::InstructionRemoved).len(), 1);
    assert_eq!(was(&removed, ChangeKind::InstructionAdded).len(), 0);
    let added = diff_of(&one, &both);
    assert_eq!(was(&added, ChangeKind::InstructionRemoved).len(), 0);
    assert_eq!(was(&added, ChangeKind::InstructionAdded).len(), 1);
}

#[test]
fn a_new_instruction_that_pays_without_a_signer_is_reported() {
    let old = program(PAY, VAULT);
    let new = anchor(
        &format!(
            "pub fn withdraw(ctx: Context<Withdraw>) -> Result<()> {{ {PAY} Ok(()) }}
             pub fn sweep(ctx: Context<Sweep>) -> Result<()> {{ {PAY} Ok(()) }}"
        ),
        &[
            accounts("Withdraw", VAULT),
            accounts(
                "Sweep",
                "#[account(mut)] pub vault: Account<'info, Vault>, #[account(mut)] pub to: UncheckedAccount<'info>,",
            ),
        ]
        .concat(),
    );
    let diff = diff_of(&old, &new);
    let of = |kind| -> Vec<&Diff> {
        std::iter::repeat_n(
            &diff,
            diff.changes.iter().filter(|c| c.kind == kind).count(),
        )
        .collect()
    };
    assert_eq!(of(ChangeKind::InstructionAdded).len(), 1);
    assert_eq!(of(ChangeKind::NoSigner).len(), 1);
    assert_eq!(was(&diff, ChangeKind::Unbound), ["to"]);
    assert!(!diff.has_any(&[ChangeKind::Removed]));
}

#[test]
fn a_check_that_may_sit_in_unread_code_is_unclear_and_not_removed() {
    let body = format!("outside::verify(&ctx.accounts.vault, &ctx.accounts.authority)?; {PAY}");
    let diff = diff_of(&program(PAY, VAULT), &program(&body, VAULT_WITHOUT_LINK));
    assert_eq!(
        was(&diff, ChangeKind::Unclear)[0],
        "vault.authority == authority.key()"
    );
    assert!(!diff.has_any(&[ChangeKind::Removed]), "{:#?}", diff.changes);
}

#[test]
fn a_change_to_an_amount_limit_is_not_an_access_change() {
    let limit = |n: u32| format!("require!(ctx.accounts.vault.total < {n}, E::Limit); {PAY}");
    let diff = diff_of(&program(&limit(5), VAULT), &program(&limit(9), VAULT));
    assert!(diff.changes.is_empty(), "{:#?}", diff.changes);
}

#[test]
fn one_shared_accounts_struct_makes_one_line_for_all_its_instructions() {
    let two = |fields: &str| {
        anchor(
            &format!(
                "pub fn a(ctx: Context<Both>) -> Result<()> {{ {PAY} Ok(()) }}
                 pub fn b(ctx: Context<Both>) -> Result<()> {{ {PAY} Ok(()) }}"
            ),
            &accounts("Both", fields),
        )
    };
    let diff = diff_of(&two(VAULT), &two(VAULT_WITHOUT_LINK));
    let removed: Vec<_> = diff
        .changes
        .iter()
        .filter(|c| c.kind == ChangeKind::Removed)
        .collect();
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0].instructions, ["a", "b"]);
}

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_suspect"))
        .args(args)
        .output()
        .unwrap()
}

fn git(repo: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn repository() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q"]);
    for (fields, tag) in [(VAULT, "one"), (VAULT_WITHOUT_LINK, "two")] {
        write(dir.path(), &[("src/lib.rs", &program(PAY, fields))]);
        git(dir.path(), &["add", "."]);
        git(dir.path(), &["commit", "-q", "-m", tag]);
        git(dir.path(), &["tag", tag]);
    }
    dir
}

#[test]
fn two_revisions_are_compared_without_touching_the_working_tree() {
    let repo = repository();
    let path = repo.path().to_str().unwrap();
    let edited = "this is not committed";
    write(repo.path(), &[("src/lib.rs", edited)]);
    let out = run(&["diff", "--git", "one..two", path, "--json"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let diff: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(diff["schema"], "suspect.diff/v1");
    assert_eq!(diff["changes"][0]["kind"], "removed");
    assert_eq!(diff["changes"][0]["old_span"]["file"], "src/lib.rs");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("src/lib.rs")).unwrap(),
        edited
    );
}

#[test]
fn the_exit_code_tells_a_removed_check_from_an_error() {
    let repo = repository();
    let path = repo.path().to_str().unwrap();
    let code = |args: &[&str]| run(args).status.code();
    assert_eq!(code(&["diff", "--git", "one..two", path]), Some(0));
    assert_eq!(
        code(&["diff", "--git", "one..two", path, "--fail-on", "removed"]),
        Some(3)
    );
    assert_eq!(
        code(&["diff", "--git", "two..one", path, "--fail-on", "removed"]),
        Some(0)
    );
    assert_eq!(
        code(&[
            "diff",
            "--git",
            "one..missing",
            path,
            "--fail-on",
            "removed"
        ]),
        Some(2)
    );
    let help = String::from_utf8(run(&["diff", "--help"]).stdout).unwrap();
    for text in ["0 ", "2 ", "3 ", "--fail-on"] {
        assert!(help.contains(text), "{help}");
    }
}

#[test]
fn a_revision_that_looks_like_an_option_is_refused() {
    for range in [
        "--output=x..two",
        "one",
        "..two",
        "one..",
        "one...two",
        "a b..two",
    ] {
        assert!(diff::git::range(range).is_err(), "{range}");
    }
    assert!(diff::git::range("HEAD~1..v1.0").is_ok());
}

#[test]
fn a_diff_never_grades_and_runs_the_same_twice() {
    let make = || {
        diff_of(
            &program(PAY, VAULT),
            &program(PAY, "#[account(mut)] pub vault: UncheckedAccount<'info>,"),
        )
    };
    let (a, b) = (make(), make());
    assert_eq!(diff::json(&a).unwrap(), diff::json(&b).unwrap());
    let out = format!("{}{}", diff::text(&a), diff::json(&a).unwrap()).to_lowercase();
    for word in ["severity", "vulnerable", "exploitab", "critical"] {
        assert!(!out.contains(word), "{word}");
    }
}

#[test]
fn every_format_of_a_diff_is_well_formed_and_carries_every_change() {
    let repo = repository();
    let path = repo.path().to_str().unwrap();
    let schema: Value =
        serde_json::from_str(include_str!("../schemas/suspect.diff.v1.schema.json")).unwrap();
    for range in ["one..two", "two..one", "one..one"] {
        let of = |format| -> Value {
            serde_json::from_slice(&run(&["diff", "--git", range, path, format]).stdout).unwrap()
        };
        let (json, sarif) = (of("--json"), of("--sarif"));
        let mut errors = Vec::new();
        validate(&json, &schema, &schema, "$", &mut errors);
        assert!(errors.is_empty(), "{range}: {errors:?}");
        let changes = json["changes"].as_array().unwrap();
        let results = sarif["runs"][0]["results"].as_array().unwrap();
        assert_eq!(changes.len(), results.len(), "{range}");
        for (change, result) in changes.iter().zip(results) {
            let rule = format!("suspect.diff/{}", change["kind"].as_str().unwrap());
            assert_eq!(result["ruleId"], rule);
            assert_eq!(result["level"], "note");
            let message = result["message"]["text"].as_str().unwrap();
            for part in ["now", "reason"].iter().filter_map(|k| change[k].as_str()) {
                assert!(
                    message.contains(&format!(": {part}"))
                        || message.contains(&format!("; {part}")),
                    "{message}"
                );
            }
            assert!(
                !message.contains(": :") && !message.ends_with(": "),
                "{message}"
            );
            assert_eq!(result["locations"].as_array().unwrap().len(), 1);
        }
    }
}

#[test]
fn wrong_arguments_are_errors_and_never_an_empty_diff() {
    for args in [
        vec!["diff"],
        vec!["diff", "."],
        vec!["diff", "--git", "a..b", ".", "."],
        vec!["diff", "no-such-old", "no-such-new"],
        vec!["diff", ".", ".", "--fail-on", "everything"],
    ] {
        let out = run(&args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
    }
}

#[test]
fn two_revisions_are_read_from_one_repository_only() {
    let repo = repository();
    let path = repo.path().to_str().unwrap();
    let out = run(&["diff", "--git", "one..two", path, path]);
    assert_eq!(out.status.code(), Some(2));
    let message = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(
        message.contains("give one repository, not two paths"),
        "{message}"
    );
}

#[test]
fn a_rename_that_turns_the_two_sides_of_an_equality_round_is_not_a_change() {
    let with = |first: &str| {
        program(
            &format!("require_keys_eq!(ctx.accounts.{first}.key(), ctx.accounts.middle.key());"),
            &format!(
                "/// CHECK: compared
                 pub {first}: UncheckedAccount<'info>,
                 pub middle: Signer<'info>,"
            ),
        )
    };
    let diff = diff_of(&with("aaa"), &with("zzz"));
    assert!(diff.changes.is_empty(), "{:#?}", diff.changes);
    let field = |name: &str| {
        program(PAY, VAULT)
            .replace("authority: Pubkey", &format!("{name}: Pubkey"))
            .replace(
                "has_one = authority",
                &format!("constraint = vault.{name} == vault.owner"),
            )
    };
    let diff = diff_of(&field("aaa"), &field("zzz"));
    assert!(diff.changes.is_empty(), "{:#?}", diff.changes);
}

#[test]
fn only_source_files_and_manifests_are_taken_out_of_git() {
    let repo = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| git(repo.path(), args);
    git(&["init", "-q"]);
    let files = [
        ("src/lib.rs", "fn a() {}\n"),
        ("src/empty.rs", ""),
        ("src/deep/no_newline.rs", "fn b() {}"),
        ("Cargo.toml", "[package]\n"),
        ("notes.txt", "never read"),
        ("rs", "never read"),
        ("z.sol", "contract Z {\n\n}\n\n"),
    ];
    for (path, text) in files {
        let path = repo.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    git(&["add", "."]);
    let blob = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
    git(&[
        "update-index",
        "--add",
        "--cacheinfo",
        &format!("160000,{blob},sub.rs"),
    ]);
    let id = Command::new("git")
        .arg("-C")
        .arg(repo.path())
        .args(["rev-parse", ":src/lib.rs"])
        .output()
        .unwrap();
    let id = String::from_utf8(id.stdout).unwrap();
    git(&[
        "update-index",
        "--add",
        "--cacheinfo",
        &format!("120000,{},link.rs", id.trim()),
    ]);
    git(&["commit", "-q", "-m", "one"]);

    let out = tempfile::tempdir().unwrap();
    diff::git::checkout(repo.path(), "HEAD", out.path()).unwrap();
    for (path, text) in files {
        let found = std::fs::read_to_string(out.path().join(path)).ok();
        let expected = (text != "never read").then(|| text.to_string());
        assert_eq!(found, expected, "{path}");
    }
    for path in ["sub.rs", "link.rs"] {
        assert!(!out.path().join(path).exists(), "{path}");
    }
}

#[test]
fn a_check_that_can_no_longer_be_decided_is_unclear_with_its_reason() {
    let source = support::anchor_go(
        "require_keys_eq!(ctx.accounts.vault.owner, ctx.accounts.who.key());",
        "pub vault: Account<'info, Vault>, pub who: UncheckedAccount<'info>,",
    );
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), source).unwrap();
    let load = || load_program(dir.path(), FrameworkChoice::Auto).unwrap().0;
    let (old, mut new) = (load(), load());
    for check in &mut new.entry_points[0].checks.as_mut().unwrap().checks {
        if check.kind == CheckKind::KeyEq {
            check.enforcement = Enforcement::Unknown {
                reason: "a macro decides it".into(),
            };
        }
    }
    let source_of = |label, program| Source { label, program };
    let diff = diff::build(&source_of("old", &old), &source_of("new", &new)).unwrap();
    let [change] = &diff.changes[..] else {
        panic!("{:?}", diff.changes);
    };
    assert_eq!(change.kind, ChangeKind::Unclear);
    assert_eq!(change.reason.as_deref(), Some("a macro decides it"));
}

const TWO_VAULTS: &str = "#[account(mut)] pub vault: Account<'info, Vault>,
    pub peer: Account<'info, Vault>, pub other: UncheckedAccount<'info>, pub who: Signer<'info>,";

fn lines_when_deleted(check: &str, items: &str) -> Vec<(ChangeKind, String)> {
    let with = |body: &str| program(&format!("{body} {PAY}"), TWO_VAULTS) + items;
    diff_of(&with(check), &with(""))
        .changes
        .into_iter()
        .map(|c| (c.kind, c.was.unwrap_or_default()))
        .collect()
}

#[test]
fn a_removed_check_of_a_key_is_listed_although_the_other_side_is_not_resolved() {
    const DERIVES: &str = "
        impl Vault { pub fn slot_of(&self, k: &Pubkey) -> Pubkey { Pubkey::new_from_array(hash(k.as_ref()).to_bytes()) } }";
    for (check, listed) in [
        (
            "require_keys_eq!(ctx.accounts.other.key(), ctx.accounts.vault.slot_of(&ctx.accounts.who.key()));",
            "other.key()",
        ),
        (
            "require!(seen.contains(&ctx.accounts.other.key()), E);",
            "other.key()",
        ),
        (
            "let held = read(&ctx.accounts.other)?; require_keys_eq!(held.voter, ctx.accounts.vault.admin);",
            "vault.admin",
        ),
    ] {
        let lines = lines_when_deleted(check, DERIVES);
        assert!(
            lines
                .iter()
                .any(|(kind, was)| *kind == ChangeKind::Removed && was.contains(listed)),
            "{check}: {lines:?}"
        );
    }
}

#[test]
fn two_checks_of_one_text_about_two_accounts_are_two_checks() {
    let check = |from: &str| {
        format!(
            "let held = ctx.accounts.{from}.delegation(); require_keys_eq!(held.voter, ctx.accounts.vault.admin);"
        )
    };
    let (peer, other) = (check("peer"), check("other"));
    let both = format!("{peer} {other} {PAY}");
    for (left, lost) in [(&peer, "other"), (&other, "peer")] {
        let one = format!("{left} {PAY}");
        let diff = diff_of(&program(&both, TWO_VAULTS), &program(&one, TWO_VAULTS));
        let text = format!("held.voter == vault.admin (about {lost})");
        assert_eq!(was(&diff, ChangeKind::Removed), [&text], "{diff:#?}");
    }
}

#[test]
fn a_check_rewritten_in_a_form_that_is_not_followed_is_unclear() {
    let with = |check: &str| program(&format!("{check} {PAY}"), TWO_VAULTS);
    let before = with("require_keys_eq!(ctx.accounts.vault.owner, ctx.accounts.other.key());");
    let after = with(
        "require_keys_eq!(ctx.accounts.vault.owner, pack(ctx.accounts.other.delegation()).voter);",
    );
    let diff = diff_of(&before, &after);
    assert!(
        was(&diff, ChangeKind::Unclear).contains(&"vault.owner == other.key()"),
        "{diff:#?}"
    );
    assert_eq!(was(&diff, ChangeKind::Removed), Vec::<&str>::new());
}

#[test]
fn a_removed_tie_of_two_accounts_through_a_number_is_listed() {
    let lines = lines_when_deleted(
        "require!(ctx.accounts.vault.total == ctx.accounts.peer.total, E);",
        "",
    );
    assert_eq!(
        lines,
        [(ChangeKind::Removed, "peer.total == vault.total".to_string())]
    );
    let lines = lines_when_deleted(
        "require!(ctx.accounts.vault.total == 1 || ctx.accounts.vault.total == ctx.accounts.peer.total, E);",
        "",
    );
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].1.contains("peer.total"), "{lines:?}");
}

#[test]
fn a_removed_limit_that_ties_no_two_accounts_is_still_not_listed() {
    for check in [
        "require!(ctx.accounts.vault.total == 5, E);",
        "require!(LIMIT == ctx.accounts.vault.total, E);",
        "require!(ctx.accounts.vault.total > ctx.accounts.peer.total, E);",
        "require!(ctx.accounts.vault.total != ctx.accounts.peer.total, E);",
        "require!(ctx.accounts.vault.total == ctx.accounts.vault.cap, E);",
    ] {
        assert_eq!(lines_when_deleted(check, ""), [], "{check}");
    }
}

#[test]
fn an_amount_limit_on_the_line_of_a_check_that_is_not_followed_is_not_an_access_change() {
    let key = "let held = ctx.accounts.other.delegation(); require_keys_eq!(held.voter, ctx.accounts.vault.admin);";
    let limit = "require!(ctx.accounts.vault.total == 5, E);";
    let both = program(&format!("{key} {limit} {PAY}"), TWO_VAULTS);
    let one = program(&format!("{key} {PAY}"), TWO_VAULTS);
    let diff = diff_of(&both, &one);
    assert!(diff.changes.is_empty(), "{diff:#?}");
}

#[test]
fn a_comparison_of_a_value_that_is_not_followed_counts_only_when_a_side_is_a_key() {
    let held = "let held = ctx.accounts.other.delegation();";
    for (check, listed) in [
        ("require!(held.amount == 1000000, E);", false),
        (
            "require!(held.amount == ctx.accounts.vault.total, E);",
            false,
        ),
        (
            "require!(held.amount <= ctx.accounts.vault.total, E);",
            false,
        ),
        ("require!(!held.paused, E);", false),
        ("require!(held.index != 0 || held.paused, E);", false),
        ("require!(held.voter == ctx.accounts.vault.admin, E);", true),
        ("require!(held.voter != ctx.accounts.vault.admin, E);", true),
        ("require!(held.voter == SomeProgram::ID, E);", true),
        ("require!(held.voter == SomeProgram::id(), E);", true),
        (
            "require!(held.paused || ctx.accounts.vault.admin == held.voter, E);",
            true,
        ),
    ] {
        let lines = lines_when_deleted(&format!("{held} {check}"), "");
        assert_eq!(!lines.is_empty(), listed, "{check}: {lines:?}");
    }
}

#[test]
fn a_gap_on_the_same_line_as_an_unchanged_check_still_makes_a_lost_check_unclear() {
    let kept = "let held = ctx.accounts.peer.delegation(); require_keys_eq!(held.voter, ctx.accounts.vault.admin);";
    let lost = "require_keys_eq!(ctx.accounts.vault.owner, ctx.accounts.other.key());";
    let rewritten =
        "require_keys_eq!(ctx.accounts.vault.owner, pack(ctx.accounts.other.delegation()).voter);";
    let with = |check: &str| program(&format!("{kept} {check} {PAY}"), TWO_VAULTS);
    let diff = diff_of(&with(lost), &with(rewritten));
    let unclear = diff
        .changes
        .iter()
        .find(|c| c.was.as_deref() == Some("vault.owner == other.key()"))
        .unwrap();
    assert_eq!(unclear.kind, ChangeKind::Unclear);
    assert!(
        unclear.reason.as_deref().unwrap().contains("pack("),
        "{unclear:#?}"
    );
}

#[test]
fn a_key_check_on_an_account_without_a_name_is_listed_when_it_goes_and_not_when_it_comes() {
    let check = "require_keys_eq!(ctx.remaining_accounts[0].key(), ctx.accounts.vault.admin);";
    let nameless = "require!(ctx.remaining_accounts[0].key() == SomeProgram::ID, E);";
    let kinds: Vec<ChangeKind> = lines_when_deleted(check, "")
        .into_iter()
        .map(|(kind, _)| kind)
        .collect();
    assert_eq!(kinds, [ChangeKind::Removed, ChangeKind::Unbound]);
    assert_eq!(lines_when_deleted(nameless, "").len(), 1);
    let with = |check: &str| program(&format!("{check} {PAY}"), TWO_VAULTS);
    assert!(diff_of(&with(""), &with(nameless)).changes.is_empty());
}

fn broken(source: &str) -> String {
    source.replacen("pub fn withdraw", "fn ( pub fn withdraw", 1)
}

#[test]
fn a_file_that_cannot_be_parsed_is_named_and_its_instructions_are_not_called_removed() {
    let source = program(PAY, VAULT);
    let diff = diff_of(&source, &broken(&source));
    assert_eq!(
        was(&diff, ChangeKind::InstructionRemoved),
        Vec::<&str>::new()
    );
    let unclear: Vec<_> = diff
        .changes
        .iter()
        .filter(|c| c.kind == ChangeKind::Unclear)
        .collect();
    assert_eq!(unclear.len(), 1, "{:?}", diff.changes);
    assert_eq!(unclear[0].instructions, ["withdraw"]);
    assert!(unclear[0].reason.as_deref().unwrap().contains("not read"));
    assert_eq!(unclear[0].old_span.as_ref().unwrap().file, "src/lib.rs");
    let named = "src/lib.rs";
    assert_eq!(diff.new.files_not_read[0].file, named);
    assert!(diff.old.files_not_read.is_empty());
    let text = diff::text(&diff);
    assert!(text.contains("new: src/lib.rs: parse error"), "{text}");
    let json: Value = serde_json::from_str(&diff::json(&diff).unwrap()).unwrap();
    assert_eq!(json["new"]["files_not_read"][0]["file"], named);
    let schema: Value =
        serde_json::from_str(include_str!("../schemas/suspect.diff.v1.schema.json")).unwrap();
    let mut errors = Vec::new();
    validate(&json, &schema, &schema, "$", &mut errors);
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn a_check_declared_in_a_file_that_was_not_read_is_unclear_and_not_removed() {
    let lib = "use anchor_lang::prelude::*; mod accs; use accs::*;
        #[program] pub mod p { use super::*;
        pub fn withdraw(ctx: Context<Withdraw>) -> Result<()> {
            **ctx.accounts.vault.to_account_info().try_borrow_mut_lamports()? -= 1; Ok(()) } }";
    let accounts = "use super::*;
        #[derive(Accounts)] pub struct Withdraw<'info> {
            #[account(mut, has_one = admin)] pub vault: Account<'info, Vault>, pub admin: Signer<'info> }
        #[account] pub struct Vault { pub admin: Pubkey }";
    let unread = format!("{accounts} fn (");
    let tree = |accs: &'static str| [("src/lib.rs", lib), ("src/accs.rs", accs)];
    let unread: &'static str = unread.leak();
    let diff = diff_trees(&tree(accounts), &tree(unread));
    let kinds: BTreeSet<ChangeKind> = diff.changes.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, BTreeSet::from([ChangeKind::Unclear]), "{diff:#?}");
    let what = was(&diff, ChangeKind::Unclear);
    assert!(what.contains(&"admin must sign"), "{what:?}");
    for change in &diff.changes {
        let reason = change.reason.as_deref().unwrap();
        assert!(reason.starts_with("src/accs.rs was not read"), "{reason}");
        assert_eq!(change.old_span.as_ref().unwrap().file, "src/accs.rs");
        assert_eq!(change.new_span.as_ref().unwrap().file, "src/lib.rs");
        let signs = change.was.as_deref() == Some("admin must sign");
        assert!(!signs || change.account.as_deref() == Some("admin"));
    }
    let signer_gone: &'static str = accounts
        .replace("Signer<'info>", "UncheckedAccount<'info>")
        .leak();
    let diff = diff_trees(&tree(accounts), &tree(signer_gone));
    assert!(was(&diff, ChangeKind::Removed).contains(&"admin must sign"));
}

#[test]
fn an_instruction_is_not_called_new_when_the_old_file_was_not_read() {
    let source = program(PAY, VAULT);
    let diff = diff_of(&broken(&source), &source);
    let added: Vec<_> = diff
        .changes
        .iter()
        .filter(|c| c.kind == ChangeKind::InstructionAdded)
        .collect();
    assert_eq!(added.len(), 1);
    assert!(
        added[0]
            .reason
            .as_deref()
            .unwrap()
            .contains("may not be new")
    );
    assert!(diff::text(&diff).contains("old: src/lib.rs: parse error"));
}

#[test]
fn a_gate_is_an_error_when_a_file_of_the_new_version_was_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let source = program(PAY, VAULT);
    let text = broken(&source);
    write(
        dir.path(),
        &[
            ("good/src/lib.rs", source.as_str()),
            ("bad/src/lib.rs", text.as_str()),
            ("same_a/src/lib.rs", source.as_str()),
            ("same_a/src/template.rs", "fn ( {{name}}"),
            ("same_b/src/lib.rs", source.as_str()),
            ("same_b/src/template.rs", "fn ( {{name}}"),
            ("edited/src/lib.rs", source.as_str()),
            ("edited/src/template.rs", "fn ( {{other}}"),
        ],
    );
    std::fs::create_dir_all(dir.path().join("bytes/src")).unwrap();
    std::fs::write(dir.path().join("bytes/src/lib.rs"), &source).unwrap();
    std::fs::write(dir.path().join("bytes/src/more.rs"), [0xff, 0xfe, 0]).unwrap();
    let path = |name: &str| dir.path().join(name).display().to_string();
    for (old, new, gate, code, names) in [
        ("good", "bad", true, 2, "src/lib.rs"),
        ("good", "bad", false, 0, ""),
        ("bad", "good", true, 0, ""),
        ("same_a", "same_b", true, 0, ""),
        ("same_a", "edited", true, 2, "src/template.rs"),
        ("good", "bytes", true, 2, "src/more.rs"),
    ] {
        let (old_path, new_path) = (path(old), path(new));
        let mut args = vec!["diff", &old_path, &new_path, "--sarif"];
        if gate {
            args.extend(["--fail-on", "removed,weakened"]);
        }
        let out = run(&args);
        assert_eq!(out.status.code(), Some(code), "{old} {new} {gate}");
        let errors = String::from_utf8_lossy(&out.stderr).to_string();
        let refusal = errors.lines().find(|l| l.contains("--fail-on"));
        assert_eq!(refusal.is_some(), code == 2, "{errors}");
        assert!(refusal.unwrap_or_default().contains(names), "{errors}");
        let sarif: Value = serde_json::from_slice(&out.stdout).unwrap();
        let listed = sarif["runs"][0]["results"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["ruleId"] == "suspect.diff/not-read")
            .count();
        assert_eq!(
            listed > 0,
            old == "bad" || old == "same_a" || new != "good",
            "{old} {new}"
        );
    }
}

fn run_diff_cli(old: &Path, new: &Path, extra: &[&str]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_suspect"));
    cmd.arg("diff").arg(old).arg(new).args(extra);
    cmd.output().unwrap()
}

#[test]
fn fail_on_loss_stops_on_all_three_f2_cases_and_partial_key_slice() {
    let good = anchor(
        "pub fn withdraw(ctx: Context<Withdraw>, claimed: Pubkey) -> Result<()> { require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key()); **ctx.accounts.vault.to_account_info().try_borrow_mut_lamports()? -= 1; Ok(()) }",
        &accounts(
            "Withdraw",
            "#[account(mut)] pub vault: Account<'info, Vault>, #[account(mut)] pub authority: Signer<'info>,",
        ),
    );
    let good_has_one = program(PAY, VAULT);
    let moved = r#"use anchor_lang::prelude::*;
declare_id!("11111111111111111111111111111111");
#[path = "w.inc"]
mod w;
#[program]
pub mod p {
    use super::*;
    pub fn withdraw(ctx: Context<Withdraw>) -> Result<()> { w::withdraw(ctx) }
}
#[account]
pub struct Vault { pub authority: Pubkey }
#[derive(Accounts)]
pub struct Withdraw<'info> { #[account(mut)] pub vault: Account<'info, Vault>, pub authority: Signer<'info> }
"#;
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write(a.path(), &[("src/lib.rs", &good_has_one)]);
    write(b.path(), &[("src/lib.rs", moved)]);
    let out_loss = run_diff_cli(a.path(), b.path(), &["--fail-on", "loss"]);
    assert_eq!(out_loss.status.code(), Some(3));

    let other_crate = program(
        "other_crate::verify(&ctx.accounts.vault, &ctx.accounts.authority)?; **ctx.accounts.vault.to_account_info().try_borrow_mut_lamports()? -= 1;",
        VAULT_WITHOUT_LINK,
    );
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write(a.path(), &[("src/lib.rs", &good_has_one)]);
    write(b.path(), &[("src/lib.rs", &other_crate)]);
    assert_eq!(
        run_diff_cli(a.path(), b.path(), &["--fail-on", "removed,weakened"])
            .status
            .code(),
        Some(0)
    );
    assert_eq!(
        run_diff_cli(a.path(), b.path(), &["--fail-on", "loss"])
            .status
            .code(),
        Some(3)
    );

    let claimed = anchor(
        "pub fn withdraw(ctx: Context<Withdraw>, claimed: Pubkey) -> Result<()> { require_keys_eq!(ctx.accounts.vault.authority, claimed); **ctx.accounts.vault.to_account_info().try_borrow_mut_lamports()? -= 1; Ok(()) }",
        &accounts(
            "Withdraw",
            "#[account(mut)] pub vault: Account<'info, Vault>, #[account(mut)] pub authority: Signer<'info>,",
        ),
    );
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write(a.path(), &[("src/lib.rs", &good)]);
    write(b.path(), &[("src/lib.rs", &claimed)]);
    assert_eq!(
        run_diff_cli(a.path(), b.path(), &["--fail-on", "removed,weakened"])
            .status
            .code(),
        Some(0)
    );
    assert_eq!(
        run_diff_cli(a.path(), b.path(), &["--fail-on", "loss"])
            .status
            .code(),
        Some(3)
    );

    let sliced = anchor(
        "pub fn withdraw(ctx: Context<Withdraw>, claimed: Pubkey) -> Result<()> { require!(ctx.accounts.vault.authority.to_bytes()[..4] == ctx.accounts.authority.key().to_bytes()[..4], E::Bad); **ctx.accounts.vault.to_account_info().try_borrow_mut_lamports()? -= 1; Ok(()) }",
        &accounts(
            "Withdraw",
            "#[account(mut)] pub vault: Account<'info, Vault>, #[account(mut)] pub authority: Signer<'info>,",
        ),
    );
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write(a.path(), &[("src/lib.rs", &good)]);
    write(b.path(), &[("src/lib.rs", &sliced)]);
    assert_eq!(
        run_diff_cli(a.path(), b.path(), &["--fail-on", "loss"])
            .status
            .code(),
        Some(3)
    );

    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write(a.path(), &[("src/lib.rs", &good)]);
    write(b.path(), &[("src/lib.rs", &good)]);
    assert_eq!(
        run_diff_cli(a.path(), b.path(), &["--fail-on", "loss"])
            .status
            .code(),
        Some(0)
    );
}
