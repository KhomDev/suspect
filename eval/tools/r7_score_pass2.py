#!/usr/bin/env python3
import argparse
import collections
import hashlib
import json
import math
from pathlib import Path

Z = 1.959963984540054
VERDICTS = ["correct", "incorrect", "ambiguous"]
R7_COMMIT = "b2627de3f11af9f1c9db071b07f9b787a35521b1"

DISPOSITIONS = {
0: ("unchanged-correct", "correct", "claim text identical to baseline"),
1: ("unchanged-correct", "correct", "claim text identical to baseline"),
2: ("fixed", "correct", "false bound_to custody (field equality, declared on custody) is gone; bound_to is lp_token_account and pool"),
3: ("fixed", "correct", "false guard pool.aum_usd, pool.key() at remove_liquidity.rs:132 and :234 is gone"),
4: ("unchanged-correct", "correct", "claim text identical to baseline"),
5: ("unchanged-correct", "correct", "claim text identical to baseline"),
6: ("unchanged-correct", "correct", "claim text identical to baseline"),
7: ("fixed", "correct", "redeem_all_tokens now lists the cpi-callee spl_token::transfer guard at redeem_cpi.rs:32"),
8: ("fixed", "correct", "claim_rewards now lists the access_control validate guards on rewards_token_mint"),
9: ("unchanged-correct", "correct", "claim text identical to baseline"),
10: ("unchanged-correct", "correct", "original owner guard remains; added destination-address check matches processor.rs:295; duplicate owner guard is redundant, not false"),
11: ("fixed", "correct", "owner check span moved from next_account_info line 84 to the check at processor.rs:115, site helper instead of attribute"),
12: ("fixed", "correct", "owner check span moved from next_account_info line 195 to the check at processor.rs:220, site helper instead of attribute"),
13: ("fixed", "correct", "signer and owner check spans now point at processor.rs:300-303 and :307, site helper; residual duplicate constraint labels the same owner comparison as address ="),
14: ("unchanged-correct", "correct", "claim text identical to baseline"),
15: ("unchanged-correct", "correct", "claim text identical to baseline"),
16: ("unchanged-correct", "correct", "claim text identical to baseline"),
17: ("unchanged-correct", "correct", "claim text identical to baseline"),
18: ("unchanged-correct", "correct", "claim text identical to baseline"),
19: ("unchanged-correct", "correct", "claim text identical to baseline"),
20: ("unchanged-correct", "correct", "claim text identical to baseline"),
21: ("unchanged-correct", "correct", "claim text identical to baseline"),
22: ("unchanged-correct", "correct", "claim text identical to baseline"),
23: ("unchanged-correct", "correct", "claim text identical to baseline"),
24: ("still-incorrect", "incorrect", "Err account_main is still unbound; create_and_check_pda at instructions.rs:283 still not attached"),
25: ("fixed", "correct", "Ok signer_account is no longer unbound; entrypoint signer check at lib.rs:54-57 is attached"),
26: ("fixed", "correct", "Ok authority is no longer unbound; expected_authority_pubkey check at processor.rs:72 is attached"),
27: ("unchanged-correct", "correct", "claim text identical to baseline"),
28: ("unchanged-correct", "correct", "claim text identical to baseline"),
29: ("unchanged-correct", "correct", "claim text identical to baseline"),
30: ("fixed", "correct", "thread_delete moved from missing_in to enforced_in for Thread authority == authority.key()"),
31: ("unchanged-correct", "correct", "claim text identical to baseline"),
32: ("ambiguous", "ambiguous", "Fee seeds include worker.key() disagreement is unchanged"),
33: ("fixed", "correct", "relation is now dispensing_custody.key() != receiving_custody.key()"),
34: ("unchanged-correct", "correct", "claim text identical to baseline"),
35: ("fixed", "correct", "ambiguous relation mint == lp_token_mint.key() is no longer printed"),
36: ("fixed", "correct", "Position owner relation is now enforced in add_collateral, close_position and remove_collateral, and missing in liquidate"),
37: ("unchanged-correct", "correct", "claim text identical to baseline"),
38: ("still-incorrect", "incorrect", "Miner rescue_tokens disagreement still says spl_token::transfer binds it to miner_token_account and drops the assert_keys_neq inequality"),
39: ("unchanged-correct", "correct", "claim text identical to baseline"),
40: ("ambiguous", "ambiguous", "MsTransaction ms == multisig.key() disagreement is unchanged"),
41: ("unchanged-correct", "correct", "claim text identical to baseline"),
42: ("unchanged-correct", "correct", "claim text identical to baseline"),
43: ("unchanged-correct", "correct", "claim text identical to baseline"),
44: ("fixed", "correct", "false no_signer line on the light Err arm is gone"),
45: ("fixed", "correct", "false no_signer line on the light Ok arm is gone"),
46: ("unchanged-correct", "correct", "claim text identical to baseline"),
47: ("ambiguous", "ambiguous", "token-vesting Init no_signer line is unchanged"),
48: ("ambiguous", "ambiguous", "thread_exec eq unknown is unchanged"),
49: ("unchanged-correct", "correct", "claim text identical to baseline"),
50: ("unchanged-correct", "correct", "claim text identical to baseline"),
51: ("fixed", "correct", "reason no longer names SnapshotFrame::eq; it now says method eq on an unresolved receiver"),
52: ("unchanged-correct", "correct", "claim text identical to baseline"),
53: ("unchanged-correct", "correct", "claim text identical to baseline"),
54: ("unchanged-correct", "correct", "claim text identical to baseline"),
55: ("unchanged-correct", "correct", "claim text identical to baseline"),
56: ("unchanged-correct", "correct", "claim text identical to baseline"),
57: ("fixed", "correct", "false unknown for self.stake.validate() is gone"),
58: ("unchanged-correct", "correct", "claim text identical to baseline"),
59: ("fixed", "correct", "false unknown for usize::from in reject_transaction is gone"),
60: ("fixed", "correct", "false unknown for usize::from in cancel_transaction is gone"),
61: ("fixed", "correct", "false instruction Err and its unknown are gone"),
}


def wilson(k, n):
    if n == 0:
        return None, None
    p = k / n
    denom = 1 + Z * Z / n
    centre = (p + Z * Z / (2 * n)) / denom
    half = Z * math.sqrt(p * (1 - p) / n + Z * Z / (4 * n * n)) / denom
    return round(centre - half, 4), round(centre + half, 4)


def kappa(pairs):
    n = len(pairs)
    if n == 0:
        return None
    agree = sum(1 for a, b in pairs if a == b) / n
    ca = collections.Counter(a for a, _ in pairs)
    cb = collections.Counter(b for _, b in pairs)
    pe = sum((ca[v] / n) * (cb[v] / n) for v in VERDICTS)
    if pe == 1:
        return 1.0 if agree == 1 else None
    return round((agree - pe) / (1 - pe), 4)


def load(path):
    return [json.loads(l) for l in Path(path).read_text().splitlines() if l.strip()]


def summary(rows, verdict_key):
    n = len(rows)
    strict = sum(1 for r in rows if r[verdict_key] == "correct")
    lenient = sum(1 for r in rows if r[verdict_key] in ("correct", "ambiguous"))
    lo, hi = wilson(strict, n)
    llo, lhi = wilson(lenient, n)
    return {
        "n": n,
        "correct": strict,
        "counts": dict(collections.Counter(r[verdict_key] for r in rows)),
        "strict_rate": round(strict / n, 4) if n else None,
        "wilson_95_low": lo,
        "wilson_95_high": hi,
        "lenient_rate": round(lenient / n, 4) if n else None,
        "lenient_wilson_95_low": llo,
        "lenient_wilson_95_high": lhi,
    }


def find_postfix(cell, pop):
    same = [c for c in pop if c["cell_id"] == cell["cell_id"]]
    if same:
        return "identical", same[0]["claim_text"]
    if cell["claim_type"] == "disagreement":
        d0 = cell.get("disagreement_json") or {}
        hits = []
        for c in pop:
            if c["program"] != cell["program"] or c["claim_type"] != "disagreement":
                continue
            d = c.get("disagreement_json") or {}
            if d.get("state_type") == d0.get("state_type") and d.get("relation") == d0.get("relation"):
                hits.append(c)
        if hits:
            return "same-relation", hits[0]["claim_text"]
        return "absent", None
    hits = [
        c for c in pop
        if c["program"] == cell["program"]
        and c.get("instruction") == cell.get("instruction")
        and c.get("account") == cell.get("account")
        and c.get("source_span") == cell.get("source_span")
        and c["claim_type"] in ("binding", "unbound", "no_signer", "unknown")
    ]
    if cell["claim_type"] in ("unknown", "no_signer"):
        hits = [
            c for c in pop
            if c["program"] == cell["program"]
            and c["claim_type"] == cell["claim_type"]
            and c.get("instruction") == cell.get("instruction")
            and c.get("source_span") == cell.get("source_span")
        ]
    if not hits:
        return "absent", None
    if len(hits) == 1:
        return "changed", hits[0]["claim_text"]
    return "changed-multiple", [h["claim_text"] for h in hits]


def score_recheck(out):
    packet = load(out / "map_packet.jsonl")
    adj = {r["packet_index"]: r for r in load(out / "labels_adjudicated.jsonl")}
    pop = load(out / "map_population_r7.jsonl")
    cells = []
    for p in packet:
        i = p["packet_index"]
        disp, after, note = DISPOSITIONS[i]
        before = adj[i]["verdict"]
        match, text = find_postfix(p, pop)
        cells.append({
            "packet_index": i,
            "cell_id": p["cell_id"],
            "claim_type": p["claim_type"],
            "framework": p["framework"],
            "program": p["program"],
            "instruction": p.get("instruction"),
            "account": p.get("account"),
            "source_span": p.get("source_span"),
            "baseline_verdict": before,
            "postfix_verdict": after,
            "disposition": disp,
            "postfix_match": match,
            "baseline_claim_text": p["claim_text"],
            "postfix_claim_text": text,
            "note": note,
            "reader_kind": "ai",
        })
    if len(cells) != 62:
        raise SystemExit(f"expected 62 cells, got {len(cells)}")
    before_rows = [{"verdict": c["baseline_verdict"], "claim_type": c["claim_type"], "framework": c["framework"]} for c in cells]
    after_rows = [{"verdict": c["postfix_verdict"], "claim_type": c["claim_type"], "framework": c["framework"]} for c in cells]

    def block(name, pred):
        b = [r for r in before_rows if pred(r)]
        a = [r for r in after_rows if pred(r)]
        bs = summary(b, "verdict")
        aa = summary(a, "verdict")
        delta = None
        if bs["strict_rate"] is not None and aa["strict_rate"] is not None:
            delta = round(aa["strict_rate"] - bs["strict_rate"], 4)
        return {"stratum": name, "before": bs, "after": aa, "strict_rate_delta": delta}

    strata = [block("overall", lambda r: True)]
    for ct in ["binding", "unbound", "disagreement", "no_signer", "unknown"]:
        strata.append(block(f"claim_type:{ct}", lambda r, ct=ct: r["claim_type"] == ct))
    for fw in ["anchor", "native"]:
        strata.append(block(f"framework:{fw}", lambda r, fw=fw: r["framework"] == fw))
    disp_counts = dict(collections.Counter(c["disposition"] for c in cells))
    regressions = [c["packet_index"] for c in cells if c["disposition"] == "regressed"]
    still = [c["packet_index"] for c in cells if c["disposition"] == "still-incorrect"]
    result = {
        "schema": "suspect.eval.r7-recheck/v1",
        "commit": R7_COMMIT,
        "binary": "/workspace/suspect-r7/r7-suspect",
        "baseline_binary": "/workspace/suspect-r7/baseline-suspect",
        "seed": 20261225,
        "packet": "eval/r7/map_packet.jsonl",
        "packet_sha256": hashlib.sha256((out / "map_packet.jsonl").read_bytes()).hexdigest(),
        "reader_kind": "ai",
        "reader_note": "AI readers, not human. The post-fix disposition of each baseline cell was judged by the same R7 research agent against the Rust source and the post-fix map output.",
        "accuracy_definition": "strict = correct / n; lenient = (correct + ambiguous) / n",
        "disposition_counts": disp_counts,
        "regressed_packet_indices": regressions,
        "still_incorrect_packet_indices": still,
        "strata": strata,
        "cells": cells,
    }
    (out / "map_accuracy_r7_recheck.json").write_text(json.dumps(result, indent=2, sort_keys=True) + "\n")
    print(json.dumps({"dispositions": disp_counts, "regressions": regressions, "still_incorrect": still}, indent=1))
    for s in strata:
        print(s["stratum"], "before", s["before"]["correct"], "/", s["before"]["n"], s["before"]["strict_rate"], s["before"]["wilson_95_low"], s["before"]["wilson_95_high"], "after", s["after"]["correct"], "/", s["after"]["n"], s["after"]["strict_rate"], s["after"]["wilson_95_low"], s["after"]["wilson_95_high"], "delta", s["strict_rate_delta"])


def score_fresh(out):
    packet_path = out / "map_packet_fresh.jsonl"
    digest = hashlib.sha256(packet_path.read_bytes()).hexdigest()
    recorded = (out / "map_packet_fresh.sha256").read_text().split()[0]
    if digest != recorded:
        raise SystemExit(f"fresh packet sha mismatch: {digest} != {recorded}")
    packet = load(packet_path)
    baseline = load(out / "map_packet.jsonl")
    overlap = {c["cell_id"] for c in packet} & {c["cell_id"] for c in baseline}
    if overlap:
        raise SystemExit(f"fresh sample overlaps baseline cell ids: {sorted(overlap)}")
    ra = {r["cell_id"]: r for r in load(out / "labels_fresh_reader_a.jsonl")}
    rb = {r["cell_id"]: r for r in load(out / "labels_fresh_reader_b.jsonl")}
    adj = load(out / "labels_fresh_adjudicated.jsonl")
    ids = [r["cell_id"] for r in adj]
    if set(ids) != set(ra) or set(ids) != set(rb) or set(ids) != {c["cell_id"] for c in packet}:
        raise SystemExit("fresh label files do not cover the same cells")
    pairs = [(ra[i]["verdict"], rb[i]["verdict"]) for i in ids]
    k_all = kappa(pairs)
    agree = sum(1 for x, y in pairs if x == y)
    disagreements = [
        {
            "cell_id": i,
            "packet_index": ra[i]["packet_index"],
            "claim_type": ra[i]["claim_type"],
            "reader_a": ra[i]["verdict"],
            "reader_b": rb[i]["verdict"],
            "adjudicated": next(r["verdict"] for r in adj if r["cell_id"] == i),
        }
        for i in ids if ra[i]["verdict"] != rb[i]["verdict"]
    ]

    def row(name, rows):
        s = summary(rows, "verdict")
        s.update({
            "schema": "suspect.eval.r7-metrics/v1",
            "stratum": name,
            "reader_kind": "ai",
            "reader_note": "AI readers, not human",
            "commit": R7_COMMIT,
        })
        return s

    strata = [row("overall", adj)]
    for ct in ["binding", "unbound", "disagreement", "no_signer", "unknown"]:
        rows = [r for r in adj if r["claim_type"] == ct]
        if rows:
            strata.append(row(f"claim_type:{ct}", rows))
    for fw in ["anchor", "native"]:
        rows = [r for r in adj if r["framework"] == fw]
        if rows:
            strata.append(row(f"framework:{fw}", rows))
    remaining = [
        {
            "packet_index": r["packet_index"],
            "claim_type": r["claim_type"],
            "framework": r["framework"],
            "program": r["program"],
            "instruction": r["instruction"],
            "account": r["account"],
            "source_span": r["source_span"],
            "verdict": r["verdict"],
            "root_cause": r["root_cause"],
            "evidence": r["evidence"],
        }
        for r in adj if r["verdict"] != "correct"
    ]
    overall = strata[0]
    result = {
        "schema": "suspect.eval.r7-metrics-report/v1",
        "commit": R7_COMMIT,
        "seed": 20261226,
        "packet_sha256": digest,
        "reader_kind": "ai",
        "reader_note": "AI readers, not human. Both readers are AI passes by the same R7 research agent: reader A judged from the source lines at the reported span, reader B from the full instruction, helper and Accounts-struct context. They are not independent human auditors.",
        "accuracy_definition": "strict = adjudicated correct / n; lenient = (correct + ambiguous) / n",
        "no_signer_note": "All 4 remaining no_signer cells were in the baseline census, so the fresh sample has 0 no_signer cells. The 40 cells are 10 each of binding, unbound, disagreement and unknown.",
        "agreement": {
            "cohen_kappa_raw_before_adjudication": k_all,
            "observed_agreement": round(agree / len(pairs), 4),
            "cells": len(pairs),
            "disagreements": len(disagreements),
            "disagreement_list": disagreements,
        },
        "precision_gate": {
            "target": "overall accuracy >= 90% with Wilson 95% lower bound >= 80% (Amendment 11 section 3)",
            "strict_rate": overall["strict_rate"],
            "strict_wilson_95_low": overall["wilson_95_low"],
            "strict_pass": overall["strict_rate"] >= 0.9 and overall["wilson_95_low"] >= 0.8,
            "lenient_rate": overall["lenient_rate"],
            "lenient_wilson_95_low": overall["lenient_wilson_95_low"],
        },
        "remaining_non_correct": remaining,
        "strata": strata,
    }
    (out / "map_accuracy_r7_fresh.json").write_text(json.dumps(result, indent=2, sort_keys=True) + "\n")
    print(json.dumps({"overall": overall, "kappa": k_all, "disagreements": len(disagreements), "remaining": remaining}, indent=1))
    for s in strata:
        print(s["stratum"], s["correct"], "/", s["n"], s["strict_rate"], s["wilson_95_low"], s["wilson_95_high"], s["counts"])


def main():
    ap = argparse.ArgumentParser(description="R7 post-fix recheck and fresh-sample scoring")
    ap.add_argument("--dir", default="eval/r7")
    ap.add_argument("--score", choices=["recheck", "fresh", "both"], default="both")
    a = ap.parse_args()
    out = Path(a.dir)
    if a.score in ("recheck", "both"):
        score_recheck(out)
    if a.score in ("fresh", "both"):
        score_fresh(out)


if __name__ == "__main__":
    main()
