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
    assert_eq!(
        seen,
        [
            "cargo-deny",
            "cargo-deny,cargo-audit",
            "cargo-fuzz",
            "cargo-llvm-cov",
            "cargo-mutants"
        ]
    );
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

fn top_level_block(text: &str, key: &str) -> Vec<String> {
    let mut lines = text.lines().skip_while(|l| l.trim_end() != key);
    assert!(
        lines.next().is_some(),
        "ci.yml has no top-level `{key}` key"
    );
    lines
        .take_while(|l| {
            l.trim().is_empty() || l.starts_with(' ') || l.trim_start().starts_with('#')
        })
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .map(|l| l.trim().to_string())
        .collect()
}

#[test]
fn ci_runs_once_per_pull_request_on_main_pushes_and_on_manual_dispatch() {
    let block = trigger_block(&ci());
    let mut events = event_keys(&block);
    events.sort();
    assert_eq!(
        events,
        ["pull_request", "push", "workflow_dispatch"],
        "ci.yml must trigger on exactly pull_request, push and workflow_dispatch"
    );
    let branches = push_branches(&block);
    assert_eq!(
        branches,
        ["main"],
        "push must be limited to main, so a push to an s/** branch with an open PR does not start a second run beside the pull_request run"
    );
    let push_filters: Vec<&String> = block
        .iter()
        .skip_while(|l| l.trim() != "push:")
        .skip(1)
        .take_while(|l| l.starts_with("    "))
        .collect();
    assert_eq!(
        push_filters.len(),
        1,
        "push must carry only a branches filter: {push_filters:?}"
    );
}

#[test]
fn ci_cancels_stale_pull_request_runs_but_never_main_runs() {
    let block = top_level_block(&ci(), "concurrency:");
    let group = block
        .iter()
        .find_map(|l| l.strip_prefix("group: "))
        .expect("concurrency group");
    assert!(
        group.contains("github.workflow"),
        "concurrency group must be scoped to the workflow: {group}"
    );
    assert!(
        group.contains("github.event.pull_request.number") && group.contains("github.ref"),
        "concurrency group must key pull requests by number and other runs by ref: {group}"
    );
    let cancel = block
        .iter()
        .find_map(|l| l.strip_prefix("cancel-in-progress: "))
        .expect("cancel-in-progress");
    assert_eq!(
        cancel, "${{ github.ref != 'refs/heads/main' }}",
        "a new push to a pull request must cancel its stale run, and runs on main must never be cancelled"
    );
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

#[test]
fn the_mutation_job_does_not_hide_an_error_of_its_tool() {
    let text = ci();
    let hiding: Vec<&str> = text
        .lines()
        .filter(|line| line.contains("cargo mutants") && line.contains("2>/dev/null"))
        .collect();
    assert!(hiding.is_empty(), "{hiding:?}");
}

#[test]
fn every_mutant_exclusion_is_one_complete_pattern() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(".cargo/mutants.toml");
    let text = std::fs::read_to_string(path).expect("read .cargo/mutants.toml");
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'));
    assert_eq!(lines.next(), Some("exclude_re = ["));
    let mut entries: Vec<&str> = lines.collect();
    assert_eq!(entries.pop(), Some("]"));
    assert!(!entries.is_empty());
    for entry in entries {
        let is_complete = [("'^src/", "$',"), ("\"^src/", "$\",")]
            .iter()
            .any(|(start, end)| entry.starts_with(start) && entry.ends_with(end));
        assert!(is_complete, "{entry}");
    }
}

#[test]
fn a_release_is_only_ever_a_draft_made_from_a_tag() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows/release.yml");
    let text = std::fs::read_to_string(path).expect("read release.yml");
    assert_eq!(text.matches("gh release create").count(), 1);
    assert_eq!(text.matches("contents: write").count(), 1);
    let (_, draft_job) = text.split_once("\n  draft:\n").expect("draft job");
    assert!(draft_job.contains("if: github.ref_type == 'tag'"));
    assert!(draft_job.contains("contents: write"));
    assert!(draft_job.contains("--draft"));
    for publishes in ["cargo publish", "mcp-publisher", "--draft=false"] {
        assert!(!text.contains(publishes), "{publishes}");
    }
}
