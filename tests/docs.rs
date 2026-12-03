//! The README example is generated from a committed fixture. This test keeps
//! the two from drifting: it regenerates the text and compares it to the block
//! between the markers in README.md.

use std::path::PathBuf;

use suspect::scan::{FrameworkChoice, scan_with};

const BEGIN: &str = "<!-- BEGIN GENERATED EXAMPLE -->";
const END: &str = "<!-- END GENERATED EXAMPLE -->";

fn readme_block(readme: &str) -> String {
    let start = readme.find(BEGIN).expect("BEGIN marker") + BEGIN.len();
    let rest = &readme[start..];
    let end = rest.find(END).expect("END marker");
    // Strip the surrounding markdown fence.
    let body = &rest[..end];
    let body = body.trim();
    let body = body.strip_prefix("```text").unwrap_or(body);
    let body = body.strip_suffix("```").unwrap_or(body);
    body.trim_matches('\n').to_string()
}

#[test]
fn readme_example_matches_fixture() {
    let readme =
        std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("README.md"))
            .expect("README.md");
    let block = readme_block(&readme);

    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/vault-anchor");
    let (run, _p, _w) = scan_with(&dir, FrameworkChoice::Auto, 25, true).expect("scan");
    let generated = suspect::render::text(&run);

    assert_eq!(
        block.trim_end(),
        generated.trim_end(),
        "README example drifted from the fixture; regenerate it"
    );
}
