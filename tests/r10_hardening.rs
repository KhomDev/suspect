#![cfg(feature = "experimental")]

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use suspect::frontend::{cosmwasm, move_lang};
use suspect::ir::{AccountKind, ArithKind, Framework, ParamKind, SinkKind};
use suspect::map;
use suspect::scan::{FrameworkChoice, load_program};
use tempfile::tempdir;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn suspect_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_suspect"))
}

fn suspect_mcp_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_suspect-mcp"))
}

fn send_mcp(lines: &[&str]) -> Vec<Value> {
    let mut child = Command::new(suspect_mcp_bin())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn suspect-mcp");
    {
        let mut stdin = child.stdin.take().expect("mcp stdin");
        for line in lines {
            writeln!(stdin, "{line}").expect("write mcp line");
        }
    }
    let out = child.wait_with_output().expect("wait suspect-mcp");
    assert!(
        out.status.success(),
        "suspect-mcp failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .expect("utf8 stdout")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("valid JSON-RPC response"))
        .collect()
}

fn validate_schema(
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
        return validate_schema(value, target, root_schema, path, errors);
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
        }
    }
    if let Some(c) = schema.get("const")
        && value != c
    {
        errors.push(format!("{path}: expected const {c:?}, got {value}"));
    }
    if let Some(Value::Array(allowed)) = schema.get("enum")
        && !allowed.contains(value)
    {
        errors.push(format!("{path}: {value} not in enum {allowed:?}"));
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
                Some(sub) => validate_schema(v, sub, root_schema, &format!("{path}.{k}"), errors),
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
            validate_schema(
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
fn all_twenty_four_r10_fuzz_seeds_parse_and_map_without_panicking() {
    let move_dir = repo().join("fuzz/corpus/move_parse");
    let cw_dir = repo().join("fuzz/corpus/cosmwasm_parse");
    if !move_dir.is_dir() || !cw_dir.is_dir() {
        return;
    }

    let mut move_count = 0usize;
    for entry in fs::read_dir(&move_dir).expect("move corpus dir") {
        let path = entry.expect("entry").path();
        if !path.is_file() {
            continue;
        }
        let bytes = fs::read(&path).expect("read move seed bytes");
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if let Ok(src) = std::str::from_utf8(&bytes) {
            for variant in ["sui", "aptos"] {
                let p1 = move_lang::parse_files(
                    &[(format!("sources/{name}"), src.to_string())],
                    Some(variant.to_string()),
                );
                let p2 = move_lang::parse_files(
                    &[(format!("sources/{name}"), src.to_string())],
                    Some(variant.to_string()),
                );
                let m1 = map::build(&p1);
                let m2 = map::build(&p2);
                assert_eq!(
                    map::text(&m1),
                    map::text(&m2),
                    "move seed {name} ({variant}) text not deterministic"
                );
                assert_eq!(
                    map::json(&m1).expect("json"),
                    map::json(&m2).expect("json"),
                    "move seed {name} ({variant}) JSON not deterministic"
                );
            }
        }
        move_count += 1;
    }

    let mut cw_count = 0usize;
    for entry in fs::read_dir(&cw_dir).expect("cosmwasm corpus dir") {
        let path = entry.expect("entry").path();
        if !path.is_file() {
            continue;
        }
        let bytes = fs::read(&path).expect("read cosmwasm seed bytes");
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if let Ok(src) = std::str::from_utf8(&bytes) {
            let p1 = cosmwasm::parse_files(
                &[(format!("src/{name}"), src.to_string())],
                Some("cosmwasm".to_string()),
            );
            let p2 = cosmwasm::parse_files(
                &[(format!("src/{name}"), src.to_string())],
                Some("cosmwasm".to_string()),
            );
            let m1 = map::build(&p1);
            let m2 = map::build(&p2);
            assert_eq!(
                map::text(&m1),
                map::text(&m2),
                "cosmwasm seed {name} text not deterministic"
            );
            assert_eq!(
                map::json(&m1).expect("json"),
                map::json(&m2).expect("json"),
                "cosmwasm seed {name} JSON not deterministic"
            );
        }
        cw_count += 1;
    }

    assert!(
        move_count >= 12,
        "expected >=12 move fuzz seeds, got {move_count}"
    );
    assert!(
        cw_count >= 12,
        "expected >=12 cosmwasm fuzz seeds, got {cw_count}"
    );
}

#[test]
fn move_sui_vault_example_polarity_cli_schema_sarif_and_mcp() {
    let vuln = repo().join("examples/move-sui-vault");
    let fixed = repo().join("examples/move-sui-vault-fixed");
    let schema: Value = serde_json::from_str(
        &fs::read_to_string(repo().join("schemas/suspect.map.v2.schema.json")).unwrap(),
    )
    .expect("schema json");

    let (p_vuln, _) = load_program(&vuln, FrameworkChoice::Auto).expect("load sui vuln");
    let (p_fixed, _) = load_program(&fixed, FrameworkChoice::Auto).expect("load sui fixed");
    assert_eq!(p_vuln.framework, Framework::Move);
    assert_eq!(p_vuln.framework_variant.as_deref(), Some("sui-move"));
    assert_eq!(p_fixed.framework, Framework::Move);
    assert_eq!(p_fixed.framework_variant.as_deref(), Some("sui-move"));

    let m_vuln = map::build(&p_vuln);
    let m_fixed = map::build(&p_fixed);

    assert!(
        m_vuln
            .disagreements
            .iter()
            .chain(&m_vuln.minority_relations)
            .any(|d| {
                d.enforced_in.iter().any(|s| s.instruction == "set_fee_bps")
                    && d.missing_in
                        .iter()
                        .any(|s| s.instruction == "set_fee_recipient")
                    && d.missing_in.iter().any(|s| s.instruction == "withdraw")
            }),
        "sui vulnerable vault must flag set_fee_recipient and withdraw missing relative to set_fee_bps: {:?}",
        m_vuln.disagreements
    );

    assert!(
        m_fixed
            .disagreements
            .iter()
            .chain(&m_fixed.minority_relations)
            .any(|d| {
                d.enforced_in.iter().any(|s| s.instruction == "set_fee_bps")
                    && d.enforced_in
                        .iter()
                        .any(|s| s.instruction == "set_fee_recipient")
                    && d.enforced_in.iter().any(|s| s.instruction == "withdraw")
                    && !d
                        .missing_in
                        .iter()
                        .any(|s| s.instruction == "set_fee_recipient")
                    && !d.missing_in.iter().any(|s| s.instruction == "withdraw")
            }),
        "sui fixed vault must move set_fee_recipient and withdraw into enforced_in: {:?}",
        m_fixed.disagreements
    );

    for (label, dir) in [("move-sui-vault", &vuln), ("move-sui-vault-fixed", &fixed)] {
        for flag in ["move", "sui"] {
            let out = Command::new(suspect_bin())
                .args(["map", "--frontend", flag, "--json"])
                .arg(dir)
                .output()
                .expect("run suspect map --frontend");
            assert!(
                out.status.success(),
                "{label} --frontend {flag} failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let doc: Value = serde_json::from_slice(&out.stdout).expect("valid map json");
            let mut errors = Vec::new();
            validate_schema(&doc, &schema, &schema, label, &mut errors);
            assert!(errors.is_empty(), "{label} schema errors: {errors:#?}");
            assert_eq!(doc["framework"], "move");
        }

        let sarif_out = Command::new(suspect_bin())
            .args(["map", "--sarif"])
            .arg(dir)
            .output()
            .expect("run suspect map --sarif");
        assert!(sarif_out.status.success());
        let sarif: Value = serde_json::from_slice(&sarif_out.stdout).expect("valid sarif");
        assert_eq!(sarif["version"], "2.1.0");
        assert_eq!(
            sarif["runs"][0]["invocations"][0]["properties"]["framework"],
            "move"
        );
        for res in sarif["runs"][0]["results"].as_array().unwrap() {
            assert_eq!(res["level"], "note");
            for loc in res["locations"].as_array().unwrap() {
                let uri = loc["physicalLocation"]["artifactLocation"]["uri"]
                    .as_str()
                    .unwrap();
                assert!(!uri.contains('\\'), "SARIF URI has backslash: {uri}");
                assert_eq!(uri, "sources/vault.move");
            }
        }
    }

    let reqs = [json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "suspect_map",
            "arguments": {
                "target": vuln.display().to_string(),
                "framework": "sui",
                "format": "json"
            }
        }
    })
    .to_string()];
    let refs: Vec<&str> = reqs.iter().map(String::as_str).collect();
    let resps = send_mcp(&refs);
    assert_eq!(resps.len(), 1);
    let txt = resps[0]["result"]["content"][0]["text"].as_str().unwrap();
    let mcp_doc: Value = serde_json::from_str(txt).expect("valid mcp map json");
    assert_eq!(mcp_doc["schema"], "suspect.map/v2");
    assert_eq!(mcp_doc["framework"], "move");
}

#[test]
fn move_aptos_vault_example_polarity_cli_schema_sarif_and_mcp() {
    let vuln = repo().join("examples/move-aptos-vault");
    let fixed = repo().join("examples/move-aptos-vault-fixed");
    let schema: Value = serde_json::from_str(
        &fs::read_to_string(repo().join("schemas/suspect.map.v2.schema.json")).unwrap(),
    )
    .expect("schema json");

    let (p_vuln, _) = load_program(&vuln, FrameworkChoice::Auto).expect("load aptos vuln");
    let (p_fixed, _) = load_program(&fixed, FrameworkChoice::Auto).expect("load aptos fixed");
    assert_eq!(p_vuln.framework, Framework::Move);
    assert_eq!(p_vuln.framework_variant.as_deref(), Some("aptos-move"));
    assert_eq!(p_fixed.framework, Framework::Move);
    assert_eq!(p_fixed.framework_variant.as_deref(), Some("aptos-move"));

    let m_vuln = map::build(&p_vuln);
    let m_fixed = map::build(&p_fixed);

    assert!(
        m_vuln
            .disagreements
            .iter()
            .chain(&m_vuln.minority_relations)
            .any(|d| {
                d.enforced_in.iter().any(|s| s.instruction == "set_fee_bps")
                    && d.missing_in
                        .iter()
                        .any(|s| s.instruction == "set_fee_recipient")
                    && d.missing_in.iter().any(|s| s.instruction == "withdraw")
            }),
        "aptos vulnerable vault must flag set_fee_recipient and withdraw missing: {:?}",
        m_vuln.disagreements
    );

    assert!(
        m_fixed
            .disagreements
            .iter()
            .chain(&m_fixed.minority_relations)
            .any(|d| {
                d.enforced_in.iter().any(|s| s.instruction == "set_fee_bps")
                    && d.enforced_in
                        .iter()
                        .any(|s| s.instruction == "set_fee_recipient")
                    && d.enforced_in.iter().any(|s| s.instruction == "withdraw")
                    && !d
                        .missing_in
                        .iter()
                        .any(|s| s.instruction == "set_fee_recipient")
                    && !d.missing_in.iter().any(|s| s.instruction == "withdraw")
            }),
        "aptos fixed vault must enforce authority in set_fee_recipient and withdraw: {:?}",
        m_fixed.disagreements
    );

    for (label, dir) in [
        ("move-aptos-vault", &vuln),
        ("move-aptos-vault-fixed", &fixed),
    ] {
        let out = Command::new(suspect_bin())
            .args(["map", "--frontend", "aptos", "--json"])
            .arg(dir)
            .output()
            .expect("run suspect map --frontend aptos");
        assert!(out.status.success());
        let doc: Value = serde_json::from_slice(&out.stdout).expect("valid aptos json");
        let mut errors = Vec::new();
        validate_schema(&doc, &schema, &schema, label, &mut errors);
        assert!(errors.is_empty(), "{label} schema errors: {errors:#?}");
        assert_eq!(doc["framework"], "move");
    }

    let reqs = [json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "suspect_map",
            "arguments": {
                "target": fixed.display().to_string(),
                "framework": "aptos",
                "format": "json"
            }
        }
    })
    .to_string()];
    let refs: Vec<&str> = reqs.iter().map(String::as_str).collect();
    let resps = send_mcp(&refs);
    assert_eq!(resps.len(), 1);
    let txt = resps[0]["result"]["content"][0]["text"].as_str().unwrap();
    let mcp_doc: Value = serde_json::from_str(txt).expect("valid mcp aptos map json");
    assert_eq!(mcp_doc["schema"], "suspect.map/v2");
    assert_eq!(mcp_doc["framework"], "move");
}

#[test]
fn cosmwasm_vault_example_polarity_cli_schema_sarif_and_mcp() {
    let vuln = repo().join("examples/cosmwasm-vault");
    let fixed = repo().join("examples/cosmwasm-vault-fixed");
    if !vuln.is_dir() || !fixed.is_dir() {
        return;
    }
    let schema: Value = serde_json::from_str(
        &fs::read_to_string(repo().join("schemas/suspect.map.v2.schema.json")).unwrap(),
    )
    .expect("schema json");

    let (p_vuln, _) = load_program(&vuln, FrameworkChoice::Auto).expect("load cw vuln");
    let (p_fixed, _) = load_program(&fixed, FrameworkChoice::Auto).expect("load cw fixed");
    assert_eq!(p_vuln.framework, Framework::Cosmwasm);
    assert_eq!(p_fixed.framework, Framework::Cosmwasm);

    let names: BTreeSet<&str> = p_vuln
        .entry_points
        .iter()
        .map(|e| e.name.as_str())
        .collect();
    assert!(names.contains("instantiate"));
    assert!(names.contains("execute::deposit"));
    assert!(names.contains("execute::set_fee_recipient"));
    assert!(names.contains("execute::withdraw"));
    assert!(names.contains("execute::set_fee_bps"));
    assert!(names.contains("migrate"));
    assert!(
        !names.contains("query"),
        "query entry_point must be skipped"
    );

    let m_vuln = map::build(&p_vuln);
    let m_fixed = map::build(&p_fixed);

    assert!(
        m_vuln
            .disagreements
            .iter()
            .chain(&m_vuln.minority_relations)
            .any(|d| {
                d.enforced_in
                    .iter()
                    .any(|s| s.instruction == "execute::set_fee_bps")
                    && d.missing_in
                        .iter()
                        .any(|s| s.instruction == "execute::set_fee_recipient")
            }),
        "cosmwasm vulnerable vault must flag execute::set_fee_recipient missing: {:?}",
        m_vuln.disagreements
    );

    assert!(
        m_fixed
            .disagreements
            .iter()
            .chain(&m_fixed.minority_relations)
            .any(|d| {
                d.enforced_in
                    .iter()
                    .any(|s| s.instruction == "execute::set_fee_bps")
                    && d.enforced_in
                        .iter()
                        .any(|s| s.instruction == "execute::set_fee_recipient")
                    && d.enforced_in
                        .iter()
                        .any(|s| s.instruction == "execute::withdraw")
                    && !d
                        .missing_in
                        .iter()
                        .any(|s| s.instruction == "execute::set_fee_recipient")
                    && !d
                        .missing_in
                        .iter()
                        .any(|s| s.instruction == "execute::withdraw")
            }),
        "cosmwasm fixed vault must enforce authority in set_fee_recipient and withdraw: {:?}",
        m_fixed.disagreements
    );

    for (label, dir) in [("cosmwasm-vault", &vuln), ("cosmwasm-vault-fixed", &fixed)] {
        for flag in ["cosmwasm", "cw"] {
            let out = Command::new(suspect_bin())
                .args(["map", "--frontend", flag, "--json"])
                .arg(dir)
                .output()
                .expect("run suspect map --frontend cosmwasm");
            assert!(
                out.status.success(),
                "{label} --frontend {flag} failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let doc: Value = serde_json::from_slice(&out.stdout).expect("valid cw json");
            let mut errors = Vec::new();
            validate_schema(&doc, &schema, &schema, label, &mut errors);
            assert!(errors.is_empty(), "{label} schema errors: {errors:#?}");
            assert_eq!(doc["framework"], "cosmwasm");
        }
    }

    let reqs = [json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {
            "name": "suspect_map",
            "arguments": {
                "target": vuln.display().to_string(),
                "framework": "cosmwasm",
                "format": "json"
            }
        }
    })
    .to_string()];
    let refs: Vec<&str> = reqs.iter().map(String::as_str).collect();
    let resps = send_mcp(&refs);
    assert_eq!(resps.len(), 1);
    let txt = resps[0]["result"]["content"][0]["text"].as_str().unwrap();
    let mcp_doc: Value = serde_json::from_str(txt).expect("valid mcp cw map json");
    assert_eq!(mcp_doc["schema"], "suspect.map/v2");
    assert_eq!(mcp_doc["framework"], "cosmwasm");
}

#[test]
fn move_detect_dialect_kills_scoring_and_comment_mutants() {
    assert_eq!(
        move_lang::detect_dialect(
            &[(
                "Move.toml".into(),
                "[dependencies]\nSui = { git = \"https://github.com/MystenLabs/sui.git\" }\n"
                    .into()
            )],
            &[]
        )
        .as_deref(),
        Some("sui-move")
    );
    assert_eq!(
        move_lang::detect_dialect(
            &[(
                "Move.toml".into(),
                "[dependencies]\n# Sui = commented out\nAptosFramework = { local = \"../aptos-core\" }\n".into()
            )],
            &[]
        )
        .as_deref(),
        Some("aptos-move")
    );
    assert_eq!(
        move_lang::detect_dialect(
            &[],
            &[(
                "sources/a.move".into(),
                "module p::a { use sui::tx_context::TxContext; public entry fun f(ctx: &mut TxContext) {} }".into()
            )]
        )
        .as_deref(),
        Some("sui-move")
    );
    assert_eq!(
        move_lang::detect_dialect(
            &[],
            &[(
                "sources/a.move".into(),
                "module p::a { use aptos_framework::coin; public entry fun f(s: &signer) { let _ = borrow_global_mut<V>(@0x1); } }".into()
            )]
        )
        .as_deref(),
        Some("aptos-move")
    );
    assert_eq!(
        move_lang::detect_dialect(
            &[("Move.toml".into(), "[package]\nname = \"neutral\"\n".into())],
            &[(
                "sources/a.move".into(),
                "module p::a { public fun noop() {} }".into()
            )]
        ),
        Some("move".to_string())
    );
}

#[test]
fn move_parser_kills_comments_attributes_types_helpers_guards_and_sinks_mutants() {
    let src = r#"
module demo::hardening {
    // line comment with public entry fun fake() {}
    /* block comment
       public entry fun also_fake() {}
    */
    struct Vault has key {
        id: UID,
        admin: address,
        fee_bps: u64,
        total: u64,
    }

    struct AdminCap has key, store {
        id: UID,
    }

    struct Badge has drop {}

    #[test]
    fun skipped_unit_test() {}

    #[test_only]
    public fun skipped_test_only(v: &mut Vault) {
        v.fee_bps = 1;
    }

    #[view]
    public fun skipped_view(v: &Vault): u64 {
        v.fee_bps
    }

    fun check_admin(vault: &Vault, ctx: &TxContext) {
        let caller = tx_context::sender(ctx);
        assert!(caller == vault.admin, 1);
    }

    fun check_abort(vault: &Vault, account: &signer) {
        let addr = signer::address_of(account);
        if (addr != vault.admin) abort 2;
    }

    public entry fun update_via_helper(
        vault: &mut Vault,
        clock: &Clock,
        payment: Coin<SUI>,
        amount: u64,
        recipient: address,
        vault_id: ID,
        ctx: &mut TxContext,
    ) {
        check_admin(vault, ctx);
        let _note = "string with // and /* not a comment */ and {";
        let share = amount / 100;
        vault.total = share;
        transfer::public_transfer(payment, recipient);
    }

    public fun cap_gated_action(
        _cap: &AdminCap,
        badge: &Badge,
        vault: &mut Vault,
        ctx: &mut TxContext,
    ) {
        let _ = badge;
        vault.fee_bps = 50;
        let _s = tx_context::sender(ctx);
    }

    public(package) fun pkg_internal_only(v: &mut Vault) {
        v.fee_bps = 9;
    }

    public entry fun aptos_style_update(
        account: &signer,
        vault_addr: address,
        amount: u64,
    ) acquires Vault {
        let v = borrow_global_mut<Vault>(vault_addr);
        check_abort(v, account);
        v.total = amount;
        coin::transfer<AptosCoin>(account, vault_addr, amount);
    }

    public entry fun aptos_init(account: &signer) {
        move_to(account, Vault { id: 0, admin: signer::address_of(account), fee_bps: 0, total: 0 });
    }

    public entry fun aptos_destroy(account: &signer, vault_addr: address) acquires Vault {
        let v = move_from<Vault>(vault_addr);
        check_abort(&v, account);
    }
}
"#;

    let p = move_lang::parse_files(
        &[("sources\\hardening.move".to_string(), src.to_string())],
        Some("sui".to_string()),
    );
    assert_eq!(p.framework, Framework::Move);
    assert_eq!(p.files, vec!["sources/hardening.move".to_string()]);

    let ep_names: BTreeSet<&str> = p.entry_points.iter().map(|e| e.name.as_str()).collect();
    assert!(
        !ep_names.contains("fake"),
        "line-commented fun must be ignored"
    );
    assert!(
        !ep_names.contains("also_fake"),
        "block-commented fun must be ignored"
    );
    assert!(
        !ep_names.contains("skipped_unit_test"),
        "#[test] must be skipped"
    );
    assert!(
        !ep_names.contains("skipped_test_only"),
        "#[test_only] must be skipped"
    );
    assert!(
        !ep_names.contains("skipped_view"),
        "#[view] must be skipped"
    );
    assert!(
        !ep_names.contains("check_admin"),
        "private helper must not be entry point"
    );
    assert!(
        !ep_names.contains("check_abort"),
        "private helper must not be entry point"
    );
    assert!(
        !ep_names.contains("pkg_internal_only"),
        "public(package) fun must not be external entry point"
    );
    assert!(ep_names.contains("update_via_helper"));
    assert!(ep_names.contains("cap_gated_action"));
    assert!(ep_names.contains("aptos_style_update"));
    assert!(ep_names.contains("aptos_init"));
    assert!(ep_names.contains("aptos_destroy"));

    let ep = |name: &str| {
        p.entry_points
            .iter()
            .find(|e| e.name == name)
            .unwrap_or_else(|| panic!("missing entry point {name}"))
    };

    let upd = ep("update_via_helper");
    assert!(
        !upd.guards.is_empty(),
        "helper guard must propagate into update_via_helper"
    );
    assert!(!upd.writes.is_empty(), "vault.total write must be recorded");
    assert!(
        upd.sinks.iter().any(|s| s.kind == SinkKind::TokenTransfer),
        "transfer::public_transfer must record TokenTransfer sink"
    );
    assert!(
        upd.arith.iter().any(|a| a.kind == ArithKind::Div),
        "division must record ArithKind::Div"
    );
    assert!(
        upd.accounts
            .iter()
            .any(|a| a.name == "clock" && matches!(a.kind, AccountKind::Sysvar { .. })),
        "Clock param must classify as Sysvar"
    );
    assert!(
        upd.accounts
            .iter()
            .any(|a| a.name == "payment" && matches!(a.kind, AccountKind::TokenAccount { .. })),
        "Coin<SUI> param must classify as TokenAccount"
    );
    assert!(
        upd.params
            .iter()
            .any(|pr| pr.name == "amount" && pr.kind == ParamKind::Numeric),
        "u64 param must classify as Numeric"
    );
    assert!(
        upd.accounts
            .iter()
            .any(|a| a.name == "recipient" && matches!(a.kind, AccountKind::UncheckedAccount)),
        "address param must classify as UncheckedAccount"
    );
    assert!(
        upd.params
            .iter()
            .any(|pr| pr.name == "vault_id" && pr.kind == ParamKind::Identity),
        "ID param must classify as Identity"
    );

    let cap_ep = ep("cap_gated_action");
    assert!(
        cap_ep
            .accounts
            .iter()
            .any(|a| a.is_signer() && a.name == "_cap"),
        "&AdminCap must be modeled as signer capability"
    );
    assert!(
        cap_ep
            .accounts
            .iter()
            .any(|a| a.is_signer() && a.name == "badge"),
        "&Badge must be modeled as signer capability"
    );

    let aptos_upd = ep("aptos_style_update");
    assert!(
        !aptos_upd.guards.is_empty(),
        "if (addr != vault.admin) abort helper guard must propagate"
    );
    assert!(
        aptos_upd
            .accounts
            .iter()
            .any(|a| a.writable && a.state_type() == Some("Vault")),
        "borrow_global_mut<Vault> must synthesize writable Vault account"
    );
    assert!(
        aptos_upd
            .sinks
            .iter()
            .any(|s| s.kind == SinkKind::TokenTransfer),
        "coin::transfer must record TokenTransfer sink"
    );

    let aptos_init = ep("aptos_init");
    assert!(
        aptos_init
            .accounts
            .iter()
            .any(|a| a.writable && a.state_type() == Some("Vault")),
        "move_to must synthesize writable Vault account"
    );

    let aptos_destroy = ep("aptos_destroy");
    assert!(
        aptos_destroy
            .accounts
            .iter()
            .any(|a| a.writable && a.state_type() == Some("Vault")),
        "move_from<Vault> must synthesize writable Vault account"
    );

    let deep = format!(
        "module d::m {{ public fun f() {{ {} {} }} }}",
        "{".repeat(600),
        "}".repeat(600)
    );
    let p_deep = move_lang::parse_files(&[("sources/deep.move".into(), deep)], Some("sui".into()));
    assert!(
        p_deep.unknowns.iter().any(|u| u.reason.contains("nesting")),
        "deeply nested Move file must record nesting unknown"
    );
}

#[test]
fn cosmwasm_parser_kills_dispatch_storage_guards_helpers_sinks_and_error_mutants() {
    let src = r#"
use cosmwasm_std::{
    entry_point, BankMsg, Binary, Coin, CosmosMsg, Deps, DepsMut, Env, MessageInfo, Response,
    StdResult, SubMsg, Uint128, WasmMsg,
};
use cw_storage_plus::{Item, Map};

pub struct Config {
    pub admin: String,
    pub fee_bps: u64,
}

pub const CONFIG: Item<Config> = Item::new("config");
pub const BALANCES: Map<&str, Uint128> = Map::new("balances");

pub enum ExecuteMsg {
    UpdateFee { fee_bps: u64 },
    Withdraw { recipient: String, amount: Uint128 },
    Relay { contract_addr: String, msg: Binary },
    Pause {},
    Unprotected { recipient: String },
}

fn assert_admin(deps: &DepsMut, info: &MessageInfo) -> Result<Config, String> {
    let cfg = CONFIG.load(deps.storage).map_err(|e| e.to_string())?;
    let caller = info.sender.clone();
    if caller != cfg.admin {
        return Err("unauthorized".to_string());
    }
    Ok(cfg)
}

#[entry_point]
pub fn execute(
    deps: DepsMut,
    env: Env,
    info: MessageInfo,
    msg: ExecuteMsg,
) -> Result<Response, String> {
    match msg {
        ExecuteMsg::UpdateFee { fee_bps } => handle_update_fee(deps, info, fee_bps),
        ExecuteMsg::Withdraw { recipient, amount } => handle_withdraw(deps, info, recipient, amount),
        ExecuteMsg::Relay { contract_addr, msg } => handle_relay(deps, env, info, contract_addr, msg),
        ExecuteMsg::Pause {} => {
            let mut cfg = CONFIG.load(deps.storage).map_err(|e| e.to_string())?;
            ensure_eq!(info.sender, cfg.admin, "not admin");
            cfg.fee_bps = 0;
            CONFIG.save(deps.storage, &cfg).map_err(|e| e.to_string())?;
            Ok(Response::new())
        }
        ExecuteMsg::Unprotected { recipient } => {
            let mut cfg = CONFIG.load(deps.storage).map_err(|e| e.to_string())?;
            cfg.admin = recipient;
            CONFIG.save(deps.storage, &cfg).map_err(|e| e.to_string())?;
            Ok(Response::new())
        }
    }
}

fn handle_update_fee(deps: DepsMut, info: MessageInfo, fee_bps: u64) -> Result<Response, String> {
    let mut cfg = assert_admin(&deps, &info)?;
    cfg.fee_bps = fee_bps / 2;
    CONFIG.save(deps.storage, &cfg).map_err(|e| e.to_string())?;
    Ok(Response::new())
}

fn handle_withdraw(
    deps: DepsMut,
    info: MessageInfo,
    recipient: String,
    amount: Uint128,
) -> Result<Response, String> {
    let cfg = CONFIG.load(deps.storage).map_err(|e| e.to_string())?;
    ensure!(info.sender == cfg.admin, "unauthorized");
    BALANCES.remove(deps.storage, &recipient);
    let send = BankMsg::Send {
        to_address: recipient,
        amount: vec![Coin::new(amount.u128(), "uatom")],
    };
    Ok(Response::new().add_message(send))
}

fn handle_relay(
    deps: DepsMut,
    _env: Env,
    info: MessageInfo,
    contract_addr: String,
    msg: Binary,
) -> Result<Response, String> {
    cw_ownable::assert_owner(deps.storage, &info.sender).map_err(|e| e.to_string())?;
    let exec = WasmMsg::Execute {
        contract_addr,
        msg,
        funds: vec![],
    };
    Ok(Response::new().add_submessage(SubMsg::new(CosmosMsg::Wasm(exec))))
}

#[entry_point]
pub fn query(_deps: Deps, _env: Env, _msg: Binary) -> StdResult<Binary> {
    Ok(Binary::default())
}

#[entry_point]
pub fn sudo(deps: DepsMut, _env: Env, _msg: Binary) -> Result<Response, String> {
    let mut cfg = CONFIG.load(deps.storage).map_err(|e| e.to_string())?;
    cfg.fee_bps = 10;
    CONFIG.save(deps.storage, &cfg).map_err(|e| e.to_string())?;
    Ok(Response::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[entry_point]
    pub fn execute(_deps: DepsMut, _env: Env, _info: MessageInfo, _msg: ExecuteMsg) -> Result<Response, String> {
        Ok(Response::new())
    }
}
"#;

    let p = cosmwasm::parse_files(
        &[("src\\contract.rs".to_string(), src.to_string())],
        Some("cosmwasm".to_string()),
    );
    assert_eq!(p.framework, Framework::Cosmwasm);
    assert_eq!(p.files, vec!["src/contract.rs".to_string()]);

    let ep = |name: &str| {
        p.entry_points
            .iter()
            .find(|e| e.name == name)
            .unwrap_or_else(|| panic!("missing entry point {name}"))
    };

    assert!(
        !p.entry_points.iter().any(|e| e.name == "query"),
        "query must be excluded"
    );
    assert!(p.entry_points.iter().any(|e| e.name == "sudo"));

    let upd = ep("execute::update_fee");
    assert!(
        !upd.guards.is_empty(),
        "helper assert_admin guard must propagate to execute::update_fee"
    );
    assert!(
        upd.arith.iter().any(|a| a.kind == ArithKind::Div),
        "fee_bps / 2 must record ArithKind::Div"
    );
    assert!(
        upd.accounts
            .iter()
            .any(|a| a.name == "config" && a.writable),
        "CONFIG.save must mark config writable"
    );

    let wd = ep("execute::withdraw");
    assert!(!wd.guards.is_empty(), "ensure! guard must be recorded");
    assert!(
        wd.sinks.iter().any(|s| s.kind == SinkKind::TokenTransfer),
        "BankMsg::Send must record TokenTransfer sink"
    );
    assert!(
        wd.accounts
            .iter()
            .any(|a| a.name == "balances" && a.writable),
        "BALANCES.remove must mark balances writable"
    );

    let relay = ep("execute::relay");
    assert!(
        !relay.guards.is_empty(),
        "cw_ownable::assert_owner must record guard"
    );
    assert!(
        relay.sinks.iter().any(|s| s.kind == SinkKind::Invoke),
        "WasmMsg::Execute must record Invoke sink"
    );

    let pause = ep("execute::pause");
    assert!(
        !pause.guards.is_empty(),
        "inline match arm ensure_eq! must record guard"
    );

    let unprot = ep("execute::unprotected");
    assert!(
        unprot.guards.is_empty(),
        "unprotected match arm must have no guards"
    );

    let m = map::build(&p);
    assert!(
        m.disagreements
            .iter()
            .chain(&m.minority_relations)
            .any(|d| {
                d.enforced_in
                    .iter()
                    .any(|s| s.instruction == "execute::withdraw")
                    && d.enforced_in
                        .iter()
                        .any(|s| s.instruction == "execute::pause")
                    && d.missing_in
                        .iter()
                        .any(|s| s.instruction == "execute::unprotected")
            }),
        "expected disagreement between execute::update_fee and execute::unprotected: {:?}",
        m.disagreements
    );

    let p_err = cosmwasm::parse_files(
        &[("src/broken.rs".into(), "pub fn broken( { {{{".into())],
        Some("cosmwasm".into()),
    );
    assert!(
        p_err
            .unknowns
            .iter()
            .any(|u| u.reason.contains("syn parse error")),
        "invalid Rust must record syn parse error unknown"
    );

    let deep = format!("pub fn f() {{ {} {} }}", "{".repeat(600), "}".repeat(600));
    let p_deep = cosmwasm::parse_files(&[("src/deep.rs".into(), deep)], Some("cosmwasm".into()));
    assert!(
        p_deep.unknowns.iter().any(|u| u.reason.contains("nesting")),
        "deeply nested CosmWasm file must record nesting unknown"
    );
}

#[test]
fn cosmwasm_source_filter_skips_tests_and_examples_directories() {
    let dir = tempdir().unwrap();
    fs::write(
        dir.path().join("Cargo.toml"),
        "[package]\nname = \"cw-demo\"\nversion = \"0.1.0\"\n[dependencies]\ncosmwasm-std = \"2.0\"\n",
    )
    .unwrap();
    fs::create_dir_all(dir.path().join("src")).unwrap();
    fs::create_dir_all(dir.path().join("tests")).unwrap();
    fs::write(
        dir.path().join("src/contract.rs"),
        r#"
use cosmwasm_std::{entry_point, DepsMut, Env, MessageInfo, Response};
#[entry_point]
pub fn execute(_deps: DepsMut, _env: Env, _info: MessageInfo, _msg: u8) -> Result<Response, String> {
    Ok(Response::new())
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("tests/integration.rs"),
        r#"
use cosmwasm_std::{entry_point, DepsMut, Env, MessageInfo, Response};
#[entry_point]
pub fn execute(_deps: DepsMut, _env: Env, _info: MessageInfo, _msg: u8) -> Result<Response, String> {
    Ok(Response::new())
}
"#,
    )
    .unwrap();

    let (program, _) = load_program(dir.path(), FrameworkChoice::Auto).expect("load cw dir");
    assert_eq!(program.framework, Framework::Cosmwasm);
    assert_eq!(program.files, vec!["src/contract.rs".to_string()]);
    assert_eq!(program.entry_points.len(), 1);
}

#[test]
fn move_and_cosmwasm_auto_detect_single_file_targets() {
    let dir = tempdir().unwrap();
    let mv_file = dir.path().join("vault.move");
    fs::write(
        &mv_file,
        "module p::v {\n    use sui::tx_context::TxContext;\n    public entry fun ping(ctx: &mut TxContext) {\n        let _ = tx_context::sender(ctx);\n    }\n}\n",
    )
    .unwrap();
    let (p_mv, _) = load_program(&mv_file, FrameworkChoice::Auto).expect("load single .move");
    assert_eq!(p_mv.framework, Framework::Move);
    assert_eq!(p_mv.framework_variant.as_deref(), Some("sui-move"));
    assert_eq!(p_mv.entry_points.len(), 1);

    let cw_file = dir.path().join("contract.rs");
    fs::write(
        &cw_file,
        "use cosmwasm_std::{entry_point, DepsMut, Env, MessageInfo, Response};\n#[entry_point]\npub fn execute(_deps: DepsMut, _env: Env, _info: MessageInfo, _msg: u8) -> Result<Response, String> { Ok(Response::new()) }\n",
    )
    .unwrap();
    let (p_cw, _) = load_program(&cw_file, FrameworkChoice::Auto).expect("load single cw .rs");
    assert_eq!(p_cw.framework, Framework::Cosmwasm);
    assert_eq!(p_cw.entry_points.len(), 1);
}
