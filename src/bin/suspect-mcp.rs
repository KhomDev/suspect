use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use serde_json::{Value, json};
use suspect::confirm::{ConfirmArgs, Location};
use suspect::map;
use suspect::render;
use suspect::scan::{self, FrameworkChoice};

fn main() -> std::process::ExitCode {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();

    for line in stdin.lock().lines() {
        let Ok(line) = line else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Value>(trimmed) {
            Ok(req) => handle_request(&req),
            Err(e) => Some(json_error(Value::Null, -32700, format!("parse error: {e}"))),
        };
        if let Some(resp) = response
            && (writeln!(out, "{resp}").is_err() || out.flush().is_err())
        {
            break;
        }
    }
    std::process::ExitCode::SUCCESS
}

fn handle_request(req: &Value) -> Option<Value> {
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let id = req.get("id").cloned();

    if method.starts_with("notifications/") {
        return None;
    }

    let id = id.unwrap_or(Value::Null);
    match method {
        "initialize" => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": {
                    "name": "suspect",
                    "version": suspect::VERSION
                }
            }
        })),
        "ping" => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {}
        })),
        "tools/list" => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "tools": tools_schema() }
        })),
        "tools/call" => {
            let params = req.get("params").cloned().unwrap_or(Value::Null);
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let result = call_tool(name, &args);
            Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": result
            }))
        }
        other => Some(json_error(id, -32601, format!("method not found: {other}"))),
    }
}

fn json_error(id: Value, code: i64, message: String) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

fn tools_schema() -> Value {
    json!([
        {
            "name": "suspect_map",
            "description": "Build the deterministic account-constraint map for a Solana (Anchor, Native, Pinocchio), Foundry (Solidity), Titanoboa/Moccasin (Vyper), Move (Sui/Aptos), or CosmWasm project. Never a verdict.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "target": {
                        "type": "string",
                        "description": "Path to the project directory or source file."
                    },
                    "framework": {
                        "type": "string",
                        "enum": ["auto", "anchor", "native", "pinocchio", "foundry", "solidity", "vyper", "moccasin", "titanoboa", "move", "sui", "aptos", "cosmwasm"],
                        "default": "auto",
                        "description": "Frontend/framework selector."
                    },
                    "format": {
                        "type": "string",
                        "enum": ["json", "text", "sarif"],
                        "default": "json",
                        "description": "Output format."
                    }
                },
                "required": ["target"]
            }
        },
        {
            "name": "suspect_scan",
            "description": "Run suspect scan on a Solana, Foundry (Solidity), Titanoboa/Moccasin (Vyper), Move (Sui/Aptos), or CosmWasm target and return ranked hypotheses or coverage.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "target": {
                        "type": "string",
                        "description": "Path to the project directory or source file."
                    },
                    "framework": {
                        "type": "string",
                        "enum": ["auto", "anchor", "native", "pinocchio", "foundry", "solidity", "vyper", "moccasin", "titanoboa", "move", "sui", "aptos", "cosmwasm"],
                        "default": "auto"
                    },
                    "budget": {
                        "type": "integer",
                        "default": 25
                    },
                    "experimental": {
                        "type": "boolean",
                        "default": false
                    },
                    "format": {
                        "type": "string",
                        "enum": ["json", "text", "sarif"],
                        "default": "json"
                    }
                },
                "required": ["target"]
            }
        },
        {
            "name": "suspect_confirm",
            "description": "Emit or run a confirmation harness (Route L for Solana, forge test for Foundry, mox/pytest for Vyper) for a hypothesis id.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "program": { "type": "string" },
                    "emit": { "type": "string" },
                    "location": {
                        "type": "string",
                        "enum": ["local", "public-ci"],
                        "default": "local"
                    },
                    "emit_only": {
                        "type": "boolean",
                        "default": true
                    }
                },
                "required": ["id", "program", "emit"]
            }
        }
    ])
}

fn call_tool(name: &str, args: &Value) -> Value {
    let outcome: anyhow::Result<String> = match name {
        "suspect_map" => run_map(args),
        "suspect_scan" => run_scan(args),
        "suspect_confirm" => run_confirm(args),
        other => Err(anyhow::anyhow!("unknown tool: {other}")),
    };
    match outcome {
        Ok(text) => json!({
            "content": [{ "type": "text", "text": text }],
            "isError": false
        }),
        Err(e) => json!({
            "content": [{ "type": "text", "text": format!("{e:#}") }],
            "isError": true
        }),
    }
}

fn parse_framework(args: &Value) -> anyhow::Result<FrameworkChoice> {
    let raw = args
        .get("framework")
        .or_else(|| args.get("frontend"))
        .and_then(Value::as_str)
        .unwrap_or("auto");
    FrameworkChoice::parse(raw).ok_or_else(|| {
        anyhow::anyhow!(
            "unknown framework {raw:?}; expected auto|anchor|native|pinocchio|foundry|solidity|vyper|moccasin|move|sui|aptos|cosmwasm"
        )
    })
}

fn run_map(args: &Value) -> anyhow::Result<String> {
    let target = args
        .get("target")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("missing required argument: target"))?;
    let fw = parse_framework(args)?;
    let format = args.get("format").and_then(Value::as_str).unwrap_or("json");
    let (program, _warnings) = scan::load_program(&PathBuf::from(target), fw)?;
    let m = map::build(&program);
    match format {
        "json" => map::json(&m),
        "text" => Ok(map::text(&m)),
        "sarif" => render::sarif::map_sarif(&m),
        other => anyhow::bail!("unknown format {other:?}; expected json|text|sarif"),
    }
}

fn run_scan(args: &Value) -> anyhow::Result<String> {
    let target = args
        .get("target")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("missing required argument: target"))?;
    let fw = parse_framework(args)?;
    let budget = args.get("budget").and_then(Value::as_u64).unwrap_or(25) as usize;
    let experimental = args
        .get("experimental")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let format = args.get("format").and_then(Value::as_str).unwrap_or("json");
    let (run, _program, _warnings) =
        scan::scan_with(&PathBuf::from(target), fw, budget, experimental)?;
    match format {
        "json" => render::json(&run),
        "text" => Ok(render::text(&run)),
        "sarif" => render::sarif(&run),
        other => anyhow::bail!("unknown format {other:?}; expected json|text|sarif"),
    }
}

fn run_confirm(args: &Value) -> anyhow::Result<String> {
    let id = args
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("missing required argument: id"))?;
    let program = args
        .get("program")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("missing required argument: program"))?;
    let emit = args
        .get("emit")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("missing required argument: emit"))?;
    let location = Location::parse(
        args.get("location")
            .and_then(Value::as_str)
            .unwrap_or("local"),
    )?;
    let emit_only = args
        .get("emit_only")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let res = suspect::confirm::confirm(ConfirmArgs {
        id: id.to_string(),
        program: PathBuf::from(program),
        so: None,
        emit: PathBuf::from(emit),
        location,
        budget: 200,
        experimental: true,
        emit_only,
    })?;
    Ok(serde_json::to_string_pretty(&res)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn mcp_initialize_and_tools_list() {
        let init =
            handle_request(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"})).unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "suspect");

        let list =
            handle_request(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).unwrap();
        let tools = list["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 3);
    }

    #[test]
    fn mcp_map_handles_foundry_and_vyper() {
        let dir = tempdir().unwrap();
        std::fs::write(dir.path().join("foundry.toml"), "[profile.default]\n").unwrap();
        std::fs::create_dir_all(dir.path().join("src")).unwrap();
        std::fs::write(
            dir.path().join("src/V.sol"),
            "contract V { address owner; function sweep(address to) external { to.call{value: 1}(\"\"); } }",
        )
        .unwrap();

        let resp = handle_request(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "suspect_map",
                "arguments": {
                    "target": dir.path().to_str().unwrap(),
                    "framework": "foundry",
                    "format": "json"
                }
            }
        }))
        .unwrap();
        assert_eq!(resp["result"]["isError"], false);
        let body = resp["result"]["content"][0]["text"].as_str().unwrap();
        let parsed: Value = serde_json::from_str(body).unwrap();
        assert_eq!(parsed["framework"], "solidity");
        assert_eq!(parsed["instructions"].as_array().unwrap().len(), 1);
    }
}
