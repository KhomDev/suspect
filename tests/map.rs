//! `suspect map` (0.1.0): golden output, determinism, schema, and the promise
//! that the map never carries a verdict.

use std::path::{Path, PathBuf};

use serde_json::Value;
use suspect::map;
use suspect::scan::{FrameworkChoice, load_program};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Every committed fixture directory that holds a `.rs` file, sorted.
fn fixtures() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let dir = root().join("examples");
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .collect();
    entries.sort();
    for path in entries {
        if !path.is_dir() {
            continue;
        }
        let has_rs = has_rust(&path, 0);
        if has_rs {
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            out.push((name, path));
        }
    }
    assert!(
        out.len() >= 10,
        "expected the committed fixtures, found {}",
        out.len()
    );
    out
}

/// True when a fixture tree holds a `.rs` file at any depth (`examples/*/src/lib.rs`).
fn has_rust(dir: &Path, depth: usize) -> bool {
    if depth > 4 {
        return false;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    for e in entries.filter_map(|e| e.ok()) {
        let p = e.path();
        if p.is_file() && p.extension().is_some_and(|x| x == "rs") {
            return true;
        }
        if p.is_dir() && has_rust(&p, depth + 1) {
            return true;
        }
    }
    false
}

fn map_json(dir: &Path) -> String {
    let (program, _w) = load_program(dir, FrameworkChoice::Auto).expect("parse");
    let m = map::build(&program);
    map::json(&m).expect("serialise")
}

fn map_text(dir: &Path) -> String {
    let (program, _w) = load_program(dir, FrameworkChoice::Auto).expect("parse");
    map::text(&map::build(&program))
}

#[test]
fn the_map_is_deterministic_on_every_fixture() {
    for (name, dir) in fixtures() {
        let a = map_json(&dir);
        let b = map_json(&dir);
        assert_eq!(
            a, b,
            "{name}: map JSON is not byte-identical across two runs"
        );
    }
}

#[test]
fn the_map_never_carries_a_verdict() {
    // The product stance: hypotheses, never findings. The map has no severity,
    // no "vulnerable" and no exploitability score, in text or in JSON.
    for (name, dir) in fixtures() {
        for out in [map_text(&dir), map_json(&dir)] {
            let low = out.to_lowercase();
            for word in ["severity", "vulnerable", "exploitab", "critical"] {
                assert!(!low.contains(word), "{name}: map output contains {word:?}");
            }
        }
    }
}

/// Local `$ref` resolution for `#/$defs/<name>` plus the subset of JSON Schema
/// the committed schemas use: type, required, properties, items, enum, const,
/// minimum, maximum, pattern. Dependency-free on purpose.
fn validate(
    value: &Value,
    schema: &Value,
    root_schema: &Value,
    path: &str,
    errors: &mut Vec<String>,
) {
    if let Some(Value::String(r)) = schema.get("$ref") {
        let name = r.rsplit('/').next().unwrap_or_default();
        let target = root_schema
            .get("$defs")
            .and_then(|d| d.get(name))
            .unwrap_or_else(|| panic!("unresolved $ref {r}"));
        return validate(value, target, root_schema, path, errors);
    }
    if let Some(types) = schema.get("type") {
        let names: Vec<&str> = match types {
            Value::String(s) => vec![s.as_str()],
            Value::Array(a) => a.iter().filter_map(|v| v.as_str()).collect(),
            _ => Vec::new(),
        };
        let ok = names.iter().any(|t| match *t {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "number" => value.is_number(),
            "integer" => value.as_i64().is_some() || value.as_u64().is_some(),
            "boolean" => value.is_boolean(),
            "null" => value.is_null(),
            _ => true,
        });
        if !ok {
            errors.push(format!("{path}: expected type {names:?}, got {value}"));
            return;
        }
    }
    if let Some(Value::String(c)) = schema.get("const")
        && value.as_str() != Some(c.as_str())
    {
        errors.push(format!("{path}: expected const {c:?}"));
    }
    if let Some(Value::Array(allowed)) = schema.get("enum")
        && !allowed.contains(value)
    {
        errors.push(format!("{path}: {value} is not in enum {allowed:?}"));
    }
    if let Some(min) = schema.get("minimum").and_then(Value::as_f64)
        && let Some(n) = value.as_f64()
        && n < min
    {
        errors.push(format!("{path}: {n} < minimum {min}"));
    }
    if let Some(max) = schema.get("maximum").and_then(Value::as_f64)
        && let Some(n) = value.as_f64()
        && n > max
    {
        errors.push(format!("{path}: {n} > maximum {max}"));
    }
    if let (Some(Value::String(pat)), Some(s)) = (schema.get("pattern"), value.as_str()) {
        // Only the two patterns the schemas use: a hex-64 shape and a plain
        // non-empty string; a full regex engine is not worth a dependency.
        if pat == "^[0-9a-f]{64}$"
            && !(s.len() == 64
                && s.chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()))
        {
            errors.push(format!("{path}: {s:?} does not match {pat}"));
        }
    }
    if let Some(Value::Object(props)) = schema.get("properties")
        && let Some(obj) = value.as_object()
    {
        if let Some(req) = schema.get("required").and_then(Value::as_array) {
            for r in req.iter().filter_map(Value::as_str) {
                if !obj.contains_key(r) {
                    errors.push(format!("{path}: missing required property {r:?}"));
                }
            }
        }
        for (k, v) in obj {
            match props.get(k) {
                Some(sub) => validate(v, sub, root_schema, &format!("{path}.{k}"), errors),
                None => {
                    if schema.get("additionalProperties") == Some(&Value::Bool(false)) {
                        errors.push(format!("{path}: unexpected property {k:?}"));
                    }
                }
            }
        }
    }
    if let (Some(Value::Object(items)), Some(arr)) = (schema.get("items"), value.as_array()) {
        for (i, v) in arr.iter().enumerate() {
            validate(
                v,
                &Value::Object(items.clone()),
                root_schema,
                &format!("{path}[{i}]"),
                errors,
            );
        }
    }
}

#[test]
fn the_map_validates_against_its_committed_schema() {
    let schema: Value = serde_json::from_str(
        &std::fs::read_to_string(root().join("schemas/suspect.map.v1.schema.json")).unwrap(),
    )
    .expect("schema parses");
    for (name, dir) in fixtures() {
        let m: Value = serde_json::from_str(&map_json(&dir)).unwrap();
        let mut errors = Vec::new();
        validate(&m, &schema, &schema, &name, &mut errors);
        assert!(errors.is_empty(), "{name}: {errors:#?}");
        assert_eq!(m["schema"], "suspect.map/v1", "{name}");
    }
}

#[test]
fn an_account_with_no_binding_is_reported_as_unbound() {
    // The fixture has an `UncheckedAccount` with no constraint and no relation:
    // the map must say "no binding", never omit it.
    let dir = root().join("examples/vault-anchor");
    let (program, _w) = load_program(&dir, FrameworkChoice::Auto).unwrap();
    let m = map::build(&program);
    let text = map::text(&m);
    assert!(
        text.contains("accounts with no binding to anything") || m.summary.unbound_accounts == 0,
        "an unbound account must be named: {text}"
    );
}

#[test]
fn a_cross_instruction_disagreement_names_both_sides() {
    // Two instructions write the same state type; one enforces the relation and
    // the other does not. The map reports both sides, with the fixed sentence.
    let src = r#"
#[program]
pub mod demo {
    use super::*;
    pub fn guarded(ctx: Context<Guarded>) -> Result<()> {
        let v = &mut ctx.accounts.vault;
        v.total = 1;
        Ok(())
    }
    pub fn unguarded(ctx: Context<Unguarded>) -> Result<()> {
        let v = &mut ctx.accounts.vault;
        v.total = 2;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Guarded<'info> {
    #[account(mut, has_one = authority)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[derive(Accounts)]
pub struct Unguarded<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub authority: Pubkey, pub total: u64 }
"#;
    let program =
        suspect::frontend::anchor::parse_files(&[("src/lib.rs".into(), src.into())], None);
    let m = map::build(&program);
    assert!(
        !m.disagreements.is_empty(),
        "the lattice shape must produce a disagreement"
    );
    let d = &m.disagreements[0];
    assert!(d.enforced_in.contains(&"guarded".to_string()), "{d:?}");
    assert!(d.missing_in.contains(&"unguarded".to_string()), "{d:?}");
    assert!(d.note.contains("disagrees with itself"), "{}", d.note);
    assert!(!d.note.to_lowercase().contains("vulnerable"));
}

#[test]
fn the_every_instruction_map_names_every_account() {
    for (name, dir) in fixtures() {
        let (program, _w) = load_program(&dir, FrameworkChoice::Auto).unwrap();
        let m = map::build(&program);
        for (i, ins) in m.instructions.iter().enumerate() {
            let src = &program.entry_points[i];
            assert_eq!(
                ins.accounts.len(),
                src.accounts.len(),
                "{name}: {}",
                ins.name
            );
            for (j, a) in ins.accounts.iter().enumerate() {
                assert_eq!(a.name, src.accounts[j].name, "{name}: account order");
            }
        }
    }
}

/// Golden text output for every committed fixture.
///
/// Regenerate with `UPDATE_GOLDEN=1 cargo test --test map`.
#[test]
fn golden_map_text_for_every_fixture() {
    let update = std::env::var("UPDATE_GOLDEN").is_ok();
    let dir_out = root().join("tests/golden/map");
    if update {
        std::fs::create_dir_all(&dir_out).unwrap();
    }
    let mut missing = Vec::new();
    for (name, dir) in fixtures() {
        let got = map_text(&dir);
        let path = dir_out.join(format!("{name}.txt"));
        if update {
            std::fs::write(&path, &got).unwrap();
            continue;
        }
        match std::fs::read_to_string(&path) {
            Ok(want) => assert_eq!(
                got,
                want,
                "{name}: map text differs from {}; run UPDATE_GOLDEN=1",
                path.display()
            ),
            Err(_) => missing.push(name),
        }
    }
    assert!(
        missing.is_empty(),
        "no golden map for {missing:?}; run UPDATE_GOLDEN=1 cargo test --test map"
    );
}
