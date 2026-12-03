#!/usr/bin/env python3
"""Sweep named generator parameters over a fixed PLANT-TUNE slice (R3 B2.3).

What it measures, per parameter setting:
  * PLANT-TUNE detection on a fixed, seeded, operator-stratified sample of the
    Squads v4 mutant manifest (the slice and the seed are fixed *before* the
    sweep: `--sample` and `SLICE_SEED` are recorded in the output);
  * the "no new hypothesis" rate on the same sample;
  * hypotheses per kLOC over the TUNE panel (volume, a precision proxy);
  * DEV recall@25 against B1 (in-sample, both corpora).

What it does **not** measure: TUNE construction precision. That needs two
blinded readers and a labelled sample, and this session produced no labels; the
sweep reports it as NOT MEASURED rather than substituting volume for it.

Mechanics: the original tree is copied once (real copy, never a hardlink, so a
mutated write can never reach the panel clone). For each mutant the one changed
file is written, the tree is scanned, and the original bytes are restored.

Offline. Run from the repository root:

    python eval/tools/sweep_operating_points.py --manifest <private.json> \
        --out eval/results/operating-point-sweep.json
"""
from __future__ import annotations

import argparse
import json
import os
import random
import shutil
import stat
import subprocess
import sys
import time
from collections import defaultdict
from pathlib import Path

import measure

SLICE_SEED = 20261203
TUNE_SLICE = "plant-tune-squads-v4-stratified"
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

SETTINGS = [
    ("r3-default", []),
    ("sx02-no-untyped-value-path", ["SX02.untyped_value_path=0"]),
    ("sx01-majority", ["SX01.sibling_share_min=0.5"]),
    ("sx01-require-sink", ["SX01.require_sink=1"]),
    ("sx06-support5", ["SX06.min_support=5"]),
]


COPY_IGNORE = shutil.ignore_patterns(".git", "target", "node_modules", "vendor")


def _make_writable(func, path, _exc):
    """rmtree on Windows fails on git's read-only pack files (WinError 5).

    The original failure of this script on this host was exactly that: the
    second run could not delete `.corpus/plant-sweep/tree0/.git/objects/pack`
    and the process died before printing anything.
    """
    try:
        os.chmod(path, stat.S_IWRITE)
        func(path)
    except OSError:
        pass


def force_rmtree(path: Path) -> None:
    if path.exists():
        shutil.rmtree(path, onexc=_make_writable)


def stratified_sample(mutants: list[dict], n: int, seed: int) -> list[dict]:
    by_op: dict[str, list[dict]] = defaultdict(list)
    for m in mutants:
        by_op[m["operator"]].append(m)
    rng = random.Random(seed)
    for group in by_op.values():
        group.sort(key=lambda m: m["mutant_id"])
        rng.shuffle(group)
    out: list[dict] = []
    ops = sorted(by_op)
    while len(out) < n and any(by_op[o] for o in ops):
        for op in ops:
            if by_op[op] and len(out) < n:
                out.append(by_op[op].pop())
    return out


def scan(binary: str, target: Path, params: list[str]) -> dict:
    args = [binary, "scan", str(target), "--json", "--budget", "50", "--experimental"]
    for p in params:
        args += ["--param", p]
    return json.loads(subprocess.check_output(args, text=True, stderr=subprocess.DEVNULL))


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--manifest", required=True, help="private manifest with paths (never committed)")
    ap.add_argument("--sample", type=int, default=12)
    ap.add_argument("--workdir", default=".corpus/plant-sweep")
    ap.add_argument("--panel-dir", default=".corpus/panel")
    ap.add_argument("--binary", default="target/debug/suspect.exe")
    ap.add_argument("--dev-corpus-v1", default="eval/recall-sol-v1/.corpus")
    ap.add_argument("--dev-corpus-v2", default="eval/recall-sol-v2/.corpus")
    ap.add_argument("--out", required=True)
    ap.add_argument(
        "--precision",
        help="JSON file mapping setting name -> measured TUNE construction precision "
        "(newline-free; produced by the labelling step). Absent means NOT MEASURED.",
    )
    args = ap.parse_args()

    mechanisms, mapping = measure.load_vocab(Path("vocab/mechanisms.yaml"))
    manifest = json.loads(Path(args.manifest).read_text(encoding="utf-8"))
    sample = stratified_sample(manifest["mutants"], args.sample, SLICE_SEED)

    # One real copy of the original tree. A hardlink would let a mutated write
    # reach the panel clone.
    work = Path(args.workdir)
    force_rmtree(work)
    originals: dict[str, Path] = {}
    for m in sample:
        originals.setdefault(m["original"], None)
    tree_map: dict[str, Path] = {}
    for i, (orig, _) in enumerate(sorted(originals.items())):
        dest = work / f"tree{i}"
        shutil.copytree(orig, dest, ignore=COPY_IGNORE)
        tree_map[orig] = dest

    file_backup: dict[tuple[str, str], str] = {}
    results = []
    precision = json.loads(Path(args.precision).read_text(encoding="utf-8")) if args.precision else {}
    out: dict = {
        "schema": "suspect.param_sweep/v1",
        "slice": {"id": TUNE_SLICE, "seed": SLICE_SEED, "sample": len(sample),
                  "repo": "Squads Protocol v4", "role": "TUNE"},
        "panel": PANEL,
        "settings": results,
    }

    def flush() -> None:
        Path(args.out).parent.mkdir(parents=True, exist_ok=True)
        Path(args.out).write_text(json.dumps(out, indent=2) + "\n", encoding="utf-8")

    for name, params in SETTINGS:
        t0 = time.time()
        entries = []
        original_runs: dict[str, dict] = {}
        for m in sample:
            orig = m["original"]
            tree = tree_map[orig]
            if orig not in original_runs:
                original_runs[orig] = scan(args.binary, tree, params)
            target_file = tree / m["file"]
            key = (orig, m["file"])
            original_text = file_backup.get(key) or (Path(orig) / m["file"]).read_text(encoding="utf-8")
            file_backup[key] = original_text
            target_file.unlink(missing_ok=True)
            target_file.write_text(m["mutant_file"], encoding="utf-8")
            mutant_run = scan(args.binary, tree, params)
            target_file.unlink(missing_ok=True)
            target_file.write_text(original_text, encoding="utf-8")
            entries.append(
                {
                    **{k: m[k] for k in ("mutant_id", "operator", "class", "file", "line_start", "line_end")},
                    "original_hypotheses": original_runs[orig].get("hypotheses", [])
                    + original_runs[orig].get("parked", []),
                    "mutant_hypotheses": mutant_run.get("hypotheses", []) + mutant_run.get("parked", []),
                }
            )
        planted = measure.summarize_planted(entries, mapping, 25)

        loc = 0
        hyps = 0
        for repo in PANEL:
            path = Path(args.panel_dir) / repo
            if not path.is_dir():
                continue
            run = scan(args.binary, path, params)
            loc += run.get("loc", 0)
            hyps += run.get("hypotheses_total", 0)
        volume = {"hypotheses": hyps, "loc": loc, "per_kloc": (hyps * 1000.0 / loc) if loc else None}

        dev_rows = []
        per_corpus = {}
        for label, inv, corpus in (
            ("recall-sol-v1", "eval/recall-sol-v1/inventory.json", args.dev_corpus_v1),
            ("recall-sol-v2", "eval/recall-sol-v2/inventory.json", args.dev_corpus_v2),
        ):
            units = measure.load_units(Path(inv), None, "DEV")
            old = measure.EXTRA_BIN_ARGS
            measure.EXTRA_BIN_ARGS = [t for p in params for t in ("--param", p)]
            try:
                rows = [measure.measure_unit(args.binary, u, Path(corpus), mapping, mechanisms, 25) for u in units]
            finally:
                measure.EXTRA_BIN_ARGS = old
            per_corpus[label] = measure.summarize(rows, 25)
            dev_rows.extend(rows)
        dev = measure.summarize(dev_rows, 25)

        setting_precision = precision.get(name, {
            "status": "NOT MEASURED",
            "reason": "no blinded labels were produced for this setting",
        })
        results.append(
            {
                "setting": name,
                "params": params,
                "planted": planted,
                "volume": volume,
                "precision": setting_precision,
                "dev": {
                    "n": dev["n"],
                    "suspect": dev["cells"]["suspect"],
                    "b1": dev["cells"]["b1"],
                    "b2": dev["cells"]["b2"],
                    "paired_suspect_b1": dev.get("paired_suspect_b1"),
                    "gt_unmapped": dev.get("gt_unmapped"),
                    "per_corpus": {
                        label: {
                            "n": sub["n"],
                            "suspect": sub["cells"]["suspect"],
                            "b1": sub["cells"]["b1"],
                            "b2": sub["cells"]["b2"],
                        }
                        for label, sub in per_corpus.items()
                    },
                },
                "seconds": round(time.time() - t0, 1),
            }
        )
        flush()
        det = planted["per_operator"]
        det_k = sum(v["k"] for v in det.values())
        det_n = sum(v["n"] for v in det.values())
        vol = volume["per_kloc"]
        print(f"{name}: detected {det_k}/{det_n}, "
              f"no_new {planted['no_new_hypothesis']['k']}/{planted['no_new_hypothesis']['n']}, "
              f"volume {vol:.2f}/kLOC, dev {dev['cells']['suspect']['k']}/{dev['n']} "
              f"({time.time() - t0:.0f}s)", flush=True)

    out["notes"] = [
        "PLANT-TUNE detection, never real-bug recall (Amendment 2 A2.4).",
        "The slice and the seed were fixed before the sweep; the sample is operator-stratified.",
        "DEV recall is in-sample and DEV-only; it never enters the verdict.",
        "precision.status is NOT MEASURED for any setting that has no blinded labelled sample; "
        "volume is a volume figure, never a precision figure.",
    ]
    flush()
    print(f"wrote {args.out}")
    return 0



if __name__ == "__main__":
    sys.exit(main())
