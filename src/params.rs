//! Named, documented generator parameters (R3 B2.2).
//!
//! Every filter a generator applies that can plausibly trade recall against
//! precision is named here, with a default that is the R3 starting point. The
//! `experimental` and `default` operating points in `data/operating_points.json`
//! are simply two named settings of these parameters (Amendment 3 A3.5), and
//! `eval/tools/sweep_operating_points.py` sweeps them.
//!
//! The values are set once, from the CLI (`--param name=value`, repeatable) or
//! from a JSON file (`--params file.json`), before any generator runs. Nothing
//! reads the environment and nothing reads the clock, so a scan stays offline
//! and deterministic for a given parameter set.
//!
//! A unit on the value is never a bare integer where a rate is meant: a rate is
//! in `0.0..=1.0`, a count is an integer, and a toggle is `0.0` or `1.0`.

use std::collections::BTreeMap;
use std::sync::OnceLock;

/// `(name, default, kind, documentation)`. `kind` is one of `rate`, `count`,
/// `toggle`.
pub const DEFAULTS: &[(&str, f64, &str, &str)] = &[
    (
        "SX01.sibling_share_min",
        0.0,
        "rate",
        "Emit a cross-instruction omission only when at least this share of the same-role sibling instructions enforce the relation. 0.0 keeps every sibling; 0.5 keeps the majority.",
    ),
    (
        "SX01.require_target_present",
        1.0,
        "toggle",
        "Require the relation target to be one of the instruction's own accounts. On by default (review R1); off re-admits 'the target is not even passed' shapes.",
    ),
    (
        "SX01.require_sink",
        0.0,
        "toggle",
        "Require a value sink to be reachable from the writing instruction. Off by default; on trades recall for precision on non-value paths.",
    ),
    (
        "SX01.max_per_group",
        0.0,
        "count",
        "Cap the hypotheses emitted per (state type, role group). 0 means no cap.",
    ),
    (
        "SX02.untyped_value_path",
        1.0,
        "toggle",
        "Emit `account-owner-unchecked` for a writable UncheckedAccount/AccountInfo whose only constraint is `mut` on an entry point that reaches a value sink (the withdraw-destination shape).",
    ),
    (
        "SX02.caller_bump",
        1.0,
        "toggle",
        "Emit `pda-noncanonical-bump` for a bump taken from an instruction parameter.",
    ),
    (
        "SX02.authority_field_binding",
        1.0,
        "toggle",
        "Emit `account-relation-unchecked` when a touched authority field is not bound to the present signer.",
    ),
    (
        "SX02.exclude_seed_bound",
        1.0,
        "toggle",
        "Treat a seed that includes the relation target as a binding (suppresses the hypothesis).",
    ),
    (
        "SX02.exclude_address_bound",
        1.0,
        "toggle",
        "Treat `address =` as a binding (suppresses the hypothesis).",
    ),
    (
        "SX06.min_support",
        3.0,
        "count",
        "Minimum number of entry points that write the antecedent field before a co-update rule is used (Engler et al. say >= 3).",
    ),
    (
        "SX06.min_confidence",
        0.75,
        "rate",
        "Minimum share of antecedent writers that also write the consequent field before the deviant writer is reported.",
    ),
    (
        "SX21.authority_write",
        1.0,
        "toggle",
        "Emit `signer-missing` when an instruction rewrites a privileged (authority-named) identity field with no signer bound to the stored value.",
    ),
    (
        "SX21.identity_only",
        1.0,
        "toggle",
        "Restrict SX21 rule 1 to fields typed as a key (`Pubkey`). Off widens it to every authority-named field, including numeric config (`fee_bps`, `paused`).",
    ),
    (
        "SX21.mint_lifecycle",
        1.0,
        "toggle",
        "Emit `signer-missing` for a creation path that leaves a mint/freeze authority set where a sibling instruction revokes one.",
    ),
    (
        "SX07.div_before_mul",
        1.0,
        "toggle",
        "Emit `rounding-precision` for a division whose truncated quotient is multiplied afterwards (`(a / b) * c`, or `x.checked_div(d)?.checked_mul(m)?`). Off leaves only the narrowing-cast shape.",
    ),
    (
        "SX07.narrowing_cast",
        1.0,
        "toggle",
        "Emit `rounding-precision` for a division result narrowed with an unchecked `as uN` cast (`as u8`..`as u64`). Off leaves only the divide-before-multiply shape.",
    ),
    (
        "SX07.require_sink",
        1.0,
        "toggle",
        "Require the entry point that carries the rounding site to reach a value sink. Off admits the site as a parked hypothesis instead of skipping it.",
    ),
    (
        "SX07.max_per_entry",
        0.0,
        "count",
        "Cap the rounding sites reported per entry point, in source order. 0 means no cap.",
    ),
    (
        "SX22.write_without_mut",
        1.0,
        "toggle",
        "Emit `account-mutability` when the body writes a field of an account the instruction declares without `mut` (writes through `init`/`close`/`realloc` accounts are excluded: those imply `mut`).",
    ),
    (
        "SX22.cpi_readonly_for_mut",
        1.0,
        "toggle",
        "Emit `account-mutability` when a `mut` account is passed to a CPI through the immutable anchor-v2 handle (`cpi_handle()`) while the same account set uses the mutable handle elsewhere.",
    ),
    (
        "SX22.cpi_writable_for_readonly",
        1.0,
        "toggle",
        "Emit `account-mutability` (the mirror) when an account declared without `mut` is passed to a CPI through the mutable handle (`cpi_handle_mut()`).",
    ),
    (
        "SX22.min_sibling_mut_handles",
        1.0,
        "count",
        "Minimum number of other accounts of the same instruction that must use the mutable CPI handle before a read-only handle on a `mut` account counts as the deviant shape. 0 reports every read-only handle on a `mut` account.",
    ),
    (
        "SX22.require_sink",
        1.0,
        "toggle",
        "Require the entry point to reach a value sink before a mutability shape is reported. Off admits it as a parked hypothesis.",
    ),
    (
        "SX08.init_if_needed",
        1.0,
        "toggle",
        "Emit `account-revival` for an `init_if_needed` account (a second call re-initialises live state).",
    ),
    (
        "SX08.prefunded_init",
        0.0,
        "toggle",
        "Emit `initialisation` for `init` on a PDA whose lamports are not constrained (the account can be pre-funded by anyone). Off by default since R6: Anchor `init` funds, allocates and assigns an already-funded account instead of failing, and the Route L run under Amendment 10 refuted this shape on its own fixture (eval/results/confirm-a10-fixtures-r6.json).",
    ),
    (
        "SX08.close_reinit",
        1.0,
        "toggle",
        "Emit `account-revival` when an instruction closes an account without a body write and some instruction can `init` the same state type.",
    ),
    (
        "SX08.realloc",
        1.0,
        "toggle",
        "Emit `account-revival` for a `realloc` with no write in the same instruction.",
    ),
];

static ACTIVE: OnceLock<BTreeMap<String, f64>> = OnceLock::new();

fn defaults_map() -> BTreeMap<String, f64> {
    DEFAULTS
        .iter()
        .map(|(n, d, _, _)| (n.to_string(), *d))
        .collect()
}

/// Install the active parameter set. Called once, from the CLI, before any
/// generator runs. An unknown name is an error, so a typo cannot silently do
/// nothing.
pub fn install(overrides: impl IntoIterator<Item = (String, f64)>) -> Result<(), String> {
    let mut map = defaults_map();
    for (name, value) in overrides {
        if !map.contains_key(&name) {
            return Err(format!(
                "unknown parameter {name:?}; known: {}",
                DEFAULTS
                    .iter()
                    .map(|(n, _, _, _)| *n)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if !value.is_finite() || value < 0.0 {
            return Err(format!(
                "parameter {name:?} must be a finite non-negative number"
            ));
        }
        map.insert(name, value);
    }
    ACTIVE
        .set(map)
        .map_err(|_| "parameters were already installed".to_string())
}

/// Parse `name=value` pairs.
pub fn parse_assignments(items: &[String]) -> Result<Vec<(String, f64)>, String> {
    let mut out = Vec::new();
    for item in items {
        let Some((name, value)) = item.split_once('=') else {
            return Err(format!("--param expects name=value, got {item:?}"));
        };
        let v: f64 = value
            .trim()
            .parse()
            .map_err(|_| format!("--param {name}: {value:?} is not a number"))?;
        out.push((name.trim().to_string(), v));
    }
    Ok(out)
}

/// Parse a JSON object of `name: number` pairs (a `--params` file).
pub fn parse_json(text: &str) -> Result<Vec<(String, f64)>, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("--params is not JSON: {e}"))?;
    let Some(obj) = value.as_object() else {
        return Err("--params must be a JSON object of name: number".into());
    };
    let mut out = Vec::new();
    for (k, v) in obj {
        let Some(n) = v.as_f64() else {
            return Err(format!("--params {k} is not a number"));
        };
        out.push((k.clone(), n));
    }
    Ok(out)
}

pub fn get(name: &str) -> f64 {
    if let Some(map) = ACTIVE.get()
        && let Some(v) = map.get(name)
    {
        return *v;
    }
    DEFAULTS
        .iter()
        .find(|(n, _, _, _)| *n == name)
        .map(|(_, d, _, _)| *d)
        .unwrap_or(0.0)
}

pub fn flag(name: &str) -> bool {
    get(name) >= 0.5
}

pub fn count(name: &str) -> usize {
    get(name).round().max(0.0) as usize
}

/// The active set as JSON, for a run manifest or a sweep record.
pub fn active_json() -> serde_json::Value {
    let map = ACTIVE.get().cloned().unwrap_or_else(defaults_map);
    serde_json::Value::Object(
        map.into_iter()
            .map(|(k, v)| (k, serde_json::Value::from(v)))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_cover_each_parameter_kind() {
        for (name, default, kind, doc) in DEFAULTS {
            assert!(!doc.is_empty(), "{name} needs documentation");
            assert!(*default >= 0.0);
            match *kind {
                "rate" => assert!(*default <= 1.0, "{name} is a rate"),
                "toggle" => assert!(*default == 0.0 || *default == 1.0, "{name} is a toggle"),
                "count" => assert_eq!(default.fract(), 0.0, "{name} is a count"),
                other => panic!("unknown kind {other}"),
            }
        }
    }

    #[test]
    fn unknown_parameter_is_an_error() {
        let err = install(vec![("SX01.nope".to_string(), 1.0)]).unwrap_err();
        assert!(err.contains("unknown parameter"), "{err}");
    }

    #[test]
    fn assignments_parse() {
        let pairs = parse_assignments(&[
            "SX06.min_support=5".into(),
            "SX01.sibling_share_min=0.25".into(),
        ])
        .unwrap();
        assert_eq!(pairs[0], ("SX06.min_support".to_string(), 5.0));
        assert!(parse_assignments(&["SX06.min_support".into()]).is_err());
        assert!(parse_assignments(&["SX06.min_support=x".into()]).is_err());
    }

    #[test]
    fn json_params_parse() {
        let pairs = parse_json(r#"{"SX06.min_confidence": 0.5}"#).unwrap();
        assert_eq!(pairs[0], ("SX06.min_confidence".to_string(), 0.5));
        assert!(parse_json("[]").is_err());
    }

    #[test]
    fn uninstalled_reads_the_default() {
        // The binary installs once; a unit test process sees the defaults.
        assert_eq!(get("SX06.min_support"), 3.0);
        assert!(flag("SX01.require_target_present"));
    }

    #[test]
    fn defaults_map_carries_every_documented_default() {
        let map = defaults_map();
        assert_eq!(map.len(), DEFAULTS.len());
        for (name, default, _, _) in DEFAULTS {
            assert_eq!(map.get(*name), Some(default), "{name}");
        }
    }

    #[test]
    fn count_rounds_the_documented_default() {
        assert_eq!(count("SX06.min_support"), 3);
        assert_eq!(count("SX01.require_target_present"), 1);
        assert_eq!(count("no.such.parameter"), 0);
    }

    #[test]
    fn active_json_is_the_parameter_object() {
        let v = active_json();
        let obj = v.as_object().expect("an object of name: number");
        assert_eq!(obj.len(), DEFAULTS.len());
        assert!(obj.contains_key("SX06.min_confidence"), "{obj:?}");
    }

    #[test]
    fn a_non_finite_or_negative_value_is_rejected() {
        let err = install(vec![("SX06.min_support".to_string(), f64::NAN)]).unwrap_err();
        assert!(err.contains("finite non-negative"), "{err}");
        let err = install(vec![("SX06.min_support".to_string(), -1.0)]).unwrap_err();
        assert!(err.contains("finite non-negative"), "{err}");
    }

    #[test]
    fn zero_is_a_finite_non_negative_value() {
        // 0.0 is the documented default of this parameter, so installing it
        // cannot change what any other test observes; the point is that the
        // boundary value is accepted rather than rejected.
        assert_eq!(
            install(vec![("SX01.max_per_group".to_string(), 0.0)]),
            Ok(())
        );
        assert_eq!(get("SX01.max_per_group"), 0.0);
    }
}
