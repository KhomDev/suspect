#!/usr/bin/env python3
"""Measure `suspect` on the real-code panel (prompt 4.0).

The panel is DEV-only: public Anchor/native/Pinocchio programs pinned by repo
and commit, cloned into the gitignored `.corpus/panel/`. It carries no ground
truth and never enters a recall number. It answers one question: does the
frontend read real code?

    panel.py --pins eval/panel/pins.json --binary target/debug/suspect \
        --label before-r1 --out eval/panel/PANEL.md

Metrics, per program and pooled:
  - entry points, and the body-resolution rate: an entry point counts as
    resolved when it has body facts (writes, sinks, arithmetic or guards) or
    carries an Unknown with a reason (prompt 4.0). A silently empty entry point
    counts against the rate.
  - account-kind resolution: the share of accounts classified `Other`.
  - hypotheses per kLOC, per-generator counts, parked share.
  - the not-examined share from the coverage map.

Offline after the first clone. No number is written to docs/.
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from pathlib import Path


def run(cmd: list[str]) -> str:
    return subprocess.check_output(cmd, text=True, stderr=subprocess.DEVNULL)


def tree_sha1(repo: str) -> str:
    return run(["git", "-C", repo, "rev-parse", "HEAD^{tree}"]).strip()


def count_loc(root: Path) -> int:
    total = 0
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = [
            d
            for d in dirnames
            if d not in {"target", ".git", "node_modules", "vendor", "tests", "test", "benches"}
        ]
        for fn in filenames:
            if not fn.endswith(".rs") or fn.endswith("_test.rs"):
                continue
            p = Path(dirpath) / fn
            try:
                with p.open("r", encoding="utf-8", errors="replace") as fh:
                    total += sum(1 for _ in fh)
            except OSError:
                pass
    return total


def scan(binary: str, target: Path) -> tuple[dict, dict]:
    env = dict(os.environ)
    out = run([binary, "scan", str(target), "--json", "--budget", "25", "--experimental"])
    ir = run([binary, "scan", str(target), "--dump-ir"])
    return json.loads(out), json.loads(ir)


def measure(binary: str, prog: dict, corpus: Path) -> dict:
    name = prog["name"]
    dest = corpus / prog.get("clone_dir", name)
    rec: dict = {"name": name, "framework": prog.get("framework"), "status": "ok"}
    if not (dest / ".git").is_dir():
        rec["status"] = "not fetched"
        return rec
    head = run(["git", "-C", str(dest), "rev-parse", "HEAD"]).strip()
    rec["commit"] = prog["commit"]
    rec["commit_ok"] = head == prog["commit"]
    rec["tree_sha1"] = tree_sha1(str(dest))
    if prog.get("framework") not in ("solana-anchor", "solana-native", "solana-pinocchio"):
        rec["status"] = f"frontend not implemented for {prog.get('framework')}"
        return rec
    target = dest / prog.get("path", "")
    if not target.is_dir():
        rec["status"] = f"path missing: {prog.get('path')}"
        return rec
    rec["loc"] = count_loc(target)
    try:
        run_json, ir = scan(binary, target)
    except subprocess.CalledProcessError as exc:
        rec["status"] = f"scan failed: {exc}"
        return rec

    eps = ir.get("entry_points", [])
    rec["entry_points"] = len(eps)
    rec["with_writes"] = sum(1 for e in eps if e.get("writes"))
    rec["with_sinks"] = sum(1 for e in eps if e.get("sinks"))
    rec["body_resolved"] = sum(
        1
        for e in eps
        if e.get("writes") or e.get("reads") or e.get("sinks") or e.get("arith") or e.get("guards") or e.get("unknowns")
    )
    rec["empty_silent"] = sum(
        1
        for e in eps
        if not (e.get("writes") or e.get("reads") or e.get("sinks") or e.get("arith") or e.get("guards") or e.get("unknowns"))
    )
    rec["ir_unknowns"] = len(ir.get("unknowns", [])) + sum(len(e.get("unknowns", [])) for e in eps)

    kinds: dict[str, int] = {}
    for e in eps:
        for a in e.get("accounts", []):
            k = a.get("kind", {}).get("kind", "?")
            kinds[k] = kinds.get(k, 0) + 1
    rec["account_kinds"] = kinds
    rec["accounts"] = sum(kinds.values())
    rec["other_accounts"] = kinds.get("other", 0)

    reached = run_json.get("hypotheses", [])
    parked = run_json.get("parked", [])
    hyps = reached + parked
    rec["hypotheses"] = len(hyps)
    gen: dict[str, int] = {}
    for h in hyps:
        gen[h.get("generator", "?")] = gen.get(h.get("generator", "?"), 0) + 1
    rec["generators"] = gen
    rec["parked"] = len(parked)
    cov = run_json.get("coverage", {})
    rec["cells_total"] = cov.get("cells_total", 0)
    rec["cells_not_examined"] = cov.get("cells_not_examined", 0)
    return rec


def pct(k: int, n: int) -> str:
    return f"{100.0 * k / n:.1f}%" if n else "-"


def render(label: str, rows: list[dict], pins: dict) -> str:
    anchor = [r for r in rows if r.get("framework") == "solana-anchor"]
    native = [r for r in rows if r.get("framework") != "solana-anchor"]
    lines = [
        f"# Real-code panel - {label}",
        "",
        "DEV only. No ground truth, no recall number, never a benchmark unit "
        "(prompt §4.0). Programs are pinned by repo and commit in `pins.json` and "
        "cloned into the gitignored `.corpus/panel/`.",
        "",
        "Body resolution: an entry point counts when it has body facts (writes, "
        "sinks, arithmetic or guards) or an `Unknown` with a reason. A silently "
        "empty entry point counts against the rate; that is the defect R1-1 fixes.",
        "",
        "Anchor programs",
        "",
        "| program | commit | tree | LOC | entry pts | resolved | silent | writes | sinks | Other accts | hyps | parked | not examined |",
        "|---|---|---|---|---|---|---|---|---|---|---|---|---|",
    ]
    for r in anchor:
        if r.get("status") != "ok":
            lines.append(
                f"| {r['name']} | {r.get('commit','')[:12]} | {r.get('tree_sha1','')[:12]} "
                f"| - | - | - | - | - | - | - | - | - | {r['status']} |"
            )
            continue
        lines.append(
            "| {name} | {commit} | {tree} | {loc} | {eps} | {res} ({resp}) | {silent} | {w} | {s} | "
            "{other}/{acc} ({otherp}) | {hyps} ({hpk}/kLOC) | {parked} | {ne}/{ct} ({nep}) |".format(
                name=r["name"],
                commit=r.get("commit", "")[:12],
                tree=r.get("tree_sha1", "")[:12],
                loc=r.get("loc", 0),
                eps=r.get("entry_points", 0),
                res=r.get("body_resolved", 0),
                resp=pct(r.get("body_resolved", 0), r.get("entry_points", 0)),
                silent=r.get("empty_silent", 0),
                w=r.get("with_writes", 0),
                s=r.get("with_sinks", 0),
                other=r.get("other_accounts", 0),
                acc=r.get("accounts", 0),
                otherp=pct(r.get("other_accounts", 0), r.get("accounts", 0)),
                hyps=r.get("hypotheses", 0),
                hpk=f"{r.get('hypotheses', 0) / (r['loc'] / 1000):.1f}" if r.get("loc") else "-",
                parked=r.get("parked", 0),
                ne=r.get("cells_not_examined", 0),
                ct=r.get("cells_total", 0),
                nep=pct(r.get("cells_not_examined", 0), r.get("cells_total", 0)),
            )
        )
    if native:
        lines += [
            "",
            "## Native / Pinocchio programs",
            "",
            "The native/Pinocchio frontend (R3 B4) resolves `entrypoint!`/",
            "`program_entrypoint!`, the dispatch `match`, `next_account_info` /",
            "`split_first` account order, `invoke`/`invoke_signed` and lamport",
            "moves. A crate with no entry point (an instruction/state library) is",
            "reported with zero entry points and the reason, never guessed.",
            "",
            "| program | framework | entry pts | resolved | silent | accounts | writes | sinks | hyps | not examined | status |",
            "|---|---|---|---|---|---|---|---|---|---|---|",
        ]
        for r in native:
            lines.append(
                "| {name} | {fw} | {eps} | {res} ({resp}) | {silent} | {acc} | {w} | {s} | {hyps} | {ne}/{ct} | {st} |".format(
                    name=r["name"],
                    fw=r.get("framework", ""),
                    eps=r.get("entry_points", 0),
                    res=r.get("body_resolved", 0),
                    resp=pct(r.get("body_resolved", 0), r.get("entry_points", 0)),
                    silent=r.get("empty_silent", 0),
                    acc=r.get("accounts", 0),
                    w=r.get("with_writes", 0),
                    s=r.get("with_sinks", 0),
                    hyps=r.get("hypotheses", 0),
                    ne=r.get("cells_not_examined", 0),
                    ct=r.get("cells_total", 0),
                    st=r.get("status", ""),
                )
            )

    ok = [r for r in anchor if r.get("status") == "ok"]
    if ok:
        eps = sum(r["entry_points"] for r in ok)
        res = sum(r["body_resolved"] for r in ok)
        silent = sum(r["empty_silent"] for r in ok)
        other = sum(r["other_accounts"] for r in ok)
        acc = sum(r["accounts"] for r in ok)
        hyps = sum(r["hypotheses"] for r in ok)
        loc = sum(r.get("loc", 0) for r in ok)
        ne = sum(r["cells_not_examined"] for r in ok)
        ct = sum(r["cells_total"] for r in ok)
        lines += [
            "",
            "## Pooled (Anchor)",
            "",
            f"- entry points: {eps}; body-resolved {res} ({pct(res, eps)}); silently empty {silent}",
            f"- account-kind `Other`: {other}/{acc} ({pct(other, acc)})",
            f"- hypotheses: {hyps} over {loc} LOC ({hyps / (loc / 1000):.1f} per kLOC)"
            if loc
            else f"- hypotheses: {hyps}",
            f"- not examined: {ne}/{ct} ({pct(ne, ct)})",
            "",
            "Per-generator: "
            + ", ".join(
                f"{g}={sum(r.get('generators', {}).get(g, 0) for r in ok)}"
                for g in sorted({g for r in ok for g in r.get("generators", {})})
            ),
            "",
        ]

    nat_ok = [r for r in native if r.get("status") == "ok"]
    if nat_ok:
        eps = sum(r["entry_points"] for r in nat_ok)
        res = sum(r["body_resolved"] for r in nat_ok)
        silent = sum(r["empty_silent"] for r in nat_ok)
        hyps = sum(r["hypotheses"] for r in nat_ok)
        loc = sum(r.get("loc", 0) for r in nat_ok)
        lines += [
            "## Pooled (native + Pinocchio)",
            "",
            f"- entry points: {eps}; body-resolved {res} ({pct(res, eps)}); silently empty {silent}",
            f"- hypotheses: {hyps} over {loc} LOC ({hyps / (loc / 1000):.1f} per kLOC)"
            if loc
            else f"- hypotheses: {hyps}",
            "",
            "Per-generator: "
            + ", ".join(
                f"{g}={sum(r.get('generators', {}).get(g, 0) for r in nat_ok)}"
                for g in sorted({g for r in nat_ok for g in r.get("generators", {})})
            ),
            "",
        ]

    reserved = pins.get("reserved_candidates", [])
    if reserved:
        lines += ["## Reserved candidates (not examined)", ""]
        for r in reserved:
            lines.append(f"- `{r['repo']}` at `{r['commit']}`: {r['decision']}. {r['reason']}")
        lines.append("")
    return "\n".join(lines)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--pins", default="eval/panel/pins.json")
    ap.add_argument("--corpus", default=".corpus/panel")
    ap.add_argument("--binary", default="target/debug/suspect")
    ap.add_argument("--label", required=True)
    ap.add_argument("--out", default="eval/panel/PANEL.md")
    args = ap.parse_args()

    pins = json.loads(Path(args.pins).read_text(encoding="utf-8"))
    binary = os.path.abspath(args.binary)
    rows = [measure(binary, p, Path(args.corpus)) for p in pins["programs"]]
    Path(args.out).write_text(render(args.label, rows, pins) + "\n", encoding="utf-8")
    print(f"wrote {args.out} ({len(rows)} programs)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
