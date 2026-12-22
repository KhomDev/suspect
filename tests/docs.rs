//! The examples in the docs are generated from committed fixtures. These tests
//! regenerate each block and compare it, so the two cannot drift.
//!
//! Regenerate with `UPDATE_GOLDEN=1 cargo test --test docs`.

use std::path::PathBuf;

use suspect::map;
use suspect::scan::{FrameworkChoice, load_program, scan_with};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Compares the fenced block between `<!-- BEGIN name -->` and its END marker
/// in `file` with `want`, or writes it when `UPDATE_GOLDEN` is set.
fn block(file: &str, name: &str, lang: &str, want: &str) {
    let path = root().join(file);
    let doc = std::fs::read_to_string(&path).expect(file);
    let begin = format!("<!-- BEGIN {name} -->");
    let end = format!("<!-- END {name} -->");
    let start = doc.find(&begin).expect("BEGIN marker") + begin.len();
    let stop = start + doc[start..].find(&end).expect("END marker");
    let want = format!("\n```{lang}\n{}\n```\n", want.trim_matches('\n'));
    if std::env::var("UPDATE_GOLDEN").is_ok() {
        let new = format!("{}{want}{}", &doc[..start], &doc[stop..]);
        std::fs::write(&path, new).expect("write");
        return;
    }
    assert_eq!(
        doc[start..stop].replace("\r\n", "\n"),
        want,
        "{file}: the `{name}` block drifted from its fixture; run UPDATE_GOLDEN=1"
    );
}

#[test]
fn readme_map_example_matches_fixture() {
    let dir = root().join("examples/two-withdraws");
    let src = std::fs::read_to_string(dir.join("src/lib.rs"))
        .unwrap()
        .replace("\r\n", "\n");
    // The two `Accounts` structs: the only difference between the instructions.
    let from = src.find("#[derive(Accounts)]").expect("first struct");
    let to = src.find("#[account]\n").expect("state type");
    block("README.md", "GENERATED MAP SOURCE", "rust", &src[from..to]);

    let (program, _w) = load_program(&dir, FrameworkChoice::Auto).expect("parse");
    let text = map::text(&map::build(&program));
    let tail = text
        .find("cross-instruction disagreements")
        .expect("section");
    let shown = &text[tail..];
    // What the README says the example shows.
    assert!(shown.contains("enforced in: withdraw\n"), "{shown}");
    assert!(shown.contains("missing in:  withdraw_fees\n"), "{shown}");
    block("README.md", "GENERATED MAP EXAMPLE", "text", shown);
}

#[test]
fn generator_example_matches_fixture() {
    let dir = root().join("examples/vault-anchor");
    let (run, _p, _w) = scan_with(&dir, FrameworkChoice::Auto, 25, true).expect("scan");
    let generated = suspect::render::text(&run);
    block(
        "docs/generators.md",
        "GENERATED EXAMPLE",
        "text",
        &generated,
    );
}
