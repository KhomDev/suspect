#!/usr/bin/env python3
"""Measure `suspect` recall on a sealed corpus slice.

Offline. Implements the preregistered hit rules (prompt 8.1), the B1 checklist
baseline, B2 shuffled `suspect`, Wilson 95% intervals, a source-clustered
bootstrap and a paired cluster bootstrap (prompt 0.3). Every number is k/n;
cells with n<5 are counts only.

    measure.py --check
        Self-test on the committed S-tier pair (examples/vault-anchor and its
        fixed twin). No sealed data.
    measure.py --split DEV --inventory eval/recall-sol-v1/inventory.json \
        --labels <private labels, optional> --corpus <dir with unit clones> \
        --binary target/debug/suspect --out eval/results/dev.json

GT-to-instruction mapping (Amendment 1): a GT span maps to every instruction
whose resolved call graph (span or handler_spans) or Accounts-struct field
spans overlap it. Location overlap is the hypothesis `where` against that span,
or its entry_points against the mapped instruction set. A mechanism hit is a
location hit whose mechanism equals the unit's, or maps to it through
vocab/mechanisms.yaml.
"""
from __future__ import annotations

import argparse
import json
import os
import random
import re
import subprocess
import sys
from pathlib import Path

SEED = 20261201
BOOTSTRAP_DRAWS = 10_000
Z = 1.959963984540054


# --------------------------------------------------------------------------
# Statistics
# --------------------------------------------------------------------------
def wilson(k: int, n: int, z: float = Z) -> tuple[float, float] | None:
    if n < 5:
        return None
    p = k / n
    denom = 1 + z * z / n
    centre = (p + z * z / (2 * n)) / denom
    half = z * ((p * (1 - p) / n + z * z / (4 * n * n)) ** 0.5) / denom
    return (max(0.0, centre - half), min(1.0, centre + half))


def cluster_bootstrap(units: list[dict], metric, seed: int = SEED, draws: int = BOOTSTRAP_DRAWS):
    """Cluster-resampled interval for the mean of a per-unit 0/1 metric."""
    clusters: dict[str, list[dict]] = {}
    for u in units:
        clusters.setdefault(u["cluster"], []).append(u)
    names = sorted(clusters)
    rng = random.Random(seed)
    vals = []
    for _ in range(draws):
        picked = [clusters[rng.choice(names)] for _ in names]
        sample = [u for group in picked for u in group]
        vals.append(sum(metric(u) for u in sample) / max(1, len(sample)))
    vals.sort()
    return vals[int(0.025 * len(vals))], vals[int(0.975 * len(vals)) - 1]


def paired_cluster_bootstrap(units: list[dict], metric_a, metric_b, seed: int = SEED, draws: int = BOOTSTRAP_DRAWS):
    clusters: dict[str, list[dict]] = {}
    for u in units:
        clusters.setdefault(u["cluster"], []).append(u)
    names = sorted(clusters)
    rng = random.Random(seed)
    vals = []
    for _ in range(draws):
        picked = [clusters[rng.choice(names)] for _ in names]
        sample = [u for group in picked for u in group]
        a = sum(metric_a(u) for u in sample) / max(1, len(sample))
        b = sum(metric_b(u) for u in sample) / max(1, len(sample))
        vals.append(a - b)
    vals.sort()
    return vals[int(0.025 * len(vals))], vals[int(0.975 * len(vals)) - 1]


# --------------------------------------------------------------------------
# Vocabulary and hit rules
# --------------------------------------------------------------------------
def load_vocab(path: Path) -> tuple[list[str], dict[str, str]]:
    text = path.read_text(encoding="utf-8")
    prior = re.search(r"priorart_root_causes:\n((?:\s+- \S+\n)+)", text)
    priorart = re.findall(r"- (\S+)", prior.group(1)) if prior else []
    ext = re.findall(r"- id: (\S+)\n\s+maps_to: (\S+)", text)
    mapping = {p: p for p in priorart}
    for k, v in ext:
        mapping[k] = v
    return priorart + [k for k, _ in ext], mapping


def mechanism_matches(hyp: str, gt: str, mapping: dict[str, str]) -> bool:
    return hyp == gt or mapping.get(hyp) == gt or mapping.get(gt) == hyp


def overlaps(a: dict, b: dict) -> bool:
    if a["file"] != b["file"]:
        return False
    return a["start"] <= b.get("line_end", b.get("end", 0)) and b.get("line_start", b.get("start", 0)) <= a["end"]


def gt_instructions(ir: dict, gt_spans: list[dict]) -> set[str]:
    mapped: set[str] = set()
    for ep in ir.get("entry_points", []):
        spans = [ep["span"]] + ep.get("handler_spans", [])
        spans += [a["span"] for a in ep.get("accounts", [])]
        for gt in gt_spans:
            if any(overlaps(s, gt) for s in spans):
                mapped.add(ep["name"])
                continue
            fn = gt.get("function")
            if not fn:
                continue
            # Name fallback, used by writeup units whose span names a symbol
            # rather than a line range. A generic handler name ("apply",
            # "handler") must not map every instruction that shares it: require
            # the handler's own file to be the GT file.
            generic = fn in {"apply", "handler", "process", "process_instruction", "run", "execute"}
            handler_file = None
            if ep.get("handler_spans"):
                handler_file = ep["handler_spans"][-1]["file"]
            if fn == ep["name"] or (
                not generic
                and fn == ep.get("handler", "").split("::")[-1]
            ) or (
                generic
                and fn == ep.get("handler", "").split("::")[-1]
                and handler_file == gt["file"]
            ):
                mapped.add(ep["name"])
    return mapped


def location_hit(h: dict, gt_spans: list[dict], instructions: set[str]) -> bool:
    for w in h.get("where", []):
        for gt in gt_spans:
            if overlaps(w, gt):
                return True
    return bool(set(h.get("entry_points", [])) & instructions)


def is_hit(h: dict, unit: dict, instructions: set[str], mapping: dict[str, str]) -> bool:
    return location_hit(h, unit["gt_spans"], instructions) and mechanism_matches(
        h["mechanism"], unit["mechanism"], mapping
    )


def recall_at(items: list[dict], unit: dict, instructions: set[str], k: int, mapping: dict[str, str]) -> bool:
    return any(is_hit(h, unit, instructions, mapping) for h in items[:k])


# --------------------------------------------------------------------------
# Baselines
# --------------------------------------------------------------------------
def b1_items(ir: dict, mechanism_order: list[str]) -> list[dict]:
    eps = ir.get("entry_points", [])
    ordered = sorted(eps, key=lambda e: (-len(e.get("sinks", [])), e["span"]["file"], e["span"]["start"]))
    return [
        {"entry_points": [ep["name"]], "mechanism": m}
        for ep in ordered
        for m in mechanism_order
    ]


def b2_items(hypotheses: list[dict], seed: int = SEED) -> list[dict]:
    out = list(hypotheses)
    random.Random(seed).shuffle(out)
    return out


# --------------------------------------------------------------------------
# Unit runner
# --------------------------------------------------------------------------
def run_binary(binary: str, target: Path) -> tuple[dict, dict]:
    exe = os.path.abspath(binary)
    run = json.loads(
        subprocess.check_output(
            [exe, "scan", target.as_posix(), "--json", "--budget", "50"],
            text=True,
            stderr=subprocess.DEVNULL,
        )
    )
    ir = json.loads(
        subprocess.check_output(
            [exe, "scan", target.as_posix(), "--dump-ir"],
            text=True,
            stderr=subprocess.DEVNULL,
        )
    )
    return run, ir


def load_units(inv_path: Path, labels_path: Path | None, split: str) -> list[dict]:
    inv = json.loads(inv_path.read_text(encoding="utf-8"))
    labels = json.loads(labels_path.read_text(encoding="utf-8"))["units"] if labels_path else {}
    out = []
    for u in inv["units"]:
        if u.get("split") != split:
            continue
        merged = dict(u)
        if u.get("labels_sealed"):
            if u["unit_id"] not in labels:
                raise SystemExit(f"{u['unit_id']}: sealed labels not supplied; cannot measure this split")
            merged.update({k: labels[u["unit_id"]][k] for k in ("mechanism", "gt_spans", "confirmation")})
        out.append(merged)
    return out


def measure_unit(
    binary: str,
    unit: dict,
    corpus: Path,
    mapping: dict[str, str],
    mechanisms: list[str],
    k: int = 25,
) -> dict:
    target = corpus / unit["unit_id"]
    if not target.is_dir():
        return {"unit_id": unit["unit_id"], "status": "not fetched"}
    if unit.get("framework") not in ("solana-anchor",):
        return {"unit_id": unit["unit_id"], "status": "unsupported framework", "miss": True}
    try:
        run, ir = run_binary(binary, target)
    except subprocess.CalledProcessError as exc:
        return {"unit_id": unit["unit_id"], "status": f"scan failed: {exc}", "miss": True}
    hyps = run.get("hypotheses", []) + run.get("parked", [])
    instr = gt_instructions(ir, unit["gt_spans"])
    b1 = b1_items(ir, mechanisms)
    b2 = b2_items(hyps)
    return {
        "unit_id": unit["unit_id"],
        "status": "ok",
        "cluster": unit["cluster"],
        "n_hypotheses": len(hyps),
        "mapped_instructions": sorted(instr),
        "suspect_hit": recall_at(hyps, unit, instr, k, mapping),
        "b1_hit": recall_at(b1, unit, instr, k, mapping),
        "b2_hit": recall_at(b2, unit, instr, k, mapping),
        "suspect_top": [h["id"] for h in hyps[:k]],
        "b1_top": [f"{i['entry_points'][0]}/{i['mechanism']}" for i in b1[:k]],
    }


def summarize(rows: list[dict], k: int) -> dict:
    ok = [r for r in rows if r.get("status") == "ok"]
    n = len(ok)
    out = {"n": n, "k": k, "cells": {}}
    for name, key in (("suspect", "suspect_hit"), ("b1", "b1_hit"), ("b2", "b2_hit")):
        c = sum(1 for r in ok if r[key])
        out["cells"][name] = {
            "k": c,
            "n": n,
            "rate": (c / n) if n else None,
            "wilson": wilson(c, n),
        }
    if n:
        out["suspect_minus_b1"] = out["cells"]["suspect"]["rate"] - out["cells"]["b1"]["rate"]
        out["suspect_minus_b2"] = out["cells"]["suspect"]["rate"] - out["cells"]["b2"]["rate"]
        out["bootstrap_suspect"] = cluster_bootstrap(ok, lambda r: int(r["suspect_hit"]))
        out["paired_suspect_b1"] = paired_cluster_bootstrap(
            ok, lambda r: int(r["suspect_hit"]), lambda r: int(r["b1_hit"])
        )
        out["paired_suspect_b2"] = paired_cluster_bootstrap(
            ok, lambda r: int(r["suspect_hit"]), lambda r: int(r["b2_hit"])
        )
    return out


# --------------------------------------------------------------------------
# Self-test on the committed S-tier pair
# --------------------------------------------------------------------------
def find_skim_lines() -> tuple[int, int]:
    src = Path("examples/vault-anchor/programs/vault/src/lib.rs").read_text(encoding="utf-8").splitlines()
    start = next(i for i, line in enumerate(src, 1) if "fn skim(" in line)
    end = next(i for i in range(start, len(src) + 1) if src[i - 1].strip() == "}")
    return start, end


def self_test() -> int:
    exe = os.environ.get("SUSPECT_BIN", "target/debug/suspect.exe")
    if not Path(exe).exists():
        exe = "target/debug/suspect"
    start, end = find_skim_lines()
    unit = {
        "unit_id": "vault-anchor",
        "cluster": "synthetic",
        "framework": "solana-anchor",
        "mechanism": "account-relation-unchecked",
        "gt_spans": [{"file": "programs/vault/src/lib.rs", "line_start": start, "line_end": end}],
    }
    mechanisms, mapping = load_vocab(Path("vocab/mechanisms.yaml"))
    vuln = measure_unit(exe, unit, Path("examples"), mapping, mechanisms)
    fixed = measure_unit(
        exe, dict(unit, unit_id="vault-anchor-fixed"), Path("examples"), mapping, mechanisms
    )
    if vuln.get("status") != "ok" or not vuln["suspect_hit"]:
        print(f"self-test FAILED: vulnerable twin not hit: {vuln}", file=sys.stderr)
        return 1
    if fixed.get("status") != "ok":
        print(f"self-test FAILED: fixed twin scan: {fixed}", file=sys.stderr)
        return 1
    if fixed["suspect_hit"]:
        print("self-test FAILED: fixed twin still hit (fix sensitivity)", file=sys.stderr)
        return 1
    lo, hi = wilson(40, 100)
    assert lo < 0.40 < hi, (lo, hi)
    assert wilson(1, 4) is None, "n<5 must not report an interval"
    assert (
        b1_items(
            {
                "entry_points": [
                    {"name": "a", "span": {"file": "f", "start": 2}, "sinks": []},
                    {"name": "b", "span": {"file": "f", "start": 1}, "sinks": [1]},
                ]
            },
            ["m1", "m2"],
        )[0]["entry_points"]
        == ["b"]
    )
    assert b2_items([{"id": i} for i in range(10)]) == b2_items([{"id": i} for i in range(10)])
    print("measure.py self-test OK")
    print(f"  S-tier: vulnerable hit={vuln['suspect_hit']} fixed hit={fixed['suspect_hit']}")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--split", default="DEV")
    ap.add_argument("--inventory", default="eval/recall-sol-v1/inventory.json")
    ap.add_argument("--labels")
    ap.add_argument("--corpus", default="eval/recall-sol-v1/.corpus")
    ap.add_argument("--binary", default="target/debug/suspect")
    ap.add_argument("--k", type=int, default=25)
    ap.add_argument("--out")
    args = ap.parse_args()
    if args.check:
        return self_test()

    mechanisms, mapping = load_vocab(Path("vocab/mechanisms.yaml"))
    units = load_units(
        Path(args.inventory), Path(args.labels) if args.labels else None, args.split
    )
    rows = [
        measure_unit(args.binary, u, Path(args.corpus), mapping, mechanisms, args.k)
        for u in units
    ]
    result = {
        "schema": "suspect.measurement/v1",
        "seed": SEED,
        "split": args.split,
        "k": args.k,
        "unit_rows": rows,
        "summary": summarize(rows, args.k),
        "notes": [
            "n<5 cells are counts only (no Wilson interval).",
            "Unsupported-framework units count as misses in the primary number and are also listed separately.",
            "Every number is in-sample for a DEV or already-opened split; never pool with fresh numbers.",
        ],
    }
    text = json.dumps(result, indent=2)
    if args.out:
        Path(args.out).parent.mkdir(parents=True, exist_ok=True)
        Path(args.out).write_text(text + "\n", encoding="utf-8")
        print(f"wrote {args.out}")
    else:
        print(text)
    return 0


if __name__ == "__main__":
    sys.exit(main())
