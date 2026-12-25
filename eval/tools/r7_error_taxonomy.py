#!/usr/bin/env python3
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
D = ROOT / "eval/r7"

DETAIL = {
2: {"source": "programs/perpetuals/src/instructions/add_liquidity.rs:34 and :84-90", "expected": "bound_to lists lp_token_account (field equality) and pool (PDA seeds); no custody field-equality binding", "fix": "bound_to attaches a field-equality relation declared on another account to the wrong account; check which account declares the constraint before adding the reverse edge"},
3: {"source": "programs/perpetuals/src/instructions/remove_liquidity.rs:132 and :234", "expected": "no assign-binding guard, or detail naming the assigned expression pool.get_assets_under_management_usd(...)", "fix": "assign-binding is recorded for pool.aum_usd = <method call> and prints the right-hand side as pool.key(); only record AssignBinding when the right-hand side is <account>.key()"},
7: {"source": "programs/quarry-redeemer/src/lib.rs:78-81", "expected": "redeemer carries the same cpi-callee spl_token::transfer guard that redeem_tokens shows, because redeem_all_tokens calls redeem_tokens(ctx, amount)", "fix": "follow intra-program calls from one #[program] handler to another handler with the same Context type"},
8: {"source": "programs/quarry-mine/src/lib.rs:248 and programs/quarry-mine/src/instructions/claim_rewards.rs:163-196", "expected": "rewards_token_mint lists the validate guards that compare it with mint_wrapper.token_mint, claim.rewarder.rewards_token_mint and mint_wrapper", "fix": "read #[access_control(ctx.accounts.validate())] and attach checks from the Validate impl to the instruction"},
11: {"source": "program/src/processor.rs:114-117", "expected": "constraint: owner = ... [program/src/processor.rs:114] at handler; bound to vesting_account", "fix": "native checks are reported with the span of the next_account_info fetch and site 'attribute'; use the span of the check and site 'handler'"},
12: {"source": "program/src/processor.rs:219-222", "expected": "constraint: owner = ... [program/src/processor.rs:219] at handler; bound to vesting_account", "fix": "same native span/site defect as Create"},
13: {"source": "program/src/processor.rs:300-303 and :307-310", "expected": "constraint: signer [program/src/processor.rs:300] at handler; constraint: owner = ... [program/src/processor.rs:307] at handler", "fix": "same native span/site defect"},
24: {"source": "program/src/lib.rs:103-131 and program/src/instructions.rs:283", "expected": "account_main is bound by the PDA check in create_and_check_pda (derived_pubkey.0 != *passed_in_pda.key)", "fix": "the arm body calls a helper that checks account_main; follow helper calls from match-arm bodies"},
25: {"source": "program/src/lib.rs:54-57", "expected": "signer_account is checked as a signer in the entrypoint, so it is not unbound", "fix": "propagate entrypoint checks that run before dispatch (is_signer on the first account) to every instruction arm"},
26: {"source": "program/src/processor.rs:68-74", "expected": "authority bound by expected_authority_pubkey != *authority.key (PDA check)", "fix": "native frontend misses a key comparison against a find_program_address result stored in a local"},
30: {"source": "programs/thread/src/instructions/thread_delete.rs:5", "expected": "thread_delete is not in missing_in, or the relation notes the OR with thread.key()", "fix": "a constraint joined by || that contains authority.key().eq(&thread.authority) is not counted as enforcing the authority relation"},
32: {"source": "programs/network/src/jobs/distribute_fees/process_entry.rs:22-26", "expected": "either list the fee accounts as enforcing the worker binding through fee.worker + has_one = worker, or state the relation as syntactic seeds", "fix": "decide whether seeds through a stored field plus has_one count as the same relation"},
33: {"source": "programs/perpetuals/src/instructions/swap.rs:132", "expected": "relation dispensing_custody.key() != receiving_custody.key()", "fix": "key-eq guards from require_keys_neq! lose the inequality and disagreements print them as =="},
35: {"source": "programs/perpetuals/src/instructions/add_liquidity.rs:34", "expected": "relation lp_token_account.mint == lp_token_mint.key()", "fix": "relation text drops the account prefix of the left side"},
36: {"source": "programs/perpetuals/src/instructions/liquidate.rs:43-49; add_collateral.rs:36-44", "expected": "liquidate does not enforce position.owner == signer.key(); add_collateral, remove_collateral and close_position do (has_one = owner and seeds owner.key())", "fix": "seeds containing position.owner are read as owner == signer.key() on liquidate, and has_one = owner is not counted on the owner-signed instructions"},
38: {"source": "programs/quarry-mine/src/instructions/rescue_tokens.rs:50", "expected": "relation states the inequality, or the CPI binding is not merged with the neq validation", "fix": "relation text omits polarity"},
40: {"source": "programs/roles/src/account.rs:393-404", "expected": "proxy instructions that seed transaction with multisig.key() are recognised as binding transaction to multisig, or the disagreement states it compares only the ms field", "fix": "PDA-seed binding to multisig is not treated as equivalent to transaction.ms == multisig.key()"},
44: {"source": "program/src/lib.rs:54-57 and :132", "expected": "no 'no signer' line: the entrypoint checks signer_account.is_signer; also the arm performs no CPI", "fix": "entrypoint signer check not propagated; match arm Err(_) treated as an instruction with a CPI sink"},
45: {"source": "program/src/lib.rs:54-57", "expected": "no 'no signer' line: the entrypoint checks signer_account.is_signer", "fix": "entrypoint signer check not propagated to instruction arms"},
47: {"source": "program/src/processor.rs:52-68", "expected": "either no line, or a line that says the System Program requires the payer signature", "fix": "cpi-callee table does not credit the system_instruction::create_account payer signer requirement"},
48: {"source": "programs/thread/src/instructions/thread_exec.rs:89", "expected": "no Unknown, or Unknown that names a library equality method", "fix": "Pubkey::eq reported as a crate method"},
51: {"source": "programs/network/src/jobs/delete_snapshot/process_frame.rs:67", "expected": "reason names the integer receiver, e.g. method eq on u64", "fix": "receiver type in the Unknown reason is taken from a nearby account name"},
57: {"source": "programs/quarry-merge-mine/src/account_validators.rs:141-143", "expected": "validate resolved to impl Validate for QuarryStake, and its checks attached", "fix": "self.stake.validate() inside a Validate impl is not resolved although the impl is in the same module"},
59: {"source": "programs/squads-mpl/src/lib.rs:337", "expected": "no Unknown for usize::from", "fix": "std conversion usize::from classified as unresolved crate call"},
60: {"source": "programs/squads-mpl/src/lib.rs:362", "expected": "no Unknown for usize::from", "fix": "std conversion usize::from classified as unresolved crate call"},
61: {"source": "program/src/lib.rs:132", "expected": "no instruction named Err; the arm returns an error", "fix": "native frontend turns a match arm Err(_) => Err(...) into an instruction entry point"},
}


def main():
    packet = {json.loads(l)["cell_id"]: json.loads(l) for l in (D / "map_packet.jsonl").read_text().splitlines()}
    adj = [json.loads(l) for l in (D / "labels_adjudicated.jsonl").read_text().splitlines()]
    items = []
    for r in adj:
        if r["verdict"] == "correct":
            continue
        p = packet[r["cell_id"]]
        d = DETAIL[r["packet_index"]]
        items.append({
            "packet_index": r["packet_index"],
            "cell_id": r["cell_id"],
            "verdict": r["verdict"],
            "root_cause": r["root_cause"],
            "claim_type": r["claim_type"],
            "framework": r["framework"],
            "program": r["program"],
            "repo": p["repo"],
            "repo_commit": p["repo_commit"],
            "instruction": r["instruction"],
            "account": r["account"],
            "source": d["source"],
            "map_output": r["claim_text"],
            "expected": d["expected"],
            "evidence": r["evidence"],
            "suggested_fix": d["fix"],
        })
    causes = {}
    for it in items:
        causes.setdefault(it["root_cause"], []).append(it["packet_index"])
    doc = {
        "schema": "suspect.eval.r7-error-taxonomy/v1",
        "commit": "3a81a32717267cd4f05eb764d4068212ce49571c",
        "reader_kind": "ai",
        "reader_note": "AI readers, not human",
        "non_correct_cells": len(items),
        "incorrect_cells": sum(1 for i in items if i["verdict"] == "incorrect"),
        "ambiguous_cells": sum(1 for i in items if i["verdict"] == "ambiguous"),
        "by_root_cause": causes,
        "items": items,
    }
    (D / "error_taxonomy.json").write_text(json.dumps(doc, indent=2, sort_keys=True, ensure_ascii=False) + "\n")
    lines = [
        "# R7 map-cell error taxonomy (baseline 3a81a32)",
        "",
        "Labels are from AI readers, not human. Source: eval/r7/labels_adjudicated.jsonl over the packet eval/r7/map_packet.jsonl (seed 20261225).",
        "",
        f"Non-correct cells: {len(items)} ({doc['incorrect_cells']} incorrect, {doc['ambiguous_cells']} ambiguous) out of 62 sampled.",
        "",
        "## Root-cause groups for Engineering",
        "",
        "| Root cause | Cells (packet index) |",
        "|---|---|",
    ]
    for c, idx in sorted(causes.items()):
        lines.append(f"| {c} | {', '.join(str(i) for i in idx)} |")
    lines += [
        "",
        "Top engineering targets, by how many sampled cells they explain:",
        "",
        "1. Native frontend span and site: checks found in native bodies are printed with the span of the next_account_info fetch and 'at attribute' (cells 11, 12, 13).",
        "2. Native entrypoint checks are not propagated: light-protocol checks signer_account.is_signer at program/src/lib.rs:54 before dispatch, yet signer_account is unbound and two 'no signer' lines are printed (cells 25, 44, 45).",
        "3. Match arms become instructions: light-protocol 'Err(_) => Err(...)' is emitted as 'instruction Err' (cells 24, 44, 61).",
        "4. Relation normalisation drops polarity or the left-hand account, and assign-binding misreports the right-hand side (cells 2, 3, 33, 36, 38).",
        "5. Checks in Validate impls behind #[access_control(ctx.accounts.validate())], and calls from one handler to another, are not attached (cells 7, 8, 57).",
        "6. Disjunction constraints (||) are not counted as enforcing a relation (cell 30).",
        "7. Unknown reasons misclassify std/library calls (usize::from, Pubkey::eq) and misname receivers (cells 48, 51, 59, 60).",
        "",
        "## Every non-correct cell",
        "",
    ]
    for it in items:
        lines += [
            f"### Cell {it['packet_index']} ({it['cell_id']}): {it['verdict']} / {it['root_cause']}",
            "",
            f"- Claim type: {it['claim_type']}; framework: {it['framework']}",
            f"- Program: {it['program']} ({it['repo']} @ {it['repo_commit']})",
            f"- Instruction: {it['instruction']}; account: {it['account']}",
            f"- Source: {it['source']}",
            "- Map output:",
            "",
            "~~~",
            it["map_output"],
            "~~~",
            "",
            f"- Expected: {it['expected']}",
            f"- Evidence: {it['evidence']}",
            f"- Suggested fix: {it['suggested_fix']}",
            "",
        ]
    (D / "error_taxonomy.md").write_text("\n".join(lines))
    print(len(items), causes)


if __name__ == "__main__":
    main()
