#!/usr/bin/env python3
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PACKET = ROOT / "eval/r7/map_packet.jsonl"
OUT = ROOT / "eval/r7"
COMMIT = "3a81a32717267cd4f05eb764d4068212ce49571c"

A = {
0: ("correct", "none", "process_frame.rs:38 address = config.epoch_thread on thread: Signer"),
1: ("correct", "none", "get_entry_price_and_fee.rs:30-35 seeds = [b'custody', pool.key(), custody.mint]"),
2: ("correct", "none", "add_liquidity.rs:84-89 mut, seeds = [b'lp_token_mint', pool.key()]"),
3: ("incorrect", "relation_norm", "remove_liquidity.rs:132 pool.aum_usd = pool.get_assets_under_management_usd(...); guard detail says pool.aum_usd, pool.key() but the right-hand side is not pool.key()"),
4: ("correct", "none", "set_custom_oracle_price_permissionless.rs:37-44 seeds = [b'oracle_account', pool.key(), custody.mint]"),
5: ("correct", "none", "create_operator.rs:5 operator.base = ctx.accounts.base.key()"),
6: ("correct", "none", "merge-mine lib.rs:398 constraint = miner_vault.key() == miner.token_vault_key"),
7: ("correct", "none", "redeemer lib.rs:121 #[account(mut)] pub redeemer"),
8: ("correct", "none", "claim_rewards.rs:114 #[account(mut)] pub rewards_token_mint"),
9: ("correct", "none", "program-manager lib.rs:178-185 seeds = [b'squad', multisig.key(), b'pmanage']"),
10: ("correct", "none", "processor.rs:307 destination_token_account.owner != *destination_token_account_owner.key"),
11: ("incorrect", "rendering", "processor.rs:84 is the next_account_info line; the owner check is at processor.rs:114-117 and native code has no attribute"),
12: ("incorrect", "rendering", "processor.rs:195 is the next_account_info line; the owner check is at processor.rs:219-222 and native code has no attribute"),
13: ("incorrect", "rendering", "processor.rs:279 is the next_account_info line; signer check is at processor.rs:300 and owner check at processor.rs:307; labelled at attribute"),
14: ("correct", "none", "merge-mine lib.rs:402 pub token_program: Program<Token>"),
15: ("correct", "none", "new_minter.rs:58 pub system_program: Program<System>"),
16: ("correct", "none", "new_rewarder_v2.rs:62 pub system_program: Program<System>"),
17: ("correct", "none", "redeemer lib.rs:141 pub token_program: Program<Token>"),
18: ("correct", "none", "create_quarry.rs:57-59 unused placeholder UncheckedAccount"),
19: ("correct", "none", "merge-mine lib.rs:405 pub mine_program: Program<QuarryMine>"),
20: ("correct", "none", "merge-mine lib.rs:267 pub system_program: Program<System>"),
21: ("correct", "none", "claim_rewards.rs:108 pub mint_wrapper_program"),
22: ("correct", "none", "roles account.rs:227 pub squads_program: Program<SquadsMpl>"),
23: ("correct", "none", "squads-mpl account.rs:34 pub system_program: Program<System>"),
24: ("correct", "none", "instructions.rs:151 let account_main = next_account_info(account)?"),
25: ("correct", "none", "processor.rs:32 let signer_account = next_account_info(account)?"),
26: ("correct", "none", "processor.rs:67 let authority = next_account_info(account)?"),
27: ("correct", "none", "processor.rs:82 let spl_token_account = next_account_info(accounts_iter)?"),
28: ("correct", "none", "pool_rotate.rs:47 has_one = signatory; worker_claim.rs:17 has_one = authority, a different field"),
29: ("correct", "none", "delegation_claim.rs:18 has_one = authority; process_entry.rs checks delegation.id and has_one = worker only"),
30: ("incorrect", "frontend_gap", "thread_delete.rs:5 constraint = authority.key().eq(&thread.authority) || authority.key().eq(&thread.key()) enforces the authority relation, but thread_delete is listed in missing_in"),
31: ("correct", "none", "thread_create.rs:19-22 seeds include authority.key(); other thread instructions seed with thread.authority"),
32: ("ambiguous", "source_ambiguous", "process_entry.rs:22-26 seeds = [SEED_FEE, fee.worker] with has_one = worker: bound through the stored field, not worker.key() in seeds"),
33: ("incorrect", "relation_norm", "swap.rs:132 and get_swap_amount_and_fees.rs:73 require_keys_neq!(receiving_custody.key(), dispensing_custody.key()); printed as =="),
34: ("correct", "none", "set_custom_oracle_price_permissionless.rs:32 constraint = custody.key() == params.custody_account"),
35: ("ambiguous", "source_ambiguous", "add_liquidity.rs:34 constraint = lp_token_account.mint == lp_token_mint.key(); left side is the token account mint, printed as bare mint under state type Custody"),
36: ("incorrect", "relation_norm", "liquidate.rs:43-49 seeds use position.owner and there is no owner signer; add_collateral.rs:37 and close_position.rs:36 have has_one = owner"),
37: ("correct", "none", "create_quarry.rs:5-9 seeds include token_mint.key()"),
38: ("ambiguous", "source_ambiguous", "rescue_tokens.rs:50 assert_keys_neq!(self.miner.token_vault_key, self.miner_token_account); relation printed without polarity"),
39: ("correct", "none", "withdraw moves tokens out of miner_vault"),
40: ("ambiguous", "source_ambiguous", "approve_proxy transaction seeds include multisig.key(); bound to multisig by PDA seeds, not by the ms field"),
41: ("correct", "none", "roles account.rs:223 constraint = user.origin_key == creator.key(); change_role is gated by payer membership"),
42: ("correct", "none", "multisig lib.rs:233-243 ExecuteTransaction has no Signer"),
43: ("correct", "none", "quarry-mine lib.rs:364 This can be called by anyone; ExtractFees has no Signer"),
44: ("incorrect", "frontend_gap", "light lib.rs:54-57 if !signer_account.is_signer runs before the match arm"),
45: ("incorrect", "frontend_gap", "light lib.rs:54-57 if !signer_account.is_signer runs before the Ok arm"),
46: ("correct", "none", "token-vesting Unlock has no is_signer check; the vesting PDA signs"),
47: ("incorrect", "implicit_check", "process_init invoke_signed create_account with payer; the System Program requires the payer signature"),
48: ("ambiguous", "source_ambiguous", "thread_exec.rs:89 acc.pubkey.eq(&PAYER_PUBKEY); Pubkey equality reported as a crate method"),
49: ("correct", "none", "thread_kickoff.rs:78 let data_hash = hasher.finish()"),
50: ("correct", "none", "thread_kickoff.rs:263 try_borrow_mut_lamports"),
51: ("incorrect", "rendering", "process_frame.rs:67 snapshot_frame.id.checked_add(1).unwrap().eq(...); receiver is an integer, not SnapshotFrame"),
52: ("correct", "none", "multisig.rs:67 infos.extend_from_slice(ctx.remaining_accounts)"),
53: ("correct", "none", "pool.rs:775 custody.get_interest_amount_usd(...)"),
54: ("correct", "none", "close_position.rs:185 get_token_amount(...)"),
55: ("correct", "none", "multisig.rs:59 hasher.finish()"),
56: ("correct", "none", "pool.rs:791 custody.get_collective_position(Side::Short)"),
57: ("incorrect", "frontend_gap", "account_validators.rs:143 self.stake.validate()? resolves to the Validate impl for QuarryStake in the same file"),
58: ("correct", "none", "roles lib.rs:110 ctx.accounts.rent.minimum_balance(...)"),
59: ("incorrect", "rendering", "squads-mpl lib.rs:337 usize::from is a std conversion, not a crate call that may hide a write"),
60: ("incorrect", "rendering", "squads-mpl lib.rs:362 usize::from is a std conversion, not a crate call that may hide a write"),
61: ("ambiguous", "source_ambiguous", "light lib.rs:132 Err(_) => Err(ProgramError::InvalidInstructionData); the arm is an error return, and the map lists it as an instruction named Err"),
}

B = dict(A)
B.update({
2: ("incorrect", "relation_norm", "add_liquidity.rs has no field-equality constraint between custody and lp_token_mint; lp_token_account.mint == lp_token_mint.key() is at line 34"),
6: ("incorrect", "relation_norm", "merge-mine lib.rs:398 binds miner_vault to miner, but bound_to is empty"),
7: ("incorrect", "frontend_gap", "redeem_all_tokens calls redeem_tokens, whose body does the token CPI; redeem_tokens shows the cpi-callee guard on redeemer, redeem_all_tokens does not"),
8: ("incorrect", "frontend_gap", "claim_rewards has access_control validate (quarry-mine lib.rs:248); validate checks rewards_token_mint (claim_rewards.rs:170-183)"),
11: ("incorrect", "relation_norm", "processor.rs:114-117 owner check binds vesting_token_account to vesting_account_key, but bound_to is empty and the span/site point at the account fetch labelled attribute"),
12: ("incorrect", "relation_norm", "processor.rs:219-222 owner check binds vesting_token_account to vesting_account_key, but bound_to is empty and the span/site point at the account fetch labelled attribute"),
24: ("incorrect", "frontend_gap", "the Err arm at lib.rs:103-131 calls create_and_try_initialize_tmp_storage_pda, and create_and_check_pda checks the PDA key (instructions.rs:283)"),
25: ("incorrect", "frontend_gap", "light lib.rs:54 if !signer_account.is_signer; signer_account is checked as a signer in the entrypoint"),
26: ("incorrect", "frontend_gap", "processor.rs:69-74 expected_authority_pubkey != *authority.key checks authority against the program PDA"),
31: ("ambiguous", "source_ambiguous", "other thread instructions seed with thread.authority, which re-derives the PDA from the stored authority"),
32: ("incorrect", "relation_norm", "process_entry and process_frame seed fee by fee.worker plus has_one = worker, binding fee to worker"),
38: ("incorrect", "relation_norm", "rescue_tokens.rs:50 requires miner_token_account != miner.token_vault_key; the printed relation drops the inequality"),
40: ("incorrect", "relation_norm", "proxy instructions constrain transaction by seeds including multisig.key(), so they bind transaction to multisig"),
44: ("incorrect", "frontend_gap", "light lib.rs:54 checks signer_account.is_signer; the Err arm at lib.rs:132 is an error return that performs no CPI"),
47: ("correct", "none", "process_init has no is_signer check on payer; the System Program CPI enforces the payer signature"),
61: ("incorrect", "frontend_gap", "light lib.rs:132 is a match arm returning an error, not an instruction; the map emits it as instruction Err"),
})

ADJ = dict(B)
ADJ.update({
2: ("incorrect", "relation_norm", "bound_to lists custody (field equality, declared on custody) but add_liquidity declares no custody/lp_token_mint field equality; line 34 is lp_token_account.mint == lp_token_mint.key()"),
6: ("correct", "none", "the constraint miner_vault.key() == miner.token_vault_key is printed on the account; empty bound_to is not printed as bound to nothing unless the account is unbound"),
11: ("incorrect", "rendering", "the owner check text is right, but its span is the next_account_info line (processor.rs:84) and its site is attribute in a native program"),
12: ("incorrect", "rendering", "the owner check text is right, but its span is the next_account_info line (processor.rs:195) and its site is attribute in a native program"),
13: ("incorrect", "rendering", "signer and owner checks are right in content, but spans point at the next_account_info line (processor.rs:279) and the site is attribute in a native program"),
31: ("correct", "none", "the relation is literally seeds include authority.key(); the other thread instructions seed with the stored thread.authority, a different relation"),
32: ("ambiguous", "source_ambiguous", "missing_in fee accounts are seeded by fee.worker and has_one = worker; whether that enforces seeds include worker.key() depends on treating the stored field as the worker key"),
35: ("ambiguous", "source_ambiguous", "relation printed as mint == lp_token_mint.key() under state type Custody; the source left side is lp_token_account.mint"),
38: ("incorrect", "relation_norm", "rescue_tokens validate asserts miner_token_account != miner.token_vault_key (rescue_tokens.rs:50); the disagreement relation drops the inequality"),
40: ("ambiguous", "source_ambiguous", "proxy instructions bind transaction to multisig through PDA seeds that include multisig.key(), not through transaction.ms == multisig.key()"),
47: ("ambiguous", "source_ambiguous", "process_init never reads payer.is_signer, but create_account fails unless payer signed; docs/map.md notes the line can be present where a called program checks a signature"),
48: ("ambiguous", "source_ambiguous", "Pubkey::eq is a library method; the Unknown is true but the note that a crate method of that name exists is not checkable from this span"),
61: ("incorrect", "frontend_gap", "light lib.rs:132 Err(_) match arm is reported as an instruction; the Unknown reason is literally true but describes a non-instruction"),
})


def write(path, table, reader_id):
    rows = [json.loads(l) for l in PACKET.read_text().splitlines()]
    with path.open("w") as f:
        for r in rows:
            verdict, cause, evidence = table[r["packet_index"]]
            out = {
                "schema": "suspect.eval.mapcell-label/v1",
                "commit": COMMIT,
                "seed": 20261225,
                "cell_id": r["cell_id"],
                "packet_index": r["packet_index"],
                "program": r["program"],
                "framework": r["framework"],
                "instruction": r["instruction"],
                "account": r["account"],
                "claim_type": r["claim_type"],
                "claim_text": r["claim_text"],
                "source_span": r["source_span"],
                "reader_id": reader_id,
                "reader_kind": "ai",
                "verdict": verdict,
                "root_cause": cause,
                "evidence": evidence,
            }
            f.write(json.dumps(out, sort_keys=True, ensure_ascii=False) + "\n")


write(OUT / "labels_reader_a.jsonl", A, "reader-a")
write(OUT / "labels_reader_b.jsonl", B, "reader-b")
write(OUT / "labels_adjudicated.jsonl", ADJ, "adjudicator")
print("written", len(A), len(B), len(ADJ))
