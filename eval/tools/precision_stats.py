#!/usr/bin/env python3
"""Agreement and per-generator construction precision for the panel sample.

    precision_stats.py --reader-a A.json --reader-b B.json --mapping mapping.json
        [--adjudication adjudication.json] [--out PRECISION_RESULT.md]

Labels are AI labels, not human labels. A disagreement is not a confirmed
"real": without an adjudication entry it is counted as not-real for the gate.
A generator is enabled by default only if the Wilson lower bound of its real
share is >= 50%; n<5 is counts only.
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

Z = 1.959963984540054


def wilson(k: int, n: int):
    if n < 5:
        return None
    p = k / n
    denom = 1 + Z * Z / n
    centre = (p + Z * Z / (2 * n)) / denom
    half = Z * ((p * (1 - p) / n + Z * Z / (4 * n * n)) ** 0.5) / denom
    return (max(0.0, centre - half), min(1.0, centre + half))


def kappa(a: list[str], b: list[str]) -> tuple[float, float]:
    cats = sorted(set(a) | set(b))
    n = len(a)
    if n == 0:
        return 0.0, 0.0
    po = sum(1 for x, y in zip(a, b) if x == y) / n
    pe = sum((a.count(c) / n) * (b.count(c) / n) for c in cats)
    if pe == 1:
        return po, 1.0
    return po, (po - pe) / (1 - pe)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--reader-a", required=True)
    ap.add_argument("--reader-b")
    ap.add_argument("--mapping", required=True)
    ap.add_argument("--adjudication")
    ap.add_argument("--out", default="eval/panel/PRECISION_RESULT.md")
    args = ap.parse_args()

    ra = json.loads(Path(args.reader_a).read_text(encoding="utf-8"))
    rb = json.loads(Path(args.reader_b).read_text(encoding="utf-8")) if args.reader_b else None
    mapping = json.loads(Path(args.mapping).read_text(encoding="utf-8"))
    adj = (
        json.loads(Path(args.adjudication).read_text(encoding="utf-8"))
        if args.adjudication
        else {}
    )
    ids = sorted(mapping["items"])
    a = [ra[i]["verdict"] for i in ids]
    b = [rb[i]["verdict"] for i in ids] if rb else None
    po, kp = kappa(a, b) if b else (None, None)

    adjudicated: dict[str, str] = {}
    disagreements = []
    for idx, i in enumerate(ids):
        va = a[idx]
        vb = b[idx] if b else None
        if i in adj:
            adjudicated[i] = adj[i]["verdict"]
        elif vb is None:
            adjudicated[i] = va
        elif va == vb:
            adjudicated[i] = va
        else:
            adjudicated[i] = "false"  # conservative: disagreement is not confirmed real
            disagreements.append(i)

    per: dict[str, list[str]] = {}
    for i in ids:
        g = mapping["items"][i]["generator"]
        per.setdefault(g, []).append(adjudicated[i])

    lines = [
        "# Panel construction precision - result",
        "",
        f"Seed `{mapping['seed']}`; n = {len(ids)}.",
        "",
    ]
    if b is None:
        lines += [
            "**One reader only.** No second independent reader was available for this",
            "sample, so Cohen's kappa is NOT MEASURED and this number is weaker than",
            "the two-reader number the gate rule requires. A generator with a PASS here",
            "is not thereby gate-eligible.",
            "",
        ]
    else:
        lines += [
            "Two blinded AI readers; these are AI labels, not human labels.",
            "",
            f"- raw agreement: {sum(1 for x, y in zip(a, b) if x == y)}/{len(ids)}",
            f"- Cohen's kappa (3 categories): {kp:.3f}",
            f"- disagreements counted as not-real unless adjudicated: {len(disagreements)}",
        ]
    lines += [
        "| generator | n | real | rate | Wilson 95% | gate (lower >= 50%) |",
        "|---|---|---|---|---|---|",
    ]
    for g in sorted(per):
        vals = per[g]
        n = len(vals)
        k = sum(1 for v in vals if v == "real")
        w = wilson(k, n)
        gate = "n<5: counts only"
        if w:
            gate = "PASS" if w[0] >= 0.5 else "FAIL"
        lines.append(
            f"| {g} | {n} | {k} | {(k / n):.1%} | "
            f"{'n<5' if w is None else f'[{w[0]:.1%}, {w[1]:.1%}]'} | {gate} |"
        )
    if disagreements:
        lines += ["", "Disagreements (counted not-real unless adjudicated): "
                  + ", ".join(f"`{d}`" for d in disagreements)]
    Path(args.out).write_text("\n".join(lines) + "\n", encoding="utf-8")
    print("\n".join(lines))
    return 0


if __name__ == "__main__":
    sys.exit(main())
