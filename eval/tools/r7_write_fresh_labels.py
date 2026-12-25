#!/usr/bin/env python3
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PACKET = ROOT / "eval/r7/map_packet_fresh.jsonl"
OUT = ROOT / "eval/r7"
COMMIT = "b2627de3f11af9f1c9db071b07f9b787a35521b1"
SEED = 20261226

A = {
0: ("correct", "none", "upgrade_custody.rs:69-73 mut and seeds = [b'multisig'] on AccountLoader<Multisig>"),
1: ("correct", "none", "get_pnl.rs:16-19 seeds = [b'perpetuals']"),
2: ("correct", "none", "open_position.rs:97-102 mut and seeds = [b'custody_token_account', pool.key(), collateral_custody.mint]"),
3: ("correct", "none", "set_custom_oracle_price_permissionless.rs:28-33 seeds and constraint = custody.key() == params.custody_account"),
4: ("correct", "none", "quarry-registry lib.rs:77-79 payer: Signer, #[account(mut)]"),
5: ("correct", "none", "quarry-operator lib.rs:178-180 operator #[account(mut)]"),
6: ("correct", "none", "light instructions.rs:150 signer_account = next_account_info; the signer check is not on this line"),
7: ("correct", "none", "processor.rs:82-89 and :104 check merkle_tree_pda key and owner"),
8: ("correct", "none", "processor.rs:109-116 checks merkle_tree_pda_token key"),
9: ("correct", "none", "token-vesting processor.rs:213 header_state.destination_address != *destination_token_account.key"),
10: ("correct", "none", "rescue_tokens.rs:40-41 pub token_program: Program<Token>"),
11: ("correct", "none", "create_operator.rs:56-57 pub quarry_mine_program: Program<QuarryMine>"),
12: ("correct", "none", "mint-wrapper lib.rs:233-234 pub token_program: Program<Token>"),
13: ("correct", "none", "create_miner.rs:57-58 pub system_program: Program<System>"),
14: ("correct", "none", "new_wrapper.rs:49-50 pub token_program: Program<Token>"),
15: ("correct", "none", "squads-mpl account.rs:137 pub system_program: Program<System>"),
16: ("correct", "none", "processor.rs:57 let two_leaves_pda = next_account_info(account)?; no check on this line"),
17: ("correct", "none", "processor.rs:62 let system_program_account = next_account_info(account)?"),
18: ("correct", "none", "instructions.rs:153 let rent_sysvar_info = next_account_info(account)?"),
19: ("correct", "none", "token-vesting processor.rs:37 let rent_sysvar_account = next_account_info"),
20: ("correct", "none", "relation worker == worker.key(); enforced list matches has_one = worker sites"),
21: ("correct", "none", "delegation_create seeds include worker.key(); other listed instructions seed with delegation.worker"),
22: ("correct", "none", "webhook_create seeds include authority.key(); webhook_respond seeds with webhook.authority"),
23: ("correct", "none", "add_collateral, remove_collateral and close_position have has_one = owner; liquidate does not"),
24: ("correct", "none", "open_position.rs:145 require_keys_eq!(custody.key(), collateral_custody.key())"),
25: ("correct", "none", "new_registry seeds include rewarder.key(); sync_quarry has no such seeds"),
26: ("correct", "none", "create_operator seeds include base.key(); set_admin operator has no seeds"),
27: ("correct", "none", "extract_fees transfers from claim_fee_token_account"),
28: ("correct", "none", "init_merge_miner seeds include owner.key()"),
29: ("correct", "none", "activate_transaction and add_instruction constrain transaction.creator == creator.key()"),
30: ("correct", "none", "worker_claim.rs:33 worker.to_account_info().try_borrow_mut_lamports()"),
31: ("correct", "none", "create_entry.rs:131 snapshot.total_frames.lt(&registry.total_workers)"),
32: ("correct", "none", "add_liquidity.rs:221 token_ema_price.get_asset_amount_usd(...)"),
33: ("correct", "none", "multisig.rs:67 infos.extend_from_slice(ctx.remaining_accounts)"),
34: ("correct", "none", "multisig.rs:67 infos.extend_from_slice(ctx.remaining_accounts)"),
35: ("ambiguous", "rendering", "pool.rs:91-93 self.custodies.iter().position(...); the reason names Pool::position"),
36: ("correct", "none", "pool.rs:770 custody.get_interest_amount_usd(...)"),
37: ("ambiguous", "frontend_gap", "account_validators.rs:93 self.stake.validate()?; the span alone does not show the Validate impl"),
38: ("incorrect", "rendering", "state.rs:233 self.approved.binary_search(&member).ok(); ok is Option::ok, not MsTransaction::ok"),
39: ("correct", "none", "squads-mpl lib.rs:575 invoke_signed(&ix, &ix_account_infos, &[&authority_seeds])"),
}

B = {
0: ("correct", "none", "UpgradeCustody multisig is AccountLoader with mut and seeds = [b'multisig']; no other binding is claimed"),
1: ("correct", "none", "GetPnl perpetuals is constrained by seeds = [b'perpetuals']"),
2: ("correct", "none", "collateral_custody_token_account seeds include pool.key() and collateral_custody.mint"),
3: ("correct", "none", "custody has seeds from pool and constraint custody.key() == params.custody_account"),
4: ("correct", "none", "payer is a mutable signer; the only listed constraint is mut"),
5: ("correct", "none", "set_admin assigns operator.admin = delegate.key() at lib.rs:55 and validate checks operator.admin == admin at account_validators.rs:7"),
6: ("correct", "none", "entrypoint lib.rs:54-57 rejects the call unless signer_account.is_signer, before the Err arm"),
7: ("correct", "none", "processor.rs:82-89 and :104, plus state_roots.rs:88-93 and :99, check merkle tree key and owner"),
8: ("correct", "none", "processor.rs:109-116 checks merkle_tree_pda_token key against the stored merkle tree token account"),
9: ("correct", "none", "Unlock checks header_state.destination_address != *destination_token_account.key at processor.rs:213"),
10: ("correct", "none", "token_program is Program<Token>; Anchor checks the program id, and no cross-account binding is declared"),
11: ("correct", "none", "quarry_mine_program is Program<QuarryMine> with no declared binding"),
12: ("correct", "none", "token_program is Program<Token> with no declared binding"),
13: ("correct", "none", "system_program is Program<System> with no declared binding"),
14: ("correct", "none", "token_program is Program<Token> with no declared binding"),
15: ("correct", "none", "system_program is Program<System> with no declared binding"),
16: ("incorrect", "frontend_gap", "processor.rs:250-253 passes two_leaves_pda to create_and_check_pda, which checks derived_pubkey.0 != *passed_in_pda.key at instructions.rs:283"),
17: ("correct", "none", "system_program_account is passed to CPI helpers; no key check binds it to another account"),
18: ("correct", "none", "rent_sysvar_info is read with Rent::from_account_info; no cross-account binding"),
19: ("correct", "none", "rent_sysvar_account is read with Rent::from_account_info at processor.rs:41; no cross-account binding"),
20: ("correct", "none", "has_one = worker is on the enforced instructions; delegation_claim, delegation_deposit and delegation_withdraw have has_one = authority only"),
21: ("correct", "none", "delegation_create seeds with worker.key(); the missing instructions seed with the stored delegation.worker, a different syntactic relation"),
22: ("correct", "none", "webhook_respond seeds with webhook.authority.as_ref(), not authority.key()"),
23: ("correct", "none", "liquidate seeds use position.owner and has no owner signer; the three enforced instructions have has_one = owner"),
24: ("ambiguous", "source_ambiguous", "open_position.rs:137-146 requires collateral_custody.key() != custody.key() on one branch and == on the other"),
25: ("correct", "none", "sync_quarry checks quarry.rewarder == registry.rewarder, not seeds include rewarder.key()"),
26: ("ambiguous", "source_ambiguous", "delegate instructions sign with gen_operator_signer_seeds, which includes operator.base; set_admin has no seeds"),
27: ("correct", "none", "extract_fees is the rewarder instruction that transfers claim_fee_token_account"),
28: ("correct", "none", "stake and withdraw check mm owner equality, not PDA seeds include owner.key()"),
29: ("correct", "none", "only activate_transaction and add_instruction constrain transaction.creator == creator.key()"),
30: ("correct", "none", "try_borrow_mut_lamports is a lamport write; the Unknown is a true unresolved-method record"),
31: ("correct", "none", "lt compares two integers; the Unknown says external method lt on an unresolved receiver"),
32: ("correct", "none", "get_asset_amount_usd is called on token_ema_price; unresolved receiver is accurate"),
33: ("correct", "none", "extend_from_slice appends remaining_accounts; same site as the baseline correct unknown"),
34: ("correct", "none", "extend_from_slice appends remaining_accounts"),
35: ("incorrect", "rendering", "pool.rs:93 is Iterator::position on self.custodies.iter(), not a Pool method"),
36: ("correct", "none", "get_interest_amount_usd is called on custody"),
37: ("incorrect", "frontend_gap", "self.stake.validate() resolves to impl Validate for QuarryStake in the same file at account_validators.rs:163"),
38: ("incorrect", "rendering", "binary_search(...).ok() is Option::ok; the reason names MsTransaction::ok"),
39: ("correct", "none", "invoke_signed is a CPI; reporting it as an unresolved crate call is a true unknown"),
}

ADJ = {
0: ("correct", "none", "upgrade_custody.rs:69-73 mut and seeds = [b'multisig']"),
1: ("correct", "none", "get_pnl.rs:16-19 seeds = [b'perpetuals']"),
2: ("correct", "none", "open_position.rs:97-102 seeds bind the token account to pool"),
3: ("correct", "none", "set_custom_oracle_price_permissionless.rs:28-33 seeds and custody.key() == params.custody_account"),
4: ("correct", "none", "payer is Signer with mut"),
5: ("correct", "none", "assignment operator.admin = delegate.key() and validate operator.admin == admin; same assign-binding convention as baseline cell 5"),
6: ("correct", "none", "lib.rs:54-57 checks signer_account.is_signer before dispatch"),
7: ("correct", "none", "merkle_tree_pda key and owner checks are printed at the check lines"),
8: ("correct", "none", "merkle_tree_pda_token key check is printed at processor.rs:109-116"),
9: ("correct", "none", "processor.rs:213 destination address check"),
10: ("correct", "none", "Program<Token> with no declared cross-account binding"),
11: ("correct", "none", "Program<QuarryMine> with no declared cross-account binding"),
12: ("correct", "none", "Program<Token> with no declared cross-account binding"),
13: ("correct", "none", "Program<System> with no declared cross-account binding"),
14: ("correct", "none", "Program<Token> with no declared cross-account binding"),
15: ("correct", "none", "Program<System> with no declared cross-account binding"),
16: ("incorrect", "frontend_gap", "two_leaves_pda is checked by create_and_check_pda at processor.rs:250 and instructions.rs:283, but the map still lists it as unbound"),
17: ("correct", "none", "system program account has no cross-account binding"),
18: ("correct", "none", "rent sysvar has no cross-account binding"),
19: ("correct", "none", "rent sysvar has no cross-account binding"),
20: ("correct", "none", "has_one = worker is absent on delegation_claim, delegation_deposit and delegation_withdraw"),
21: ("correct", "none", "missing instructions seed with stored delegation.worker, not worker.key()"),
22: ("correct", "none", "webhook_respond seeds with stored webhook.authority"),
23: ("correct", "none", "liquidate does not enforce owner == owner.key(); the listed enforced instructions do"),
24: ("ambiguous", "source_ambiguous", "open_position enforces equality only when collateral custody is the same account, and inequality on the other branch"),
25: ("correct", "none", "sync_quarry does not rederive registry seeds from rewarder.key()"),
26: ("ambiguous", "source_ambiguous", "delegate instructions use signer seeds that include operator.base, so whether they enforce seeds include base.key() is not purely syntactic"),
27: ("correct", "none", "extract_fees transfers from claim_fee_token_account"),
28: ("correct", "none", "later instructions check owner equality with stored mm.owner, not seeds include owner.key()"),
29: ("correct", "none", "creator equality is only on activate_transaction and add_instruction"),
30: ("correct", "none", "try_borrow_mut_lamports unknown is accurate"),
31: ("correct", "none", "lt on integer comparison is accurately described"),
32: ("correct", "none", "get_asset_amount_usd unknown is accurate"),
33: ("correct", "none", "extend_from_slice unknown is accurate"),
34: ("correct", "none", "extend_from_slice unknown is accurate"),
35: ("incorrect", "rendering", "position is Iterator::position on custodies, but the reason names Pool::position"),
36: ("correct", "none", "get_interest_amount_usd unknown is accurate"),
37: ("incorrect", "frontend_gap", "self.stake.validate() resolves to impl Validate for QuarryStake at account_validators.rs:163"),
38: ("incorrect", "rendering", "ok is Option::ok after binary_search, but the reason names MsTransaction::ok"),
39: ("correct", "none", "invoke_signed is present and reported unresolved"),
}


def row(cell, reader_id, verdict, cause, evidence):
    return {
        "schema": "suspect.eval.mapcell-label/v1",
        "cell_id": cell["cell_id"],
        "packet_index": cell["packet_index"],
        "seed": SEED,
        "commit": COMMIT,
        "reader_id": reader_id,
        "reader_kind": "ai",
        "program": cell["program"],
        "framework": cell["framework"],
        "claim_type": cell["claim_type"],
        "instruction": cell.get("instruction"),
        "account": cell.get("account"),
        "source_span": cell.get("source_span"),
        "claim_text": cell["claim_text"],
        "verdict": verdict,
        "root_cause": cause,
        "evidence": evidence,
    }


def main():
    cells = [json.loads(l) for l in PACKET.read_text().splitlines() if l.strip()]
    if len(cells) != 40:
        raise SystemExit(f"expected 40 fresh cells, got {len(cells)}")
    for name, table, reader in (
        ("labels_fresh_reader_a.jsonl", A, "reader_a"),
        ("labels_fresh_reader_b.jsonl", B, "reader_b"),
        ("labels_fresh_adjudicated.jsonl", ADJ, "adjudicator"),
    ):
        with (OUT / name).open("w") as f:
            for cell in cells:
                verdict, cause, evidence = table[cell["packet_index"]]
                f.write(json.dumps(row(cell, reader, verdict, cause, evidence), sort_keys=True, ensure_ascii=False) + "\n")
    print("wrote fresh labels", len(cells))


if __name__ == "__main__":
    main()
