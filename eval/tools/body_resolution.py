#!/usr/bin/env python3
"""Body resolution of the native and Pinocchio frontend (R3 B4).

For each program crate it reports the numbers the B4 acceptance is written in:

  * `entry_points`: dispatch arms (or the single entry function) the frontend
    found; a crate with no `entrypoint!` yields 0 and one program-level
    `unknown` with the reason;
  * `body_resolved`: entry points with body facts (writes, reads, sinks,
    arithmetic, guards) or an `Unknown` with a reason - the same definition
    `eval/tools/panel.py` uses;
  * `silent`: entry points with neither, which count against the rate;
  * account kinds, state types, hypotheses at `--experimental`.

    body_resolution.py --target spl-token-lending=.corpus/panel/spl/token-lending/program \
        --out eval/results/body-resolution-r3b4.json

Read-only: it runs `suspect scan --dump-ir` and `--json --experimental`.
"""
from __future__ import annotations

import argparse
import json
import subprocess
import sys
from pathlib import Path


def run_json(args: list[str]) -> dict:
    return json.loads(subprocess.check_output(args, text=True, stderr=subprocess.DEVNULL))


def measure(binary: str, name: str, target: Path) -> dict:
    rec: dict = {"name": name, "path": target.as_posix()}
    if not target.is_dir():
        rec["status"] = "path missing"
        return rec
    ir = run_json([binary, "scan", target.as_posix(), "--dump-ir"])
    run = run_json(
        [binary, "scan", target.as_posix(), "--json", "--budget", "50", "--experimental"]
    )
    eps = ir.get("entry_points", [])
    facts = ("writes", "reads", "sinks", "arith", "guards", "unknowns")
    resolved = sum(1 for e in eps if any(e.get(f) for f in facts))
    silent = sum(1 for e in eps if not any(e.get(f) for f in facts))
    flag_resolved = sum(1 for e in eps if e.get("body_resolved"))
    kinds: dict[str, int] = {}
    for e in eps:
        for a in e.get("accounts", []):
            k = a.get("kind", {}).get("kind", "?")
            kinds[k] = kinds.get(k, 0) + 1
    hyps = run.get("hypotheses", []) + run.get("parked", [])
    per_gen: dict[str, int] = {}
    for h in hyps:
        per_gen[h.get("generator", "?")] = per_gen.get(h.get("generator", "?"), 0) + 1
    rec.update(
        {
            "status": "ok",
            "framework": ir.get("framework"),
            "loc": ir.get("loc", 0),
            "entry_points": len(eps),
            "body_resolved": resolved,
            "body_resolved_flag": flag_resolved,
            "silent": silent,
            "rate": (resolved / len(eps)) if eps else None,
            "accounts": sum(kinds.values()),
            "account_kinds": dict(sorted(kinds.items())),
            "state_types": len(ir.get("state_types", [])),
            "with_writes": sum(1 for e in eps if e.get("writes")),
            "with_sinks": sum(1 for e in eps if e.get("sinks")),
            "hypotheses": len(hyps),
            "hypotheses_per_kloc": run.get("hypotheses_per_kloc"),
            "per_generator": dict(sorted(per_gen.items())),
            "program_unknowns": [u.get("reason", "") for u in ir.get("unknowns", [])],
            "entry_unknowns": sorted(
                {u.get("reason", "") for e in eps for u in e.get("unknowns", [])}
            ),
        }
    )
    return rec


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--binary", default="target/debug/suspect.exe")
    ap.add_argument("--target", action="append", default=[], help="name=path")
    ap.add_argument("--out")
    args = ap.parse_args()
    if not args.target:
        raise SystemExit("pass at least one --target name=path")
    rows = []
    for spec in args.target:
        name, _, path = spec.partition("=")
        rows.append(measure(args.binary, name, Path(path)))
    eps = sum(r.get("entry_points", 0) for r in rows)
    res = sum(r.get("body_resolved", 0) for r in rows)
    flags = sum(r.get("body_resolved_flag", 0) for r in rows)
    silent = sum(r.get("silent", 0) for r in rows)
    for r in rows:
        rate = f"{100.0 * r['body_resolved'] / r['entry_points']:.1f}%" if r.get("entry_points") else "-"
        print(
            f"{r['name']:28s} {r.get('framework', '?'):10s} eps {r.get('entry_points', 0):3d} "
            f"resolved {r.get('body_resolved', 0):3d} ({rate}) silent {r.get('silent', 0)} "
            f"ir-flag {r.get('body_resolved_flag', 0):3d} hyps {r.get('hypotheses', 0)}"
        )
    print(f"pooled: {res}/{eps} resolved ({100.0 * res / eps:.1f}%), IR flag {flags}" if eps else "pooled: 0 entry points")
    out = {
        "schema": "suspect.body-resolution/v1",
        "note": (
            "Entry points are dispatch arms; body-resolved means body facts or an Unknown "
            "with a reason (identical to eval/tools/panel.py). body_resolved_flag is the IR's "
            "own `body_resolved` field. No labels and no truth."
        ),
        "totals": {
            "entry_points": eps,
            "body_resolved": res,
            "body_resolved_flag": flags,
            "silent": silent,
            "rate": (res / eps) if eps else None,
        },
        "programs": rows,
    }
    if args.out:
        Path(args.out).write_text(json.dumps(out, indent=2) + "\n", encoding="utf-8")
        print(f"wrote {args.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
