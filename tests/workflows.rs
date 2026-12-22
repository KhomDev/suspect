//! The workflows must pin every action to a commit and name the tool they
//! install. `taiki-e/install-action@cargo-fuzz` stopped selecting a tool, so the
//! weekly fuzz job failed before it ran a single input.

use std::path::Path;

/// Every `uses:` line of every workflow, with the lines of the step after it.
fn steps() -> Vec<(String, String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows");
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("workflow directory") {
        let path = entry.expect("entry").path();
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(&path).expect("read workflow");
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            let t = line.trim_start().trim_start_matches("- ");
            let Some(uses) = t.strip_prefix("uses: ") else {
                continue;
            };
            let rest: Vec<&str> = lines[i + 1..]
                .iter()
                .copied()
                .take_while(|l| !l.trim_start().starts_with("- "))
                .collect();
            out.push((file.clone(), uses.to_string(), rest.join("\n")));
        }
    }
    assert!(!out.is_empty(), "no `uses:` line was read");
    out
}

#[test]
fn every_action_is_pinned_to_a_commit() {
    for (file, uses, _) in steps() {
        let reference = uses
            .split_whitespace()
            .next()
            .and_then(|u| u.split_once('@'))
            .map(|(_, r)| r)
            .unwrap_or("");
        assert!(
            reference.len() == 40 && reference.bytes().all(|b| b.is_ascii_hexdigit()),
            "{file}: `{uses}` is not pinned to a commit"
        );
    }
}

#[test]
fn every_tool_install_names_its_tool() {
    let mut seen = Vec::new();
    for (file, uses, rest) in steps() {
        if !uses.starts_with("taiki-e/install-action@") {
            continue;
        }
        let tool = rest
            .lines()
            .find_map(|l| l.trim().strip_prefix("tool: "))
            .unwrap_or_else(|| panic!("{file}: `{uses}` installs no tool"));
        seen.push(tool.to_string());
    }
    seen.sort();
    assert_eq!(seen, ["cargo-fuzz", "cargo-llvm-cov", "cargo-mutants"]);
}
