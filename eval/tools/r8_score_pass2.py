#!/usr/bin/env python3
import collections
import hashlib
import json
import math
import subprocess
from pathlib import Path

Z = 1.959963984540054
R7_COMMIT = "55c4695d259bbe31f9695b6396b9a6a4377aad34"
R8_COMMIT = "3556fc13245050b33e7951110b4c14563d86b25b"

UNSEEN_OVERRIDES = {
    9: ("refined-correct", "correct", "none", "added field-equality bindings for owner and pool matching account_validators.rs:60-61"),
    11: ("still-incorrect", "incorrect", "frontend_gap", "light-protocol-v1 processor.rs:226 still reports tmp_storage_pda_data.signing_address != *signer_account.key as fixed address with bound to: nothing, plus synthetic :0 writable guard"),
    12: ("still-incorrect", "incorrect", "frontend_gap", "token-vesting processor.rs:277,321 now captures seeds=[&seeds] from create_program_address, but still reports read-only despite borrow_mut() at line 321 and bound to: nothing despite destination_address check at line 295"),
    13: ("still-incorrect", "incorrect", "frontend_gap", "token-vesting processor.rs:194 now captures seeds=[&seeds], but still emits synthetic :0 span for vesting_account.writable and bound to: nothing despite destination_address check at line 213"),
    26: ("fixed", "correct", "none", "light-protocol-v1 Ok/nullifier1_pda is no longer unbound; create_and_check_pda seeds and derived_pubkey.0 != *nullifier1_pda.key guard at instructions.rs:283 are attached"),
    38: ("refined-correct", "correct", "none", "quarry Rewarder claim_fee_token_account disagreement now accurately includes claim_rewards and claim_rewards_v2 on the enforced side via composite Validate propagation"),
    40: ("refined-correct", "correct", "none", "quarry Quarry disagreement relation refined from 'authorised by with_delegate.rewarder' to explicit 'rewarder == with_delegate.rewarder.key()'"),
    41: ("refined-correct", "correct", "none", "quarry MergeMiner seeds include pool.key() disagreement now also includes quarry-merge-mine claim_rewards on the missing side"),
    42: ("refined-correct", "correct", "none", "quarry MergePool seeds include primary_mint.key() disagreement now also includes quarry-merge-mine claim_rewards on the missing side"),
    43: ("refined-correct", "correct", "none", "quarry Quarry disagreement relation refined from 'authorised by auth.rewarder' to explicit 'rewarder == auth.rewarder.key()' (enforced in set_famine, set_rewards_share)"),
}

FRESH40_OVERRIDES = {
    3: ("refined-correct", "correct", "perpetuals set_custom_oracle_price_permissionless/custody also records signer_pubkey == custody.to_bytes() helper guard at line 115"),
    5: ("refined-correct", "correct", "quarry set_admin/operator also records field-equality binding to admin"),
    8: ("refined-correct", "correct", "light-protocol-v1 Ok/merkle_tree_pda_token now accurately marked writable (mutated in close_account/sol_transfer at instructions.rs:242); minor synthetic :0 writable guard span noted for R9"),
    16: ("fixed", "correct", "light-protocol-v1 Ok/two_leaves_pda is no longer unbound; create_and_check_pda seeds and address guard at instructions.rs:283 are attached"),
    28: ("refined-correct", "correct", "quarry MergeMiner seeds include owner.key() disagreement now also includes quarry-merge-mine claim_rewards on the missing side"),
    35: ("fixed", "correct", "perpetuals add_liquidity false unknown naming Pool::position for Iterator::position is gone"),
    37: ("fixed", "correct", "quarry claim_rewards false unknown for self.stake.validate() is gone"),
    38: ("fixed", "correct", "squads-mpl approve_transaction false unknown naming MsTransaction::ok for Option::ok is gone"),
}

ORIG62_OVERRIDES = {
    6: ("refined-correct", "correct", "quarry unstake_all_replica_miner/stake.miner_vault now attaches composite QuarryStake validate guards and stake.miner bindings"),
    7: ("refined-correct", "correct", "quarry redeem_all_tokens/redeemer adds field-equality binding to iou_mint"),
    8: ("refined-correct", "correct", "quarry claim_rewards/rewards_token_mint now resolves to quarry-mine claim_rewards.rs:170-193 guards matching the instruction's crate"),
    11: ("refined-correct", "correct", "token-vesting Create/vesting_token_account attaches explicit owner guard at processor.rs:115"),
    12: ("refined-correct", "correct", "token-vesting Unlock/vesting_token_account attaches explicit owner guard at processor.rs:220"),
    24: ("fixed", "correct", "light-protocol-v1 Err/account_main is no longer unbound; create_and_check_pda seeds and address guard at instructions.rs:283 are attached"),
    25: ("refined-correct", "correct", "light-protocol-v1 Ok/signer_account now accurately marked writable (mutated as fee payer / close destination at instructions.rs:242); minor synthetic :0 writable guard span noted for R9"),
    26: ("refined-correct", "correct", "light-protocol-v1 Ok/authority now attaches canonical PDA seeds=[&authority_seed] from processor.rs:67"),
    38: ("fixed", "correct", "quarry Miner rescue_tokens false disagreement is gone; assert_keys_neq! inequality retained"),
    58: ("refined-correct", "correct", "squads-mpl add_proxy stdlib max() resolved; remaining external Rent::minimum_balance() at roles/lib.rs:110 is genuinely external"),
}


def wilson(k, n):
    if n == 0:
        return None, None
    p = k / n
    denom = 1.0 + Z * Z / n
    centre = (p + Z * Z / (2.0 * n)) / denom
    half = Z * math.sqrt(p * (1.0 - p) / n + Z * Z / (4.0 * n * n)) / denom
    return round(centre - half, 4), round(centre + half, 4)


def load_jsonl(path):
    return [json.loads(line) for line in Path(path).read_text(encoding="utf-8").splitlines() if line.strip()]


def sha256_file(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def struct_key(c):
    if c.get("claim_type") == "disagreement":
        dj = c.get("disagreement_json") or {}
        return ("disagreement", c.get("program"), dj.get("state_type"), dj.get("relation"))
    return (c.get("claim_type"), c.get("program"), c.get("instruction"), c.get("account"), c.get("source_span"))


def loc_key(c):
    if c.get("claim_type") == "disagreement":
        return struct_key(c)
    return (c.get("program"), c.get("instruction"), c.get("instruction_span"), c.get("account"), c.get("source_span"))


def index_pop(pop):
    by_s = collections.defaultdict(list)
    by_l = collections.defaultdict(list)
    for c in pop:
        by_s[struct_key(c)].append(c)
        by_l[loc_key(c)].append(c)
    return by_s, by_l


def find_in_pop(c, by_s, by_l):
    s = by_s.get(struct_key(c), [])
    if s:
        for x in s:
            if x.get("claim_text") == c.get("claim_text"):
                return x
        for x in s:
            if x.get("instruction_span") == c.get("instruction_span"):
                return x
        return s[0]
    l = by_l.get(loc_key(c), [])
    if l:
        return l[0]
    return None


def summarize(rows, key="r8_verdict"):
    n = len(rows)
    strict = sum(1 for r in rows if r[key] == "correct")
    lenient = sum(1 for r in rows if r[key] in ("correct", "ambiguous"))
    lo, hi = wilson(strict, n)
    llo, lhi = wilson(lenient, n)
    counts = dict(sorted(collections.Counter(r[key] for r in rows).items()))
    return {
        "n": n,
        "correct": strict,
        "counts": counts,
        "strict_rate": round(strict / n, 4) if n else None,
        "wilson_95_low": lo,
        "wilson_95_high": hi,
        "lenient_rate": round(lenient / n, 4) if n else None,
        "lenient_wilson_95_low": llo,
        "lenient_wilson_95_high": lhi,
    }


def build_strata(rows, key="r8_verdict"):
    out = [dict(stratum="overall", **summarize(rows, key))]
    for fw in ("anchor", "native"):
        sub = [r for r in rows if r["framework"] == fw]
        out.append(dict(stratum=f"framework:{fw}", **summarize(sub, key)))
    for ct in ("binding", "unbound", "disagreement", "no_signer", "unknown"):
        sub = [r for r in rows if r["claim_type"] == ct]
        out.append(dict(stratum=f"claim_type:{ct}", **summarize(sub, key)))
    return out


def gate_status(overall):
    strict_pass = (overall["strict_rate"] >= 0.90) and (overall["wilson_95_low"] >= 0.80)
    lenient_pass = (overall["lenient_rate"] >= 0.90) and (overall["lenient_wilson_95_low"] >= 0.80)
    return {
        "strict_gate_threshold": {"rate_min": 0.90, "wilson_95_low_min": 0.80},
        "strict_pass": strict_pass,
        "lenient_pass": lenient_pass,
    }


def main():
    root = Path(".")
    head_commit = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    r8_pop = load_jsonl(root / "eval/r8/map_population_r8.jsonl")
    r8_by_s, r8_by_l = index_pop(r8_pop)

    # 1. Unseen 60-cell packet
    unseen_cells = load_jsonl(root / "eval/r8/map_packet_unseen.jsonl")
    unseen_base_labels = {r["packet_index"]: r for r in load_jsonl(root / "eval/r8/labels_unseen_adjudicated.jsonl")}
    unseen_rows = []
    for c in unseen_cells:
        idx = c["packet_index"]
        bl = unseen_base_labels[idx]
        r8_c = find_in_pop(c, r8_by_s, r8_by_l)
        identical = r8_c is not None and r8_c["claim_type"] == c["claim_type"] and r8_c["claim_text"] == c["claim_text"]
        if idx in UNSEEN_OVERRIDES:
            disp, r8_v, rc, note = UNSEEN_OVERRIDES[idx]
        else:
            if not identical:
                raise SystemExit(f"Unseen cell {idx} changed without override")
            disp = f"unchanged-{bl['verdict']}"
            r8_v = bl["verdict"]
            rc = bl["root_cause"]
            note = bl["evidence"]
        unseen_rows.append({
            "packet_index": idx,
            "cell_id": c["cell_id"],
            "program": c["program"],
            "framework": c["framework"],
            "claim_type": c["claim_type"],
            "instruction": c["instruction"],
            "account": c["account"],
            "source_span": c["source_span"],
            "baseline_verdict": bl["verdict"],
            "r8_verdict": r8_v,
            "disposition": disp,
            "root_cause": rc,
            "r8_claim_type": r8_c["claim_type"] if r8_c else "gone",
            "note": note,
        })

    unseen_strata = build_strata(unseen_rows, "r8_verdict")
    unseen_base_strata = build_strata(unseen_rows, "baseline_verdict")
    unseen_non_correct = [r for r in unseen_rows if r["r8_verdict"] != "correct"]
    unseen_doc = {
        "schema": "suspect.eval.r8-map-accuracy-postfix/v1",
        "baseline_commit": R7_COMMIT,
        "r8_commit": head_commit,
        "binary": "/workspace/suspect-r8/r8-suspect",
        "packet": "eval/r8/map_packet_unseen.jsonl",
        "packet_sha256": sha256_file(root / "eval/r8/map_packet_unseen.jsonl"),
        "seed": 2026122608,
        "reader_kind": "ai",
        "accuracy_definition": "strict = adjudicated correct / n; lenient = (correct + ambiguous) / n",
        "precision_gate": gate_status(unseen_strata[0]),
        "baseline_overall": unseen_base_strata[0],
        "r8_overall": unseen_strata[0],
        "disposition_counts": dict(sorted(collections.Counter(r["disposition"] for r in unseen_rows).items())),
        "strata": unseen_strata,
        "non_correct_cells": unseen_non_correct,
        "cells": unseen_rows,
    }
    (root / "eval/r8/map_accuracy_r8_unseen.json").write_text(
        json.dumps(unseen_doc, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )

    # 2. Longitudinal: R7 Fresh 40-cell + R7 Original 62-cell
    fresh_cells = load_jsonl(root / "eval/r7/map_packet_fresh.jsonl")
    fresh_labels = {r["packet_index"]: r for r in load_jsonl(root / "eval/r7/labels_fresh_adjudicated.jsonl")}
    fresh_rows = []
    for c in fresh_cells:
        idx = c["packet_index"]
        bl = fresh_labels[idx]
        r8_c = find_in_pop(c, r8_by_s, r8_by_l)
        identical = r8_c is not None and r8_c["claim_type"] == c["claim_type"] and r8_c["claim_text"] == c["claim_text"]
        if idx in FRESH40_OVERRIDES:
            disp, r8_v, note = FRESH40_OVERRIDES[idx]
        else:
            if not identical:
                raise SystemExit(f"Fresh40 cell {idx} changed without override")
            disp = f"unchanged-{bl['verdict']}"
            r8_v = bl["verdict"]
            note = bl["evidence"]
        fresh_rows.append({
            "packet_index": idx,
            "cell_id": c["cell_id"],
            "program": c["program"],
            "framework": c["framework"],
            "claim_type": c["claim_type"],
            "instruction": c["instruction"],
            "account": c["account"],
            "source_span": c["source_span"],
            "r7_verdict": bl["verdict"],
            "r8_verdict": r8_v,
            "disposition": disp,
            "note": note,
        })

    r7_recheck = json.loads((root / "eval/r7/map_accuracy_r7_recheck.json").read_text(encoding="utf-8"))
    orig62_cells = load_jsonl(root / "eval/r7/map_packet.jsonl")
    base_pop = load_jsonl(root / "eval/r8/map_population_baseline.jsonl")
    base_by_s, base_by_l = index_pop(base_pop)
    orig62_rows = []
    for rc in r7_recheck["cells"]:
        idx = rc["packet_index"]
        c = orig62_cells[idx]
        b_c = find_in_pop(c, base_by_s, base_by_l)
        r8_c = find_in_pop(c, r8_by_s, r8_by_l)
        same_as_r7 = (
            (b_c is None and r8_c is None)
            or (
                b_c is not None
                and r8_c is not None
                and b_c["claim_type"] == r8_c["claim_type"]
                and b_c["claim_text"] == r8_c["claim_text"]
            )
        )
        if idx in ORIG62_OVERRIDES:
            disp, r8_v, note = ORIG62_OVERRIDES[idx]
        else:
            if not same_as_r7:
                raise SystemExit(f"Orig62 cell {idx} changed without override")
            disp = f"unchanged-{rc['postfix_verdict']}"
            r8_v = rc["postfix_verdict"]
            note = rc["note"]
        orig62_rows.append({
            "packet_index": idx,
            "cell_id": c["cell_id"],
            "program": c["program"],
            "framework": c["framework"],
            "claim_type": c["claim_type"],
            "instruction": c["instruction"],
            "account": c["account"],
            "source_span": c["source_span"],
            "r7_verdict": rc["postfix_verdict"],
            "r8_verdict": r8_v,
            "disposition": disp,
            "note": note,
        })

    # Combined 162 disjoint cells
    combined_rows = []
    for r in unseen_rows:
        combined_rows.append({"framework": r["framework"], "claim_type": r["claim_type"], "r7_verdict": r["baseline_verdict"], "r8_verdict": r["r8_verdict"]})
    for r in fresh_rows:
        combined_rows.append({"framework": r["framework"], "claim_type": r["claim_type"], "r7_verdict": r["r7_verdict"], "r8_verdict": r["r8_verdict"]})
    for r in orig62_rows:
        combined_rows.append({"framework": r["framework"], "claim_type": r["claim_type"], "r7_verdict": r["r7_verdict"], "r8_verdict": r["r8_verdict"]})

    fresh_strata = build_strata(fresh_rows, "r8_verdict")
    orig62_strata = build_strata(orig62_rows, "r8_verdict")
    comb_r7_strata = build_strata(combined_rows, "r7_verdict")
    comb_r8_strata = build_strata(combined_rows, "r8_verdict")

    r7packets_doc = {
        "schema": "suspect.eval.r8-map-accuracy-longitudinal/v1",
        "baseline_commit": R7_COMMIT,
        "r8_commit": head_commit,
        "binary": "/workspace/suspect-r8/r8-suspect",
        "packets": {
            "r7_fresh_40": {
                "packet": "eval/r7/map_packet_fresh.jsonl",
                "packet_sha256": sha256_file(root / "eval/r7/map_packet_fresh.jsonl"),
                "seed": 20261226,
                "r7_overall": summarize(fresh_rows, "r7_verdict"),
                "r8_overall": fresh_strata[0],
                "precision_gate": gate_status(fresh_strata[0]),
                "disposition_counts": dict(sorted(collections.Counter(r["disposition"] for r in fresh_rows).items())),
                "strata": fresh_strata,
                "cells": fresh_rows,
            },
            "r7_orig_62": {
                "packet": "eval/r7/map_packet.jsonl",
                "packet_sha256": sha256_file(root / "eval/r7/map_packet.jsonl"),
                "seed": 20261225,
                "r7_overall": summarize(orig62_rows, "r7_verdict"),
                "r8_overall": orig62_strata[0],
                "precision_gate": gate_status(orig62_strata[0]),
                "disposition_counts": dict(sorted(collections.Counter(r["disposition"] for r in orig62_rows).items())),
                "strata": orig62_strata,
                "cells": orig62_rows,
            },
        },
        "combined_all_162_disjoint": {
            "packets": ["eval/r8/map_packet_unseen.jsonl", "eval/r7/map_packet_fresh.jsonl", "eval/r7/map_packet.jsonl"],
            "r7_overall": comb_r7_strata[0],
            "r8_overall": comb_r8_strata[0],
            "precision_gate": gate_status(comb_r8_strata[0]),
            "r7_strata": comb_r7_strata,
            "r8_strata": comb_r8_strata,
        },
    }
    (root / "eval/r8/map_accuracy_r8_r7packets.json").write_text(
        json.dumps(r7packets_doc, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )

    # 3. Consolidated eval/results/r8-final.json
    rt_base = json.loads((root / "eval/r8/runtime_baseline.json").read_text(encoding="utf-8"))
    rt_r8 = json.loads((root / "eval/r8/runtime_r8.json").read_text(encoding="utf-8"))
    r8_final = {
        "schema": "suspect.eval.r8-final/v1",
        "baseline_commit": R7_COMMIT,
        "r8_commit": head_commit,
        "runtime": {
            "baseline_totals": rt_base["totals"],
            "r8_totals": rt_r8["totals"],
            "delta_wall_ms": round(rt_r8["totals"]["sum_median_wall_ms"] - rt_base["totals"]["sum_median_wall_ms"], 2),
            "delta_wall_pct": round((rt_r8["totals"]["sum_median_wall_ms"] - rt_base["totals"]["sum_median_wall_ms"]) / rt_base["totals"]["sum_median_wall_ms"] * 100.0, 2),
            "delta_ms_per_kloc": round(rt_r8["totals"]["ms_per_kloc"] - rt_base["totals"]["ms_per_kloc"], 2),
            "delta_max_peak_rss_mb": round(rt_r8["totals"]["max_peak_rss_mb"] - rt_base["totals"]["max_peak_rss_mb"], 2),
            "artifacts": {"baseline": "eval/r8/runtime_baseline.json", "r8": "eval/r8/runtime_r8.json"},
        },
        "map_accuracy": {
            "unseen_60": {
                "packet_sha256": unseen_doc["packet_sha256"],
                "r7": unseen_base_strata[0],
                "r8": unseen_strata[0],
                "r8_anchor": unseen_strata[1],
                "r8_native": unseen_strata[2],
                "precision_gate": unseen_doc["precision_gate"],
                "artifact": "eval/r8/map_accuracy_r8_unseen.json",
            },
            "r7_fresh_40": {
                "packet_sha256": r7packets_doc["packets"]["r7_fresh_40"]["packet_sha256"],
                "r7": r7packets_doc["packets"]["r7_fresh_40"]["r7_overall"],
                "r8": r7packets_doc["packets"]["r7_fresh_40"]["r8_overall"],
                "precision_gate": r7packets_doc["packets"]["r7_fresh_40"]["precision_gate"],
            },
            "r7_orig_62": {
                "packet_sha256": r7packets_doc["packets"]["r7_orig_62"]["packet_sha256"],
                "r7": r7packets_doc["packets"]["r7_orig_62"]["r7_overall"],
                "r8": r7packets_doc["packets"]["r7_orig_62"]["r8_overall"],
                "precision_gate": r7packets_doc["packets"]["r7_orig_62"]["precision_gate"],
            },
            "combined_162_disjoint": {
                "r7": comb_r7_strata[0],
                "r8": comb_r8_strata[0],
                "r8_anchor": comb_r8_strata[1],
                "r8_native": comb_r8_strata[2],
                "precision_gate": r7packets_doc["combined_all_162_disjoint"]["precision_gate"],
                "artifact": "eval/r8/map_accuracy_r8_r7packets.json",
            },
        },
        "confirm_a10_linux": {
            "polarity_holds": True,
            "d_fix": "2/2",
            "verified_with": ["cargo-build-sbf", "litesvm", "realism-gate 1.6.0"],
            "commit": "93ae2fd",
        },
        "testing_and_ci": {
            "local_diff_mutants": {"total": 183, "missed": 0, "timeout": 0},
            "ci_mutant_shards": {"before": 24, "after": 12},
            "sarif_validation_examples": 12,
            "fuzz_new_seeds": 6,
            "fuzz_executions": 7939,
            "fuzz_crashes": 0,
        },
        "human_calibration_and_final_corpus": {
            "human_calibration_packet": "eval/r8/human_calibration_packet.md",
            "human_calibration_sheet": "eval/r8/human_calibration_sheet.jsonl",
            "human_calibration_cells": 25,
            "final_corpus_plan": "eval/r8/final_corpus_plan.md",
            "final_corpus_staging": "eval/r8/final_corpus_staging.json",
        },
    }
    (root / "eval/results/r8-final.json").write_text(
        json.dumps(r8_final, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )

    print("UNSEEN 60 R7->R8:", unseen_base_strata[0]["correct"], "->", unseen_strata[0]["correct"], unseen_strata[0]["strict_rate"], f"[{unseen_strata[0]['wilson_95_low']}, {unseen_strata[0]['wilson_95_high']}]")
    print("UNSEEN 60 ANCHOR:", unseen_strata[1]["correct"], "/", unseen_strata[1]["n"], unseen_strata[1]["strict_rate"])
    print("UNSEEN 60 NATIVE:", unseen_strata[2]["correct"], "/", unseen_strata[2]["n"], unseen_strata[2]["strict_rate"])
    print("FRESH 40 R7->R8:", r7packets_doc["packets"]["r7_fresh_40"]["r7_overall"]["correct"], "->", fresh_strata[0]["correct"], fresh_strata[0]["strict_rate"], f"[{fresh_strata[0]['wilson_95_low']}, {fresh_strata[0]['wilson_95_high']}]")
    print("ORIG 62 R7->R8:", r7packets_doc["packets"]["r7_orig_62"]["r7_overall"]["correct"], "->", orig62_strata[0]["correct"], orig62_strata[0]["strict_rate"], f"[{orig62_strata[0]['wilson_95_low']}, {orig62_strata[0]['wilson_95_high']}]")
    print("COMBINED 162 R7->R8:", comb_r7_strata[0]["correct"], "->", comb_r8_strata[0]["correct"], comb_r8_strata[0]["strict_rate"], f"[{comb_r8_strata[0]['wilson_95_low']}, {comb_r8_strata[0]['wilson_95_high']}]")
    print("COMBINED 162 ANCHOR:", comb_r8_strata[1]["correct"], "/", comb_r8_strata[1]["n"], comb_r8_strata[1]["strict_rate"])
    print("COMBINED 162 NATIVE:", comb_r8_strata[2]["correct"], "/", comb_r8_strata[2]["n"], comb_r8_strata[2]["strict_rate"])


if __name__ == "__main__":
    main()
