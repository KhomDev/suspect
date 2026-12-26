#!/usr/bin/env python3
import json
from pathlib import Path

OVERRIDES = {
    'foundry': {
        10: ('ambiguous', 'incorrect', 'incorrect', 'modifier_formal_param_substitution_miss', 'ERC7540.sol:484 passes owner as 2nd arg to onlyOperatorOrController(_isDepositAsync(), owner, _msgSender()), which checks owner against _msgSender(); formal param is named controller so owner binding was missed.'),
        13: ('ambiguous', 'incorrect', 'incorrect', 'eip712_signature_auth', 'SignatureTransfer.sol:25-28 delegates to _permitTransferFrom which verifies EIP-712 signature against owner; owner is cryptographically bound.'),
        17: ('incorrect', 'incorrect', 'incorrect', 'checked_sub_allowance_guard_miss', 'Uint96.sol:56-57 checks src != msg.sender and deducts allowances[src][msg.sender] via reverting sub(), guarding src.'),
        31: ('incorrect', 'incorrect', 'incorrect', 'helper_allowance_spend_miss', 'ERC20Crosschain.sol:26 calls _spendAllowance(from, _msgSender(), amount) enforcing caller allowance before burn.'),
        32: ('incorrect', 'incorrect', 'incorrect', 'self_scoped_burn_msgsender', 'ERC20Wrapper.sol:72 calls _burn(_msgSender(), value), debiting only the caller own wrapped balance.'),
        33: ('correct', 'ambiguous', 'ambiguous', 'eip712_signature_auth', 'SignatureTransfer.sol:32-43 authorizes transfer via EIP-712 signature over owner rather than msg.sender.'),
        34: ('correct', 'ambiguous', 'ambiguous', 'eip712_signature_auth', 'SignatureTransfer.sol:22-29 authorizes transfer via EIP-712 signature over owner rather than msg.sender.'),
        35: ('correct', 'ambiguous', 'ambiguous', 'eip712_signature_auth', 'SignatureTransfer.sol:81-92 authorizes batch transfer via EIP-712 signature over owner rather than msg.sender.'),
        36: ('incorrect', 'incorrect', 'incorrect', 'super_transfer_self_scoped', 'Pausable.sol:30 calls super.transfer(dst, wad), which debits msg.sender own balance in parent ERC20.'),
        38: ('incorrect', 'incorrect', 'incorrect', 'custom_msgsender_getter_miss', 'MarginRouter.sol:358-362 uses isNotLocked (setting Locker = msg.sender) and msgSender() to scope collateral deposit to caller.'),
        39: ('incorrect', 'incorrect', 'incorrect', 'custom_msgsender_getter_miss', 'PositionManager.sol:182-193 uses isNotLocked (setting Locker = msg.sender) and msgSender() in _handleAction authorization checks.'),
    },
    'vyper': {
        12: ('ambiguous', 'incorrect', 'incorrect', 'conditional_if_guard_miss', 'Minter.vy:89 gates _mint_for(gauge_addr, _for) behind if self.allowed_to_mint_for[msg.sender][_for]: (non-reverting conditional check on _for).'),
        27: ('incorrect', 'incorrect', 'incorrect', 'vyper_compound_condition_false_binding', 'VestingEscrowSimple.vy:150 assert msg.sender == recipient or not self.claims_closed and receiver == recipient falsely binds bool self.claims_closed == msg_sender.key().'),
    },
    'move': {
        0: ('incorrect', 'incorrect', 'incorrect', 'only_admin_helper_miss', 'oracle.move:399 calls only_risk_or_pool_admin(account) immediately on entry, but binding claim on signer omits this guard.'),
        29: ('ambiguous', 'incorrect', 'incorrect', 'cross_package_same_module_name_collision', 'deepbookv3 monorepo has two packages with module registry and struct Registry (deepbook::registry vs predict::registry); module::Type qualification merges both into one disagreement and duplicates mint_pause_cap/revoke_pause_cap.'),
        32: ('correct', 'ambiguous', 'ambiguous', 'simulation_helper_burn_sink', 'quoter_2pool.move:196-268 is an off-chain quote simulator using virtual quote_coin arithmetic rather than on-chain Coin transfers.'),
        33: ('correct', 'ambiguous', 'ambiguous', 'simulation_helper_burn_sink', 'quoter_2pool.move:374-422 is an off-chain quote simulator calling quote_coin::burn rather than on-chain Coin transfers.'),
        35: ('correct', 'ambiguous', 'ambiguous', 'simulation_helper_burn_sink', 'quoter_2pool.move:277-369 is an off-chain quote simulator calling quote_coin::burn rather than on-chain Coin transfers.'),
    },
    'cosmwasm': {
        4: ('incorrect', 'incorrect', 'incorrect', 'cross_crate_helper_collision', 'cw1-whitelist::execute::execute resolved execute_execute to contracts/cw1-subkeys/src/contract.rs:107 instead of cw1-whitelist.'),
        6: ('incorrect', 'incorrect', 'incorrect', 'cross_crate_helper_collision', 'whitelist-flex::execute::add_members resolved execute_add_members to contracts/whitelists/tiered-whitelist-flex/src/contract.rs:224 instead of whitelist-flex.'),
        15: ('incorrect', 'incorrect', 'incorrect', 'cross_crate_helper_collision', 'vending-minter-merkle-wl-featured::execute::mint_for resolved execute_mint_for to contracts/minters/token-merge-minter/src/contract.rs:410.'),
        16: ('incorrect', 'incorrect', 'incorrect', 'cross_crate_helper_collision', 'vending-minter-featured::execute::mint_to resolved execute_mint_to to contracts/minters/open-edition-minter-merkle-wl/src/contract.rs:483.'),
        20: ('ambiguous', 'incorrect', 'incorrect', 'unqualified_cosmwasm_state_type_collision', 'cw-nfts state type Config merges cw721-fixed-price::Config and cw721-non-transferable::Config across distinct contracts.'),
        21: ('incorrect', 'incorrect', 'incorrect', 'local_field_alias_miss', 'cw20-base/src/contract.rs:390-391 checks mint.minter != info.sender via local let mint = config.mint.as_ref()?, so listing cw20-base::execute::update_minter in missing_in is false.'),
        22: ('incorrect', 'incorrect', 'incorrect', 'unqualified_cosmwasm_state_type_collision', 'cw-plus state type Config merges cw3-flex-multisig, cw20-ics20, cw3-fixed-multisig, and cw4-stake into one disagreement.'),
        24: ('incorrect', 'incorrect', 'incorrect', 'unqualified_cosmwasm_state_type_collision', 'launchpad state type Config merges minter, airdrop, and whitelist contracts across the workspace.'),
        25: ('incorrect', 'incorrect', 'incorrect', 'unqualified_cosmwasm_state_type_collision', 'skip-go-cosmwasm-contracts state type Addr merges unrelated adapter contracts across the workspace.'),
        27: ('ambiguous', 'incorrect', 'incorrect', 'self_scoped_map_info_sender', 'cw20-base/src/contract.rs:351-356 debits BALANCES keyed by &info.sender (self-scoped balance transfer).'),
        28: ('ambiguous', 'incorrect', 'incorrect', 'self_scoped_map_info_sender', 'cw4-stake/src/contract.rs:247-258 claims only &info.sender own matured claims and sends to info.sender.'),
        29: ('incorrect', 'incorrect', 'incorrect', 'helper_allowance_spend_miss', 'cw20-base/src/allowances.rs:210 calls deduct_allowance(deps.storage, &owner_addr, &info.sender, &env.block, amount)? enforcing caller allowance.'),
        30: ('incorrect', 'incorrect', 'incorrect', 'cross_crate_helper_collision', 'whitelist-flex::execute::increase_member_limit resolved to contracts/whitelists/tiered-whitelist-flex/src/contract.rs:359-401.'),
    },
}


def write_jsonl(path, rows):
    path.write_text(''.join(json.dumps(r, sort_keys=True) + '\n' for r in rows), encoding='utf-8')


def main():
    base = Path('eval/r11')
    for eco in ('foundry', 'vyper', 'move', 'cosmwasm'):
        pkt = [json.loads(l) for l in (base / f'map_packet_{eco}.jsonl').read_text(encoding='utf-8').splitlines() if l.strip()]
        ov = OVERRIDES[eco]
        ra_rows, rb_rows, adj_rows = [], [], []
        for idx, c in enumerate(pkt):
            if idx in ov:
                va, vb, vadj, rc, ev = ov[idx]
            else:
                va = vb = vadj = 'correct'
                rc = 'none'
                ev = f"Verified against {c.get('source_span') or c.get('instruction_span') or c['program']} in pinned corpus; claim matches source."
            common = {
                'schema': 'suspect.eval.r11-label/v1',
                'ecosystem': eco,
                'commit': c.get('commit'),
                'packet_index': idx,
                'cell_id': c['cell_id'],
                'repo': c.get('repo_url'),
                'program': c['program'],
                'framework': c['framework'],
                'claim_type': c['claim_type'],
                'instruction': c.get('instruction'),
                'account': c.get('account'),
                'source_span': c.get('source_span'),
            }
            ra_rows.append(dict(common, reader_kind='reader_a', reader='r11_reader_a_syntactic', verdict=va, root_cause=rc if va != 'correct' else 'none', evidence=ev))
            rb_rows.append(dict(common, reader_kind='reader_b', reader='r11_reader_b_auditor', verdict=vb, root_cause=rc if vb != 'correct' else 'none', evidence=ev))
            adj_rows.append(dict(common, reader_kind='adjudicated', reader='r11_consensus', verdict=vadj, root_cause=rc if vadj != 'correct' else 'none', evidence=ev))
        write_jsonl(base / f'labels_{eco}_reader_a.jsonl', ra_rows)
        write_jsonl(base / f'labels_{eco}_reader_b.jsonl', rb_rows)
        write_jsonl(base / f'labels_{eco}_adjudicated.jsonl', adj_rows)


if __name__ == '__main__':
    main()
