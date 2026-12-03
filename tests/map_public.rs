//! R5 §3.4 (R4-D6): golden `suspect map` output on public, non-bounty teaching
//! programs, pinned by URL and commit in `data/public_map_pins.json`.
//!
//! No third-party text is committed: each program directory has a SHA-256 of the
//! map text and the map's counts. The clones are fetched at run time
//! (`eval/tools/fetch_public.py .corpus/public`) and are never written to.
//!
//! The test is skipped when the clones are absent, unless `SUSPECT_REQUIRE_PUBLIC=1`
//! (CI sets it after fetching). Regenerate with
//! `UPDATE_GOLDEN=1 SUSPECT_PUBLIC_CORPUS=<dir> cargo test --test map_public`.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use suspect::map;
use suspect::scan::{FrameworkChoice, load_program};
use suspect::sha256;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn corpus() -> PathBuf {
    std::env::var("SUSPECT_PUBLIC_CORPUS")
        .map(PathBuf::from)
        .unwrap_or_else(|_| root().join(".corpus/public"))
}

/// Program directories under `base` matching a `*`-only glob, sorted.
fn expand(base: &Path, pattern: &str) -> Vec<PathBuf> {
    let mut level = vec![base.to_path_buf()];
    for seg in pattern.split('/') {
        let mut next = Vec::new();
        for dir in &level {
            if seg == "*" {
                let Ok(rd) = std::fs::read_dir(dir) else {
                    continue;
                };
                next.extend(
                    rd.filter_map(|e| e.ok())
                        .map(|e| e.path())
                        .filter(|p| p.is_dir()),
                );
            } else if dir.join(seg).is_dir() {
                next.push(dir.join(seg));
            }
        }
        level = next;
    }
    level.sort();
    level
}

fn measure(dir: &Path) -> Option<Value> {
    let (program, _w) = load_program(dir, FrameworkChoice::Auto).ok()?;
    let m = map::build(&program);
    let text = map::text(&m);
    Some(json!({
        "sha256": sha256::hex(&sha256::digest(text.as_bytes())),
        "instructions": m.summary.instructions,
        "accounts": m.summary.accounts,
        "unbound_accounts": m.summary.unbound_accounts,
        "disagreements": m.summary.disagreements,
    }))
}

#[test]
fn public_program_maps_match_their_pinned_golden() {
    let pins_path = root().join("data/public_map_pins.json");
    let mut pins: Value =
        serde_json::from_str(&std::fs::read_to_string(&pins_path).unwrap()).unwrap();
    let corpus = corpus();
    let update = std::env::var("UPDATE_GOLDEN").is_ok();
    let required = std::env::var("SUSPECT_REQUIRE_PUBLIC").is_ok_and(|v| v == "1");

    let repos = pins["repos"].as_array().unwrap().clone();
    let present: Vec<bool> = repos
        .iter()
        .map(|r| corpus.join(r["name"].as_str().unwrap()).is_dir())
        .collect();
    if !present.iter().all(|p| *p) {
        assert!(
            !required,
            "SUSPECT_REQUIRE_PUBLIC=1 but the public clones are missing under {}; run eval/tools/fetch_public.py",
            corpus.display()
        );
        eprintln!(
            "skipped: public clones not found under {}",
            corpus.display()
        );
        return;
    }

    let mut golden = Vec::new();
    for repo in &repos {
        let name = repo["name"].as_str().unwrap();
        for dir in expand(&corpus.join(name), repo["glob_depth"].as_str().unwrap()) {
            let rel = dir
                .strip_prefix(corpus.join(name))
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if let Some(mut v) = measure(&dir) {
                v["repo"] = json!(name);
                v["path"] = json!(rel);
                golden.push(v);
            }
        }
    }
    assert!(
        golden.len() >= 20,
        "expected at least 20 public programs, found {}",
        golden.len()
    );

    // Determinism: a second pass is byte-identical.
    let again: Vec<Value> = golden
        .iter()
        .map(|g| {
            let p = corpus
                .join(g["repo"].as_str().unwrap())
                .join(g["path"].as_str().unwrap());
            let mut v = measure(&p).unwrap();
            v["repo"] = g["repo"].clone();
            v["path"] = g["path"].clone();
            v
        })
        .collect();
    assert_eq!(
        golden, again,
        "the map is not deterministic on public programs"
    );

    if update {
        pins["golden"] = Value::Array(golden);
        std::fs::write(
            &pins_path,
            serde_json::to_string_pretty(&pins).unwrap() + "\n",
        )
        .unwrap();
        return;
    }
    let want = pins["golden"].as_array().unwrap();
    assert!(
        !want.is_empty(),
        "no golden recorded; run with UPDATE_GOLDEN=1"
    );
    assert_eq!(
        &golden, want,
        "public map output drifted from data/public_map_pins.json; review and run UPDATE_GOLDEN=1"
    );
}
