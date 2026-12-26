mod support;
use support::{VAULT_AND_AUTHORITY, anchor_go};
use suspect::scan::{FrameworkChoice, load_program};

fn source() -> String {
    anchor_go("ctx.accounts.vault.total = 1;", VAULT_AND_AUTHORITY)
}

fn reasons(target: &std::path::Path) -> Vec<String> {
    let (program, _) = load_program(target, FrameworkChoice::Auto).unwrap();
    program.all_unknowns().map(|u| u.reason.clone()).collect()
}

#[test]
fn a_target_inside_a_skipped_name_is_still_read() {
    for name in ["vendor", "target"] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join(name);
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("lib.rs"), source()).unwrap();
        let (program, _) = load_program(&root, FrameworkChoice::Auto).unwrap();
        assert_eq!(program.entry_points.len(), 1, "{name}");
    }
}

#[test]
fn a_single_file_target_keeps_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("lib.rs");
    std::fs::write(&file, source()).unwrap();
    let (program, _) = load_program(&file, FrameworkChoice::Auto).unwrap();
    assert_eq!(program.entry_points.len(), 1);
    assert_eq!(program.entry_points[0].span.file, "lib.rs");
}

#[test]
fn every_input_that_was_not_read_is_named_in_the_result() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("lib.rs"), source()).unwrap();
    assert_eq!(reasons(dir.path()), Vec::<String>::new());
    std::fs::write(dir.path().join("latin.rs"), b"// \xe9\n").unwrap();
    std::fs::write(dir.path().join("big.rs"), "// x\n".repeat(500_000)).unwrap();
    std::fs::create_dir(dir.path().join("vendor")).unwrap();
    let reasons = reasons(dir.path());
    for name in ["latin.rs", "big.rs", "vendor"] {
        assert!(
            reasons.iter().any(|r| r.starts_with(&format!("{name}: "))),
            "{name}: {reasons:?}"
        );
    }
}
