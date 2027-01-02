use proptest::prelude::*;
use serde_json::Value;
use suspect::frontend::anchor;
use suspect::map;

const VERDICT_WORDS: [&str; 4] = ["severity", "vulnerable", "exploitab", "critical"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Account,
    Loader,
    Unchecked,
    Signer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Check {
    None,
    HasOne,
    ConstraintEq,
    Seeds,
    SignerAttr,
}

#[derive(Debug, Clone)]
struct Field {
    name: String,
    kind: Kind,
    mutable: bool,
    check: Check,
}

#[derive(Debug, Clone)]
struct Ix {
    name: String,
    fields: Vec<Field>,
}

fn kind_strategy() -> impl Strategy<Value = Kind> {
    prop_oneof![
        3 => Just(Kind::Account),
        2 => Just(Kind::Loader),
        2 => Just(Kind::Unchecked),
        2 => Just(Kind::Signer),
    ]
}

fn check_strategy() -> impl Strategy<Value = Check> {
    prop_oneof![
        2 => Just(Check::None),
        2 => Just(Check::HasOne),
        2 => Just(Check::ConstraintEq),
        2 => Just(Check::Seeds),
        1 => Just(Check::SignerAttr),
    ]
}

fn ident() -> impl Strategy<Value = String> {
    "[a-z][a-z_]{2,8}".prop_filter("not a keyword", |s| {
        !matches!(
            s.as_str(),
            "ref"
                | "mut"
                | "type"
                | "move"
                | "loop"
                | "self"
                | "crate"
                | "super"
                | "where"
                | "async"
                | "await"
                | "dyn"
                | "box"
                | "impl"
                | "let"
                | "fn"
                | "mod"
                | "use"
                | "pub"
                | "in"
                | "for"
                | "if"
                | "else"
                | "match"
                | "return"
                | "true"
                | "false"
                | "const"
                | "static"
                | "struct"
                | "enum"
                | "trait"
                | "unsafe"
                | "extern"
                | "as"
                | "break"
                | "continue"
                | "while"
                | "yield"
                | "try"
                | "gen"
                | "abstract"
                | "become"
                | "do"
                | "final"
                | "macro"
                | "override"
                | "priv"
                | "typeof"
                | "unsized"
                | "virtual"
        )
    })
}

fn field_strategy() -> impl Strategy<Value = Field> {
    (ident(), kind_strategy(), any::<bool>(), check_strategy()).prop_map(
        |(name, kind, mutable, check)| Field {
            name,
            kind,
            mutable,
            check,
        },
    )
}

fn ix_strategy() -> impl Strategy<Value = Ix> {
    (ident(), prop::collection::vec(field_strategy(), 1..6)).prop_map(|(name, mut fields)| {
        let mut seen = std::collections::BTreeSet::new();
        fields.retain(|f| seen.insert(f.name.clone()));
        Ix { name, fields }
    })
}

fn program_strategy() -> impl Strategy<Value = Vec<Ix>> {
    prop::collection::vec(ix_strategy(), 1..4)
        .prop_map(|mut ixs| {
            let mut seen = std::collections::BTreeSet::new();
            ixs.retain(|i| seen.insert(i.name.clone()) && !i.fields.is_empty());
            ixs
        })
        .prop_filter("at least one instruction", |ixs| !ixs.is_empty())
}

fn camel(name: &str) -> String {
    let joined: String = name
        .split('_')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut c = p.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect();
    format!("Accounts{joined}")
}

fn authority_of(ix: &Ix) -> Option<String> {
    ix.fields
        .iter()
        .find(|f| f.kind == Kind::Signer)
        .or_else(|| ix.fields.iter().find(|f| f.kind != Kind::Signer))
        .map(|f| f.name.clone())
}

fn render(ixs: &[Ix]) -> String {
    let mut s = String::from(
        "use anchor_lang::prelude::*;\n\n#[program]\npub mod demo {\n    use super::*;\n",
    );
    for (idx, ix) in ixs.iter().enumerate() {
        s.push_str(&format!(
            "    pub fn {0}(ctx: Context<{1}{2}>) -> Result<()> {{ Ok(()) }}\n",
            ix.name,
            camel(&ix.name),
            idx
        ));
    }
    s.push_str("}\n");
    for (idx, ix) in ixs.iter().enumerate() {
        let authority = authority_of(ix).unwrap_or_default();
        s.push_str("\n#[derive(Accounts)]\npub struct ");
        s.push_str(&format!("{}{}", camel(&ix.name), idx));
        s.push_str("<'info> {\n");
        for f in &ix.fields {
            let mut attrs: Vec<String> = Vec::new();
            if f.mutable {
                attrs.push("mut".to_string());
            }
            let target_ok = f.name != authority;
            match f.check {
                Check::None => {}
                Check::HasOne if target_ok && f.kind != Kind::Signer => {
                    attrs.push(format!("has_one = {authority}"));
                }
                Check::ConstraintEq if target_ok && f.kind != Kind::Signer => {
                    attrs.push(format!(
                        "constraint = {}.authority == {authority}.key()",
                        f.name
                    ));
                }
                Check::Seeds if target_ok => {
                    attrs.push(format!(
                        "seeds = [b\"vault\", {authority}.key().as_ref()], bump"
                    ));
                }
                Check::SignerAttr if f.kind != Kind::Signer => {
                    attrs.push("signer".to_string());
                }
                _ => {}
            }
            if !attrs.is_empty() {
                s.push_str(&format!("    #[account({})]\n", attrs.join(", ")));
            }
            if f.kind == Kind::Unchecked {
                s.push_str("    /// CHECK: generated\n");
            }
            let ty = match f.kind {
                Kind::Account => "Account<'info, Vault>",
                Kind::Loader => "AccountLoader<'info, Vault>",
                Kind::Unchecked => "UncheckedAccount<'info>",
                Kind::Signer => "Signer<'info>",
            };
            s.push_str(&format!("    pub {}: {ty},\n", f.name));
        }
        s.push_str("}\n");
    }
    s.push_str("\n#[account]\npub struct Vault { pub authority: Pubkey }\n");
    s
}

fn effective_check(ix: &Ix, f: &Field) -> Check {
    let authority = authority_of(ix).unwrap_or_default();
    let target_ok = f.name != authority;
    match f.check {
        Check::HasOne if target_ok && f.kind != Kind::Signer => Check::HasOne,
        Check::ConstraintEq if target_ok && f.kind != Kind::Signer => Check::ConstraintEq,
        Check::Seeds if target_ok => Check::Seeds,
        Check::SignerAttr if f.kind != Kind::Signer => Check::SignerAttr,
        _ => Check::None,
    }
}

struct Rendered {
    text: String,
    json: String,
    value: Value,
}

fn render_map(src: &str) -> Rendered {
    let p = anchor::parse_files(&[("src/lib.rs".to_string(), src.to_string())], None);
    let m = map::build(&p);
    let json = map::json(&m).expect("serialise");
    let value = serde_json::from_str(&json).expect("map JSON parses");
    Rendered {
        text: map::text(&m),
        json,
        value,
    }
}

fn compact(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

fn details(acct: &Value, key: &str) -> Vec<String> {
    acct[key]
        .as_array()
        .map(|v| {
            v.iter()
                .map(|c| compact(c["detail"].as_str().unwrap_or("")))
                .collect()
        })
        .unwrap_or_default()
}

fn bound(acct: &Value) -> Vec<String> {
    acct["bound_to"]
        .as_array()
        .map(|v| {
            v.iter()
                .map(|b| b["account"].as_str().unwrap_or("").to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn check_program(ixs: &[Ix]) -> Result<(), TestCaseError> {
    let src = render(ixs);
    let a = render_map(&src);
    let b = render_map(&src);
    prop_assert_eq!(&a.text, &b.text, "text differs across runs\n{}", src);
    prop_assert_eq!(&a.json, &b.json, "JSON differs across runs\n{}", src);
    prop_assert_eq!(a.value["schema"].as_str(), Some("suspect.map/v2"));
    for out in [&a.text, &a.json] {
        let low = out.to_lowercase();
        for word in VERDICT_WORDS {
            prop_assert!(!low.contains(word), "verdict word {}\n{}", word, out);
        }
    }
    let mapped = a.value["instructions"].as_array().unwrap();
    prop_assert_eq!(
        mapped.len(),
        ixs.len(),
        "instruction dropped\n{}\n{}",
        src,
        a.json
    );
    for ix in ixs {
        let hits: Vec<&Value> = mapped
            .iter()
            .filter(|m| m["name"] == ix.name.as_str())
            .collect();
        prop_assert_eq!(
            hits.len(),
            1,
            "instruction {} not mapped once\n{}",
            ix.name,
            src
        );
        let m = hits[0];
        let accounts = m["accounts"].as_array().unwrap();
        let names: Vec<&str> = accounts
            .iter()
            .map(|x| x["name"].as_str().unwrap())
            .collect();
        let declared: Vec<&str> = ix.fields.iter().map(|f| f.name.as_str()).collect();
        prop_assert_eq!(&names, &declared, "accounts dropped or reordered\n{}", src);
        let authority = authority_of(ix).unwrap_or_default();
        for f in &ix.fields {
            let acct = accounts
                .iter()
                .find(|x| x["name"] == f.name.as_str())
                .unwrap();
            if f.kind == Kind::Signer {
                prop_assert_eq!(
                    acct["signer"].as_bool(),
                    Some(true),
                    "Signer {} not marked signer\n{}",
                    f.name,
                    src
                );
            }
            if f.mutable {
                prop_assert_eq!(
                    acct["writable"].as_bool(),
                    Some(true),
                    "#[account(mut)] {} not writable\n{}",
                    f.name,
                    src
                );
            }
            let expected_kind = match f.kind {
                Kind::Account => "Account<Vault>".to_string(),
                Kind::Loader => "AccountLoader<Vault>".to_string(),
                Kind::Unchecked => "UncheckedAccount".to_string(),
                Kind::Signer => "Signer".to_string(),
            };
            prop_assert_eq!(
                acct["kind"].as_str(),
                Some(expected_kind.as_str()),
                "kind of {}\n{}",
                f.name,
                src
            );
            let c = details(acct, "constraints");
            match effective_check(ix, f) {
                Check::None => {}
                Check::HasOne => {
                    prop_assert!(
                        c.iter().any(|d| *d == format!("has_one={authority}")),
                        "has_one = {} missing on {}: {:?}\n{}",
                        authority,
                        f.name,
                        c,
                        src
                    );
                    prop_assert!(
                        bound(acct).contains(&authority),
                        "has_one = {} on {} is not a binding: {:?}\n{}",
                        authority,
                        f.name,
                        bound(acct),
                        src
                    );
                }
                Check::ConstraintEq => {
                    let want = format!("constraint={}.authority=={}.key()", f.name, authority);
                    prop_assert!(
                        c.contains(&want),
                        "{} missing on {}: {:?}\n{}",
                        want,
                        f.name,
                        c,
                        src
                    );
                }
                Check::Seeds => {
                    prop_assert!(
                        c.iter().any(|d| d.starts_with("seeds=")
                            && d.contains(&format!("{authority}.key()"))),
                        "seeds naming {} missing on {}: {:?}\n{}",
                        authority,
                        f.name,
                        c,
                        src
                    );
                    prop_assert!(
                        bound(acct).contains(&authority),
                        "seeds naming {} on {} is not a binding: {:?}\n{}",
                        authority,
                        f.name,
                        bound(acct),
                        src
                    );
                }
                Check::SignerAttr => {
                    prop_assert_eq!(
                        acct["signer"].as_bool(),
                        Some(true),
                        "#[account(signer)] on {} not marked signer\n{}",
                        f.name,
                        src
                    );
                }
            }
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn generated_anchor_programs_keep_every_declared_check(ixs in program_strategy()) {
        check_program(&ixs)?;
    }
}

#[test]
fn the_generator_renders_syntactically_valid_rust() {
    let ix = Ix {
        name: "withdraw".into(),
        fields: vec![
            Field {
                name: "vault".into(),
                kind: Kind::Loader,
                mutable: true,
                check: Check::HasOne,
            },
            Field {
                name: "authority".into(),
                kind: Kind::Signer,
                mutable: false,
                check: Check::None,
            },
            Field {
                name: "extra".into(),
                kind: Kind::Unchecked,
                mutable: false,
                check: Check::SignerAttr,
            },
        ],
    };
    let src = render(std::slice::from_ref(&ix));
    syn::parse_file(&src).expect("generated source parses as Rust");
    check_program(&[ix]).unwrap();
}

#[test]
fn summary_and_sarif_name_account_compared_only_with_caller_argument() {
    let src = r#"use anchor_lang::prelude::*;
declare_id!("11111111111111111111111111111111");
const ADMIN: Pubkey = Pubkey::new_from_array([1u8; 32]);
#[program]
pub mod m {
    use super::*;
    pub fn withdraw(ctx: Context<P>, claimed: Pubkey) -> Result<()> {
        require_keys_eq!(ctx.accounts.vault.authority, claimed);
        require_keys_eq!(ctx.accounts.pinned.key(), ADMIN);
        Ok(())
    }
}
#[account] pub struct Vault { pub authority: Pubkey }
#[derive(Accounts)] pub struct P<'info> {
    #[account(mut)] pub vault: Account<'info, Vault>,
    pub pinned: UncheckedAccount<'info>,
    #[account(mut)] pub authority: Signer<'info>,
}
"#;
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), src).unwrap();
    let (prog, _) =
        suspect::scan::load_program(dir.path(), suspect::scan::FrameworkChoice::Anchor).unwrap();
    let m = map::build(&prog);
    let summary = map::summary(&m);
    assert!(
        summary.contains("compared only with a value the caller passes"),
        "{summary}"
    );
    assert!(summary.contains("withdraw: vault"), "{summary}");
    assert!(!summary.contains("withdraw: pinned"), "{summary}");
    assert!(
        summary.contains("other checked accounts not tied to another account"),
        "{summary}"
    );
    let sarif: Value =
        serde_json::from_str(&suspect::render::sarif::map_sarif(&m).unwrap()).unwrap();
    let rules: Vec<&str> = sarif["runs"][0]["results"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["ruleId"].as_str())
        .collect();
    assert!(
        rules.contains(&"suspect.map/caller-checked-account"),
        "{rules:?}"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]
    #[test]
    fn every_non_bound_account_appears_in_summary_or_is_counted(ixs in program_strategy()) {
        let src = render(&ixs);
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("src/lib.rs"), &src).unwrap();
        let (prog, _) = suspect::scan::load_program(dir.path(), suspect::scan::FrameworkChoice::Anchor).unwrap();
        let m = map::build(&prog);
        let summary = map::summary(&m);
        let mut counted_other_checked = 0usize;
        for ins in &m.instructions {
            for acc in &ins.accounts {
                if acc.status == map::AccountStatus::Bound {
                    continue;
                }
                if acc.status == map::AccountStatus::Checked && !summary.contains(&format!("{}: {}", ins.name, acc.name)) {
                    counted_other_checked += 1;
                } else {
                    prop_assert!(
                        summary.contains(&acc.name) || summary.contains("and "),
                        "non-bound account {}:{} ({:?}) missing from summary:
{}",
                        ins.name, acc.name, acc.status, summary
                    );
                }
            }
        }
        if counted_other_checked > 0 {
            prop_assert!(
                summary.contains(&format!("other checked accounts not tied to another account (signer, program, sysvar, PDA or constant): {counted_other_checked}")),
                "expected other checked count {counted_other_checked} in summary:
{summary}"
            );
        }
    }
}
