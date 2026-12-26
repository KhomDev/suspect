use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use suspect::confirm::{ConfirmArgs, ConfirmStatus, Location, UnconfirmedReason, confirm};
use suspect::facts;
use suspect::falsify;
use suspect::frontend::{foundry, vyper};
use suspect::ir::{Framework, SinkKind};
use suspect::map;
use suspect::scan::{self, FrameworkChoice};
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

#[test]
fn all_twenty_r9_fuzz_seeds_parse_and_map_without_panicking() {
    let foundry_dir = repo().join("fuzz/corpus/foundry_parse");
    let vyper_dir = repo().join("fuzz/corpus/vyper_parse");

    let mut foundry_count = 0usize;
    for entry in fs::read_dir(&foundry_dir).expect("foundry corpus dir") {
        let path = entry.expect("entry").path();
        if !path.is_file() {
            continue;
        }
        let src = fs::read_to_string(&path).expect("read foundry seed");
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let p1 = foundry::parse_files(
            &[(format!("src/{name}"), src.clone())],
            Some("foundry".into()),
        );
        let p2 = foundry::parse_files(&[(format!("src/{name}"), src)], Some("foundry".into()));
        let m1 = map::build(&p1);
        let m2 = map::build(&p2);
        assert_eq!(
            map::text(&m1),
            map::text(&m2),
            "foundry seed {name} not deterministic"
        );
        assert_eq!(
            map::json(&m1).expect("json"),
            map::json(&m2).expect("json"),
            "foundry seed {name} JSON not deterministic"
        );
        foundry_count += 1;
    }

    let mut vyper_count = 0usize;
    for entry in fs::read_dir(&vyper_dir).expect("vyper corpus dir") {
        let path = entry.expect("entry").path();
        if !path.is_file() {
            continue;
        }
        let src = fs::read_to_string(&path).expect("read vyper seed");
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let p1 = vyper::parse_files(
            &[(format!("src/{name}"), src.clone())],
            Some("moccasin".into()),
        );
        let p2 = vyper::parse_files(&[(format!("src/{name}"), src)], Some("moccasin".into()));
        let m1 = map::build(&p1);
        let m2 = map::build(&p2);
        assert_eq!(
            map::text(&m1),
            map::text(&m2),
            "vyper seed {name} not deterministic"
        );
        assert_eq!(
            map::json(&m1).expect("json"),
            map::json(&m2).expect("json"),
            "vyper seed {name} JSON not deterministic"
        );
        vyper_count += 1;
    }

    assert!(
        foundry_count >= 10,
        "expected >=10 foundry seeds, got {foundry_count}"
    );
    assert!(
        vyper_count >= 10,
        "expected >=10 vyper seeds, got {vyper_count}"
    );
}

#[test]
fn foundry_parser_extracts_modifiers_helpers_sinks_and_cei() {
    let src = r#"
// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

interface IToken {
    function transfer(address to, uint256 amount) external returns (bool);
}

contract VaultHardening {
    address public owner;
    address public guardian;
    address public feeRecipient;
    IToken public token;
    mapping(address => uint256) public balances;

    error Unauthorized();

    modifier onlyOwner() {
        if (msg.sender != owner) revert Unauthorized();
        _;
    }

    function _checkGuardian() internal view {
        require(msg.sender == guardian, "not guardian");
    }

    function setFeeRecipientUnprotected(address nextRecipient) external {
        feeRecipient = nextRecipient;
    }

    function setFeeRecipientGuarded(address nextRecipient) external onlyOwner {
        feeRecipient = nextRecipient;
    }

    function pauseViaHelper(address nextRecipient) external {
        _checkGuardian();
        feeRecipient = nextRecipient;
    }

    function withdrawReentrancyRisk(uint256 amount) external {
        require(balances[msg.sender] >= amount, "low");
        (bool ok, ) = msg.sender.call{value: amount}("");
        require(ok, "fail");
        balances[msg.sender] -= amount;
    }

    function execDelegate(address impl, bytes calldata data) external onlyOwner {
        (bool ok, ) = impl.delegatecall(data);
        require(ok, "delegate failed");
    }

    function sweepToken(address to, uint256 amount) external onlyOwner {
        token.transfer(to, amount);
    }

    function destroyVault(address payable to) external onlyOwner {
        selfdestruct(to);
    }

    function readBalance(address user) external view returns (uint256) {
        return balances[user];
    }
}
"#;
    let p = foundry::parse_files(
        &[("src/VaultHardening.sol".to_string(), src.to_string())],
        Some("foundry".to_string()),
    );
    assert_eq!(p.framework, Framework::Solidity);
    assert_eq!(p.framework_variant.as_deref(), Some("foundry"));

    let ep = |name: &str| {
        p.entry_points
            .iter()
            .find(|e| e.name == name)
            .unwrap_or_else(|| panic!("missing entry point {name}"))
    };

    let unprot = ep("setFeeRecipientUnprotected");
    assert!(
        unprot.guards.is_empty(),
        "unprotected setter should have no guards"
    );
    assert!(
        !unprot.writes.is_empty(),
        "unprotected setter should write state"
    );

    let guarded = ep("setFeeRecipientGuarded");
    assert!(
        !guarded.guards.is_empty(),
        "onlyOwner modifier must propagate guard"
    );

    let helper = ep("pauseViaHelper");
    assert!(
        !helper.guards.is_empty(),
        "internal helper guard must propagate"
    );

    let withdraw = ep("withdrawReentrancyRisk");
    assert!(
        withdraw.sinks.iter().any(|s| matches!(
            s.kind,
            SinkKind::CallValue | SinkKind::Erc20Transfer | SinkKind::Other { .. }
        )),
        "withdraw should record external call sink"
    );

    let deleg = ep("execDelegate");
    assert!(!deleg.sinks.is_empty(), "delegatecall should record a sink");

    let sweep = ep("sweepToken");
    assert!(
        !sweep.sinks.is_empty(),
        "ERC20 transfer should record a sink"
    );

    let destroy = ep("destroyVault");
    assert!(
        !destroy.sinks.is_empty(),
        "selfdestruct should record a sink"
    );

    let m = map::build(&p);
    assert_eq!(m.framework, "solidity");
    assert!(
        !m.disagreements.is_empty(),
        "guarded vs unguarded feeRecipient writers must disagree"
    );
}

#[test]
fn vyper_parser_extracts_decorators_nonreentrant_helpers_and_sinks() {
    let src = r#"
# pragma version ^0.4.0

interface IERC20:
    def transfer(to: address, amount: uint256) -> bool: nonpayable

owner: public(address)
fee_recipient: public(address)
balances: public(HashMap[address, uint256])

@deploy
def __init__():
    self.owner = msg.sender

@internal
def _only_owner():
    assert msg.sender == self.owner, "not owner"

@external
def set_fee_unprotected(target: address):
    self.fee_recipient = target

@external
def set_fee_guarded(target: address):
    self._only_owner()
    self.fee_recipient = target

@external
@nonreentrant
def withdraw(amount: uint256):
    assert self.balances[msg.sender] >= amount, "insufficient"
    self.balances[msg.sender] -= amount
    send(msg.sender, amount)

@external
def raw_forward(target: address, payload: Bytes[64]):
    assert msg.sender == self.owner, "not owner"
    raw_call(target, payload)

@external
@view
def get_balance(user: address) -> uint256:
    return self.balances[user]
"#;
    let p = vyper::parse_files(
        &[("src/vault.vy".to_string(), src.to_string())],
        Some("moccasin".to_string()),
    );
    assert_eq!(p.framework, Framework::Vyper);
    assert_eq!(p.framework_variant.as_deref(), Some("moccasin"));

    let ep = |name: &str| {
        p.entry_points
            .iter()
            .find(|e| e.name == name)
            .unwrap_or_else(|| panic!("missing entry point {name}"))
    };

    assert!(ep("set_fee_unprotected").guards.is_empty());
    assert!(!ep("set_fee_guarded").guards.is_empty());
    assert!(!ep("withdraw").sinks.is_empty());
    assert!(!ep("raw_forward").sinks.is_empty());
    assert!(!ep("raw_forward").guards.is_empty());

    let m = map::build(&p);
    assert_eq!(m.framework, "vyper");
    assert!(
        !m.disagreements.is_empty(),
        "guarded vs unguarded writers must disagree"
    );
}

#[test]
fn cli_frontend_aliases_auto_detection_and_invalid_frontend_error() {
    for (flag, example, want_fw) in [
        ("foundry", "examples/evm-foundry-vault", "solidity"),
        ("solidity", "examples/evm-foundry-vault", "solidity"),
        ("vyper", "examples/evm-vyper-vault", "vyper"),
        ("moccasin", "examples/evm-vyper-vault", "vyper"),
        ("titanoboa", "examples/evm-vyper-vault", "vyper"),
    ] {
        let out = Command::new(suspect_bin())
            .args(["map", "--json", "--frontend", flag, example])
            .current_dir(repo())
            .output()
            .expect("run suspect map");
        assert!(
            out.status.success(),
            "--frontend {flag} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let doc: Value = serde_json::from_slice(&out.stdout).expect("valid map json");
        assert_eq!(doc["framework"], want_fw);
    }

    let bad = Command::new(suspect_bin())
        .args([
            "map",
            "--frontend",
            "nonexistent",
            "examples/evm-foundry-vault",
        ])
        .current_dir(repo())
        .output()
        .expect("run suspect map invalid frontend");
    assert!(!bad.status.success(), "invalid frontend must fail");
    let stderr = String::from_utf8_lossy(&bad.stderr);
    assert!(
        stderr.contains("unknown framework"),
        "unexpected stderr: {stderr}"
    );

    assert!(facts::is_supported(Framework::Solidity));
    assert!(facts::is_supported(Framework::Vyper));
}

#[test]
fn suspect_mcp_protocol_handles_init_ping_list_map_formats_and_errors() {
    let foundry_path = repo().join("examples/evm-foundry-vault");
    let vyper_path = repo().join("examples/evm-vyper-vault");

    let reqs = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}).to_string(),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
        json!({"jsonrpc": "2.0", "id": 2, "method": "ping"}).to_string(),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}).to_string(),
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "suspect_map",
                "arguments": {
                    "target": foundry_path.display().to_string(),
                    "framework": "foundry",
                    "format": "json"
                }
            }
        })
        .to_string(),
        json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "suspect_map",
                "arguments": {
                    "target": vyper_path.display().to_string(),
                    "framework": "vyper",
                    "format": "sarif"
                }
            }
        })
        .to_string(),
        json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "name": "suspect_map",
                "arguments": {
                    "target": vyper_path.display().to_string(),
                    "format": "text"
                }
            }
        })
        .to_string(),
        json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": {
                "name": "unknown_tool",
                "arguments": {}
            }
        })
        .to_string(),
        json!({"jsonrpc": "2.0", "id": 8, "method": "unknown/method"}).to_string(),
        "{not valid json".to_string(),
    ];
    let refs: Vec<&str> = reqs.iter().map(String::as_str).collect();
    let resps = send_mcp(&refs);
    assert_eq!(resps.len(), 9, "notification must produce no response");

    assert_eq!(resps[0]["id"], 1);
    assert_eq!(resps[0]["result"]["serverInfo"]["name"], "suspect");
    assert_eq!(resps[0]["result"]["protocolVersion"], "2024-11-05");

    assert_eq!(resps[1]["id"], 2);
    assert!(resps[1]["result"].is_object());

    assert_eq!(resps[2]["id"], 3);
    let tools = resps[2]["result"]["tools"].as_array().expect("tools array");
    let tool_names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    assert!(tool_names.contains(&"suspect_map"));
    assert!(tool_names.contains(&"suspect_scan"));

    assert_eq!(resps[3]["id"], 4);
    assert_ne!(resps[3]["result"]["isError"], true);
    let foundry_map_text = resps[3]["result"]["content"][0]["text"]
        .as_str()
        .expect("foundry map text");
    let foundry_doc: Value = serde_json::from_str(foundry_map_text).expect("valid map json");
    assert_eq!(foundry_doc["framework"], "solidity");

    assert_eq!(resps[4]["id"], 5);
    assert_ne!(resps[4]["result"]["isError"], true);
    let vyper_sarif_text = resps[4]["result"]["content"][0]["text"]
        .as_str()
        .expect("vyper sarif text");
    let vyper_sarif: Value = serde_json::from_str(vyper_sarif_text).expect("valid sarif json");
    assert_eq!(vyper_sarif["version"], "2.1.0");
    assert_eq!(
        vyper_sarif["runs"][0]["invocations"][0]["properties"]["framework"],
        "vyper"
    );

    assert_eq!(resps[5]["id"], 6);
    let vyper_text = resps[5]["result"]["content"][0]["text"]
        .as_str()
        .expect("vyper text");
    assert!(vyper_text.contains("framework: vyper"));

    assert_eq!(resps[6]["id"], 7);
    assert_eq!(resps[6]["result"]["isError"], true);

    assert_eq!(resps[7]["id"], 8);
    assert_eq!(resps[7]["error"]["code"], -32601);

    assert_eq!(resps[8]["error"]["code"], -32700);
}

#[test]
fn server_json_and_skill_package_are_valid_and_in_sync() {
    let server_raw = fs::read_to_string(repo().join("server.json")).expect("read server.json");
    let server: Value = serde_json::from_str(&server_raw).expect("valid server.json");
    assert_eq!(server["version"], suspect::VERSION);
    assert_eq!(server["name"], "io.github.khomdev/suspect");
    let pkg = &server["packages"][0];
    assert_eq!(pkg["registryType"], "cargo");
    assert_eq!(pkg["identifier"], "suspect");
    assert_eq!(pkg["version"], suspect::VERSION);
    assert_eq!(pkg["runtimeHint"], "suspect-mcp");
    assert_eq!(pkg["transport"]["type"], "stdio");

    let skill_path = repo().join("skills/suspect/SKILL.md");
    assert!(skill_path.is_file(), "skills/suspect/SKILL.md must exist");
    let skill = fs::read_to_string(&skill_path).expect("read SKILL.md");
    assert!(
        skill.starts_with(
            "---
"
        ),
        "SKILL.md must start with YAML frontmatter"
    );
    assert!(skill.contains("name: suspect"));
    assert!(skill.contains("suspect-mcp"));
    assert!(skill.contains("--frontend foundry"));
    assert!(skill.contains("--frontend vyper"));
}

#[test]
fn confirm_emit_only_and_falsify_work_for_foundry_and_vyper() {
    for (example, fw_choice, expected_harness, expected_falsify) in [
        (
            "examples/evm-foundry-vault",
            FrameworkChoice::Solidity,
            "SuspectConfirm.t.sol",
            "Falsify.t.sol",
        ),
        (
            "examples/evm-vyper-vault",
            FrameworkChoice::Vyper,
            "test_suspect_confirm.py",
            "test_falsify.py",
        ),
    ] {
        let target = repo().join(example);
        let (run, _, _) = scan::scan_with(&target, fw_choice, 50, true).expect("scan evm example");
        let Some(first) = run.hypotheses.first() else {
            continue;
        };

        let emit_dir = tempdir().unwrap();
        let conf = confirm(ConfirmArgs {
            id: first.id.clone(),
            program: target.clone(),
            emit: emit_dir.path().to_path_buf(),
            location: Location::Local,
            emit_only: true,
            so: None,
            budget: 50,
            experimental: true,
        })
        .expect("confirm emit_only");
        assert_eq!(conf.status, ConfirmStatus::Unconfirmed);
        assert_eq!(conf.reason, Some(UnconfirmedReason::NoSuitableTest));
        assert!(
            emit_dir.path().join(expected_harness).is_file(),
            "{example}: missing emitted harness {expected_harness}"
        );

        let falsify_dir = tempdir().unwrap();
        let fw = match fw_choice {
            FrameworkChoice::Solidity => Framework::Solidity,
            FrameworkChoice::Vyper => Framework::Vyper,
            _ => unreachable!(),
        };
        falsify::emit(&run, fw, &first.id, falsify_dir.path()).expect("falsify emit");
        assert!(
            falsify_dir.path().join(expected_falsify).is_file(),
            "{example}: missing emitted falsify file {expected_falsify}"
        );
    }
}

#[test]
fn scan_supports_single_file_solidity_and_vyper_targets() {
    let sol_file = repo().join("examples/evm-foundry-vault/src/Vault.sol");
    let (sol_prog, _) =
        scan::load_program(&sol_file, FrameworkChoice::Auto).expect("load single sol");
    assert_eq!(sol_prog.framework, Framework::Solidity);
    assert!(!sol_prog.entry_points.is_empty());

    let vy_file = repo().join("examples/evm-vyper-vault/src/vault.vy");
    let (vy_prog, _) = scan::load_program(&vy_file, FrameworkChoice::Auto).expect("load single vy");
    assert_eq!(vy_prog.framework, Framework::Vyper);
    assert!(!vy_prog.entry_points.is_empty());
}

#[test]
fn scan_auto_detects_standalone_sol_and_mixed_sol_vy_precedence() {
    let sol_only = tempdir().unwrap();
    fs::create_dir_all(sol_only.path().join("src")).unwrap();
    fs::write(
        sol_only.path().join("src/A.sol"),
        "pragma solidity ^0.8.20;
contract A { uint256 public x; function set(uint256 v) external { x = v; } }
",
    )
    .unwrap();
    let (p_sol, _) = scan::load_program(sol_only.path(), FrameworkChoice::Auto).unwrap();
    assert_eq!(p_sol.framework, Framework::Solidity);

    let mixed = tempdir().unwrap();
    fs::create_dir_all(mixed.path().join("src")).unwrap();
    fs::write(
        mixed.path().join("src/A.sol"),
        "pragma solidity ^0.8.20;
contract A { uint256 public x; function set(uint256 v) external { x = v; } }
",
    )
    .unwrap();
    fs::write(
        mixed.path().join("src/B.vy"),
        "x: public(uint256)
@external
def set(v: uint256):
    self.x = v
",
    )
    .unwrap();
    let (p_mixed, _) = scan::load_program(mixed.path(), FrameworkChoice::Auto).unwrap();
    assert_eq!(p_mixed.framework, Framework::Vyper);

    let foundry_with_vy = tempdir().unwrap();
    fs::write(
        foundry_with_vy.path().join("foundry.toml"),
        "[profile.default]\n",
    )
    .unwrap();
    fs::create_dir_all(foundry_with_vy.path().join("src")).unwrap();
    fs::write(
        foundry_with_vy.path().join("src/B.vy"),
        "x: public(uint256)\n@external\ndef set(v: uint256):\n    self.x = v\n",
    )
    .unwrap();
    let (p_fv, _) = scan::load_program(foundry_with_vy.path(), FrameworkChoice::Auto).unwrap();
    assert_eq!(p_fv.framework, Framework::Solidity);
}

fn make_foundry_hyp_fixture() -> tempfile::TempDir {
    let dir = tempdir().unwrap();
    fs::write(
        dir.path().join("foundry.toml"),
        "[profile.default]
",
    )
    .unwrap();
    fs::create_dir_all(dir.path().join("src")).unwrap();
    fs::write(
        dir.path().join("src/Vault.sol"),
        r#"
pragma solidity ^0.8.20;
contract Vault {
    address public owner;
    address public admin;
    uint256 public total;
    function set_a(address authority, uint256 v) external { require(owner == authority, "a"); total = v; (bool ok,) = payable(msg.sender).call{value: v}(""); require(ok); }
    function set_b(address authority, uint256 v) external { require(owner == authority, "b"); total = v; (bool ok,) = payable(msg.sender).call{value: v}(""); require(ok); }
    function set_c(address authority, uint256 v) external { require(owner == authority, "c"); total = v; (bool ok,) = payable(msg.sender).call{value: v}(""); require(ok); }
    function set_d(address authority, uint256 v) external { require(owner == authority, "d"); total = v; (bool ok,) = payable(msg.sender).call{value: v}(""); require(ok); }
    function set_drain(address authority, uint256 v) external {
        require(msg.sender == admin, "not admin");
        total = v;
        (bool ok, ) = payable(authority).call{value: v}("");
        require(ok);
    }
}
"#,
    )
    .unwrap();
    dir
}

fn make_vyper_hyp_fixture() -> tempfile::TempDir {
    let dir = tempdir().unwrap();
    fs::write(
        dir.path().join("moccasin.toml"),
        "[project]\nsrc = \"src\"\n",
    )
    .unwrap();
    fs::create_dir_all(dir.path().join("src")).unwrap();
    fs::write(
        dir.path().join("src/vault.vy"),
        r#"
owner: public(address)
admin: public(address)
total: public(uint256)

@external
def set_a(authority: address, v: uint256):
    assert self.owner == authority
    self.total = v
    send(msg.sender, v)

@external
def set_b(authority: address, v: uint256):
    assert self.owner == authority
    self.total = v
    send(msg.sender, v)

@external
def set_c(authority: address, v: uint256):
    assert self.owner == authority
    self.total = v
    send(msg.sender, v)

@external
def set_d(authority: address, v: uint256):
    assert self.owner == authority
    self.total = v
    send(msg.sender, v)

@external
def set_drain(authority: address, v: uint256):
    assert msg.sender == self.admin
    self.total = v
    send(authority, v)
"#,
    )
    .unwrap();
    dir
}

#[test]
fn evm_confirm_falsify_and_mcp_scan_confirm_kill_non_parser_paths() {
    let foundry_dir = make_foundry_hyp_fixture();
    let vyper_dir = make_vyper_hyp_fixture();

    let (f_run, _, _) = scan::scan_with(foundry_dir.path(), FrameworkChoice::Solidity, 50, true)
        .expect("scan foundry hyp fixture");
    assert!(
        !f_run.hypotheses.is_empty(),
        "expected at least one hypothesis on foundry fixture"
    );
    let f_id = f_run.hypotheses[0].id.clone();

    let (v_run, _, _) = scan::scan_with(vyper_dir.path(), FrameworkChoice::Vyper, 50, true)
        .expect("scan vyper hyp fixture");
    assert!(
        !v_run.hypotheses.is_empty(),
        "expected at least one hypothesis on vyper fixture"
    );
    let v_id = v_run.hypotheses[0].id.clone();

    let f_emit = tempdir().unwrap();
    let f_conf = confirm(ConfirmArgs {
        id: f_id.clone(),
        program: foundry_dir.path().to_path_buf(),
        so: None,
        emit: f_emit.path().to_path_buf(),
        location: Location::Local,
        budget: 50,
        experimental: true,
        emit_only: true,
    })
    .expect("foundry confirm emit_only");
    assert_eq!(f_conf.status, ConfirmStatus::Unconfirmed);
    assert_eq!(f_conf.reason, Some(UnconfirmedReason::NoSuitableTest));
    assert!(f_emit.path().join("SuspectConfirm.t.sol").is_file());

    let v_emit = tempdir().unwrap();
    let v_conf = confirm(ConfirmArgs {
        id: v_id.clone(),
        program: vyper_dir.path().to_path_buf(),
        so: None,
        emit: v_emit.path().to_path_buf(),
        location: Location::Local,
        budget: 50,
        experimental: true,
        emit_only: true,
    })
    .expect("vyper confirm emit_only");
    assert_eq!(v_conf.status, ConfirmStatus::Unconfirmed);
    assert_eq!(v_conf.reason, Some(UnconfirmedReason::NoSuitableTest));
    assert!(v_emit.path().join("test_suspect_confirm.py").is_file());

    let v_falsify = tempdir().unwrap();
    falsify::emit(&v_run, Framework::Vyper, &v_id, v_falsify.path()).expect("vyper falsify emit");
    let py_text =
        fs::read_to_string(v_falsify.path().join("test_falsify.py")).expect("read test_falsify.py");
    assert!(
        py_text.contains(&v_id),
        "test_falsify.py must cite hypothesis id"
    );
    assert!(
        py_text.contains("boa"),
        "test_falsify.py must reference titanoboa"
    );

    let empty_path = tempdir().unwrap();
    let nonexec_path = tempdir().unwrap();
    #[cfg(windows)]
    let (forge_stub, mox_stub) = ("forge.exe", "mox.exe");
    #[cfg(not(windows))]
    let (forge_stub, mox_stub) = ("forge", "mox");
    fs::write(
        nonexec_path.path().join(forge_stub),
        "#!/bin/sh
",
    )
    .unwrap();
    fs::write(
        nonexec_path.path().join(mox_stub),
        "#!/bin/sh
",
    )
    .unwrap();

    for (prog, hyp_id, bin_name) in [
        (foundry_dir.path(), f_id.as_str(), "forge"),
        (vyper_dir.path(), v_id.as_str(), "mox"),
    ] {
        let out_not_found = Command::new(suspect_bin())
            .env("PATH", empty_path.path())
            .args([
                "confirm",
                hyp_id,
                "--program",
                &prog.display().to_string(),
                "--emit",
                &tempdir().unwrap().path().display().to_string(),
                "--location",
                "local",
                "--experimental",
            ])
            .output()
            .expect("run confirm with empty PATH");
        let nf_doc: Value = serde_json::from_slice(&out_not_found.stdout).expect("confirm json");
        assert!(
            nf_doc["note"]
                .as_str()
                .unwrap_or("")
                .contains(&format!("{bin_name} binary not found on PATH")),
            "expected NotFound note for {bin_name}, got: {nf_doc}"
        );

        let out_perm = Command::new(suspect_bin())
            .env("PATH", nonexec_path.path())
            .args([
                "confirm",
                hyp_id,
                "--program",
                &prog.display().to_string(),
                "--emit",
                &tempdir().unwrap().path().display().to_string(),
                "--location",
                "local",
                "--experimental",
            ])
            .output()
            .expect("run confirm with non-exec binary on PATH");
        let perm_doc: Value = serde_json::from_slice(&out_perm.stdout).expect("confirm json");
        assert!(
            perm_doc["note"]
                .as_str()
                .unwrap_or("")
                .contains("failed to invoke"),
            "expected non-NotFound invoke failure note for {bin_name}, got: {perm_doc}"
        );
    }

    let mcp_emit = tempdir().unwrap();
    let reqs = [
        json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {
                "name": "suspect_scan",
                "arguments": {
                    "target": foundry_dir.path().display().to_string(),
                    "framework": "foundry",
                    "experimental": true,
                    "format": "json"
                }
            }
        })
        .to_string(),
        json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {
                "name": "suspect_confirm",
                "arguments": {
                    "id": f_id,
                    "program": foundry_dir.path().display().to_string(),
                    "emit": mcp_emit.path().display().to_string(),
                    "location": "local",
                    "emit_only": true
                }
            }
        })
        .to_string(),
    ];
    let refs: Vec<&str> = reqs.iter().map(String::as_str).collect();
    let resps = send_mcp(&refs);
    assert_eq!(resps.len(), 2);
    let scan_txt = resps[0]["result"]["content"][0]["text"].as_str().unwrap();
    let scan_doc: Value = serde_json::from_str(scan_txt).expect("valid suspect_scan json");
    assert_eq!(scan_doc["schema"], "suspect.run/v1");
    assert!(!scan_doc["hypotheses"].as_array().unwrap().is_empty());

    let conf_txt = resps[1]["result"]["content"][0]["text"].as_str().unwrap();
    let conf_doc: Value = serde_json::from_str(conf_txt).expect("valid suspect_confirm json");
    assert_eq!(conf_doc["schema"], "suspect.confirm/v1");
    assert_eq!(conf_doc["status"], "unconfirmed");
}
