#![allow(dead_code)]

use serde_json::Value;
use suspect::map;
use suspect::scan::{FrameworkChoice, load_program};

const STATE: &str = "
#[account] pub struct Vault { pub authority: Pubkey, pub admin: Pubkey, pub owner: Pubkey, pub total: u64 }
#[account] pub struct Config { pub verifier: Pubkey, pub admin: Pubkey }
";

pub const VAULT_AND_AUTHORITY: &str =
    "#[account(mut)] pub vault: Account<'info, Vault>, pub authority: Signer<'info>,";

pub fn accounts(name: &str, fields: &str) -> String {
    format!("#[derive(Accounts)] pub struct {name}<'info> {{ {fields} }}\n")
}

pub fn anchor(instructions: &str, items: &str) -> String {
    format!(
        "use anchor_lang::prelude::*;\n#[program] pub mod p {{ use super::*;\n{instructions}\n}}\n{items}{STATE}"
    )
}

pub fn anchor_go(body: &str, fields: &str) -> String {
    anchor(
        &format!("pub fn go(ctx: Context<Go>) -> Result<()> {{ {body}\nOk(()) }}"),
        &accounts("Go", fields),
    )
}

pub fn native(body: &str, items: &str) -> String {
    format!(
        "use solana_program::{{account_info::{{next_account_info, AccountInfo}}, entrypoint, entrypoint::ProgramResult, pubkey::Pubkey, program_error::ProgramError}};
entrypoint!(process_instruction);
pub fn process_instruction(program_id: &Pubkey, accounts: &[AccountInfo], data: &[u8]) -> ProgramResult {{
{body}
}}
{items}"
    )
}

pub fn map_of(source: &str) -> Value {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), source).unwrap();
    let (program, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    serde_json::from_str(&map::json(&map::build(&program)).unwrap()).unwrap()
}

pub fn summary_of(source: &str) -> String {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), source).unwrap();
    let (program, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    map::summary(&map::build(&program))
}

pub fn unknown_reasons(source: &str) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), source).unwrap();
    let (program, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    program.all_unknowns().map(|u| u.reason.clone()).collect()
}

pub fn entry_guards(source: &str, instruction_name: &str) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), source).unwrap();
    let (program, _) = load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    program
        .entry_points
        .iter()
        .find(|e| e.name == instruction_name)
        .unwrap()
        .guards
        .iter()
        .map(|g| {
            let kind = serde_json::to_value(g.kind).unwrap();
            format!("{} {}", kind.as_str().unwrap(), g.detail)
        })
        .collect()
}

pub fn instruction<'m>(map: &'m Value, name: &str) -> &'m Value {
    map["instructions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["name"] == name)
        .unwrap_or_else(|| panic!("no instruction {name}: {map}"))
}

pub fn account<'m>(map: &'m Value, instruction_name: &str, name: &str) -> &'m Value {
    instruction(map, instruction_name)["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == name)
        .unwrap_or_else(|| panic!("no account {name}: {map}"))
}

pub fn account_names(map: &Value, instruction_name: &str) -> Vec<String> {
    instruction(map, instruction_name)["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap().to_string())
        .collect()
}

pub fn bound_to(map: &Value, instruction_name: &str, name: &str) -> Vec<String> {
    let mut out: Vec<String> = account(map, instruction_name, name)["bound_to"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|b| b["enforcement"]["state"] == "always")
        .map(|b| {
            format!(
                "{} via {}",
                b["account"].as_str().unwrap(),
                b["via"].as_str().unwrap()
            )
        })
        .collect();
    out.sort();
    out
}

pub fn guard_lines(map: &Value, instruction_name: &str, name: &str) -> Vec<String> {
    account(map, instruction_name, name)["guards"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|g| g["enforcement"]["state"] == "always")
        .map(|g| {
            format!(
                "{} {}",
                g["kind"].as_str().unwrap(),
                g["detail"].as_str().unwrap()
            )
        })
        .collect()
}

pub fn validate(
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
    if let (Some(Value::String(pat)), Some(s)) = (schema.get("pattern"), value.as_str())
        && pat == "^[0-9a-f]{64}$"
        && !(s.len() == 64
            && s.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()))
    {
        errors.push(format!("{path}: {s:?} does not match {pat}"));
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
