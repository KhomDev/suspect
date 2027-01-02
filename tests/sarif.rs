use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use serde_json::Value;

const SARIF_SCHEMA: &str =
    "https://docs.oasis-open.org/sarif/sarif/v2.1.0/os/schemas/sarif-schema-2.1.0.json";

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn examples() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(repo().join("examples"))
        .expect("examples directory")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.is_dir())
        .filter(|p| {
            #[cfg(not(feature = "experimental"))]
            {
                is_anchor_fixture(p)
            }
            #[cfg(feature = "experimental")]
            {
                let _ = p;
                true
            }
        })
        .collect();
    dirs.sort();
    assert!(dirs.len() >= 2, "expected the example fixtures");
    dirs
}

fn map_sarif(target: &Path) -> Vec<u8> {
    let out = Command::new(env!("CARGO_BIN_EXE_suspect"))
        .args(["map", "--sarif"])
        .arg(target)
        .current_dir(repo())
        .output()
        .expect("spawn suspect map --sarif");
    assert!(
        out.status.success(),
        "map --sarif {} exited with {:?}: {}",
        target.display(),
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

fn parse(bytes: &[u8], target: &Path) -> Value {
    serde_json::from_slice(bytes)
        .unwrap_or_else(|e| panic!("map --sarif {} is not valid JSON: {e}", target.display()))
}

fn source_line_count(path: &Path) -> usize {
    std::fs::read_to_string(path)
        .map(|s| s.lines().count())
        .unwrap_or(0)
}

fn check_uri(uri: &str, target: &Path, label: &str) -> PathBuf {
    assert!(!uri.is_empty(), "{label}: empty artifact URI");
    assert!(
        !uri.contains('\\'),
        "{label}: artifact URI uses backslashes: {uri}"
    );
    assert!(
        !uri.contains("://") && !uri.starts_with("file:"),
        "{label}: artifact URI is not relative: {uri}"
    );
    let rel = Path::new(uri);
    assert!(
        rel.is_relative() && !uri.starts_with('/'),
        "{label}: artifact URI is absolute: {uri}"
    );
    assert!(
        rel.components().all(|c| matches!(c, Component::Normal(_))),
        "{label}: artifact URI leaves the target or is not normalised: {uri}"
    );
    let file = target.join(rel);
    assert!(
        file.is_file(),
        "{label}: artifact URI {uri} does not name a file under {}",
        target.display()
    );
    file
}

fn check_region(region: &Value, file: &Path, label: &str) {
    let start = region["startLine"]
        .as_u64()
        .unwrap_or_else(|| panic!("{label}: region has no integer startLine: {region}"));
    assert!(
        start >= 1,
        "{label}: startLine must be 1-based, got {start}"
    );
    let lines = source_line_count(file) as u64;
    assert!(
        start <= lines,
        "{label}: startLine {start} is past the end of {} ({lines} lines)",
        file.display()
    );
    if let Some(end) = region.get("endLine") {
        let end = end
            .as_u64()
            .unwrap_or_else(|| panic!("{label}: endLine is not an integer: {region}"));
        assert!(
            end >= start,
            "{label}: endLine {end} precedes startLine {start}"
        );
    }
    for key in ["startColumn", "endColumn"] {
        if let Some(col) = region.get(key) {
            assert!(
                col.as_u64().is_some_and(|c| c >= 1),
                "{label}: {key} must be a 1-based integer: {region}"
            );
        }
    }
}

fn check_sarif(v: &Value, target: &Path) -> (usize, usize) {
    let label = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    assert_eq!(v["version"], "2.1.0", "{label}: SARIF version");
    assert_eq!(v["$schema"], SARIF_SCHEMA, "{label}: SARIF $schema");
    let runs = v["runs"].as_array().expect("runs array");
    assert_eq!(runs.len(), 1, "{label}: exactly one run");
    let run = &runs[0];
    let driver = &run["tool"]["driver"];
    assert_eq!(driver["name"], "suspect", "{label}: driver name");

    let rules = driver["rules"].as_array().expect("driver rules array");
    assert!(!rules.is_empty(), "{label}: rule metadata is empty");
    let mut rule_ids = BTreeSet::new();
    for rule in rules {
        let id = rule["id"].as_str().unwrap_or("");
        assert!(!id.is_empty(), "{label}: rule without an id: {rule}");
        assert!(
            rule_ids.insert(id.to_string()),
            "{label}: duplicate rule id {id}"
        );
        let text = rule["shortDescription"]["text"].as_str().unwrap_or("");
        assert!(
            !text.trim().is_empty(),
            "{label}: rule {id} has no shortDescription text"
        );
        assert_eq!(
            rule["defaultConfiguration"]["level"], "note",
            "{label}: rule {id} default level must be note"
        );
    }

    let results = run["results"].as_array().expect("results array");
    let mut located = 0;
    for (i, result) in results.iter().enumerate() {
        let at = format!("{label} result {i}");
        assert_eq!(
            result["level"], "note",
            "{at}: every map SARIF result must be level note: {result}"
        );
        let rule_id = result["ruleId"].as_str().unwrap_or("");
        assert!(
            rule_ids.contains(rule_id),
            "{at}: ruleId {rule_id:?} is not declared in tool.driver.rules"
        );
        let message = result["message"]["text"].as_str().unwrap_or("");
        assert!(!message.trim().is_empty(), "{at}: empty message text");
        let locations = result["locations"].as_array().expect("locations array");
        for location in locations {
            let physical = &location["physicalLocation"];
            let uri = physical["artifactLocation"]["uri"]
                .as_str()
                .unwrap_or_else(|| panic!("{at}: location without an artifact URI: {location}"));
            let file = check_uri(uri, target, &at);
            check_region(&physical["region"], &file, &at);
            located += 1;
        }
    }
    (results.len(), located)
}

#[test]
fn map_sarif_on_every_example_meets_sarif_2_1_0_requirements() {
    let mut total_results = 0;
    let mut total_locations = 0;
    for target in examples() {
        let bytes = map_sarif(&target);
        let v = parse(&bytes, &target);
        let (results, located) = check_sarif(&v, &target);
        assert!(
            results > 0,
            "{}: expected at least one SARIF result",
            target.display()
        );
        total_results += results;
        total_locations += located;
    }
    assert!(total_results > 0);
    assert!(
        total_locations > 0,
        "no example produced a located SARIF result, so URI and line checks never ran"
    );
}

#[test]
fn map_sarif_on_every_example_is_byte_identical_across_three_runs() {
    for target in examples() {
        let a = map_sarif(&target);
        let b = map_sarif(&target);
        let c = map_sarif(&target);
        assert_eq!(
            a,
            b,
            "{}: SARIF differs between run 1 and 2",
            target.display()
        );
        assert_eq!(
            b,
            c,
            "{}: SARIF differs between run 2 and 3",
            target.display()
        );
    }
}

#[test]
fn map_sarif_locations_on_two_withdraws_and_vault_anchor_point_into_their_sources() {
    for (name, source) in [
        ("two-withdraws", "src/lib.rs"),
        ("vault-anchor", "programs/vault/src/lib.rs"),
    ] {
        let target = repo().join("examples").join(name);
        let v = parse(&map_sarif(&target), &target);
        let uris: BTreeSet<String> = v["runs"][0]["results"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|r| r["locations"].as_array().cloned().unwrap_or_default())
            .map(|l| {
                l["physicalLocation"]["artifactLocation"]["uri"]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect();
        assert_eq!(
            uris,
            BTreeSet::from([source.to_string()]),
            "{name}: located results must cite {source}"
        );
        let disagreements = v["runs"][0]["results"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["ruleId"] == "suspect.map/disagreement")
            .count();
        assert!(
            disagreements >= 1,
            "{name}: expected a disagreement result with locations"
        );
    }
}

#[test]
fn map_sarif_is_independent_of_the_working_directory() {
    let target = repo().join("examples/vault-anchor");
    let from_root = map_sarif(&target);
    let elsewhere = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_suspect"))
        .args(["map", "--sarif"])
        .arg(&target)
        .current_dir(elsewhere.path())
        .output()
        .expect("spawn suspect map --sarif");
    assert!(out.status.success());
    let v = parse(&out.stdout, &target);
    check_sarif(&v, &target);
    assert_eq!(
        from_root, out.stdout,
        "SARIF bytes depend on the working directory"
    );
}

#[cfg(feature = "experimental")]
#[test]
fn map_sarif_on_evm_examples_emits_real_source_locations_and_framework() {
    for (name, expected_framework, expected_source) in [
        ("evm-foundry-vault", "solidity", "src/Vault.sol"),
        ("evm-foundry-vault-fixed", "solidity", "src/Vault.sol"),
        ("evm-vyper-vault", "vyper", "src/vault.vy"),
        ("evm-vyper-vault-fixed", "vyper", "src/vault.vy"),
    ] {
        let target = repo().join("examples").join(name);
        let bytes = map_sarif(&target);
        let v = parse(&bytes, &target);
        let (results, located) = check_sarif(&v, &target);
        assert!(results >= 1, "{name}: expected at least one SARIF result");
        assert!(
            located >= 1 || name.ends_with("-fixed"),
            "{name}: expected real source-line locations, not placeholder results"
        );
        assert_eq!(
            v["runs"][0]["invocations"][0]["properties"]["framework"], expected_framework,
            "{name}: unexpected SARIF framework"
        );
        let uris: BTreeSet<String> = v["runs"][0]["results"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|r| r["locations"].as_array().cloned().unwrap_or_default())
            .map(|l| {
                l["physicalLocation"]["artifactLocation"]["uri"]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect();
        assert!(
            uris.iter().all(|uri| uri == expected_source),
            "{name}: located SARIF results must point into {expected_source}: {uris:?}"
        );
        for result in v["runs"][0]["results"].as_array().unwrap() {
            let msg = result["message"]["text"].as_str().unwrap_or("");
            assert!(
                !msg.to_ascii_lowercase().contains("unsupported"),
                "{name}: SARIF emitted an unsupported-frontend placeholder: {msg}"
            );
        }
    }
}

#[cfg(feature = "experimental")]
#[test]
fn map_sarif_on_move_and_cosmwasm_examples_emits_real_source_locations_and_framework() {
    for (name, expected_framework, expected_source) in [
        ("move-sui-vault", "move", "sources/vault.move"),
        ("move-sui-vault-fixed", "move", "sources/vault.move"),
        ("move-aptos-vault", "move", "sources/vault.move"),
        ("move-aptos-vault-fixed", "move", "sources/vault.move"),
        ("cosmwasm-vault", "cosmwasm", "src/contract.rs"),
        ("cosmwasm-vault-fixed", "cosmwasm", "src/contract.rs"),
    ] {
        let target = repo().join("examples").join(name);
        if !target.is_dir() {
            continue;
        }
        let bytes = map_sarif(&target);
        let v = parse(&bytes, &target);
        let (results, located) = check_sarif(&v, &target);
        assert!(results >= 1, "{name}: expected at least one SARIF result");
        assert!(
            located >= 1 || name.ends_with("-fixed"),
            "{name}: expected real source-line locations, not placeholder results"
        );
        assert_eq!(
            v["runs"][0]["invocations"][0]["properties"]["framework"], expected_framework,
            "{name}: unexpected SARIF framework"
        );
        let uris: BTreeSet<String> = v["runs"][0]["results"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|r| r["locations"].as_array().cloned().unwrap_or_default())
            .map(|l| {
                l["physicalLocation"]["artifactLocation"]["uri"]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect();
        assert!(
            uris.iter().all(|uri| uri == expected_source),
            "{name}: located SARIF results must point into {expected_source}: {uris:?}"
        );
        for result in v["runs"][0]["results"].as_array().unwrap() {
            let msg = result["message"]["text"].as_str().unwrap_or("");
            assert!(
                !msg.to_ascii_lowercase().contains("unsupported"),
                "{name}: SARIF emitted an unsupported-frontend placeholder: {msg}"
            );
        }
    }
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
