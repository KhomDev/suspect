#![cfg(feature = "experimental")]

use std::path::PathBuf;

use suspect::map;
use suspect::scan::{FrameworkChoice, load_program, scan_with};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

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
    let from = src.find("#[derive(Accounts)]").expect("first struct");
    let to = src.find("#[account]\n").expect("state type");
    block("README.md", "GENERATED MAP SOURCE", "rust", &src[from..to]);

    let (program, _) = load_program(&dir, FrameworkChoice::Auto).expect("parse");
    let shown = map::summary(&map::build(&program));
    assert!(
        shown.contains("is always enforced in 1 place(s); not in: withdraw_fees"),
        "{shown}"
    );
    block("README.md", "GENERATED MAP EXAMPLE", "text", &shown);
}

#[test]
fn readme_diff_example_matches_the_command() {
    let run = std::process::Command::new(env!("CARGO_BIN_EXE_suspect"))
        .current_dir(root())
        .args([
            "diff",
            "examples/vault-anchor-fixed",
            "examples/vault-anchor",
        ])
        .output()
        .unwrap();
    let shown = String::from_utf8(run.stdout).unwrap().replace("\r\n", "\n");
    let shown = &shown[..shown.find("blind spot:").expect("blind spots")];
    assert!(shown.contains("checks removed"), "{shown}");
    block("README.md", "GENERATED DIFF EXAMPLE", "text", shown);
}

const INSTALL_FROM_CRATES_IO: &str = "cargo install suspect --locked";
const INSTALL_FROM_SOURCE: &str =
    "cargo install --locked --git https://github.com/KhomDev/suspect suspect";
const NOT_PUBLISHED: &str = "1.0.0 is not published yet";

#[test]
fn install_text_says_that_1_0_is_not_published_until_the_version_is_final() {
    let is_final = !env!("CARGO_PKG_VERSION").contains('-');
    for file in ["README.md", "skills/suspect/SKILL.md"] {
        let text = std::fs::read_to_string(root().join(file)).expect(file);
        let states = (
            text.contains(NOT_PUBLISHED),
            text.contains(INSTALL_FROM_SOURCE),
        );
        assert!(text.contains(INSTALL_FROM_CRATES_IO), "{file}");
        assert_eq!(
            states,
            (!is_final, !is_final),
            "{file}: a final version has no note that it is not published; a release candidate has one"
        );
    }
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
