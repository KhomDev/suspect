mod support;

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
