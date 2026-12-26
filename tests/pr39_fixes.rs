use suspect::frontend::{cosmwasm, foundry, move_lang, vyper};
use suspect::map;

#[test]
fn solidity_if_revert_polarity() {
    let src = r#"
contract Vault {
    address public owner;
    address public admin;
    bool public paused;
    uint256 public total;

    function onlyOwnerWithdraw() external {
        if (msg.sender != owner) revert();
        total = 0;
    }

    function andRevertEscape() external {
        if (msg.sender != owner && msg.sender != admin) revert();
        total = 1;
    }

    function orRevertEnforcesBoth() external {
        if (msg.sender != owner || paused) revert();
        total = 2;
    }
}
"#;
    let prog = foundry::parse_files(&[("src/Vault.sol".into(), src.into())], None);
    let m = map::build(&prog);
    let rendered = map::text(&m);

    let only_owner = m
        .instructions
        .iter()
        .find(|i| i.name == "onlyOwnerWithdraw")
        .expect("onlyOwnerWithdraw");
    let only_owner_self = only_owner
        .accounts
        .iter()
        .find(|a| a.name == "self")
        .expect("self");
    assert!(
        !only_owner_self
            .guards
            .iter()
            .any(|g| g.detail.contains("msg_sender != self.owner")),
        "39.3: if (msg.sender != owner) revert() must not print raw rejection condition !=; got guards: {:?}",
        only_owner_self.guards
    );
    assert!(
        only_owner_self
            .constraints
            .iter()
            .any(|c| c.detail.contains("self.owner == msg_sender.key()")),
        "39.3: if (msg.sender != owner) revert() must enforce self.owner == msg_sender.key(); got: {:?}\n{rendered}",
        only_owner_self.constraints
    );
    assert!(
        !rendered.contains("guard: msg_sender != self.owner"),
        "39.3: rendered map must not print guard: msg_sender != self.owner:\n{rendered}"
    );
    assert!(
        rendered.contains("msg_sender == self.owner"),
        "39.3: rendered map must print enforced msg_sender == self.owner:\n{rendered}"
    );

    let and_rev = m
        .instructions
        .iter()
        .find(|i| i.name == "andRevertEscape")
        .expect("andRevertEscape");
    let and_rev_self = and_rev
        .accounts
        .iter()
        .find(|a| a.name == "self")
        .expect("self");
    assert!(
        !and_rev_self
            .constraints
            .iter()
            .any(|c| c.detail.contains("self.owner == msg_sender.key()")
                || c.detail.contains("self.admin == msg_sender.key()")),
        "39.3: if (a && b) revert() enforces neither side alone; got: {:?}",
        and_rev_self.constraints
    );

    let or_rev = m
        .instructions
        .iter()
        .find(|i| i.name == "orRevertEnforcesBoth")
        .expect("orRevertEnforcesBoth");
    let or_rev_self = or_rev
        .accounts
        .iter()
        .find(|a| a.name == "self")
        .expect("self");
    assert!(
        or_rev_self
            .constraints
            .iter()
            .any(|c| c.detail.contains("self.owner == msg_sender.key()")),
        "39.3: if (msg.sender != owner || paused) revert() must enforce self.owner == msg_sender.key(); got: {:?}",
        or_rev_self.constraints
    );
    assert!(
        !or_rev_self
            .constraints
            .iter()
            .any(|c| c.detail.contains("self.paused == msg_sender.key()")),
        "39.3: if (msg.sender != owner || paused) revert() must not bind paused to msg_sender; got: {:?}",
        or_rev_self.constraints
    );
    assert!(
        or_rev_self
            .guards
            .iter()
            .any(|g| g.detail.contains("!self.paused") || g.detail.contains("! self.paused")),
        "39.3: if (msg.sender != owner || paused) revert() must also enforce !self.paused; got guards: {:?}",
        or_rev_self.guards
    );
}

#[test]
fn foundry_or_condition_no_false_binding() {
    let src = r#"
contract Gate {
    address public owner;
    bool public isOpen;
    uint256 public total;

    function act() external {
        require(msg.sender == owner || isOpen);
        total = 1;
    }
}
"#;
    let prog = foundry::parse_files(&[("src/Gate.sol".into(), src.into())], None);
    let m = map::build(&prog);
    let act = m
        .instructions
        .iter()
        .find(|i| i.name == "act")
        .expect("act");
    let rendered = map::text(&m);
    let self_acc = act
        .accounts
        .iter()
        .find(|a| a.name == "self")
        .expect("self");
    assert!(
        !rendered.contains("self.isOpen == msg_sender.key()"),
        "39.4: rendered map must not print self.isOpen == msg_sender.key():\n{rendered}"
    );
    assert!(
        !self_acc
            .constraints
            .iter()
            .any(|c| c.detail.contains("self.isOpen == msg_sender.key()")),
        "39.4: require(msg.sender == owner || isOpen) must not print self.isOpen == msg_sender.key(); got: {:?}",
        self_acc.constraints
    );
    assert!(
        !self_acc
            .constraints
            .iter()
            .any(|c| c.detail.contains("self.owner == msg_sender.key()")),
        "39.4: require(msg.sender == owner || isOpen) does not enforce self.owner == msg_sender.key() when isOpen is true; got: {:?}",
        self_acc.constraints
    );
}

#[test]
fn vyper_or_condition_no_false_binding() {
    let src = r#"
owner: public(address)
is_killed: public(bool)
total: public(uint256)

@external
def act():
    assert not self.is_killed or msg.sender == self.owner
    self.total = 1
"#;
    let prog = vyper::parse_files(&[("contracts/Gate.vy".into(), src.into())], None);
    let m = map::build(&prog);
    let act = m
        .instructions
        .iter()
        .find(|i| i.name == "act")
        .expect("act");
    let rendered = map::text(&m);
    let self_acc = act
        .accounts
        .iter()
        .find(|a| a.name == "self")
        .expect("self");
    assert!(
        !rendered.contains("self.is_killed == msg_sender.key()"),
        "39.4: rendered map must not print self.is_killed == msg_sender.key():\n{rendered}"
    );
    assert!(
        !self_acc
            .constraints
            .iter()
            .any(|c| c.detail.contains("self.is_killed == msg_sender.key()")),
        "39.4: Vyper assert not self.is_killed or msg.sender == self.owner must not print self.is_killed == msg_sender.key(); got: {:?}",
        self_acc.constraints
    );
    assert!(
        !self_acc
            .constraints
            .iter()
            .any(|c| c.detail.contains("self.owner == msg_sender.key()")),
        "39.4: Vyper assert not self.is_killed or msg.sender == self.owner does not enforce self.owner == msg_sender.key(); got: {:?}",
        self_acc.constraints
    );
}

#[test]
fn foundry_unresolved_lowercase_external_call_emits_unknown() {
    let src = r#"
interface IBank {
    function pay(address to) external;
}

contract Payer {
    IBank public bank;
    uint256[] public items;

    function run(address to) external {
        bytes memory data = abi.encode(to);
        items.push(data.length);
        bank.pay(to);
    }
}
"#;
    let prog = foundry::parse_files(&[("src/Payer.sol".into(), src.into())], None);
    let run = prog
        .entry_points
        .iter()
        .find(|e| e.name == "run")
        .expect("run");
    assert!(
        run.unknowns.iter().any(|u| u.reason.contains("bank.pay")),
        "39.5: bank.pay(to) must emit an Unknown; got: {:?}",
        run.unknowns
    );
    assert!(
        !run.unknowns.iter().any(|u| u.reason.contains("abi.encode")),
        "39.5: abi.encode must not emit an Unknown; got: {:?}",
        run.unknowns
    );
    assert!(
        !run.unknowns.iter().any(|u| u.reason.contains("items.push")),
        "39.5: items.push must not emit an Unknown; got: {:?}",
        run.unknowns
    );
}

#[test]
fn move_std_modules_resolved_by_full_address() {
    let src = r#"
module demo::app {
    use std::vector;
    use sui::coin;
    use demo::math;
    use demo::pricing;

    struct State has key {
        id: UID,
        val: u64,
    }

    public entry fun run(s: &mut State, n: u64) {
        let v = vector::empty<u64>();
        vector::push_back(&mut v, n);
        let _ = coin::zero<SUI>();
        let a = demo::math::weird(n);
        let b = math::weird(n);
        let c = pricing::weird(n);
        s.val = a + b + c;
    }
}
"#;
    let prog = move_lang::parse_files(&[("sources/app.move".into(), src.into())], None);
    let run = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("run"))
        .expect("run");
    assert!(
        run.unknowns
            .iter()
            .any(|u| u.reason.contains("demo::math::weird")),
        "39.6: demo::math::weird(n) must emit Unknown; got: {:?}",
        run.unknowns
    );
    assert!(
        run.unknowns
            .iter()
            .any(|u| u.reason.contains("pricing::weird")),
        "39.6: pricing::weird(n) must emit Unknown; got: {:?}",
        run.unknowns
    );
    assert!(
        !run.unknowns.iter().any(|u| u.reason.contains("vector::")),
        "39.6: std::vector must not emit Unknown; got: {:?}",
        run.unknowns
    );
    assert!(
        !run.unknowns.iter().any(|u| u.reason.contains("coin::")),
        "39.6: sui::coin must not emit Unknown; got: {:?}",
        run.unknowns
    );
}

#[test]
fn vyper_docstring_import_is_not_false_unknown() {
    let src = r#"
"""
@title Example
import not_a_real_import
from fake_pkg import nothing
"""

owner: public(address)

@external
def set_owner(new_owner: address):
    assert msg.sender == self.owner
    self.owner = new_owner
"#;
    let prog = vyper::parse_files(&[("contracts/Doc.vy".into(), src.into())], None);
    assert!(
        !prog
            .unknowns
            .iter()
            .any(|u| u.reason.contains("imported Vyper module not resolved")),
        "39.7: import line inside triple-quoted docstring must not emit unresolved import; got: {:?}",
        prog.unknowns
    );

    let real_import_src = r#"
import real_mod

owner: public(address)

@external
def set_owner(new_owner: address):
    assert msg.sender == self.owner
    self.owner = new_owner
"#;
    let prog2 = vyper::parse_files(
        &[("contracts/Real.vy".into(), real_import_src.into())],
        None,
    );
    assert!(
        prog2
            .unknowns
            .iter()
            .any(|u| u.reason.contains("imported Vyper module not resolved")),
        "39.7: real import outside docstring must still emit unresolved import; got: {:?}",
        prog2.unknowns
    );
}

#[test]
fn cosmwasm_std_from_json_not_unresolved_helper() {
    let src = r#"
use cosmwasm_std::{entry_point, from_json, Binary, DepsMut, Env, MessageInfo, Response, StdResult};

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, _info: MessageInfo, msg: Binary) -> StdResult<Response> {
    let _parsed: u64 = from_json(&msg)?;
    let _x = mystery_helper(deps)?;
    Ok(Response::new())
}
"#;
    let prog = cosmwasm::parse_files(&[("src/contract.rs".into(), src.into())], None);
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name == "execute")
        .expect("execute");
    assert!(
        !ep.unknowns
            .iter()
            .any(|u| u.reason.contains("unresolved helper call `from_json`")),
        "39.7: from_json imported from cosmwasm_std must not be flagged as unresolved helper; got: {:?}",
        ep.unknowns
    );
    assert!(
        ep.unknowns
            .iter()
            .any(|u| u.reason.contains("unresolved helper call `mystery_helper`")),
        "39.7: genuine unresolved helper mystery_helper must still be flagged; got: {:?}",
        ep.unknowns
    );
}

#[test]
fn cosmwasm_cfg_attr_entry_point_with_trailing_attr() {
    let src = r#"
use cosmwasm_std::{entry_point, DepsMut, Env, MessageInfo, Response, StdResult};

#[cfg_attr(not(feature = "library"), entry_point, allow(dead_code))]
pub fn execute(_deps: DepsMut, _env: Env, _info: MessageInfo, _msg: u64) -> StdResult<Response> {
    Ok(Response::new())
}
"#;
    let prog = cosmwasm::parse_files(&[("src/contract.rs".into(), src.into())], None);
    let m = map::build(&prog);
    assert_eq!(
        m.instructions.len(),
        1,
        "39.8: cfg_attr with trailing allow(dead_code) must be recognized as entry_point; got {:?}",
        m.instructions
    );
    assert_eq!(m.instructions[0].name, "execute");
}
