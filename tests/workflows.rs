use std::path::Path;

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

fn ci() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows/ci.yml");
    std::fs::read_to_string(&path).expect("read ci.yml")
}

fn trigger_block(text: &str) -> Vec<String> {
    let mut lines = text.lines().skip_while(|l| l.trim_end() != "on:");
    assert!(lines.next().is_some(), "ci.yml has no top-level `on:` key");
    lines
        .take_while(|l| {
            l.trim().is_empty() || l.starts_with(' ') || l.trim_start().starts_with('#')
        })
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .map(|l| l.trim_end().to_string())
        .collect()
}

fn event_keys(block: &[String]) -> Vec<String> {
    block
        .iter()
        .filter(|l| l.starts_with("  ") && !l.starts_with("   "))
        .map(|l| l.trim().trim_end_matches(':').to_string())
        .collect()
}

fn push_branches(block: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_push = false;
    for line in block {
        let top_level_event = line.starts_with("  ") && !line.starts_with("   ");
        if top_level_event {
            in_push = line.trim() == "push:";
            continue;
        }
        if !in_push {
            continue;
        }
        let Some(list) = line.trim().strip_prefix("branches:") else {
            continue;
        };
        for item in list
            .trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .split(',')
        {
            let item = item.trim().trim_matches('"').trim_matches('\'');
            if !item.is_empty() {
                out.push(item.to_string());
            }
        }
    }
    out
}

#[test]
fn ci_runs_on_pull_requests_main_session_branches_and_manual_dispatch() {
    let block = trigger_block(&ci());
    let events = event_keys(&block);
    for event in ["push", "pull_request", "workflow_dispatch"] {
        assert!(
            events.iter().any(|e| e == event),
            "ci.yml does not trigger on {event}; events are {events:?}"
        );
    }
    let branches = push_branches(&block);
    for branch in ["main", "s/**"] {
        assert!(
            branches.iter().any(|b| b == branch),
            "ci.yml pushes do not trigger on {branch}; branches are {branches:?}"
        );
    }
}

#[test]
fn ci_enforces_fmt_clippy_test_and_contamination_check() {
    let text = ci();
    let commands: Vec<&str> = text
        .lines()
        .map(|l| l.trim().trim_start_matches("- ").trim())
        .filter(|l| !l.starts_with('#'))
        .collect();
    let has = |needle: &str| commands.iter().any(|l| l.contains(needle));
    assert!(
        commands
            .iter()
            .any(|l| l.starts_with("run: cargo fmt") && l.contains("--check")),
        "ci.yml does not run cargo fmt --check"
    );
    assert!(
        commands
            .iter()
            .any(|l| l.starts_with("run: cargo clippy") && l.contains("-D warnings")),
        "ci.yml does not run cargo clippy with -D warnings"
    );
    assert!(
        commands
            .iter()
            .any(|l| l.starts_with("run: cargo test") && l.contains("--all-targets")),
        "ci.yml does not run cargo test --all-targets"
    );
    assert!(
        has("python3 eval/tools/contamination_check.py"),
        "ci.yml does not run eval/tools/contamination_check.py"
    );
}
