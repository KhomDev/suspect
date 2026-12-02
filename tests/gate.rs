//! E1: the committed generator gate and the default-scan policy.

use std::path::PathBuf;

use serde_json::Value;
use suspect::scan::{FrameworkChoice, scan, scan_with};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join(name)
}

fn repo_file(path: &str) -> String {
    std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path))
        .unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// Minimal JSON-Schema subset validator: `type`, `required`, `properties`,
/// `items`, `enum`, `const`, `minimum`, `maximum`. Enough for the committed
/// gate schema, and deliberately dependency-free.
fn validate(value: &Value, schema: &Value, path: &str, errors: &mut Vec<String>) {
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
        for (k, sub) in props {
            if let Some(v) = obj.get(k) {
                validate(v, sub, &format!("{path}.{k}"), errors);
            }
        }
    }
    if let (Some(items), Value::Array(arr)) = (schema.get("items"), value) {
        for (i, v) in arr.iter().enumerate() {
            validate(v, items, &format!("{path}[{i}]"), errors);
        }
    }
    if let Some(Value::Number(min)) = schema.get("minimum")
        && let Some(n) = value.as_f64()
        && n < min.as_f64().unwrap_or(f64::MIN)
    {
        errors.push(format!("{path}: {n} < minimum {min}"));
    }
    if let Some(Value::Number(max)) = schema.get("maximum")
        && let Some(n) = value.as_f64()
        && n > max.as_f64().unwrap_or(f64::MAX)
    {
        errors.push(format!("{path}: {n} > maximum {max}"));
    }
}

#[test]
fn gate_file_parses_against_its_committed_schema() {
    let schema: Value = serde_json::from_str(&repo_file("schemas/generator_gate.schema.json"))
        .expect("schema parses");
    let data: Value =
        serde_json::from_str(&repo_file("data/generator_gate.json")).expect("gate data parses");
    let mut errors = Vec::new();
    validate(&data, &schema, "$", &mut errors);
    assert!(errors.is_empty(), "schema errors: {errors:#?}");
    assert_eq!(data["schema"], "suspect.generator_gate/v1");
}

#[test]
fn default_scan_emits_nothing_from_a_gated_off_generator() {
    let (run, _p, _w) = scan(&fixture("vault-anchor"), FrameworkChoice::Auto, 25).unwrap();
    for h in run.hypotheses.iter().chain(run.parked.iter()) {
        assert!(
            suspect::gate::is_enabled(&h.generator),
            "{} emitted a hypothesis from gated-off generator {}",
            h.id,
            h.generator
        );
    }
    // Every implemented generator is gated off in the committed file today.
    assert!(
        suspect::generators::implemented_ids()
            .iter()
            .all(|id| !suspect::gate::is_enabled(id))
    );
    assert!(run.hypotheses.is_empty());
    assert!(run.parked.is_empty());
    assert!(
        run.blind_spots
            .iter()
            .any(|s| s.contains("gated off by default"))
    );
}

#[test]
fn experimental_scan_marks_each_gated_hypothesis_with_its_numbers() {
    let (run, _p, _w) =
        scan_with(&fixture("vault-anchor"), FrameworkChoice::Auto, 25, true).unwrap();
    assert!(
        !run.hypotheses.is_empty(),
        "the fixture must emit something"
    );
    for h in run.hypotheses.iter().chain(run.parked.iter()) {
        if suspect::gate::is_enabled(&h.generator) {
            continue;
        }
        assert!(h.experimental, "{} is not marked experimental", h.id);
        let gate = h.gate.as_ref().expect("gate numbers");
        let entry = suspect::gate::file()
            .generators
            .iter()
            .find(|g| g.id == h.generator)
            .expect("a gated generator has a committed entry");
        assert_eq!(gate.gate_set, entry.gate_set);
        assert_eq!(gate.n, entry.n);
        assert!(matches!(
            gate.decision.as_str(),
            "fail" | "insufficient" | "pass" | "none"
        ));
    }
    assert!(run.blind_spots.iter().any(|s| s.contains("experimental")));
}

#[test]
fn enabled_ids_matches_the_enabled_entries() {
    let f = suspect::gate::file();
    let want: Vec<String> = f
        .generators
        .iter()
        .filter(|g| g.enabled)
        .map(|g| g.id.clone())
        .collect();
    assert_eq!(suspect::gate::enabled_ids(), want);
}

#[test]
fn annotate_marks_only_gated_generators() {
    let (run, _p, _w) =
        scan_with(&fixture("vault-anchor"), FrameworkChoice::Auto, 25, true).unwrap();
    let original = run.hypotheses[0].clone();
    assert!(original.experimental && original.gate.is_some());
    // Stripping and re-annotating restores the same numbers.
    let mut h = original.clone();
    h.experimental = false;
    h.gate = None;
    suspect::gate::annotate(&mut h);
    assert!(h.experimental);
    assert_eq!(h.gate, original.gate);
    // An unknown generator is left untouched (gated off by default, but the
    // committed file has no numbers to attach).
    let mut unknown = original.clone();
    unknown.generator = "SX99".into();
    unknown.experimental = false;
    unknown.gate = None;
    suspect::gate::annotate(&mut unknown);
    assert!(!unknown.experimental);
    assert!(unknown.gate.is_none());
}

#[test]
fn gate_numbers_match_the_committed_file() {
    let f = suspect::gate::file();
    for g in &f.generators {
        assert_eq!(suspect::gate::is_enabled(&g.id), g.enabled);
        let n = suspect::gate::numbers(&g.id).expect("numbers");
        assert_eq!(n.n, g.n);
        assert_eq!(n.decision, g.decision);
    }
    assert!(suspect::gate::numbers("SX99").is_none());
}
