use suspect::frontend::vyper;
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
