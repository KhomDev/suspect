#!/usr/bin/env python3
"""R4: count what the current binary emits on the TUNE panel, per generator and
per instrument (tie share at K=25).

    python eval/tools/panel_counts.py --binary target/debug/suspect.exe --out eval/results/panel-counts-r4.json

Reads `.corpus/panel/*` (the 8 Anchor programs plus SPL/Pinocchio, which the
panel also pins), runs `suspect scan --experimental --budget 50 --json`, and
records:

- hypotheses per generator (the emission that a precision sample is drawn from);
- total hypotheses and hypotheses per kLOC;
- the tie share at K=25: the largest share of the top 25 hypotheses that carry a
  single `rank_score` (R4 redesign §3.4; R3 review §1 measured 48/50 = 96% on the
  arena tree);
- the number of distinct scores in the top 25.

Hypothesis *text* is never written: only counts, scores and spans of the tie
statistic. The panel is TUNE (DEV by rule), so this is in-sample.
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
from collections import Counter
from pathlib import Path


def scan(binary: str, target: Path, budget: int) -> dict:
    out = subprocess.run(
        [binary, "scan", str(target), "--experimental", "--budget", str(budget), "--json"],
        check=True,
        capture_output=True,
        text=True,
    )
    return json.loads(out.stdout)


def tie_share(items: list[dict], k: int = 25) -> dict:
    top = items[:k]
    if not top:
        return {"k": k, "n": 0, "largest": 0, "share": None, "distinct": 0}
    counts = Counter(round(float(h["rank_score"]), 6) for h in top)
    score, n = max(counts.items(), key=lambda kv: kv[1])
    return {
        "k": k,
        "n": len(top),
        "largest": n,
        "share": n / len(top),
        "modal_score": score,
        "distinct": len(counts),
    }


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--binary", default="target/debug/suspect.exe")
    ap.add_argument("--panel", default=".corpus/panel")
    ap.add_argument("--budget", type=int, default=50)
    ap.add_argument("--out")
    args = ap.parse_args()

    rows = []
    totals: Counter[str] = Counter()
    total_h = 0
    total_loc = 0
    pooled_top: list[dict] = []
    for entry in sorted(os.listdir(args.panel)):
        d = Path(args.panel) / entry
        if not d.is_dir():
            continue
        run = scan(args.binary, d, args.budget)
        per_gen = Counter(h["generator"] for h in run["hypotheses"])
        totals.update(per_gen)
        total_h += len(run["hypotheses"])
        total_loc += run["loc"]
        pooled_top.extend(run["hypotheses"])
        rows.append(
            {
                "repo": entry,
                "loc": run["loc"],
                "hypotheses": len(run["hypotheses"]),
                "per_generator": dict(sorted(per_gen.items())),
                "tie": tie_share(run["hypotheses"]),
                "coverage": run["coverage"]["summary"],
            }
        )
    result = {
        "schema": "suspect.panel-counts/v1",
        "note": (
            "In-sample TUNE panel. Counts and rank-score distributions only; no hypothesis "
            "text is recorded."
        ),
        "binary": args.binary,
        "budget": args.budget,
        "repos": rows,
        "totals": {
            "loc": total_loc,
            "hypotheses": total_h,
            "per_generator": dict(sorted(totals.items())),
            "hypotheses_per_kloc": round(total_h * 1000.0 / total_loc, 3) if total_loc else 0.0,
        },
        "tie_pooled": tie_share(sorted(pooled_top, key=lambda h: -float(h["rank_score"]))),
    }
    text = json.dumps(result, indent=2) + "\n"
    if args.out:
        Path(args.out).parent.mkdir(parents=True, exist_ok=True)
        Path(args.out).write_text(text, encoding="utf-8")
        print(f"wrote {args.out}")
    else:
        print(text)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
