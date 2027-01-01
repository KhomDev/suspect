const EXAMPLE: &str = include_str!("../docs/github-action/suspect-diff.yml");

#[test]
fn every_action_in_the_example_is_pinned_to_a_commit() {
    let used: Vec<&str> = EXAMPLE
        .lines()
        .filter_map(|line| line.trim().trim_start_matches("- ").strip_prefix("uses: "))
        .collect();
    assert!(!used.is_empty());
    for action in used {
        let commit = action.split(['@', ' ']).nth(1).unwrap();
        assert_eq!(commit.len(), 40, "{action}");
        assert!(commit.chars().all(|c| c.is_ascii_hexdigit()), "{action}");
    }
}

#[test]
fn the_example_can_upload_results_and_cannot_write_comments() {
    assert!(EXAMPLE.contains("github/codeql-action/upload-sarif@"));
    for grant in ["pull-requests:", "issues:", "contents: write", "write-all"] {
        assert!(!EXAMPLE.contains(grant), "{grant}");
    }
}
