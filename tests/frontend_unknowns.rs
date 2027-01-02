#![cfg(feature = "experimental")]

use suspect::ir::Framework;
use suspect::map;
use suspect::scan::{FrameworkChoice, scan};

fn write_temp_project(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
    let dir =
        std::env::temp_dir().join(format!("suspect_unknowns_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (rel, body) in files {
        let p = dir.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).expect("create parent dirs");
        }
        std::fs::write(p, body).expect("write file");
    }
    dir
}

#[test]
fn solidity_unresolved_only_modifier_emits_unknown_and_never_invents_msg_sender() {
    let sol = r#"
// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

contract Vault {
    address public owner;

    function drain(address payable to, uint256 amount) external onlyNonExistent {
        (bool ok, ) = to.call{value: amount}("");
        require(ok);
    }
}
"#;
    let dir = write_temp_project(
        "sol_unresolved_only",
        &[
            (
                "foundry.toml",
                "[profile.default]
",
            ),
            ("src/Vault.sol", sol),
        ],
    );
    let (_run, prog, _warnings) = scan(&dir, FrameworkChoice::Solidity, 0).expect("scan");
    let m = map::build(&prog);
    let rendered = map::text(&m);
    let _ = std::fs::remove_dir_all(&dir);

    let reasons: Vec<&str> = prog.all_unknowns().map(|u| u.reason.as_str()).collect();
    assert!(
        reasons
            .iter()
            .any(|r| r.contains("unresolved modifier") && r.contains("onlyNonExistent")),
        "expected unresolved modifier Unknown, got: {reasons:?}"
    );
    assert!(!rendered.contains("checks msg_sender"), "{rendered}");
    let drain = m
        .instructions
        .iter()
        .find(|i| i.name == "drain")
        .expect("drain instruction");
    assert!(
        !drain.accounts.iter().any(|a| a.name == "msg_sender"),
        "must not invent msg_sender signer: {rendered}"
    );
    assert!(
        drain.signers.is_empty() && drain.no_signer.is_none(),
        "an unread modifier is neither a caller check nor proof that there is none: {rendered}"
    );
}

#[test]
fn solidity_resolved_lock_modifier_does_not_invent_msg_sender() {
    let sol = r#"
// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

contract PositionManager {
    bool public locked;

    modifier onlyIfPoolManagerLocked() {
        require(locked, "not locked");
        _;
    }

    function sweep(address payable to, uint256 amount) external onlyIfPoolManagerLocked {
        (bool ok, ) = to.call{value: amount}("");
        require(ok);
    }
}
"#;
    let dir = write_temp_project(
        "sol_lock_mod",
        &[
            (
                "foundry.toml",
                "[profile.default]
",
            ),
            ("src/PositionManager.sol", sol),
        ],
    );
    let (_run, prog, _warnings) = scan(&dir, FrameworkChoice::Solidity, 0).expect("scan");
    let m = map::build(&prog);
    let rendered = map::text(&m);
    let _ = std::fs::remove_dir_all(&dir);

    assert!(!rendered.contains("checks msg_sender"), "{rendered}");
    let sweep = m
        .instructions
        .iter()
        .find(|i| i.name == "sweep")
        .expect("sweep instruction");
    assert!(
        !sweep.accounts.iter().any(|a| a.name == "msg_sender"),
        "lock modifier must not invent msg_sender: {rendered}"
    );
    assert!(
        sweep.no_signer.is_some(),
        "lock modifier must not suppress no_signer: {rendered}"
    );
}

#[test]
fn solidity_resolved_only_owner_still_reports_real_binding() {
    let sol = r#"
// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

contract OwnedVault {
    address public owner;
    uint256 public fee;

    modifier onlyOwner() {
        require(msg.sender == owner, "not owner");
        _;
    }

    function setFee(uint256 f) external onlyOwner {
        fee = f;
    }
}
"#;
    let dir = write_temp_project(
        "sol_real_only_owner",
        &[
            (
                "foundry.toml",
                "[profile.default]
",
            ),
            ("src/OwnedVault.sol", sol),
        ],
    );
    let (_run, prog, _warnings) = scan(&dir, FrameworkChoice::Solidity, 0).expect("scan");
    let m = map::build(&prog);
    let rendered = map::text(&m);
    let _ = std::fs::remove_dir_all(&dir);

    assert!(
        rendered.contains("self.owner == msg_sender.key()"),
        "{rendered}"
    );
    let set_fee = m
        .instructions
        .iter()
        .find(|i| i.name == "setFee")
        .expect("setFee");
    assert!(set_fee.accounts.iter().any(|a| a.name == "msg_sender"));
    assert_eq!(prog.all_unknowns().count(), 0);
}

#[test]
fn foundry_reports_unknowns_for_assembly_using_and_unresolved_base() {
    let sol = r#"
// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

contract Child is ExternalBase {
    using SafeMath for uint256;
    uint256 public x;

    function poke() external {
        assembly {
            sstore(0, 1)
        }
        x = 1;
    }
}
"#;
    let dir = write_temp_project(
        "sol_unknowns",
        &[
            (
                "foundry.toml",
                "[profile.default]
",
            ),
            ("src/Child.sol", sol),
        ],
    );
    let (_run, prog, _warnings) = scan(&dir, FrameworkChoice::Solidity, 0).expect("scan");
    let _ = std::fs::remove_dir_all(&dir);

    let reasons: Vec<&str> = prog.all_unknowns().map(|u| u.reason.as_str()).collect();
    assert!(
        reasons
            .iter()
            .any(|r| r.contains("unresolved base contract"))
    );
    assert!(reasons.iter().any(|r| r.contains("library attachment")));
    assert!(reasons.iter().any(|r| r.contains("inline assembly")));
}

#[test]
fn vyper_reports_unknowns_for_imports_raw_call_and_unsafe_math() {
    let vy = r#"
from ethereum.ercs import IERC20

owner: public(address)

@external
def run(target: address, amt: uint256):
    x: uint256 = unsafe_add(amt, 1)
    raw_call(target, b"", value=x)
"#;
    let dir = write_temp_project("vy_unknowns", &[("contracts/Vault.vy", vy)]);
    let (_run, prog, _warnings) = scan(&dir, FrameworkChoice::Vyper, 0).expect("scan");
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(prog.framework, Framework::Vyper);
    let reasons: Vec<&str> = prog.all_unknowns().map(|u| u.reason.as_str()).collect();
    assert!(reasons.iter().any(|r| r.contains("imported Vyper module")));
    assert!(reasons.iter().any(|r| r.contains("raw_call")));
    assert!(reasons.iter().any(|r| r.contains("unsafe_*")));
}

#[test]
fn move_reports_unknowns_for_cross_module_calls() {
    let mv = r#"
module demo::vault {
    struct Vault has key {
        admin: address,
        balance: u64,
    }

    public entry fun withdraw(v: &mut Vault, amt: u64) {
        external_auth::verify_caller(v);
        v.balance = v.balance - amt;
    }
}
"#;
    let dir = write_temp_project(
        "mv_unknowns",
        &[
            ("Move.toml", "[package]\nname = \"demo\"\n"),
            ("sources/vault.move", mv),
        ],
    );
    let (_run, prog, _warnings) = scan(&dir, FrameworkChoice::Move, 0).expect("scan");
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(prog.framework, Framework::Move);
    let reasons: Vec<&str> = prog.all_unknowns().map(|u| u.reason.as_str()).collect();
    assert!(
        reasons
            .iter()
            .any(|r| r.contains("cross-module call") && r.contains("external_auth::verify_caller")),
        "{reasons:?}"
    );
}

#[test]
fn cosmwasm_recognizes_cfg_attr_entry_point_and_warns_on_zero_entry_points() {
    let cw = r#"
use cosmwasm_std::{entry_point, CosmosMsg, DepsMut, Env, MessageInfo, Response, StdResult, WasmMsg};

#[cfg_attr(not(feature = "library"), entry_point)]
pub fn execute(deps: DepsMut, _env: Env, _info: MessageInfo, _msg: ()) -> StdResult<Response> {
    let _ = external_helper(deps);
    let msg = CosmosMsg::Wasm(WasmMsg::Execute {
        contract_addr: "addr".into(),
        msg: Default::default(),
        funds: vec![],
    });
    Ok(Response::new().add_message(msg))
}
"#;
    let cargo = "[package]\nname = \"cw_demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\ncosmwasm-std = \"1\"\n";
    let dir = write_temp_project(
        "cw_cfg_attr",
        &[("Cargo.toml", cargo), ("src/contract.rs", cw)],
    );
    let (_run, prog, _warnings) = scan(&dir, FrameworkChoice::Cosmwasm, 0).expect("scan");
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(prog.entry_points.len(), 1);
    let reasons: Vec<&str> = prog.all_unknowns().map(|u| u.reason.as_str()).collect();
    assert!(reasons.iter().any(|r| r.contains("unresolved helper call")));
    assert!(
        reasons
            .iter()
            .any(|r| r.contains("dynamic CosmWasm message"))
    );

    let empty_cw = "pub fn helper_only() -> u64 { 42 }
";
    let empty_dir = write_temp_project(
        "cw_empty",
        &[("Cargo.toml", cargo), ("src/lib.rs", empty_cw)],
    );
    let (_run2, prog2, warnings2) = scan(&empty_dir, FrameworkChoice::Cosmwasm, 0).expect("scan");
    let _ = std::fs::remove_dir_all(&empty_dir);

    assert_eq!(prog2.entry_points.len(), 0);
    assert!(
        prog2
            .all_unknowns()
            .any(|u| u.reason.contains("no CosmWasm entry points found"))
    );
    assert!(
        warnings2
            .iter()
            .any(|(_, w)| w.contains("no entry points found"))
    );
}
