#![cfg(feature = "experimental")]

use suspect::frontend::foundry;
use suspect::map::{self, InstructionMap};

fn instruction(source: &str, name: &str) -> InstructionMap {
    let program = foundry::parse_files(&[("src/A.sol".into(), source.into())], None);
    map::build(&program)
        .instructions
        .into_iter()
        .find(|i| i.name.ends_with(name))
        .unwrap()
}

fn contract(items: &str, body: &str) -> InstructionMap {
    instruction(
        &format!(
            "contract A {{
                address owner;
                IERC20 token;
                mapping(address => mapping(address => bool)) isAuthorized;
                mapping(address => uint256) balances;
                {items}
                function pay(address onBehalf, bool c) external {{ {body} token.transfer(onBehalf, 1); }}
            }}"
        ),
        "pay",
    )
}

fn unresolved_caller_checks(ins: &InstructionMap) -> Vec<&str> {
    ins.unresolved
        .iter()
        .filter_map(|gap| gap.reason.strip_prefix("caller check not resolved: "))
        .collect()
}

fn relations(ins: &InstructionMap) -> Vec<String> {
    ins.accounts
        .iter()
        .flat_map(|a| &a.constraints)
        .map(|c| c.detail.clone())
        .collect()
}

const IS_SENDER_AUTHORIZED: &str =
    "function _isSenderAuthorized(address who) internal view returns (bool) {
    return msg.sender == who || isAuthorized[who][msg.sender];
}";

#[test]
fn row_h_a_required_helper_that_reads_the_caller_is_unresolved_and_not_no_signer() {
    for check in [
        "require(_isSenderAuthorized(onBehalf), \"no\");",
        "if (!_isSenderAuthorized(onBehalf)) revert();",
        "require(onBehalf != address(0) && _isSenderAuthorized(onBehalf));",
    ] {
        let ins = contract(IS_SENDER_AUTHORIZED, check);
        assert!(ins.no_signer.is_none(), "{check}");
        let named = unresolved_caller_checks(&ins);
        assert_eq!(named.len(), 1, "{check}: {:?}", ins.unresolved);
        assert!(
            named[0].contains("_isSenderAuthorized(onBehalf)"),
            "{named:?}"
        );
    }
}

#[test]
fn row_h_twin_a_helper_that_never_reads_the_caller_leaves_no_signer() {
    let ins = contract(
        "function _isSet(address who) internal view returns (bool) { return who != address(0); }",
        "require(_isSet(onBehalf), \"no\");",
    );
    assert!(ins.no_signer.is_some());
    assert!(unresolved_caller_checks(&ins).is_empty());
}

#[test]
fn row_h_twin_a_caller_check_that_another_condition_can_replace_leaves_no_signer() {
    let ins = contract(
        IS_SENDER_AUTHORIZED,
        "require(c || _isSenderAuthorized(onBehalf));",
    );
    assert!(ins.no_signer.is_some());
}

fn access_control(check: &str) -> InstructionMap {
    instruction(
        &format!(
            "contract Context {{ function _msgSender() internal view returns (address) {{ return msg.sender; }} }}
             contract AccessControl is Context {{
                mapping(bytes32 => mapping(address => bool)) roles;
                modifier onlyRole(bytes32 role) {{ _checkRole(role); _; }}
                function hasRole(bytes32 role, address account) public view returns (bool) {{ return roles[role][account]; }}
                function _checkRole(bytes32 role) internal view {{ {check} }}
                function _checkRole(bytes32 role, address account) internal view {{
                    if (!hasRole(role, account)) {{ revert Unauthorized(account, role); }}
                }}
             }}
             contract Payout is AccessControl {{
                IERC20 token;
                function pay(address to) external onlyRole(0x00) {{ token.transfer(to, 1); }}
             }}"
        ),
        "pay",
    )
}

#[test]
fn row_i_a_role_checked_through_an_overload_is_unresolved_and_not_no_signer() {
    let ins = access_control("_checkRole(role, _msgSender());");
    assert!(ins.no_signer.is_none());
    assert_eq!(
        unresolved_caller_checks(&ins),
        ["_checkRole(role, _msgSender())"]
    );
}

#[test]
fn row_i_twin_a_role_check_on_a_fixed_account_leaves_no_signer() {
    let ins = access_control("_checkRole(role, address(this));");
    assert!(ins.no_signer.is_some());
    assert!(unresolved_caller_checks(&ins).is_empty());
}

#[test]
fn row_j_a_lookup_by_the_caller_is_not_an_equality_with_the_caller() {
    for check in [
        "require(c != isAuthorized[msg.sender][onBehalf]);",
        "require(isAuthorized[onBehalf][msg.sender]);",
        "require(balances[msg.sender] >= 1);",
    ] {
        let ins = contract("", check);
        let claimed: Vec<String> = relations(&ins)
            .into_iter()
            .filter(|r| r.contains("== msg_sender.key()"))
            .collect();
        assert!(claimed.is_empty(), "{check}: {claimed:?}");
        assert!(
            ins.accounts
                .iter()
                .flat_map(|a| &a.guards)
                .any(|g| g.detail.contains("msg_sender")),
            "{check}: the real check is still listed"
        );
    }
}

#[test]
fn row_j_twin_an_owner_compared_with_the_caller_is_that_equality() {
    let ins = contract("", "require(msg.sender == owner);");
    assert!(relations(&ins).contains(&"constraint = self.owner == msg_sender.key()".to_string()));
}

fn wrapped(modifier: &str) -> InstructionMap {
    instruction(
        &format!(
            "contract A {{
                address owner;
                IERC20 token;
                mapping(address => mapping(address => bool)) isAuthorized;
                {IS_SENDER_AUTHORIZED}
                modifier wrapped(address who) {{ {modifier} }}
                function _fallback() internal {{ delete owner; }}
                function pay(address to) external wrapped(to) {{ token.transfer(to, 1); }}
            }}"
        ),
        "pay",
    )
}

#[test]
fn row_k_a_body_that_runs_only_for_the_admin_is_unresolved_and_not_no_signer() {
    for modifier in [
        "if (msg.sender == owner) { _; } else { _fallback(); }",
        "if (msg.sender != owner) { _fallback(); } else { _; }",
        "if (_isSenderAuthorized(who)) { _; }",
    ] {
        let ins = wrapped(modifier);
        assert!(ins.no_signer.is_none(), "{modifier}");
        assert_eq!(unresolved_caller_checks(&ins).len(), 1, "{modifier}");
    }
}

#[test]
fn row_k_twin_a_body_that_runs_on_another_condition_leaves_no_signer() {
    for modifier in [
        "if (who != owner) { _; } else { _fallback(); }",
        "if (msg.sender == owner) { _fallback(); } _;",
        "_;",
    ] {
        let ins = wrapped(modifier);
        assert!(ins.no_signer.is_some(), "{modifier}");
    }
}

#[test]
fn row_l_a_caller_check_on_one_path_does_not_hide_a_missing_signer() {
    for body in [
        "if (c) { require(msg.sender == owner); }",
        "if (c) { return; } require(msg.sender == owner);",
        "if (c) { balances[msg.sender] = 0; }",
        "if (c) { require(_isSenderAuthorized(onBehalf)); }",
    ] {
        let ins = contract(IS_SENDER_AUTHORIZED, body);
        assert!(ins.no_signer.is_some(), "{body}");
    }
}

#[test]
fn row_l_twin_the_same_check_on_every_path_is_a_signer_check() {
    for body in [
        "require(msg.sender == owner);",
        "if (c) { require(msg.sender == owner); } else { require(msg.sender == owner); }",
        "balances[msg.sender] = 0;",
    ] {
        let ins = contract("", body);
        assert!(ins.no_signer.is_none(), "{body}");
        assert!(unresolved_caller_checks(&ins).is_empty(), "{body}");
    }
}

#[test]
fn a_modifier_that_is_not_in_the_tree_leaves_the_caller_check_unresolved() {
    let ins = instruction(
        "contract A is Base { IERC20 token; function pay(address to) external onlyOwner { token.transfer(to, 1); } }",
        "pay",
    );
    assert!(ins.no_signer.is_none());
    assert!(
        ins.unresolved
            .iter()
            .any(|g| g.reason.contains("onlyOwner"))
    );
}

#[test]
fn a_helper_that_is_not_in_the_tree_leaves_the_caller_check_unresolved() {
    let ins = instruction(
        "contract A is Base { IERC20 token; function pay(address to) external { _checkOwner(); token.transfer(to, 1); } }",
        "pay",
    );
    assert!(ins.no_signer.is_none());
    assert_eq!(unresolved_caller_checks(&ins), ["_checkOwner()"]);
}

#[test]
fn an_outside_call_that_is_given_the_caller_is_unresolved_unless_it_pays_the_caller() {
    let asks = contract("", "registry.check(msg.sender, onBehalf);");
    assert!(asks.no_signer.is_none());
    assert_eq!(
        unresolved_caller_checks(&asks),
        ["registry.check(msg.sender, onBehalf)"]
    );
    let pays = contract("", "token.transfer(msg.sender, 1);");
    assert!(pays.no_signer.is_some());
}

fn vyper_relations(check: &str) -> Vec<String> {
    let source = format!(
        "owner: address
minters: HashMap[address, bool]
balances: HashMap[address, uint256]

@external
def go(amount: uint256):
    {check}
    self.balances[msg.sender] = amount
"
    );
    let program = suspect::frontend::vyper::parse_files(&[("src/a.vy".into(), source)], None);
    map::build(&program)
        .instructions
        .iter()
        .flat_map(relations)
        .filter(|r| r.contains("== msg_sender.key()"))
        .collect()
}

#[test]
fn row_j_in_vyper_a_lookup_by_the_caller_is_not_an_equality_with_the_caller() {
    for check in [
        "assert self.minters[msg.sender]",
        "assert self.balances[msg.sender] >= amount",
        "assert self.balances[msg.sender] == amount",
    ] {
        assert!(vyper_relations(check).is_empty(), "{check}");
    }
    assert_eq!(
        vyper_relations("assert msg.sender == self.owner"),
        ["constraint = self.owner == msg_sender.key()"]
    );
}

const HELPERS: &str = "
    function _reads() internal view returns (bool) { return msg.sender == owner; }
    function reads() public view returns (bool) { return msg.sender == owner; }
    function _deep() internal view returns (bool) { return _deeper(); }
    function _deeper() internal view returns (bool) { return _reads(); }
    function rejects() public view { if (msg.sender != owner) revert(); }
    function rejectsDeep() public view { rejects(); }
    function silent() public view returns (uint256) { return balances[msg.sender]; }
    function _given(address who) internal view { require(who == owner); }
    function _kept(address who) internal view returns (bool) { return balances[who] == 1; }
    function _keeps(address who) internal { balances[who] = 1; }
    function _shadowed() internal view returns (bool) { uint256 reads = 1; return reads == 1; }
    modifier either() { if (msg.sender == owner) { _; } else { revert(); } }
    modifier both() { if (msg.sender == owner) { _; } else { _; } }
    modifier short() { if (msg.sender == owner) _; }
    modifier other() { if (msg.sender == owner) { balances[owner] = 1; } else { _; } }
    modifier otherLater() { if (msg.sender == owner) { balances[owner] = 1; } else { balances[owner] = 2; _; } }
    modifier called() { if (_reads()) { _; } }
    modifier later() { require(c()); if (msg.sender == owner) { _; } }
    modifier fixedOne() { if (tx.origin == owner) { _; } }
    modifier noBody() { if (msg.sender == owner) { balances[owner] = 1; } _; }
    modifier bothSidesThenBody() { if (msg.sender == owner) { balances[owner] = 1; } else { balances[owner] = 2; } _; }
";

const CALLS: &str = "
require(_deep());
require(reads());
rejects();
rejectsDeep();
silent();
reads();
_given(msg.sender);
_keeps(msg.sender);
require(_kept(msg.sender));
if (!_kept(msg.sender)) revert();
(balances[owner]);
missing();
missing(); missing();
missing(); absent();
missing(msg.sender); rejects();
require(_shadowed());
super.missing();
Missing(owner);
new missing();
emit missing(msg.sender);
revert missing(msg.sender);
balances[owner] = 1; emit missing(msg.sender);
if (c) { emit missing(msg.sender); }
uint256(1);
registry.check(msg.sender);
registry.check(owner);
registry.of(owner).check(msg.sender);
registry.list[1].check(msg.sender);
registry.of(owner, f(1)).list[g(2)].check(msg.sender);
(registry).check(msg.sender);
registry.list[1](2).check(msg.sender);
if (c) registry.check(msg.sender);
uint256 x = registry.check(msg.sender);
uint256 y = 1 + registry.at(1).check(msg.sender);
this.registry.check(msg.sender);
Registry(owner).check(msg.sender);
token.transfer(msg.sender, 1);
abi.encode(msg.sender);
registry.abi.encode(msg.sender);
require(registry.check(msg.sender));
require(registry.check(msg.sender) || c);
missing(); registry.check(msg.sender);
address me = msg.sender; registry.check(me);
try registry.check(msg.sender) {} catch {}
try registry.check(msg.sender) {} catch { revert(); }
try registry.check(msg.sender) returns (bool ok) { require(ok); } catch {}
try registry.get(owner) returns (address a) { require(a == msg.sender); } catch { revert(); }
try registry.get(owner) returns (address a) { c = true; } catch { if (owner != msg.sender) { revert(); } }
try registry.get(owner) returns (address a) { require(a == msg.sender); } catch Error(string memory) { require(owner == msg.sender); }
try registry.get(owner) returns (address a) { require(a == msg.sender); } catch Error(string memory) { revert(); } catch { c = false; }
try registry.get(owner) returns (address a) { if (a == msg.sender) token.transfer(a, 2); } catch { c = false; }
try registry.get(owner) returns (address a) { require(a == msg.sender); } catch { token.transfer(owner, 2); }
try registry.get(owner) returns (address a) { require(a == msg.sender); } catch { return; }
try registry.get(owner) returns (address a) { require(a == owner); } catch Error(string memory) { revert(); } catch { c = false; }
try registry.get(owner) { c = true; } catch { c = false; } require(msg.sender == owner);
try registry.get(owner) { c = true; } catch { c = false; } emit paid(msg.sender);
try registry.get(owner) { emit paid(msg.sender); return; } catch { revert(); }
try registry.get{gas: 9}(owner) { require(msg.sender == owner); } catch { c = false; }
try registry.get{gas: 9}(owner) { c = true; } catch { require(msg.sender == owner); }
try registry.get{gas: 9}(owner) { require(msg.sender == owner); } catch { revert(); }
try registry.get{gas: 9}(owner) { c = true; } catch { c = false; } require(msg.sender == owner);
try token.transfer(msg.sender, 1) { c = true; } catch { c = false; }
if (c) { try registry.check(msg.sender) {} catch { revert(); } }
return registry.check(msg.sender);
assembly { if iszero(eq(caller(), sload(0))) { revert(0, 0) } }
assembly (\"memory-safe\") { if iszero(eq(caller(), sload(0))) { revert(0, 0) } }
assembly { mstore(0, 1) }
assembly { mstore(0, 1) } emit paid(caller);
if (c) { assembly { if iszero(eq(caller(), sload(0))) { revert(0, 0) } } }
";

const MODIFIERS: [&str; 10] = [
    "either",
    "both",
    "short",
    "other",
    "otherLater",
    "called",
    "later",
    "fixedOne",
    "noBody",
    "bothSidesThenBody",
];

#[test]
fn every_call_that_may_check_the_caller_is_named_as_pinned() {
    let mut all = String::new();
    let mut show = |title: &str, ins: &InstructionMap| {
        let signer = if ins.no_signer.is_some() {
            "no signer"
        } else {
            "undecided"
        };
        let named = unresolved_caller_checks(ins).join(" ; ");
        all += &format!("{title}\n    {signer}: {named}\n");
    };
    for body in CALLS.trim().lines() {
        show(body, &contract(HELPERS, body));
    }
    for modifier in MODIFIERS {
        let source = format!(
            "contract A {{
                address owner;
                IERC20 token;
                mapping(address => uint256) balances;
                {HELPERS}
                function pay(address to) external {modifier} {{ token.transfer(to, 1); }}
            }}"
        );
        show(modifier, &instruction(&source, "pay"));
    }
    let path = "tests/caller_checks.txt";
    if std::env::var("UPDATE_GOLDEN").is_ok() {
        std::fs::write(path, all).unwrap();
        return;
    }
    let pinned = std::fs::read_to_string(path).unwrap().replace('\r', "");
    assert_eq!(all, pinned, "read the drift, then run UPDATE_GOLDEN=1");
}
