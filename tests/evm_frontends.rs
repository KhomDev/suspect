#![cfg(feature = "experimental")]

use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::Value;
use suspect::ir::Framework;
use suspect::map;
use suspect::render::sarif;
use suspect::scan::{self, FrameworkChoice};
use tempfile::tempdir;

fn suspect_bin() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_BIN_EXE_suspect"))
}

fn suspect_mcp_bin() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_BIN_EXE_suspect-mcp"))
}

#[test]
fn foundry_auto_detects_and_skips_lib_test_script_out_cache() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("foundry.toml"), "[profile.default]\n").unwrap();
    for sub in ["src", "lib/oz", "test", "script", "out", "cache"] {
        fs::create_dir_all(dir.path().join(sub)).unwrap();
    }
    fs::write(
        dir.path().join("src/Treasury.sol"),
        r#"
pragma solidity ^0.8.20;
contract Treasury {
    address public owner;
    uint256 public total;
    modifier onlyOwner() {
        require(msg.sender == owner, "unauth");
        _;
    }
    function setTotal(uint256 next) external onlyOwner {
        total = next;
    }
    function rescue(address payable to) external {
        total = 0;
        (bool ok, ) = to.call{value: address(this).balance}("");
        require(ok);
    }
}
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("lib/oz/Ownable.sol"),
        "contract LibContract { function ignoredLib() external {} }",
    )
    .unwrap();
    fs::write(
        dir.path().join("test/Treasury.t.sol"),
        "contract TreasuryTest { function testFoo() external {} }",
    )
    .unwrap();
    fs::write(
        dir.path().join("script/Deploy.s.sol"),
        "contract DeployScript { function run() external {} }",
    )
    .unwrap();
    fs::write(
        dir.path().join("out/Artifact.sol"),
        "contract OutArtifact { function noop() external {} }",
    )
    .unwrap();
    fs::write(
        dir.path().join("cache/Cached.sol"),
        "contract CachedArtifact { function noop() external {} }",
    )
    .unwrap();

    let (program, _warnings) = scan::load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    assert_eq!(program.framework, Framework::Solidity);
    assert_eq!(program.framework_variant.as_deref(), Some("foundry"));
    assert_eq!(program.files, vec!["src/Treasury.sol".to_string()]);

    let m = map::build(&program);
    assert_eq!(m.framework, "solidity");
    assert_eq!(m.instructions.len(), 2);
    assert!(!m.disagreements.is_empty());

    let sarif_str = sarif::map_sarif(&m).unwrap();
    let doc: Value = serde_json::from_str(&sarif_str).unwrap();
    assert_eq!(doc["version"], "2.1.0");
    assert_eq!(
        doc["runs"][0]["invocations"][0]["properties"]["framework"],
        "solidity"
    );
    let results = doc["runs"][0]["results"].as_array().unwrap();
    assert!(
        results
            .iter()
            .any(|r| r["ruleId"] == "suspect.map/no-signer")
    );
    assert!(
        results
            .iter()
            .any(|r| r["ruleId"] == "suspect.map/unbound-account")
    );
    assert!(
        results
            .iter()
            .any(|r| r["ruleId"] == "suspect.map/disagreement")
    );
}

#[test]
fn moccasin_vyper_auto_detects_skips_non_src_and_emits_valid_sarif() {
    let dir = tempdir().unwrap();
    fs::write(
        dir.path().join("moccasin.toml"),
        r#"[project]
src = "src"
"#,
    )
    .unwrap();
    for sub in ["src", "lib", "tests", "script", ".venv", "__pycache__"] {
        fs::create_dir_all(dir.path().join(sub)).unwrap();
    }
    fs::write(
        dir.path().join("src/Pool.vy"),
        r#"
owner: public(address)
total: public(uint256)

@deploy
def __init__():
    self.owner = msg.sender

@external
@nonreentrant
def withdraw(to: address, amount: uint256):
    assert msg.sender == self.owner
    assert to != empty(address)
    self.total -= amount
    raw_call(to, b"", value=amount)

@external
def emergency_drain(target: address):
    self.total = 0
    send(target, self.balance)
"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("tests/test_pool.vy"),
        "@external\ndef ignored_test():\n    pass\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("lib/helper.vy"),
        "@external\ndef ignored_lib():\n    pass\n",
    )
    .unwrap();

    let (program, _warnings) = scan::load_program(dir.path(), FrameworkChoice::Auto).unwrap();
    assert_eq!(program.framework, Framework::Vyper);
    assert_eq!(program.framework_variant.as_deref(), Some("moccasin"));
    assert_eq!(program.files, vec!["src/Pool.vy".to_string()]);

    let m = map::build(&program);
    assert_eq!(m.framework, "vyper");
    assert_eq!(m.instructions.len(), 2);
    assert!(!m.disagreements.is_empty());

    let sarif_str = sarif::map_sarif(&m).unwrap();
    let doc: Value = serde_json::from_str(&sarif_str).unwrap();
    assert_eq!(doc["version"], "2.1.0");
    assert_eq!(
        doc["runs"][0]["invocations"][0]["properties"]["framework"],
        "vyper"
    );
    let results = doc["runs"][0]["results"].as_array().unwrap();
    assert!(
        results
            .iter()
            .any(|r| r["ruleId"] == "suspect.map/no-signer")
    );
    assert!(
        results
            .iter()
            .any(|r| r["ruleId"] == "suspect.map/disagreement")
    );
}

#[test]
fn cli_frontend_flag_works_for_foundry_and_vyper() {
    let dir = tempdir().unwrap();
    let sol = dir.path().join("Single.sol");
    fs::write(
        &sol,
        r#"contract Single { address owner; function ping(address a) external { a.call{value: 1}(""); } }"#,
    )
    .unwrap();
    let out = Command::new(suspect_bin())
        .args([
            "map",
            sol.to_str().unwrap(),
            "--frontend",
            "foundry",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["framework"], "solidity");
    assert_eq!(v["instructions"].as_array().unwrap().len(), 1);

    let vy = dir.path().join("Single.vy");
    fs::write(
        &vy,
        "owner: public(address)\n@external\ndef ping(a: address):\n    send(a, 1)\n",
    )
    .unwrap();
    let out_vy = Command::new(suspect_bin())
        .args([
            "map",
            vy.to_str().unwrap(),
            "--frontend",
            "vyper",
            "--sarif",
        ])
        .output()
        .unwrap();
    assert!(
        out_vy.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out_vy.stderr)
    );
    let v_vy: Value = serde_json::from_slice(&out_vy.stdout).unwrap();
    assert_eq!(v_vy["version"], "2.1.0");
    assert_eq!(
        v_vy["runs"][0]["invocations"][0]["properties"]["framework"],
        "vyper"
    );
}

#[test]
fn suspect_mcp_stdio_roundtrip_and_server_json_valid() {
    let manifest = fs::read_to_string(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("server.json"),
    )
    .unwrap();
    let parsed: Value = serde_json::from_str(&manifest).unwrap();
    assert_eq!(parsed["name"], "io.github.KhomDev/suspect");
    assert_eq!(parsed["packages"][0]["transport"]["type"], "stdio");

    let dir = tempdir().unwrap();
    let vy = dir.path().join("Vault.vy");
    fs::write(
        &vy,
        "owner: public(address)\n@external\ndef drain(to: address):\n    send(to, self.balance)\n",
    )
    .unwrap();

    let mut child = Command::new(suspect_mcp_bin())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            "{}",
            serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"})
        )
        .unwrap();
        writeln!(
            stdin,
            "{}",
            serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})
        )
        .unwrap();
        writeln!(
            stdin,
            "{}",
            serde_json::json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "suspect_map",
                    "arguments": {
                        "target": vy.to_str().unwrap(),
                        "framework": "vyper",
                        "format": "json"
                    }
                }
            })
        )
        .unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<Value> = stdout
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0]["result"]["serverInfo"]["name"], "suspect");
    assert_eq!(lines[1]["result"]["tools"].as_array().unwrap().len(), 3);
    assert_eq!(lines[2]["result"]["isError"], false);
    let map_json: Value =
        serde_json::from_str(lines[2]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(map_json["framework"], "vyper");
    assert_eq!(map_json["instructions"].as_array().unwrap().len(), 1);
}
