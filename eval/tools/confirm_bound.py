#!/usr/bin/env python3
"""R6 Phase B (Amendment 8): which of the A1-runnable DEV units can reach a
`suspect confirm` decision at all, from committed files only.

A8.2 defines the unit's hypothesis as the one suspect ranks for the unit's
labelled bug site; if suspect emits none there, the unit is `unconfirmed` with
reason `no-checkable-effect`. `eval/results/dev-r5-v5.json` records, per DEV
unit, `suspect_rank`: the rank of the first hypothesis at the labelled site over
the full `--experimental` list (`first_hit_rank` in `measure.py`), or null.

Usage:
    python3 eval/tools/confirm_bound.py --out eval/results/confirm-b-r6.json
"""
import argparse
import json
import math
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
EXEC = ROOT / "eval/results/c0-exec-r6.json"
DEV = ROOT / "eval/results/dev-r5-v5.json"


def wilson(k, n, z=1.959963984540054):
    if n == 0:
        return None
    p = k / n
    d = 1 + z * z / n
    c = (p + z * z / (2 * n)) / d
    h = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / d
    return [max(0.0, c - h), min(1.0, c + h)]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    ex = json.loads(EXEC.read_text())
    dev = {r["unit_id"]: r for r in json.loads(DEV.read_text())["unit_rows"]}
    runnable = sorted(r["unit_id"] for r in ex["rows"]
                      if r.get("tests_run") and r.get("class") == "public-benchmark")
    rows = []
    for u in runnable:
        d = dev[u]
        rank = d["suspect_rank"]
        if rank is None:
            row = {"unit_id": u, "status": "unconfirmed", "reason": "no-checkable-effect",
                   "dev_status": d["status"], "suspect_rank": None}
        else:
            idx = rank - 1
            hid = d["suspect_top"][idx] if idx < len(d["suspect_top"]) else None
            row = {"unit_id": u, "status": "not-run",
                   "reason": "route-r harness not built (suspect confirm has no code yet)",
                   "dev_status": d["status"], "suspect_rank": rank, "hypothesis": hid}
        row["suspect_at5"] = rank is not None and rank <= 5
        row["b1_at5"] = d["b1_rank"] is not None and d["b1_rank"] <= 5
        rows.append(row)
    n = len(rows)
    decided_max = sum(1 for r in rows if r["status"] == "not-run")
    d_lo, d_hi = 0, decided_max
    out = {
        "schema": "suspect.confirm-bound/v1",
        "preregistration": "eval/PREREGISTRATION_AMENDMENT_8_CONFIRM.md",
        "inputs": ["eval/results/c0-exec-r6.json", "eval/results/dev-r5-v5.json"],
        "n": n,
        "no_checkable_effect": sum(1 for r in rows if r["reason"] == "no-checkable-effect"),
        "not_run": decided_max,
        "D_lower": {"k": d_lo, "n": n, "rate": d_lo / n, "wilson95": wilson(d_lo, n)},
        "D_upper": {"k": d_hi, "n": n, "rate": d_hi / n, "wilson95": wilson(d_hi, n)},
        "decision_rule": "A8.6: D >= 30% keeps Route R; D < 30% builds Route L under a new amendment",
        "decision": "D < 30% for every outcome of the not-run units: Route L under a new amendment"
                    if d_hi / n < 0.30 else "undetermined until the not-run units are run",
        "recall_at5_baseline": {"suspect": sum(r["suspect_at5"] for r in rows),
                                "b1": sum(r["b1_at5"] for r in rows), "n": n,
                                "note": "from dev-r5-v5.json ranks, before any confirm; counts"},
        "not_measured": ["confirmed precision (needs a human reader, A8.4)",
                         "refutation share of K=25 hypotheses (needs confirm runs)",
                         "recall@5 with confirmed ranked first (needs confirm runs)"],
        "rows": rows,
    }
    Path(a.out).write_text(json.dumps(out, indent=1) + "\n")
    print(json.dumps({k: out[k] for k in ("n", "no_checkable_effect", "not_run", "D_lower",
                                          "D_upper", "decision", "recall_at5_baseline")}))


if __name__ == "__main__":
    main()
