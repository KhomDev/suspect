#!/usr/bin/env python3
"""Draw a seeded TUNE construction-precision sample (R3 B2.3).

Scans the `TUNE` panel at a named parameter setting, collects every emitted
hypothesis, draws a seeded sample stratified by generator, and writes:

  * `sample.json` - the full items (generator included; never shown to a reader);
  * `blind.json`  - the reader packet: mechanism, message, file and line span,
                    and the code around the site, with **no generator id**;
  * `mapping.json`- the `precision_stats.py` mapping (item id -> generator).

The seed is Amendment 3 A3.6's `20261203`. The reader labels `blind.json` with
`real`/`false`; a hypothesis is `real` only when the cited code is wrong or
unchecked in the way the mechanism claims.

    precision_sample.py --panel .corpus/panel --out .corpus/precision-r3 \
        [--per-generator 10] [--params SX02.untyped_value_path=1]
"""
from __future__ import annotations

import argparse
import json
import random
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

SEED = 20261203
PANEL = [
    "orca-whirlpools",
    "raydium-clmm",
    "marginfi-v2",
    "squads-v4",
    "marinade-liquid-staking",
    "kamino-klend",
    "tensor-marketplace",
    "meteora-damm-v2",
]


def scan(binary: str, target: Path, params: list[str]) -> dict:
    args = [binary, "scan", str(target), "--json", "--budget", "50", "--experimental"]
    for p in params:
        args += ["--param", p]
    return json.loads(subprocess.check_output(args, text=True, stderr=subprocess.DEVNULL))


def excerpt(root: Path, where: dict, pad: int = 6) -> str:
    path = root / where["file"]
    try:
        lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    except OSError:
        return ""
    a = max(0, where["start"] - 1 - pad)
    b = min(len(lines), where.get("end", where["start"]) + pad)
    return "\n".join(f"{i + 1:5d}| {lines[i]}" for i in range(a, b))


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--panel", default=".corpus/panel")
    ap.add_argument("--binary", default="target/debug/suspect.exe")
    ap.add_argument("--out", default=".corpus/precision-r3")
    ap.add_argument("--per-generator", type=int, default=10)
    ap.add_argument("--param", action="append", default=[])
    args = ap.parse_args()

    items = []
    for repo in PANEL:
        root = Path(args.panel) / repo
        if not root.is_dir():
            continue
        run = scan(args.binary, root, args.param)
        for h in run.get("hypotheses", []) + run.get("parked", []):
            items.append(
                {
                    "id": f"{repo}:{h['id']}",
                    "repo": repo,
                    "generator": h["generator"],
                    "mechanism": h["mechanism"],
                    "message": h.get("message", ""),
                    "where": h["where"],
                    "entry_points": h.get("entry_points", []),
                }
            )

    by_gen: dict[str, list[dict]] = defaultdict(list)
    for it in items:
        by_gen[it["generator"]].append(it)
    rng = random.Random(SEED)
    sample = []
    for gen in sorted(by_gen):
        group = sorted(by_gen[gen], key=lambda i: i["id"])
        rng.shuffle(group)
        sample.extend(group[: args.per_generator])

    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    (out / "sample.json").write_text(json.dumps({"seed": SEED, "items": sample}, indent=2) + "\n", encoding="utf-8")

    blind = {"seed": SEED, "instructions": (out / "INSTRUCTIONS.md").read_text(encoding="utf-8")
             if (out / "INSTRUCTIONS.md").exists() else "", "items": {}}
    mapping = {"seed": SEED, "items": {}}
    for it in sample:
        root = Path(args.panel) / it["repo"]
        where = it["where"][0]
        blind["items"][it["id"]] = {
            "mechanism": it["mechanism"],
            "message": it["message"],
            "file": f"{it['repo']}/{where['file']}",
            "lines": [where["start"], where.get("end", where["start"])],
            "code": excerpt(root, where),
        }
        mapping["items"][it["id"]] = {"generator": it["generator"], "repo": it["repo"], "file": where["file"]}
    (out / "blind.json").write_text(json.dumps(blind, indent=2) + "\n", encoding="utf-8")
    (out / "mapping.json").write_text(json.dumps(mapping, indent=2) + "\n", encoding="utf-8")

    counts = {g: len(v) for g, v in sorted(by_gen.items())}
    print("emitted per generator:", counts, "total", len(items))
    print("sample:", len(sample), {g: sum(1 for i in sample if i["generator"] == g) for g in counts})
    print(f"wrote {out}/sample.json, blind.json, mapping.json")
    return 0


if __name__ == "__main__":
    sys.exit(main())
