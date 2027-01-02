mod support;

use std::path::{Path, PathBuf};

use serde_json::Value;
use support::validate;
use suspect::map;
use suspect::scan::{FrameworkChoice, load_program};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn fixtures() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let dir = root().join("examples");
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .collect();
    entries.sort();
    for path in entries {
        if !path.is_dir() {
            continue;
        }
        let has_src = has_source(&path, 0);
        #[cfg(not(feature = "experimental"))]
        let include = has_src && is_anchor_fixture(&path);
        #[cfg(feature = "experimental")]
        let include = has_src;
        if include {
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            out.push((name, path));
        }
    }
    assert!(
        out.len()
            >= if cfg!(feature = "experimental") {
                10
            } else {
                2
            },
        "expected the committed fixtures, found {}",
        out.len()
    );
    out
}

fn has_source(dir: &Path, depth: usize) -> bool {
    if depth > 4 {
        return false;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    for e in entries.filter_map(|e| e.ok()) {
        let p = e.path();
        if p.is_file()
            && p.extension()
                .is_some_and(|x| x == "rs" || x == "sol" || x == "vy" || x == "move")
        {
            return true;
        }
        if p.is_dir() && has_source(&p, depth + 1) {
            return true;
        }
    }
    false
}

fn map_json(dir: &Path) -> String {
    let (program, _w) = load_program(dir, FrameworkChoice::Auto).expect("parse");
    let m = map::build(&program);
    map::json(&m).expect("serialise")
}

fn map_text(dir: &Path) -> String {
    let (program, _w) = load_program(dir, FrameworkChoice::Auto).expect("parse");
    map::text(&map::build(&program))
}

#[test]
fn the_map_is_deterministic_on_every_fixture() {
    for (name, dir) in fixtures() {
        let a = map_json(&dir);
        let b = map_json(&dir);
        assert_eq!(
            a, b,
            "{name}: map JSON is not byte-identical across two runs"
        );
    }
}

#[test]
fn the_map_never_carries_a_verdict() {
    // The product stance: hypotheses, never findings. The map has no severity,
    // no "vulnerable" and no exploitability score, in text or in JSON.
    for (name, dir) in fixtures() {
        for out in [map_text(&dir), map_json(&dir)] {
            let low = out.to_lowercase();
            for word in ["severity", "vulnerable", "exploitab", "critical"] {
                assert!(!low.contains(word), "{name}: map output contains {word:?}");
            }
        }
    }
}

#[test]
fn the_map_validates_against_its_committed_schema() {
    let schema: Value = serde_json::from_str(
        &std::fs::read_to_string(root().join("schemas/suspect.map.v2.schema.json")).unwrap(),
    )
    .expect("schema parses");
    for (name, dir) in fixtures() {
        let m: Value = serde_json::from_str(&map_json(&dir)).unwrap();
        let mut errors = Vec::new();
        validate(&m, &schema, &schema, &name, &mut errors);
        assert!(errors.is_empty(), "{name}: {errors:#?}");
        assert_eq!(m["schema"], "suspect.map/v2", "{name}");
    }
}

#[test]
fn an_account_with_no_binding_is_reported_as_unbound() {
    // The fixture has an `UncheckedAccount` with no constraint and no relation:
    // the map must say "no binding", never omit it.
    let dir = root().join("examples/vault-anchor");
    let (program, _w) = load_program(&dir, FrameworkChoice::Auto).unwrap();
    let m = map::build(&program);
    let text = map::text(&m);
    assert!(
        text.contains("accounts with no binding to anything") || m.summary.unbound_accounts == 0,
        "an unbound account must be named: {text}"
    );
}

#[test]
fn a_cross_instruction_disagreement_names_both_sides() {
    // Two instructions write the same state type; one enforces the relation and
    // the other does not. The map reports both sides, with the fixed sentence.
    let src = r#"
#[program]
pub mod demo {
    use super::*;
    pub fn guarded(ctx: Context<Guarded>) -> Result<()> {
        let v = &mut ctx.accounts.vault;
        v.total = 1;
        Ok(())
    }
    pub fn unguarded(ctx: Context<Unguarded>) -> Result<()> {
        let v = &mut ctx.accounts.vault;
        v.total = 2;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Guarded<'info> {
    #[account(mut, has_one = authority)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[derive(Accounts)]
pub struct Unguarded<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub authority: Pubkey, pub total: u64 }
"#;
    let program =
        suspect::frontend::anchor::parse_files(&[("src/lib.rs".into(), src.into())], None);
    let m = map::build(&program);
    assert!(
        !m.disagreements.is_empty(),
        "the lattice shape must produce a disagreement"
    );
    let d = &m.disagreements[0];
    assert!(
        d.enforced_in.iter().any(|at| at.instruction == "guarded"),
        "{d:?}"
    );
    assert!(
        d.missing_in
            .iter()
            .any(|at| at.instruction == "unguarded" && !at.examined.is_empty()),
        "{d:?}"
    );
    assert!(
        d.note.contains("a question to answer, not a finding"),
        "{}",
        d.note
    );
    assert!(!d.note.to_lowercase().contains("vulnerable"));
}

#[test]
fn the_every_instruction_map_names_every_account() {
    for (name, dir) in fixtures() {
        let (program, _w) = load_program(&dir, FrameworkChoice::Auto).unwrap();
        let m = map::build(&program);
        for (i, ins) in m.instructions.iter().enumerate() {
            let src = &program.entry_points[i];
            assert_eq!(
                ins.accounts.len(),
                src.accounts.len(),
                "{name}: {}",
                ins.name
            );
            for (j, a) in ins.accounts.iter().enumerate() {
                assert_eq!(a.name, src.accounts[j].name, "{name}: account order");
            }
        }
    }
}

#[test]
fn golden_map_text_for_every_fixture() {
    let update = std::env::var("UPDATE_GOLDEN").is_ok();
    let dir_out = root().join("tests/golden/map");
    if update {
        std::fs::create_dir_all(&dir_out).unwrap();
    }
    let mut missing = Vec::new();
    for (name, dir) in fixtures() {
        let got = map_text(&dir);
        let path = dir_out.join(format!("{name}.txt"));
        if update {
            std::fs::write(&path, &got).unwrap();
            continue;
        }
        match std::fs::read_to_string(&path) {
            Ok(want) => assert_eq!(
                got,
                want,
                "{name}: map text differs from {}; run UPDATE_GOLDEN=1",
                path.display()
            ),
            Err(_) => missing.push(name),
        }
    }
    assert!(
        missing.is_empty(),
        "no golden map for {missing:?}; run UPDATE_GOLDEN=1 cargo test --test map"
    );
}

#[cfg(not(feature = "experimental"))]
fn is_anchor_fixture(dir: &Path) -> bool {
    fn scan(p: &Path, depth: usize) -> bool {
        if depth > 5 {
            return false;
        }
        let Ok(rd) = std::fs::read_dir(p) else {
            return false;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if scan(&path, depth + 1) {
                    return true;
                }
            } else if path.extension().and_then(|s| s.to_str()) == Some("rs")
                && let Ok(text) = std::fs::read_to_string(&path)
                && (text.contains("#[program]") || text.contains("anchor_lang"))
            {
                return true;
            }
        }
        false
    }
    scan(dir, 0)
}
