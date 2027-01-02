#![cfg(feature = "experimental")]

use suspect::frontend::{cosmwasm, foundry, move_lang, vyper};
use suspect::map;

#[test]
fn vyper_extcall_args_not_treated_as_guards_minimal() {
    let src = r#"
interface IEscrow:
    def initialize(revoker: address, vault: address, recipient: address, yield_recipient: address) -> bool: nonpayable

interface IChecker:
    def verify(a: address, b: address) -> bool: view

@external
def deploy(
    escrow: address,
    vault: address,
    recipient: address,
    revoker: address,
    yield_recipient: address,
):
    assert yield_recipient != empty(address)
    assert extcall IEscrow(escrow).initialize(
        revoker,
        vault,
        recipient,
        yield_recipient,
    )

@external
def check_pair(checker: address, a: address, b: address):
    assert staticcall IChecker(checker).verify(a, b) == True
"#;
    let prog = vyper::parse_files(&[("contracts/Minimal.vy".into(), src.into())], None);
    let m = map::build(&prog);
    let rendered = map::text(&m);

    let deploy = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("deploy"))
        .expect("Minimal::deploy");
    let vault = deploy
        .accounts
        .iter()
        .find(|a| a.name == "vault")
        .expect("vault");
    assert!(
        vault.bound_to.is_empty(),
        "extcall arguments must not bind vault to other params; got {:?}\n{rendered}",
        vault.bound_to
    );
    assert!(
        !vault.guards.iter().any(|g| g.detail.contains("extcall")),
        "bare assert extcall must not be printed as a guard on vault; got {:?}\n{rendered}",
        vault.guards
    );

    let yr = deploy
        .accounts
        .iter()
        .find(|a| a.name == "yield_recipient")
        .expect("yield_recipient");
    assert!(
        yr.guards
            .iter()
            .any(|g| g.detail.contains("yield_recipient != empty(address)")),
        "real aborting condition on yield_recipient must remain; got {:?}\n{rendered}",
        yr.guards
    );
    assert!(
        !yr.bound_to
            .iter()
            .any(|b| b.account == "vault" || b.account == "recipient" || b.account == "revoker"),
        "yield_recipient must not be bound to other extcall args; got {:?}\n{rendered}",
        yr.bound_to
    );

    let deploy_ir = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("deploy"))
        .expect("Minimal::deploy ir");
    assert!(
        deploy_ir
            .unknowns
            .iter()
            .any(|u| u.reason.contains("external interface call")),
        "extcall must emit an Unknown; got {:?}",
        deploy_ir.unknowns
    );

    let check_pair = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("check_pair"))
        .expect("Minimal::check_pair");
    let a = check_pair
        .accounts
        .iter()
        .find(|acc| acc.name == "a")
        .expect("a");
    assert!(
        a.bound_to.is_empty(),
        "staticcall arguments must not bind a to b; got {:?}\n{rendered}",
        a.bound_to
    );
    assert!(
        !a.constraints
            .iter()
            .any(|c| c.detail.contains("checked(a)")),
        "staticcall argument a must not be marked checked(a); got {:?}\n{rendered}",
        a.constraints
    );
    let check_pair_ir = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("check_pair"))
        .expect("Minimal::check_pair ir");
    assert!(
        check_pair_ir
            .unknowns
            .iter()
            .any(|u| u.reason.contains("staticcall")),
        "staticcall must emit an Unknown; got {:?}",
        check_pair_ir.unknowns
    );
}

#[test]
fn vyper_deploy_erc4626_vesting_factory_fixture() {
    let src = r#"
interface IERC20:
    def balanceOf(owner: address) -> uint256: view
    def transferFrom(sender: address, receiver: address, amount: uint256) -> bool: nonpayable

interface IERC4626:
    def convertToShares(assets: uint256) -> uint256: view
    def convertToAssets(shares: uint256) -> uint256: view

interface IVestingEscrow4626:
    def initialize(
        revoker: address,
        vault: address,
        recipient: address,
        principal_assets: uint256,
        start_time: uint256,
        end_time: uint256,
        cliff_length: uint256,
        permissionless_claims: bool,
        yield_recipient: address,
    ) -> bool: nonpayable

ERC4626_TARGET: public(immutable(address))

@internal
def _validate(
    token: IERC20,
    recipient: address,
    amount: uint256,
    revoker: address,
):
    assert amount > 0
    assert recipient not in [empty(address), self, token.address, revoker]

@internal
def _fund(token: IERC20, funder: address, escrow: address, amount: uint256):
    assert extcall token.transferFrom(funder, escrow, amount, default_return_value=True)

@internal
@view
def _erc4626_funding_shares(vault: IERC4626, principal_assets: uint256) -> uint256:
    funded_shares: uint256 = staticcall vault.convertToShares(principal_assets)
    assert staticcall vault.convertToAssets(funded_shares) >= principal_assets
    return funded_shares

@external
@nonreentrant
def deploy_erc4626_vesting(
    vault: IERC20,
    recipient: address,
    principal_assets: uint256,
    max_funded_shares: uint256,
    vesting_duration: uint256,
    vesting_start: uint256,
    cliff_length: uint256,
    permissionless_claims: bool,
    revoker: address,
    yield_recipient: address,
) -> address:
    self._validate(vault, recipient, principal_assets, revoker)
    assert yield_recipient != empty(address)
    funded_shares: uint256 = self._erc4626_funding_shares(
        IERC4626(vault.address),
        principal_assets,
    )
    assert funded_shares <= max_funded_shares
    escrow: address = create_minimal_proxy_to(ERC4626_TARGET)
    self._fund(vault, msg.sender, escrow, funded_shares)
    assert extcall IVestingEscrow4626(escrow).initialize(
        revoker,
        vault.address,
        recipient,
        principal_assets,
        vesting_start,
        vesting_start + vesting_duration,
        cliff_length,
        permissionless_claims,
        yield_recipient,
    )
    return escrow
"#;
    let prog = vyper::parse_files(
        &[("contracts/VestingEscrowFactory.vy".into(), src.into())],
        None,
    );
    let m = map::build(&prog);
    let rendered = map::text(&m);

    let deploy = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("deploy_erc4626_vesting"))
        .expect("deploy_erc4626_vesting");
    let vault = deploy
        .accounts
        .iter()
        .find(|a| a.name == "vault")
        .expect("vault");
    assert!(
        !vault.bound_to.iter().any(|b| b.account == "recipient"
            || b.account == "revoker"
            || b.account == "yield_recipient"),
        "vault must not be bound to recipient/revoker/yield_recipient via extcall args; got {:?}\n{rendered}",
        vault.bound_to
    );
    assert!(
        !vault.guards.iter().any(|g| g.detail.contains("extcall")),
        "vault must not have an extcall guard; got {:?}\n{rendered}",
        vault.guards
    );
    assert!(
        vault
            .guards
            .iter()
            .any(|g| g.detail.contains("convertToAssets")),
        "real staticcall comparison guard on vault must be preserved; got {:?}\n{rendered}",
        vault.guards
    );
}

#[test]
fn cosmwasm_nois_get_randomness_after_follows_config_through_helpers() {
    let contract_src = r#"
use cosmwasm_std::{entry_point, DepsMut, Env, MessageInfo, Response, Timestamp, StdResult, IbcMsg, CosmosMsg};
use cw_storage_plus::{Item, Map};

pub const CONFIG: Item<Config> = Item::new("config");
pub const ALLOWLIST: Map<&Addr, u8> = Map::new("allowlist");

pub struct Config {
    pub prices: Vec<Coin>,
    pub allowlist_enabled: Option<bool>,
    pub min_after: Option<Timestamp>,
    pub max_after: Option<Timestamp>,
}

#[entry_point]
pub fn execute(deps: DepsMut, env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::GetRandomnessAfter { after, job_id } => {
            execute_get_randomness_after(deps, env, info, after, job_id)
        }
    }
}

fn execute_get_randomness_after(
    deps: DepsMut,
    env: Env,
    info: MessageInfo,
    after: Timestamp,
    job_id: String,
) -> Result<Response, ContractError> {
    let config = CONFIG.load(deps.storage)?;
    execute_get_randomness_impl(deps, env, info, "execute_get_randomness_after", config, after, job_id)
}

pub fn execute_get_randomness_impl(
    deps: DepsMut,
    env: Env,
    info: MessageInfo,
    action: &str,
    config: Config,
    after: Timestamp,
    job_id: String,
) -> Result<Response, ContractError> {
    validate_payment(&config.prices, &info.funds)?;

    let allowlist_enabled = config.allowlist_enabled.unwrap_or(false);
    if allowlist_enabled && !ALLOWLIST.has(deps.storage, &info.sender) {
        return Err(ContractError::SenderNotAllowed);
    }

    let min_after = config.min_after.unwrap_or(0);
    if after < min_after {
        return Err(ContractError::AfterTooLow);
    }

    let max_after = config.max_after.unwrap_or(100);
    if after > max_after {
        return Err(ContractError::AfterTooHigh);
    }

    Ok(Response::new())
}
"#;
    let jobs_src = r#"
pub fn validate_payment(prices: &[Coin], funds: &[Coin]) -> Result<(), ContractError> {
    if prices.is_empty() {
        return Err(ContractError::NoPaymentOption);
    }
    Ok(())
}
"#;
    let prog = cosmwasm::parse_files(
        &[
            (
                "contracts/nois-proxy/src/contract.rs".into(),
                contract_src.into(),
            ),
            ("contracts/nois-proxy/src/jobs.rs".into(), jobs_src.into()),
        ],
        None,
    );
    let m = map::build(&prog);
    let rendered = map::text(&m);

    let ins = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("get_randomness_after"))
        .expect("get_randomness_after");
    let config = ins
        .accounts
        .iter()
        .find(|a| a.name == "config")
        .expect("config account");
    assert!(
        config
            .guards
            .iter()
            .any(|g| g.detail.contains("config.min_after")),
        "config must inherit min_after check from execute_get_randomness_impl; got {:?}\n{rendered}",
        config.guards
    );
    assert!(
        config
            .guards
            .iter()
            .any(|g| g.detail.contains("config.prices")),
        "config must inherit prices check from nested helper validate_payment; got {:?}\n{rendered}",
        config.guards
    );
    assert!(
        config.bound_to.iter().any(|b| b.account == "allowlist"),
        "config must be bound to allowlist via allowlist_enabled check; got {:?}\n{rendered}",
        config.bound_to
    );
}

#[test]
fn cosmwasm_helper_renamed_param_binds_loaded_storage_item() {
    let src = r#"
use cosmwasm_std::{entry_point, DepsMut, Env, MessageInfo, Response};
use cw_storage_plus::Item;

pub const CONFIG: Item<Config> = Item::new("config");
pub struct Config { pub admin: Addr }

#[entry_point]
pub fn execute(deps: DepsMut, env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::Update {} => execute_update(deps, info),
    }
}

fn execute_update(deps: DepsMut, info: MessageInfo) -> Result<Response, ContractError> {
    let c = CONFIG.load(deps.storage)?;
    check_admin(&c, &info)?;
    CONFIG.save(deps.storage, &c)?;
    Ok(Response::new())
}

fn check_admin(cfg: &Config, info: &MessageInfo) -> Result<(), ContractError> {
    if cfg.admin != info.sender {
        return Err(ContractError::Unauthorized);
    }
    Ok(())
}
"#;
    let prog = cosmwasm::parse_files(&[("src/contract.rs".into(), src.into())], None);
    let m = map::build(&prog);
    let rendered = map::text(&m);

    let ins = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("update"))
        .expect("update");
    let config = ins
        .accounts
        .iter()
        .find(|a| a.name == "config")
        .expect("config");
    assert!(
        config
            .guards
            .iter()
            .any(|g| g.detail.contains("config.admin == info_sender.key()")),
        "renamed helper param cfg must bind back to config; got {:?}\n{rendered}",
        config.guards
    );
    assert!(
        config.bound_to.iter().any(|b| b.account == "info_sender"),
        "config must be bound to info_sender; got {:?}\n{rendered}",
        config.bound_to
    );
}

#[test]
fn cosmwasm_unresolved_helper_emits_unknown_not_no_binding() {
    let src = r#"
use cosmwasm_std::{entry_point, DepsMut, Env, MessageInfo, Response};

#[entry_point]
pub fn execute(deps: DepsMut, env: Env, info: MessageInfo, msg: ExecuteMsg) -> Result<Response, ContractError> {
    match msg {
        ExecuteMsg::SendTo { recipient } => execute_send(deps, info, recipient),
    }
}

fn execute_send(deps: DepsMut, info: MessageInfo, recipient: String) -> Result<Response, ContractError> {
    external_verify(&recipient)?;
    Ok(Response::new())
}
"#;
    let prog = cosmwasm::parse_files(&[("src/contract.rs".into(), src.into())], None);
    let m = map::build(&prog);
    let rendered = map::text(&m);

    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("send_to"))
        .expect("send_to ir");
    assert!(
        ep.unknowns
            .iter()
            .any(|u| u.reason.contains("external_verify") && u.reason.contains("recipient")),
        "unresolved helper must emit Unknown naming helper and recipient; got {:?}",
        ep.unknowns
    );

    let ins = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("send_to"))
        .expect("send_to");
    assert!(
        !ins.unbound_accounts.iter().any(|a| a == "recipient"),
        "recipient passed to unresolved helper must not be reported as no binding; got {:?}\n{rendered}",
        ins.unbound_accounts
    );
    let recipient = ins
        .accounts
        .iter()
        .find(|a| a.name == "recipient")
        .expect("recipient");
    assert!(
        recipient.constraints.is_empty() && recipient.guards.is_empty(),
        "unresolved helper must not invent constraints or guards on recipient; got {:?} {:?}\n{rendered}",
        recipient.constraints,
        recipient.guards
    );
}

#[test]
fn move_configure_acl_closure_post_state_assert_not_instruction_guard() {
    let src = r#"
module aave_data::v1_deployment {
    use std::signer;
    use std::vector;
    use aave_acl::acl_manage;

    public entry fun configure_acl(account: &signer, pool_admins: vector<address>) {
        assert!(acl_manage::is_default_admin(signer::address_of(account)), 1);

        vector::for_each(
            pool_admins,
            |pool_admin| {
                if (!acl_manage::is_pool_admin(pool_admin)) {
                    acl_manage::add_pool_admin(account, pool_admin);
                    assert!(acl_manage::is_pool_admin(pool_admin), 0);
                }
            }
        );
    }

    public entry fun closure_assert_cannot_authorize_caller(account: &signer, items: vector<address>, target: address) {
        vector::for_each(
            items,
            |item| {
                assert!(item == signer::address_of(account), 1);
                assert!(target == item, 2);
            }
        );
    }
}
"#;
    let prog = move_lang::parse_files(
        &[("sources/v1_deployment.move".into(), src.into())],
        Some("aptos".into()),
    );

    let cfg = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("configure_acl"))
        .expect("configure_acl");
    assert!(
        cfg.guards
            .iter()
            .any(|g| g.detail.contains("is_default_admin")),
        "top-level assert on caller must remain; got {:?}",
        cfg.guards
    );
    assert!(
        !cfg.guards
            .iter()
            .any(|g| g.detail.contains("is_pool_admin")),
        "post-state assert inside vector::for_each closure must not be recorded as an instruction guard; got {:?}",
        cfg.guards
    );
    assert!(
        cfg.unknowns.iter().any(|u| u.reason.contains("closure")),
        "assert inside Move closure must emit an Unknown; got {:?}",
        cfg.unknowns
    );

    let m = map::build(&prog);
    let rendered = map::text(&m);
    let closure_ins = m
        .instructions
        .iter()
        .find(|i| i.name.ends_with("closure_assert_cannot_authorize_caller"))
        .expect("closure_assert_cannot_authorize_caller");
    let target = closure_ins
        .accounts
        .iter()
        .find(|a| a.name == "target")
        .expect("target");
    assert!(
        target.guards.is_empty() && target.bound_to.is_empty(),
        "assert inside closure must not bind target or print as instruction guard; got {:?} {:?}\n{rendered}",
        target.guards,
        target.bound_to
    );
}

#[test]
fn item5_move_stdlib_and_project_module_resolution_vs_unresolved() {
    let acl_src = r#"
module demo::acl_manage {
    use std::signer;

    public fun assert_pool_admin(account: &signer, admin: address) {
        assert!(signer::address_of(account) == admin, 1);
    }
}
"#;
    let vault_src = r#"
module demo::vault {
    use sui::{event, table::{Self, Table}};
    use demo::acl_manage;

    struct Vault has key {
        id: UID,
        admin: address,
    }

    public entry fun resolved_calls(account: &signer, v: &mut Vault) {
        let _empty = vector::empty<u64>();
        let _none = option::none<u64>();
        let _id = object::id(v);
        event::emit(1);
        acl_manage::assert_pool_admin(account, v.admin);
    }

    public entry fun unresolved_call(account: &signer, v: &mut Vault) {
        external_guard::check_caller(account, v);
    }
}
"#;
    let shadowed_src = r#"
module demo::shadowed {
    use custom::option;

    public entry fun uses_custom_option() {
        let _x = option::none<u64>();
    }
}
"#;
    let prog = move_lang::parse_files(
        &[
            ("sources/acl_manage.move".into(), acl_src.into()),
            ("sources/vault.move".into(), vault_src.into()),
            ("sources/shadowed.move".into(), shadowed_src.into()),
        ],
        Some("sui".into()),
    );

    let resolved = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("resolved_calls"))
        .expect("resolved_calls");
    assert!(
        resolved.unknowns.is_empty(),
        "Move stdlib prelude, nested sui::{{event, ...}}, and scanned project module must not emit Unknowns; got {:?}",
        resolved.unknowns
    );
    assert!(
        resolved
            .guards
            .iter()
            .any(|g| g.detail.contains("admin") || g.detail.contains("account")),
        "following scanned project module acl_manage::assert_pool_admin must extract its guard; got {:?}",
        resolved.guards
    );

    let unresolved = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("unresolved_call"))
        .expect("unresolved_call");
    assert!(
        unresolved
            .unknowns
            .iter()
            .any(|u| u.reason.contains("external_guard::check_caller")),
        "real unresolved cross-module call must still emit Unknown; got {:?}",
        unresolved.unknowns
    );

    let shadowed = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("uses_custom_option"))
        .expect("uses_custom_option");
    assert!(
        shadowed
            .unknowns
            .iter()
            .any(|u| u.reason.contains("option::none")),
        "explicit non-stdlib use custom::option must still emit Unknown; got {:?}",
        shadowed.unknowns
    );
}

#[test]
fn item5_cosmwasm_cw2_and_cw_utils_imports_vs_unresolved() {
    let resolved_src = r#"
use cosmwasm_std::{entry_point, DepsMut, Env, MessageInfo, Response, StdResult};
use cw2::set_contract_version;
use cw_utils::nonpayable;

#[entry_point]
pub fn instantiate(deps: DepsMut, _env: Env, info: MessageInfo, _msg: ()) -> StdResult<Response> {
    nonpayable(&info)?;
    set_contract_version(deps.storage, "demo", "0.1.0")?;
    Ok(Response::new())
}
"#;
    let unresolved_src = r#"
use cosmwasm_std::{entry_point, DepsMut, Env, MessageInfo, Response, StdResult};

#[entry_point]
pub fn instantiate(deps: DepsMut, _env: Env, _info: MessageInfo, _msg: ()) -> StdResult<Response> {
    set_contract_version(deps.storage, "demo", "0.1.0")?;
    real_missing_helper(deps.storage)?;
    Ok(Response::new())
}
"#;
    let prog_ok = cosmwasm::parse_files(&[("src/contract.rs".into(), resolved_src.into())], None);
    assert!(
        prog_ok.all_unknowns().count() == 0,
        "cw2::set_contract_version and cw_utils::nonpayable imported via use must not emit Unknown; got {:?}",
        prog_ok.all_unknowns().collect::<Vec<_>>()
    );

    let prog_bad =
        cosmwasm::parse_files(&[("src/contract.rs".into(), unresolved_src.into())], None);
    let reasons: Vec<&str> = prog_bad.all_unknowns().map(|u| u.reason.as_str()).collect();
    assert!(
        reasons.iter().any(|r| r.contains("set_contract_version")),
        "bare set_contract_version without use cw2::... must still emit Unknown; got {reasons:?}"
    );
    assert!(
        reasons.iter().any(|r| r.contains("real_missing_helper")),
        "real unresolved helper must still emit Unknown; got {reasons:?}"
    );
}

#[test]
fn item5_solidity_using_library_in_scan_vs_unresolved() {
    let lib_src = r#"
// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

library SafeCast {
    function toUint128(uint256 x) internal pure returns (uint128) {
        return uint128(x);
    }
}
"#;
    let contract_src = r#"
// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

contract Vault {
    using SafeCast for uint256;
    using MissingLib for uint256;
    uint128 public total;

    function setTotal(uint256 v) external {
        total = v.toUint128();
    }
}
"#;
    let prog = foundry::parse_files(
        &[
            ("src/SafeCast.sol".into(), lib_src.into()),
            ("src/Vault.sol".into(), contract_src.into()),
        ],
        None,
    );
    let reasons: Vec<&str> = prog.all_unknowns().map(|u| u.reason.as_str()).collect();
    assert!(
        !reasons.iter().any(|r| r.contains("using SafeCast")),
        "library SafeCast is in the scan and must not emit unresolved library attachment; got {reasons:?}"
    );
    assert!(
        reasons.iter().any(|r| r.contains("using MissingLib")),
        "library MissingLib is not in the scan and must still emit Unknown; got {reasons:?}"
    );
}

#[test]
fn item5_vyper_project_module_import_in_scan_vs_unresolved() {
    let math_src = r#"
@internal
def add_one(x: uint256) -> uint256:
    return x + 1
"#;
    let vault_src = r#"
import math
from external.pkg import Missing

total: public(uint256)

@external
def bump(x: uint256):
    self.total = x
"#;
    let prog = vyper::parse_files(
        &[
            ("contracts/math.vy".into(), math_src.into()),
            ("contracts/vault.vy".into(), vault_src.into()),
        ],
        None,
    );
    let reasons: Vec<&str> = prog.all_unknowns().map(|u| u.reason.as_str()).collect();
    assert!(
        !reasons.iter().any(|r| r.contains("import math")),
        "project module math.vy is in the scan and must not emit unresolved import Unknown; got {reasons:?}"
    );
    assert!(
        reasons
            .iter()
            .any(|r| r.contains("from external.pkg import Missing")),
        "external module not in the scan must still emit Unknown; got {reasons:?}"
    );
}

#[test]
fn move_cross_module_helper_follows_same_module_callees_and_nested_asserts() {
    let acl_src = r#"
module demo::acl {
    use std::signer;

    struct Vault has key {
        id: UID,
        admin: address,
    }

    public fun check_admin(account: &signer, admin: address) {
        verify_inner(account, admin);
    }

    fun verify_inner(account: &signer, admin: address) {
        assert!(signer::address_of(account) == admin, 1);
    }

    public fun delegated_unscanned(account: &signer) {
        call_unscanned(account);
    }

    fun call_unscanned(account: &signer) {
        external_unscanned::verify(account);
    }

    public fun nested_unresolved_assert(account: &signer) {
        assert_external_only(account);
    }
}
"#;
    let utils_a = r#"
module pkg_a::utils {
    public fun check(_x: u64) {}
}
"#;
    let utils_b = r#"
module pkg_b::utils {
    public fun check(_x: u64) {}
}
"#;
    let vault_src = r#"
module demo::vault {
    use demo::acl;

    struct Vault has key {
        id: UID,
        admin: address,
    }

    public entry fun guarded_via_nested(account: &signer, v: &mut Vault) {
        acl::check_admin(account, v.admin);
        v.admin = @0x2;
    }

    public entry fun unknown_via_nested(account: &signer, v: &mut Vault) {
        acl::delegated_unscanned(account);
        v.admin = @0x2;
    }

    public entry fun unknown_via_nested_assert(account: &signer, v: &mut Vault) {
        acl::nested_unresolved_assert(account);
        v.admin = @0x2;
    }

    public entry fun ambiguous_mod_call(v: &mut Vault) {
        utils::check(1);
        v.admin = @0x2;
    }
}
"#;
    let prog = move_lang::parse_files(
        &[
            ("sources/acl.move".into(), acl_src.into()),
            ("sources/utils_a.move".into(), utils_a.into()),
            ("sources/utils_b.move".into(), utils_b.into()),
            ("sources/vault.move".into(), vault_src.into()),
        ],
        Some("aptos".into()),
    );

    let guarded = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("guarded_via_nested"))
        .expect("guarded_via_nested");
    assert!(
        guarded
            .guards
            .iter()
            .any(|g| g.detail.contains("account.key()")),
        "cross-module helper must follow same-module callee verify_inner; got guards={:?}",
        guarded.guards
    );

    let unk_nested = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("unknown_via_nested"))
        .expect("unknown_via_nested");
    assert!(
        unk_nested
            .unknowns
            .iter()
            .any(|u| u.reason.contains("external_unscanned::verify")),
        "same-module callee inside cross-module helper must propagate unresolved external call Unknown; got {:?}",
        unk_nested.unknowns
    );

    let unk_assert = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("unknown_via_nested_assert"))
        .expect("unknown_via_nested_assert");
    assert!(
        unk_assert
            .unknowns
            .iter()
            .any(|u| u.reason.contains("assert_external_only")),
        "unresolved bare assert_* inside followed helper must emit Unknown; got {:?}",
        unk_assert.unknowns
    );

    let ambig = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("ambiguous_mod_call"))
        .expect("ambiguous_mod_call");
    assert!(
        ambig
            .unknowns
            .iter()
            .any(|u| u.reason.contains("utils::check")),
        "ambiguous cross-module short name across two scanned modules must emit Unknown; got {:?}",
        ambig.unknowns
    );
}

#[test]
fn move_cross_module_assert_logged_in_scan_and_aliased() {
    let debug_src = r#"
module demo::debug {
    public fun assert_logged(_v: &mut u64) {}
}
"#;
    let vault_src = r#"
module demo::vault {
    use demo::debug as dbg;

    struct Vault has key {
        id: UID,
        bal: u64,
    }

    public entry fun drain_direct(v: &mut Vault) {
        demo::debug::assert_logged(&mut v.bal);
        v.bal = 0;
    }

    public entry fun drain_aliased(v: &mut Vault) {
        dbg::assert_logged(&mut v.bal);
        v.bal = 0;
    }
}
"#;
    let prog = move_lang::parse_files(
        &[
            ("sources/debug.move".into(), debug_src.into()),
            ("sources/vault.move".into(), vault_src.into()),
        ],
        Some("sui".into()),
    );

    for ep_name in ["drain_direct", "drain_aliased"] {
        let ep = prog
            .entry_points
            .iter()
            .find(|e| e.name.ends_with(ep_name))
            .expect(ep_name);
        assert!(
            ep.guards.is_empty(),
            "{ep_name}: empty assert_logged must not invent a guard; got {:?}",
            ep.guards
        );
        assert!(
            !ep.unknowns
                .iter()
                .any(|u| u.reason.contains("assert_logged")),
            "{ep_name}: in-scan assert_logged must be followed without unresolved Unknown; got {:?}",
            ep.unknowns
        );
    }
}

#[test]
fn vyper_local_alias_to_state_field_preserves_sender_relation() {
    let src = r#"
revoker: public(address)
recipient: public(address)
disabled_at: public(uint256)

@external
def revoke(receiver: address):
    revoker: address = self.revoker
    assert msg.sender == revoker
    self.disabled_at = block.timestamp
    self.revoker = empty(address)

@external
def revoke_reassigned(other: address):
    revoker: address = self.revoker
    revoker = other
    assert msg.sender == revoker
    self.disabled_at = block.timestamp

@external
def revoke_conditional(flag: bool):
    revoker: address = empty(address)
    if flag:
        revoker = self.revoker
    assert msg.sender == revoker
    self.disabled_at = block.timestamp
"#;
    let prog = vyper::parse_files(
        &[("contracts/VestingEscrow4626.vy".into(), src.into())],
        None,
    );

    let has_revoker_rel = |ep_name: &str| {
        let ep = prog
            .entry_points
            .iter()
            .find(|e| e.name == ep_name)
            .expect(ep_name);
        ep.accounts.iter().any(|a| {
            a.constraints.iter().any(|c| {
                matches!(c, suspect::ir::Constraint::Constraint { expr } if expr == "self.revoker == msg_sender.key()")
            })
        })
    };

    assert!(
        has_revoker_rel("revoke"),
        "local alias revoker = self.revoker must preserve self.revoker == msg_sender.key()"
    );
    assert!(
        !has_revoker_rel("revoke_reassigned"),
        "reassigned local variable must not retain self.revoker alias"
    );
    assert!(
        !has_revoker_rel("revoke_conditional"),
        "conditionally assigned local variable must not establish unconditional self.revoker alias"
    );
}

#[test]
fn review_d1_cosmwasm_if_err_inverts_condition_and_ignores_non_abort_branch() {
    let branch_src = r#"
use cosmwasm_std::{DepsMut, Env, MessageInfo, Response, StdError, Uint128, entry_point};
use cw_storage_plus::Item;

pub const ENABLE_UPDATABLE: Item<bool> = Item::new("enable_updatable");
pub const CONFIG: Item<Config> = Item::new("config");
pub const ADMIN_LIST: Item<AdminList> = Item::new("admin_list");

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, after: u64) -> Result<Response, StdError> {
    let enable_updates = ENABLE_UPDATABLE.load(deps.storage)?;
    if enable_updates {
        return Err(StdError::generic_err("already enabled"));
    }
    let config = CONFIG.load(deps.storage)?;
    if after < config.min_after {
        return Err(StdError::generic_err("too early"));
    }
    if after > config.max_after {
        return Err(StdError::generic_err("too late"));
    }
    if config.prices.is_empty() {
        return Err(StdError::generic_err("no prices"));
    }
    let admin_list = ADMIN_LIST.load(deps.storage)?;
    if !admin_list.is_admin(info.sender.as_ref()) {
        let perm = config.allow_non_admin;
        if !perm {
            return Err(StdError::generic_err("unauthorized"));
        }
    }
    ENABLE_UPDATABLE.save(deps.storage, &true)?;
    Ok(Response::new())
}
"#;
    let prog = cosmwasm::parse_files(&[("src/contract.rs".into(), branch_src.into())], None);
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("execute"))
        .expect("execute");
    let details: Vec<&str> = ep.guards.iter().map(|g| g.detail.as_str()).collect();
    assert!(
        details.contains(&"!enable_updatable"),
        "if enable_updates {{ return Err }} must invert to !enable_updatable; got {details:?}"
    );
    assert!(
        !details.contains(&"enable_updatable"),
        "must not print unflipped failing condition enable_updatable; got {details:?}"
    );
    assert!(
        details
            .iter()
            .any(|d| d.replace(" ", "").contains("after>=config.min_after")),
        "if after < config.min_after {{ return Err }} must invert to >=; got {details:?}"
    );
    assert!(
        details
            .iter()
            .any(|d| d.replace(" ", "").contains("after<=config.max_after")),
        "if after > config.max_after {{ return Err }} must invert to <=; got {details:?}"
    );
    assert!(
        details
            .iter()
            .any(|d| d.starts_with('!') && d.replace(" ", "").contains("config.prices.is_empty")),
        "if config.prices.is_empty() {{ return Err }} must invert to !...; got {details:?}"
    );
    assert!(
        !details.iter().any(|d| d.contains("is_admin")),
        "non-aborting outer if !admin_list.is_admin {{ if !perm {{ return Err }} }} must not be printed as a guard; got {details:?}"
    );
}

#[test]
fn review_d2_cosmwasm_origin_not_attached_to_computed_values_or_methods() {
    let calc_src = r#"
use cosmwasm_std::{DepsMut, Env, MessageInfo, Response, StdError, Uint128, entry_point};
use cw_storage_plus::Item;

pub const STAGE_AMOUNT: Item<Uint128> = Item::new("stage_amount");
pub const CONFIG: Item<Config> = Item::new("config");

#[entry_point]
pub fn execute(deps: DepsMut, _env: Env, info: MessageInfo, balance_amount: Uint128) -> Result<Response, StdError> {
    let total_amount = STAGE_AMOUNT.load(deps.storage)?;
    let claimed_amount = Uint128::new(5);
    let balance_to_burn = total_amount - claimed_amount;
    if balance_amount < balance_to_burn {
        return Err(StdError::generic_err("insufficient"));
    }
    let cfg = CONFIG.load(deps.storage)?;
    let can = cfg.is_admin(&info.sender);
    if !can {
        return Err(StdError::generic_err("not admin"));
    }
    let bal = deps.querier.query_balance("addr", "uatom")?;
    if bal.amount < balance_to_burn {
        return Err(StdError::generic_err("low"));
    }
    STAGE_AMOUNT.save(deps.storage, &balance_amount)?;
    Ok(Response::new())
}
"#;
    let prog = cosmwasm::parse_files(&[("src/contract.rs".into(), calc_src.into())], None);
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("execute"))
        .expect("execute");
    let details: Vec<&str> = ep.guards.iter().map(|g| g.detail.as_str()).collect();
    assert!(
        !details.iter().any(|d| d.contains("stage_amount")),
        "computed value total_amount - claimed_amount must not be rewritten to stage_amount; got {details:?}"
    );
    assert!(
        !details.iter().any(|d| d.contains("deps.amount")),
        "method result deps.querier.query_balance(...) must not be rewritten to deps; got {details:?}"
    );
    assert!(
        !details.iter().any(|d| *d == "config" || *d == "!config"),
        "method result cfg.is_admin(...) must not be rewritten to config; got {details:?}"
    );
}

#[test]
fn review_d3_move_resolves_cross_module_by_full_module_identity() {
    let a_user = r#"
module pkg_b::user {
    use pkg_b::config;
    public entry fun run(account: &signer, target: address) {
        config::assert_ok(account, target);
    }
}
"#;
    let b_cfg = r#"
module pkg_b::config {
    public fun assert_ok(_account: &signer, _target: address) {
    }
}
"#;
    let z_cfg = r#"
module pkg_a::config {
    use std::signer;
    public fun assert_ok(account: &signer, target: address) {
        assert!(signer::address_of(account) == target, 1);
    }
}
"#;
    let ext_user = r#"
module pkg_b::ext_user {
    use external_pkg::config;
    public entry fun run_ext(account: &signer, target: address) {
        config::assert_ok(account, target);
    }
}
"#;
    let prog = move_lang::parse_files(
        &[
            ("sources/a_user.move".into(), a_user.into()),
            ("sources/b_cfg.move".into(), b_cfg.into()),
            ("sources/z_cfg.move".into(), z_cfg.into()),
            ("sources/ext_user.move".into(), ext_user.into()),
        ],
        Some("aptos".into()),
    );

    let run = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("user::run"))
        .expect("user::run");
    assert!(
        run.guards.is_empty(),
        "pkg_b::user::run calls pkg_b::config::assert_ok (empty), must NOT pull guard from pkg_a::config; got {:?}",
        run.guards
    );
    assert!(
        !run.unknowns.iter().any(|u| u.reason.contains("assert_ok")),
        "pkg_b::config::assert_ok is uniquely resolved by full module identity; got {:?}",
        run.unknowns
    );

    let run_ext = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("ext_user::run_ext"))
        .expect("ext_user::run_ext");
    assert!(
        run_ext.guards.is_empty(),
        "external_pkg::config is not in scan, must not pull guard from pkg_a::config; got {:?}",
        run_ext.guards
    );
    assert!(
        run_ext
            .unknowns
            .iter()
            .any(|u| u.reason.contains("assert_ok")),
        "external_pkg::config::assert_ok not in scan must emit Unknown; got {:?}",
        run_ext.unknowns
    );
}

#[test]
fn review_d4_vyper_bare_assert_extcall_emits_unknown() {
    let src = r#"
interface IERC20:
    def transfer(receiver: address, amount: uint256) -> bool: nonpayable

vault: public(IERC20)

@external
def claim(receiver: address, shares: uint256):
    assert extcall self.vault.transfer(receiver, shares, default_return_value=True)
"#;
    let prog = vyper::parse_files(&[("contracts/Vesting.vy".into(), src.into())], None);
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name == "claim")
        .expect("claim");
    assert!(
        ep.unknowns
            .iter()
            .any(|u| u.reason.contains("external call assertion")),
        "bare assert extcall must emit an external call assertion Unknown; got {:?}",
        ep.unknowns
    );
    assert!(
        !ep.guards.iter().any(|g| g.detail.contains("receiver")),
        "bare assert extcall must still not print arguments as guards; got {:?}",
        ep.guards
    );
}

#[test]
fn review_move_closure_precheck_preserved_while_post_state_remains_unknown() {
    let src = r#"
module demo::registry {
    use std::signer;
    use std::vector;
    use aptos_std::simple_map;

    struct Registry has key {
        owner_address: address,
        feeds: simple_map::SimpleMap<vector<u8>, u64>,
    }

    public entry fun remove_feeds(
        authority: &signer, feed_ids: vector<vector<u8>>
    ) acquires Registry {
        let registry = borrow_global_mut<Registry>(@0x1);
        assert!(registry.owner_address == signer::address_of(authority), 1);

        vector::for_each(
            feed_ids,
            |feed_id| {
                assert!(
                    simple_map::contains_key(&registry.feeds, &feed_id),
                    2
                );
                simple_map::remove(&mut registry.feeds, &feed_id);
            }
        );
    }
}
"#;
    let prog = move_lang::parse_files(
        &[("sources/registry.move".into(), src.into())],
        Some("aptos".into()),
    );
    let ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.ends_with("remove_feeds"))
        .expect("remove_feeds");
    assert!(
        ep.guards
            .iter()
            .any(|g| g.detail.contains("simple_map::contains_key")),
        "direct pre-check assert at start of closure must be kept as a Require guard; got {:?}",
        ep.guards
    );
    assert!(
        !ep.unknowns.iter().any(|u| u.reason.contains("closure")),
        "direct pre-check assert in remove_feeds should not become a closure Unknown; got {:?}",
        ep.unknowns
    );
}

#[test]
fn move_conditional_cross_module_call_does_not_promote_helper_assert() {
    let fee_mod = r#"
module demo::fee {
    use std::signer;

    struct Fee has key {
        owner: address,
    }

    public fun fee_exists(addr: address): bool {
        exists<Fee>(addr)
    }

    public fun initialize_fee_default(sender: &signer) {
        assert!(signer::address_of(sender) == @demo, 1);
    }

    public fun check_admin(sender: &signer) {
        assert!(signer::address_of(sender) == @demo, 2);
    }
}
"#;
    let router_mod = r#"
module demo::router {
    use std::signer;
    use demo::fee;

    struct Pool has key {
        value: u64,
    }

    public entry fun swap_with_conditional_init(
        sender: &signer,
        pool: &mut Pool,
    ) {
        let sender_addr = signer::address_of(sender);
        if (!fee::fee_exists(sender_addr)) {
            fee::initialize_fee_default(sender);
        };
        pool.value = pool.value + 1;
    }

    public entry fun swap_with_unconditional_check(
        sender: &signer,
        pool: &mut Pool,
    ) {
        fee::check_admin(sender);
        pool.value = pool.value + 1;
    }
}
"#;
    let prog = suspect::frontend::move_lang::parse_files(
        &[
            ("sources/fee.move".into(), fee_mod.into()),
            ("sources/router.move".into(), router_mod.into()),
        ],
        None,
    );
    let cond_ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.contains("swap_with_conditional_init"))
        .expect("swap_with_conditional_init entry point");
    assert!(
        cond_ep.guards.is_empty(),
        "conditional cross-module helper call must NOT promote helper assert to unconditional guard; got {:?}",
        cond_ep.guards
    );
    let uncond_ep = prog
        .entry_points
        .iter()
        .find(|e| e.name.contains("swap_with_unconditional_check"))
        .expect("swap_with_unconditional_check entry point");
    assert!(
        !uncond_ep.guards.is_empty(),
        "unconditional cross-module helper call must still promote helper assert; got {:?}",
        uncond_ep.guards
    );
}

fn guards_of_a_call_to_an_assert_helper(call: &str) -> (usize, Vec<String>) {
    let source = format!(
        r#"
module demo::vault {{
    use std::signer;
    struct Pool has key {{ value: u64 }}
    fun assert_admin(sender: &signer) {{
        assert!(signer::address_of(sender) == @demo, 1);
    }}
    public entry fun go(sender: &signer, pool: &mut Pool, flag: bool) {{
        {call}
        pool.value = pool.value + 1;
    }}
}}
"#
    );
    let program = move_lang::parse_files(&[("sources/vault.move".into(), source)], None);
    let go = program
        .entry_points
        .iter()
        .find(|e| e.name.contains("go"))
        .unwrap();
    (
        go.guards.len(),
        go.unknowns.iter().map(|u| u.reason.clone()).collect(),
    )
}

#[test]
fn a_move_assert_helper_called_in_a_branch_is_unknown_and_not_a_guard() {
    let (guards, unknowns) =
        guards_of_a_call_to_an_assert_helper("if (flag) { assert_admin(sender); };");
    assert_eq!(guards, 0);
    assert!(
        unknowns
            .iter()
            .any(|u| u == "conditional check: assert_admin(..)"),
        "{unknowns:?}"
    );
}

#[test]
fn twin_a_move_assert_helper_called_on_every_path_is_a_guard() {
    let (guards, unknowns) = guards_of_a_call_to_an_assert_helper("assert_admin(sender);");
    assert!(guards > 0);
    assert!(unknowns.is_empty(), "{unknowns:?}");
}
