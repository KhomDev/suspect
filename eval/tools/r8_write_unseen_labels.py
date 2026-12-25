#!/usr/bin/env python3
import json
from pathlib import Path

COMMIT = "55c4695d259bbe31f9695b6396b9a6a4377aad34"
LABELS = [
  [
    0,
    "correct",
    "correct",
    "correct",
    "none",
    "process_entry.rs:35 #[account(address = Registry::pubkey())], read-only, no cross-account binding"
  ],
  [
    1,
    "correct",
    "correct",
    "correct",
    "none",
    "delegation_create.rs:38 init, payer = authority, associated_token::authority = delegation, associated_token::mint = mint"
  ],
  [
    2,
    "correct",
    "correct",
    "correct",
    "none",
    "thread_withdraw.rs:10 Signer read-only; thread at line 27 has has_one = authority binding it to thread"
  ],
  [
    3,
    "correct",
    "correct",
    "correct",
    "none",
    "remove_collateral.rs:78 mut and constraint position.collateral_custody == collateral_custody.key(); line 187 require pool.check_leverage"
  ],
  [
    4,
    "correct",
    "correct",
    "correct",
    "none",
    "get_remove_liquidity_amount_and_fee.rs:26 seeds = [b\"pool\", pool.name.as_bytes()], bump = pool.bump; referenced by custody and lp_token_mint seeds"
  ],
  [
    5,
    "incorrect",
    "incorrect",
    "incorrect",
    "frontend_gap",
    "get_pnl.rs:47 has constraint = custody_oracle_account.key() == custody.oracle.oracle_account, which binds it to custody, yet map claims bound to: nothing"
  ],
  [
    6,
    "correct",
    "correct",
    "correct",
    "none",
    "new_rewarder.rs:37 Signer; line 80 validates base.is_signer and line 6 assigns rewarder.base = base.key()"
  ],
  [
    7,
    "correct",
    "correct",
    "correct",
    "none",
    "quarry-merge-mine lib.rs:204 read-only Account<MergePool>; processor/init.rs:34 assigns mm.pool = pool.key()"
  ],
  [
    8,
    "correct",
    "correct",
    "correct",
    "none",
    "quarry-merge-mine lib.rs:236 read-only Account<MergePool>; account_validators.rs:40,46 bind pool to quarry and mm"
  ],
  [
    9,
    "correct",
    "correct",
    "correct",
    "none",
    "quarry-merge-mine lib.rs:280 mut Account<MergeMiner>; account_validators.rs:60,61,77,81 and mm_cpi.rs:138 match all reported guards and bindings"
  ],
  [
    10,
    "correct",
    "correct",
    "correct",
    "none",
    "program-manager lib.rs:360 mut Signer with seeds = [b\"squad\", multisig.key(), ...], bump, seeds::program = squads_mpl::ID"
  ],
  [
    11,
    "correct",
    "incorrect",
    "incorrect",
    "frontend_gap",
    "light-protocol-v1 processor.rs:226 checks tmp_storage_pda_data.signing_address != *signer_account.key (binding to signer_account), not a fixed address constraint on tmp_storage_pda"
  ],
  [
    12,
    "correct",
    "incorrect",
    "incorrect",
    "frontend_gap",
    "token-vesting processor.rs:277,321 mutates vesting_account via borrow_mut() and binds state.destination_address at line 295, but map reports read-only and bound to: nothing"
  ],
  [
    13,
    "incorrect",
    "incorrect",
    "incorrect",
    "frontend_gap",
    "token-vesting processor.rs:194 reports bogus span :0 for vesting_account.writable and bound to: nothing despite destination_address check at line 213"
  ],
  [
    14,
    "correct",
    "correct",
    "correct",
    "none",
    "token-vesting processor.rs:85,94-97 read-only signer check on source_token_account_owner"
  ],
  [
    15,
    "correct",
    "correct",
    "correct",
    "none",
    "webhook_respond.rs:29 worker is SystemAccount with empty #[account()] and handler only checks membership in a commented-out payout branch"
  ],
  [
    16,
    "correct",
    "correct",
    "correct",
    "none",
    "perpetuals init.rs:53 token_program is Program<Token> with no cross-account binding"
  ],
  [
    17,
    "correct",
    "correct",
    "correct",
    "none",
    "quarry-mine claim_rewards.rs:152 unused_token_account is an unbound placeholder UncheckedAccount"
  ],
  [
    18,
    "correct",
    "correct",
    "correct",
    "none",
    "quarry-mine claim_rewards.rs:148 unused_miner_vault is an unbound placeholder UncheckedAccount"
  ],
  [
    19,
    "correct",
    "correct",
    "correct",
    "none",
    "quarry-mine create_miner.rs:57 system_program is Program<System> with no cross-account binding"
  ],
  [
    20,
    "correct",
    "correct",
    "correct",
    "none",
    "quarry-merge-mine lib.rs:194 system_program is Program<System> with no cross-account binding"
  ],
  [
    21,
    "correct",
    "correct",
    "correct",
    "none",
    "quarry-merge-mine lib.rs:404 stake.mine_program is Program<QuarryMine> with no cross-account binding"
  ],
  [
    22,
    "correct",
    "correct",
    "correct",
    "none",
    "quarry-redeemer lib.rs:140 token_program is Program<Token> with no cross-account binding"
  ],
  [
    23,
    "correct",
    "correct",
    "correct",
    "none",
    "squads-mpl roles account.rs:297 squads_program is Program<SquadsMpl> with no cross-account binding"
  ],
  [
    24,
    "correct",
    "correct",
    "correct",
    "none",
    "squads-mpl roles account.rs:426 system_program is Program<System> with no cross-account binding"
  ],
  [
    25,
    "correct",
    "correct",
    "correct",
    "none",
    "squads-mpl account.rs:404 system_program is Program<System> with no cross-account binding"
  ],
  [
    26,
    "correct",
    "incorrect",
    "incorrect",
    "frontend_gap",
    "light-protocol-v1 processor.rs:146 passes nullifier1_pda into check_and_insert_nullifier -> create_and_check_pda, but map still lists it as unbound"
  ],
  [
    27,
    "correct",
    "correct",
    "correct",
    "none",
    "light-protocol-v1 processor.rs:63 token_program_account has no explicit key check or cross-account binding in processor.rs"
  ],
  [
    28,
    "correct",
    "correct",
    "correct",
    "none",
    "light-protocol-v1 processor.rs:64 rent_sysvar_info is read via Rent::from_account_info with no cross-account binding"
  ],
  [
    29,
    "correct",
    "correct",
    "correct",
    "none",
    "token-vesting processor.rs:193 clock_sysvar_account is read via Clock::from_account_info with no cross-account binding"
  ],
  [
    30,
    "correct",
    "correct",
    "correct",
    "none",
    "clockwork worker_create derives Penalty with worker.key() seed; penalty_claim uses penalty.worker.as_ref() without a worker account"
  ],
  [
    31,
    "correct",
    "correct",
    "correct",
    "none",
    "clockwork worker_claim/worker_update enforce worker.authority == authority.key(); delegation_create and distribute_fees_process_frame mutate Worker without authority check"
  ],
  [
    32,
    "correct",
    "correct",
    "correct",
    "none",
    "clockwork distribute_fees/pool_rotate bind SnapshotFrame.worker == worker.key(); take_snapshot_create_entry and delete_snapshot_* mutate SnapshotFrame without that relation"
  ],
  [
    33,
    "correct",
    "ambiguous",
    "ambiguous",
    "source_ambiguous",
    "clockwork delete_snapshot/process_entry.rs:32-38 uses snapshot_entry.snapshot_frame.as_ref() in seeds plus has_one = snapshot_frame, which is semantically equivalent to snapshot_frame.key()"
  ],
  [
    34,
    "correct",
    "ambiguous",
    "ambiguous",
    "source_ambiguous",
    "perpetuals open_position.rs:138-146 enforces custody.key() != collateral_custody.key() only on the use_collateral_custody branch and equality on the else branch"
  ],
  [
    35,
    "correct",
    "correct",
    "correct",
    "none",
    "perpetuals add_custody derives Custody with custody_token_mint.key() seed; subsequent writers use custody.mint.as_ref() instead"
  ],
  [
    36,
    "correct",
    "correct",
    "correct",
    "none",
    "perpetuals swap/get_swap_amount_and_fees enforce dispensing_custody.key() != receiving_custody.key(); single-custody writers do not have both accounts"
  ],
  [
    37,
    "correct",
    "correct",
    "correct",
    "none",
    "perpetuals add/remove_collateral, open/close_position derive Position with owner.key() seed; liquidate.rs:64 uses position.owner.as_ref() since liquidator is signer"
  ],
  [
    38,
    "correct",
    "correct",
    "correct",
    "none",
    "quarry extract_fees checks rewarder.claim_fee_token_account == claim_fee_token_account.key(); other Rewarder writers do not take claim_fee_token_account"
  ],
  [
    39,
    "correct",
    "correct",
    "correct",
    "none",
    "quarry create_miner(_v2) derive Miner with authority.key() seed; stake/unstake/claim/withdraw writers do not re-derive with authority.key()"
  ],
  [
    40,
    "correct",
    "correct",
    "correct",
    "none",
    "quarry delegate_set_famine/delegate_set_rewards_share authorise Quarry via with_delegate.rewarder; other Quarry writers use direct authority or permissionless updates"
  ],
  [
    41,
    "correct",
    "correct",
    "correct",
    "none",
    "quarry init_merge_miner(_v2) derive MergeMiner with pool.key() seed; stake/unstake/withdraw writers verify mm.pool == pool instead"
  ],
  [
    42,
    "correct",
    "correct",
    "correct",
    "none",
    "quarry new_pool(_v2) derive MergePool with primary_mint.key() seed; stake/unstake writers do not re-derive MergePool seeds"
  ],
  [
    43,
    "correct",
    "correct",
    "correct",
    "none",
    "quarry set_famine authorises Quarry via auth.rewarder; other Quarry writers use different authority paths or permissionless updates"
  ],
  [
    44,
    "correct",
    "ambiguous",
    "ambiguous",
    "source_ambiguous",
    "quarry delegate_* instructions sign with PDA seeds containing operator.base rather than an explicit base.key() account seed constraint"
  ],
  [
    45,
    "correct",
    "correct",
    "correct",
    "none",
    "clockwork process_delegation.rs:108 calls external anchor_spl::associated_token::get_associated_token_address; genuinely unresolved outside crate"
  ],
  [
    46,
    "correct",
    "correct",
    "correct",
    "none",
    "clockwork process_snapshot.rs:49 calls std::cmp::PartialOrd::gt on u64 field; genuinely external method"
  ],
  [
    47,
    "correct",
    "correct",
    "correct",
    "none",
    "clockwork create_frame.rs:98 calls std::cmp::PartialOrd::gt on u64 field; genuinely external method"
  ],
  [
    48,
    "correct",
    "correct",
    "correct",
    "none",
    "clockwork unstake_preprocess.rs:39 calls external get_associated_token_address; genuinely unresolved outside crate"
  ],
  [
    49,
    "correct",
    "correct",
    "correct",
    "none",
    "clockwork process_frame.rs:90 calls std::cmp::PartialOrd::gt on u64 field; genuinely external method"
  ],
  [
    50,
    "correct",
    "correct",
    "correct",
    "none",
    "perpetuals add_collateral.rs:120 calls perpetuals.get_time(); perpetuals.rs:83,88 has two cfg-gated fn get_time definitions"
  ],
  [
    51,
    "correct",
    "correct",
    "correct",
    "none",
    "perpetuals pool.rs:697 calls min_collateral_price.get_asset_amount_usd where local receiver type is unresolved and crate method OraclePrice::get_asset_amount_usd exists"
  ],
  [
    52,
    "correct",
    "incorrect",
    "incorrect",
    "rendering",
    "perpetuals multisig.rs:54 calls std::hash::Hasher::write on AHasher, not the crate's io::Write::write impl in upgrade_custody.rs:34"
  ],
  [
    53,
    "correct",
    "correct",
    "correct",
    "none",
    "perpetuals add_pool.rs:117 calls perpetuals.get_time(); perpetuals.rs:83,88 has two cfg-gated fn get_time definitions"
  ],
  [
    54,
    "correct",
    "correct",
    "correct",
    "none",
    "perpetuals remove_liquidity.rs:164 calls max_price.get_token_amount where local receiver type is unresolved and crate method OraclePrice::get_token_amount exists"
  ],
  [
    55,
    "correct",
    "correct",
    "correct",
    "none",
    "perpetuals pool.rs:770 calls custody.get_interest_amount_usd where local receiver type is unresolved and crate method Custody::get_interest_amount_usd exists"
  ],
  [
    56,
    "correct",
    "correct",
    "correct",
    "none",
    "perpetuals pool.rs:687 calls u64::pow external method; genuinely not examined"
  ],
  [
    57,
    "correct",
    "correct",
    "correct",
    "none",
    "perpetuals custody.rs:589 calls custody.get_collective_position on Option-unwrapped receiver; crate method Custody::get_collective_position exists"
  ],
  [
    58,
    "correct",
    "correct",
    "correct",
    "none",
    "perpetuals pool.rs:780 calls custody.get_collective_position on local receiver; crate method Custody::get_collective_position exists"
  ],
  [
    59,
    "correct",
    "correct",
    "correct",
    "none",
    "squads-mpl lib.rs:101 calls RefCell::borrow external method; genuinely not examined"
  ]
]


def main():
    packet = [json.loads(l) for l in Path("eval/r8/map_packet_unseen.jsonl").read_text(encoding="utf-8").splitlines() if l.strip()]
    if len(packet) != len(LABELS):
        raise SystemExit(f"count mismatch: {len(packet)} != {len(LABELS)}")
    by_idx = {row[0]: row for row in LABELS}
    ra_rows = []
    rb_rows = []
    adj_rows = []
    for c in packet:
        idx = c["packet_index"]
        _, va, vb, vadj, rc, ev = by_idx[idx]
        base = {
            "schema": "suspect.eval.r8-map-label/v1",
            "commit": COMMIT,
            "packet_index": idx,
            "cell_id": c["cell_id"],
            "program": c["program"],
            "framework": c["framework"],
            "claim_type": c["claim_type"],
            "instruction": c["instruction"],
            "account": c["account"],
            "source_span": c["source_span"],
        }
        ra_rows.append(dict(base, reader="reader_a", reader_kind="ai", verdict=va))
        rb_rows.append(dict(base, reader="reader_b", reader_kind="ai", verdict=vb))
        adj_rows.append(dict(base, reader="adjudicated", reader_kind="ai", verdict=vadj, root_cause=rc, evidence=ev))
    for name, rows in [
        ("eval/r8/labels_unseen_reader_a.jsonl", ra_rows),
        ("eval/r8/labels_unseen_reader_b.jsonl", rb_rows),
        ("eval/r8/labels_unseen_adjudicated.jsonl", adj_rows),
    ]:
        Path(name).write_text("\n".join(json.dumps(r, sort_keys=True) for r in rows) + "\n", encoding="utf-8")
    print(f"wrote {len(adj_rows)} labels")


if __name__ == "__main__":
    main()
