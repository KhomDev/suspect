#!/usr/bin/env python3
"""Measure `suspect` on a sealed corpus, on planted bugs, and at scale.

Offline. Implements the preregistered hit rules (prompt 8.1), the B1 checklist
baseline, B2 shuffled `suspect`, Wilson 95% intervals, a source-clustered
bootstrap and a paired cluster bootstrap (prompt 0.3). Every recall number is
k/n; cells with n<5 are counts only.

Modes
-----
    measure.py --check
        Self-test on the committed S-tier pair (examples/vault-anchor and its
        fixed twin), plus the hand-computed recall fixtures. No sealed data.
    measure.py --split DEV --inventory eval/recall-sol-v1/inventory.json \
        --labels <private labels, optional> --corpus <dir with unit clones> \
        --binary target/debug/suspect --out eval/results/dev.json
    measure.py --planted <manifest.json> --binary <bin> --out <json>
        Planted-bug scoring (prompt 3.4). A hit is a *new* hypothesis on the
        mutant (absent on the original) whose mechanism matches the operator's
        class and whose span overlaps the edited region, within top K.
    measure.py --scale <manifest.json> --binary <bin> --out <json>
        Unlabeled scale reporting (prompt 3.5): per-repo time, peak memory,
        volume, not-examined share, Unknown reasons and determinism.
    measure.py --planted-check / --scale-check
        Self-tests for the two scorers on synthetic fixtures, no binary needed.

Status policy (Amendment 1 M1.3; review E2). Unsupported-framework and
scan-failed units count as misses in the primary n, and are also reported as
their own rows. A unit that was never fetched is excluded from n and reported
separately: it is an infrastructure failure, not a miss.

GT-to-instruction mapping (Amendment 1): a GT span maps to every instruction
whose resolved call graph (span or handler_spans) or Accounts-struct field
spans overlap it. Location overlap is the hypothesis `where` against that span,
or its entry_points against the mapped instruction set. A mechanism hit is a
location hit whose mechanism equals the unit's, or maps to it through
vocab/mechanisms.yaml.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import random
import re
import statistics
import subprocess
import sys
import time
from collections import Counter
from pathlib import Path

SEED = 20261201
BOOTSTRAP_DRAWS = 10_000
Z = 1.959963984540054
SCALE_TIME_BUDGET_S = 60.0
SCALE_MEM_BUDGET_MB = 1536.0

# Extra arguments passed to every binary invocation (R3 B2: operating-point
# sweeps run the same measurement under different generator parameters).
EXTRA_BIN_ARGS: list[str] = []


# --------------------------------------------------------------------------
# Statistics
# --------------------------------------------------------------------------
def corpus_inventories(eval_dir: Path) -> list[str]:
    """Every sealed corpus inventory under `eval/recall-*/`, sorted.

    R3-D2: a DEV number must cover *all* DEV units in *every* sealed corpus.
    The check is by discovery, not by an operator's memory: whatever directories
    exist at run time are the set the run must cover.
    """
    return sorted(str(p) for p in Path(eval_dir).glob("recall-*/inventory.json"))


def _norm(path: str | Path) -> str:
    return os.path.normcase(os.path.abspath(str(path)))


def missing_inventories(given: list[str], available: list[str]) -> list[str]:
    """The available inventories the run does not measure (R3-D2).

    Order is the discovery order, so the message is deterministic.
    """
    have = {_norm(p) for p in given}
    return [p for p in available if _norm(p) not in have]


def wilson(k: int, n: int, z: float = Z) -> tuple[float, float] | None:
    if n < 5:
        return None
    p = k / n
    denom = 1 + z * z / n
    centre = (p + z * z / (2 * n)) / denom
    half = z * ((p * (1 - p) / n + z * z / (4 * n * n)) ** 0.5) / denom
    return (max(0.0, centre - half), min(1.0, centre + half))


def cluster_of(row: dict) -> str:
    return row.get("cluster") or row.get("unit_id") or "?"


def cluster_bootstrap(units: list[dict], metric, seed: int = SEED, draws: int = BOOTSTRAP_DRAWS):
    """Cluster-resampled interval for the mean of a per-unit 0/1 metric."""
    clusters: dict[str, list[dict]] = {}
    for u in units:
        clusters.setdefault(cluster_of(u), []).append(u)
    names = sorted(clusters)
    if not names:
        return (0.0, 0.0)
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
        clusters.setdefault(cluster_of(u), []).append(u)
    names = sorted(clusters)
    if not names:
        return (0.0, 0.0)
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
def parse_vocab(text: str) -> tuple[list[str], dict[str, str]]:
    """Return (all ids, id -> maps_to) from the text of vocab/mechanisms.yaml.

    An extension entry carries a `definition:` line between `id:` and
    `maps_to:`, so match the two fields inside each `- id:` block rather than
    assuming they are adjacent. The earlier regex silently returned no
    extensions, so extension-to-priorart matching never worked.
    """
    prior = re.search(r"priorart_root_causes:\n((?:\s+- \S+\n)+)", text)
    priorart = re.findall(r"- (\S+)", prior.group(1)) if prior else []
    mapping = {p: p for p in priorart}
    ext: list[str] = []
    for block in re.split(r"\n\s+- id: ", text)[1:]:
        ident = block.split("\n", 1)[0].strip()
        if not ident:
            continue
        ext.append(ident)
        m = re.search(r"^\s*maps_to:\s*(\S+)", block, re.MULTILINE)
        mapping[ident] = m.group(1) if m else ident
    return priorart + ext, mapping


def load_vocab(path: Path) -> tuple[list[str], dict[str, str]]:
    return parse_vocab(path.read_text(encoding="utf-8"))


def load_vocab_at(commit: str, path: str = "vocab/mechanisms.yaml") -> tuple[list[str], dict[str, str]]:
    """The vocabulary **as of a commit** (Amendment 3 A3.1, review R2-D1).

    Mechanism hits for V1, V2 and FINAL units are scored with the vocabulary as
    of the commit before collection, so a label-driven vocabulary change cannot
    change how a sealed unit is scored. A unit whose sealed label is not in that
    vocabulary is relabelled from its confirmation text (two blinded readers,
    choices restricted to this vocabulary) and kappa is reported; the relabelled
    value is what the labels file supplies.
    """
    out = subprocess.check_output(
        ["git", "show", f"{commit}:{path}"], text=True, stderr=subprocess.PIPE
    )
    return parse_vocab(out)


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


def first_hit_rank(items: list[dict], unit: dict, instructions: set[str], k: int | None, mapping: dict[str, str]) -> int | None:
    """1-based rank of the first hit, or None. `k=None` scans the whole list."""
    window = items if k is None else items[:k]
    for i, h in enumerate(window, 1):
        if is_hit(h, unit, instructions, mapping):
            return i
    return None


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
# Frameworks the binary can read (R3 B4 added native/Pinocchio). A unit whose
# framework is not here is reported as `unsupported framework` and counts as a
# miss (Amendment 1 M1.3), never as not-fetched.
SUPPORTED_FRAMEWORKS = ("solana-anchor", "solana-native", "solana-pinocchio")

def run_binary(binary: str, target: Path) -> tuple[dict, dict]:
    exe = os.path.abspath(binary)
    run = json.loads(
        subprocess.check_output(
            [exe, "scan", target.as_posix(), "--json", "--budget", "50", "--experimental", *EXTRA_BIN_ARGS],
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


def _base_row(unit: dict, status: str) -> dict:
    """A non-ok row still carries its cluster/framework so n and the bootstrap
    can include it (Amendment 1 M1.3, review E2)."""
    return {
        "unit_id": unit["unit_id"],
        "status": status,
        "cluster": unit.get("cluster", unit["unit_id"]),
        "framework": unit.get("framework"),
        "program_kind": unit.get("program_kind", "unspecified"),
        "suspect_hit": False,
        "b1_hit": False,
        "b2_hit": False,
        "suspect_rank": None,
        "b1_rank": None,
        "b2_rank": None,
    }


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
        return {"unit_id": unit["unit_id"], "status": "not fetched", "cluster": unit.get("cluster")}
    if unit.get("framework") not in SUPPORTED_FRAMEWORKS:
        return _base_row(unit, "unsupported framework")
    try:
        run, ir = run_binary(binary, target)
    except (subprocess.CalledProcessError, json.JSONDecodeError) as exc:
        return _base_row(unit, f"scan failed: {exc}")
    hyps = run.get("hypotheses", []) + run.get("parked", [])
    instr = gt_instructions(ir, unit["gt_spans"])
    b1 = b1_items(ir, mechanisms)
    b2 = b2_items(hyps)
    row = {
        "unit_id": unit["unit_id"],
        "status": "ok",
        "cluster": unit["cluster"],
        "framework": unit.get("framework"),
        "program_kind": unit.get("program_kind", "unspecified"),
        "n_hypotheses": len(hyps),
        "mapped_instructions": sorted(instr),
        "suspect_hit": recall_at(hyps, unit, instr, k, mapping),
        "b1_hit": recall_at(b1, unit, instr, k, mapping),
        "b2_hit": recall_at(b2, unit, instr, k, mapping),
        "suspect_rank": first_hit_rank(hyps, unit, instr, None, mapping),
        "b1_rank": first_hit_rank(b1, unit, instr, None, mapping),
        "b2_rank": first_hit_rank(b2, unit, instr, None, mapping),
        "suspect_top": [h["id"] for h in hyps[:k]],
        "b1_top": [f"{i['entry_points'][0]}/{i['mechanism']}" for i in b1[:k]],
    }
    if not instr:
        # R2-D5, Amendment 3 A3.2: a GT that maps to no instruction cannot
        # produce a location hit in any run. It is a miss (never silently
        # excluded) and is listed as its own row so the frontend gap stays
        # visible.
        row["status"] = "gt-unmapped"
        row["suspect_hit"] = False
        row["b1_hit"] = False
        row["b2_hit"] = False
        row["suspect_rank"] = None
        row["b1_rank"] = None
        row["b2_rank"] = None
    return row


def status_class(status: str) -> str:
    if status == "ok":
        return "ok"
    if status.startswith("unsupported"):
        return "unsupported framework"
    if status.startswith("scan failed"):
        return "scan failed"
    if status.startswith("gt-unmapped"):
        return "gt-unmapped"
    if status.startswith("not fetched"):
        return "not fetched"
    return status


def is_considered(row: dict) -> bool:
    """Counted in the primary n. Not-fetched units are an infrastructure
    failure and are excluded from n, then reported separately."""
    return status_class(row.get("status", "")) != "not fetched"


# Amendment 4 A4.1 names this unit as `gt-shared-helper`; A4.2 defines the
# stratum by caller count (more than three mapped entry points).
SHARED_HELPER_UNITS = {"sol-zenith-gmx-2503-m12"}
SHARED_HELPER_MIN_ENTRY_POINTS = 4


def is_shared_helper(row: dict) -> bool:
    return row.get("unit_id") in SHARED_HELPER_UNITS or len(row.get("mapped_instructions") or []) >= SHARED_HELPER_MIN_ENTRY_POINTS


def _cell(rows: list[dict], key: str) -> dict:
    n = len(rows)
    c = sum(1 for r in rows if r.get(key))
    return {"k": c, "n": n, "rate": (c / n) if n else None, "wilson": wilson(c, n) if n else None}


def strata_summary(rows: list[dict]) -> dict:
    """R5 Amendment 5 A5.3 and R4-D7: the production stratum is the primary
    development metric; every primary number is also reported with and without
    the `gt-shared-helper` stratum. n < 5 cells are counts only."""
    def block(sub: list[dict]) -> dict:
        out = {name: _cell(sub, key) for name, key in (("suspect", "suspect_hit"), ("b1", "b1_hit"), ("b2", "b2_hit"))}
        if len(sub) < 5:
            for v in out.values():
                v["rate"] = None
                v["wilson"] = None
            out["note"] = "n < 5: counts only"
        return out

    kinds = sorted({r.get("program_kind", "unspecified") for r in rows})
    out = {
        "by_program_kind": {kd: block([r for r in rows if r.get("program_kind", "unspecified") == kd]) for kd in kinds},
        "with_gt_shared_helper": block(rows),
        "without_gt_shared_helper": block([r for r in rows if not is_shared_helper(r)]),
        "gt_shared_helper_units": sorted(r["unit_id"] for r in rows if is_shared_helper(r)),
    }
    if len(out["by_program_kind"]) > 0:
        out["by_program_kind"] = {
            kd: dict(v, n_units=len([r for r in rows if r.get("program_kind", "unspecified") == kd]))
            for kd, v in out["by_program_kind"].items()
        }
    return out


def summarize(rows: list[dict], k: int) -> dict:
    considered = [r for r in rows if is_considered(r)]
    n = len(considered)
    not_fetched = [r for r in rows if status_class(r.get("status", "")) == "not fetched"]
    out = {
        "n": n,
        "k": k,
        "cells": {},
        "by_status": dict(Counter(status_class(r.get("status", "")) for r in rows)),
        "not_fetched": [r["unit_id"] for r in not_fetched],
    }
    for name, key in (("suspect", "suspect_hit"), ("b1", "b1_hit"), ("b2", "b2_hit")):
        c = sum(1 for r in considered if r.get(key))
        out["cells"][name] = {
            "k": c,
            "n": n,
            "rate": (c / n) if n else None,
            "wilson": wilson(c, n),
        }
    # Non-ok units are reported as their own rows, with the same denominators.
    for status in ("unsupported framework", "scan failed", "gt-unmapped"):
        sub = [r for r in considered if status_class(r.get("status", "")) == status]
        out["cells"][status] = {
            "k": sum(1 for r in sub if r.get("suspect_hit")),
            "n": len(sub),
            "rate": None,
            "wilson": None,
            "note": (
                "counts only; every row is a miss by Amendment 1 M1.3"
                if status != "gt-unmapped"
                else "counts only; the GT maps to no resolved instruction, so no run can hit it (Amendment 3 A3.2)"
            ),
        }
        if status == "gt-unmapped":
            out["gt_unmapped"] = [r["unit_id"] for r in sub]
    out["strata"] = strata_summary(considered)
    if n:
        out["suspect_minus_b1"] = out["cells"]["suspect"]["rate"] - out["cells"]["b1"]["rate"]
        out["suspect_minus_b2"] = out["cells"]["suspect"]["rate"] - out["cells"]["b2"]["rate"]
        out["bootstrap_suspect"] = cluster_bootstrap(considered, lambda r: int(bool(r.get("suspect_hit"))))
        out["paired_suspect_b1"] = paired_cluster_bootstrap(
            considered, lambda r: int(bool(r.get("suspect_hit"))), lambda r: int(bool(r.get("b1_hit")))
        )
        out["paired_suspect_b2"] = paired_cluster_bootstrap(
            considered, lambda r: int(bool(r.get("suspect_hit"))), lambda r: int(bool(r.get("b2_hit")))
        )
    return out


# --------------------------------------------------------------------------
# Planted-bug scoring (prompt 3.4)
# --------------------------------------------------------------------------
def same_region(h: dict, file: str, start: int, end: int) -> bool:
    for w in h.get("where", []):
        if w.get("file") != file:
            continue
        a, b = w.get("start", 0), w.get("end", w.get("start", 0))
        if a <= end and start <= b:
            return True
    return False


def score_planted_entry(entry: dict, mapping: dict[str, str], k: int = 25) -> dict:
    """A planted hit is mutant-specific: a hypothesis present on the mutant and
    absent on the original, of the operator's class, overlapping the edit."""
    orig_ids = {h["id"] for h in entry.get("original_hypotheses", [])}
    mut = entry.get("mutant_hypotheses", [])
    new = [h for h in mut if h["id"] not in orig_ids]
    rank = None
    for i, h in enumerate(mut[:k], 1):
        if h["id"] in orig_ids:
            continue
        if mechanism_matches(h["mechanism"], entry["class"], mapping) and same_region(
            h, entry["file"], entry["line_start"], entry["line_end"]
        ):
            rank = i
            break
    return {
        "mutant_id": entry["mutant_id"],
        "operator": entry["operator"],
        "class": entry["class"],
        "detected": rank is not None,
        "detect_rank": rank,
        "no_new_hypothesis": {h["id"] for h in mut} == orig_ids,
        "n_new": len(new),
        "n_mutant": len(mut),
        "new_generators": sorted(Counter(h["generator"] for h in new)),
    }


def summarize_planted(entries: list[dict], mapping: dict[str, str], k: int = 25) -> dict:
    scored = [score_planted_entry(e, mapping, k) for e in entries]
    n = len(scored)
    out = {"n": n, "k": k, "per_operator": {}, "per_class": {}, "detections_by_generator": {}}
    for field in ("operator", "class"):
        groups: dict[str, list[dict]] = {}
        for s in scored:
            groups.setdefault(s[field], []).append(s)
        for name in sorted(groups):
            grp = groups[name]
            c = sum(1 for s in grp if s["detected"])
            out[f"per_{field}"][name] = {
                "k": c,
                "n": len(grp),
                "rate": c / len(grp),
                "wilson": wilson(c, len(grp)),
            }
    gens: Counter = Counter()
    for s in scored:
        if s["detected"]:
            # attribute a detection to every new generator that produced it
            for g in s["new_generators"]:
                gens[g] += 1
    out["detections_by_generator"] = dict(sorted(gens.items()))
    out["no_new_hypothesis"] = {
        "k": sum(1 for s in scored if s["no_new_hypothesis"]),
        "n": n,
        "rate": (sum(1 for s in scored if s["no_new_hypothesis"]) / n) if n else None,
    }
    specific = [s["n_new"] for s in scored]
    out["mutant_specificity"] = {
        "mean_new_hypotheses": (statistics.mean(specific) if specific else None),
        "with_new_hypothesis": sum(1 for s in scored if s["n_new"] > 0),
        "n": n,
    }
    return out


def planted_from_manifest(manifest: dict, binary: str, k: int) -> list[dict]:
    """Run the binary on each original/mutant pair. Paths are in the manifest;
    it never contains sealed labels."""
    entries = []
    for m in manifest["mutants"]:
        orig = run_binary(binary, Path(m["original"]))[0]
        mut = run_binary(binary, Path(m["mutant"]))[0]
        entries.append(
            {
                **m,
                "original_hypotheses": orig.get("hypotheses", []) + orig.get("parked", []),
                "mutant_hypotheses": mut.get("hypotheses", []) + mut.get("parked", []),
            }
        )
    return entries


# --------------------------------------------------------------------------
# Scale reporting (prompt 3.5)
# --------------------------------------------------------------------------
def unknown_histogram(ir: dict) -> dict[str, int]:
    hist: Counter = Counter()
    for u in ir.get("unknowns", []):
        hist[u.get("reason", "?")] += 1
    for ep in ir.get("entry_points", []):
        for u in ep.get("unknowns", []):
            hist[u.get("reason", "?")] += 1
    return dict(sorted(hist.items()))


def run_measured(binary: str, target: Path, budget: int = 25) -> dict:
    """One scan, timed, with peak RSS sampled while it runs (psutil optional)."""
    exe = os.path.abspath(binary)
    start = time.perf_counter()
    proc = subprocess.Popen(
        [exe, "scan", target.as_posix(), "--json", "--budget", str(budget), "--experimental", *EXTRA_BIN_ARGS],
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        text=True,
    )
    peak = 0
    try:
        import psutil  # type: ignore

        p = psutil.Process(proc.pid)
        while proc.poll() is None:
            try:
                peak = max(peak, p.memory_info().rss)
            except psutil.Error:
                break
            time.sleep(0.05)
    except Exception:
        pass
    out, _ = proc.communicate(timeout=600)
    seconds = time.perf_counter() - start
    if proc.returncode != 0:
        raise RuntimeError(f"scan exited {proc.returncode}")
    return {"json": out, "seconds": seconds, "peak_mb": peak / (1024 * 1024)}


def measure_repo(binary: str, repo_id: str, path: Path) -> dict:
    first = run_measured(binary, path)
    second = run_measured(binary, path)
    run = json.loads(first["json"])
    ir = json.loads(
        subprocess.check_output(
            [os.path.abspath(binary), "scan", path.as_posix(), "--dump-ir"],
            text=True,
            stderr=subprocess.DEVNULL,
        )
    )
    return {
        "repo_id": repo_id,
        "loc": run.get("loc", 0),
        "hypotheses": run.get("hypotheses_total", 0),
        "seconds": first["seconds"],
        "peak_mb": max(first["peak_mb"], second["peak_mb"]),
        "cells_total": run.get("coverage", {}).get("cells_total", 0),
        "cells_not_examined": run.get("coverage", {}).get("cells_not_examined", 0),
        "unknown_reasons": unknown_histogram(ir),
        "deterministic": first["json"] == second["json"],
        "panic": False,
    }


def summarize_scale(rows: list[dict], time_budget: float = SCALE_TIME_BUDGET_S, mem_budget: float = SCALE_MEM_BUDGET_MB) -> dict:
    n = len(rows)
    timed = [r["seconds"] for r in rows if r.get("seconds") is not None]
    mems = [r["peak_mb"] for r in rows if r.get("peak_mb") is not None]
    cells = sum(r.get("cells_total", 0) for r in rows)
    not_examined = sum(r.get("cells_not_examined", 0) for r in rows)
    unknown: Counter = Counter()
    for r in rows:
        unknown.update(r.get("unknown_reasons", {}))
    return {
        "n": n,
        "loc_total": sum(r.get("loc", 0) for r in rows),
        "hypotheses_total": sum(r.get("hypotheses", 0) for r in rows),
        "hypotheses_per_kloc": (
            (sum(r.get("hypotheses", 0) for r in rows) * 1000.0 / sum(r.get("loc", 0) for r in rows))
            if sum(r.get("loc", 0) for r in rows)
            else None
        ),
        "seconds": {"median": statistics.median(timed) if timed else None, "max": max(timed) if timed else None},
        "peak_mb_max": max(mems) if mems else None,
        "over_time_budget": [r["repo_id"] for r in rows if (r.get("seconds") or 0) > time_budget],
        "over_mem_budget": [r["repo_id"] for r in rows if (r.get("peak_mb") or 0) > mem_budget],
        "panics": [r["repo_id"] for r in rows if r.get("panic")],
        "determinism_failures": [r["repo_id"] for r in rows if not r.get("deterministic", True)],
        "not_examined": {
            "cells": not_examined,
            "of": cells,
            "share": (not_examined / cells) if cells else None,
        },
        "unknown_reasons": dict(sorted(unknown.items())),
        "budgets": {"seconds": time_budget, "peak_mb": mem_budget},
    }


# --------------------------------------------------------------------------
# Self-tests
# --------------------------------------------------------------------------
def find_skim_lines() -> tuple[int, int]:
    src = Path("examples/vault-anchor/programs/vault/src/lib.rs").read_text(encoding="utf-8").splitlines()
    start = next(i for i, line in enumerate(src, 1) if "fn skim(" in line)
    end = next(i for i in range(start, len(src) + 1) if src[i - 1].strip() == "}")
    return start, end


def _synthetic_recall_fixtures() -> None:
    """Hand-computed checks for summarize(), the M1.3 miss rule and ranks."""
    unit = {
        "unit_id": "u-ok",
        "cluster": "c1",
        "mechanism": "account-relation-unchecked",
        "gt_spans": [{"file": "src/lib.rs", "line_start": 10, "line_end": 20}],
    }
    where = [{"file": "src/lib.rs", "start": 12, "end": 14}]
    hit = {"id": "SX01-1", "generator": "SX01", "mechanism": "account-relation-unchecked", "where": where, "entry_points": []}
    miss = {"id": "SX01-2", "generator": "SX01", "mechanism": "rounding-precision", "where": where, "entry_points": []}
    rows = [
        {
            "unit_id": "u-ok", "status": "ok", "cluster": "c1",
            "suspect_hit": True, "b1_hit": False, "b2_hit": False, "b1_rank": None,
        },
        {
            "unit_id": "u-unsupported", "status": "unsupported framework", "cluster": "c2",
            "suspect_hit": False, "b1_hit": False, "b2_hit": False, "b1_rank": None,
        },
        {
            "unit_id": "u-failed", "status": "scan failed: boom", "cluster": "c3",
            "suspect_hit": False, "b1_hit": False, "b2_hit": False, "b1_rank": None,
        },
        {
            "unit_id": "u-unmapped", "status": "gt-unmapped", "cluster": "c5",
            "suspect_hit": False, "b1_hit": False, "b2_hit": False, "b1_rank": None,
        },
        {
            "unit_id": "u-missing", "status": "not fetched", "cluster": "c4",
        },
    ]
    s = summarize(rows, 25)
    assert s["n"] == 4, s  # unsupported, scan-failed and gt-unmapped are misses; not-fetched is excluded
    assert s["cells"]["suspect"] == {"k": 1, "n": 4, "rate": 1 / 4, "wilson": None}, s["cells"]["suspect"]
    assert s["cells"]["unsupported framework"]["n"] == 1
    assert s["cells"]["scan failed"]["n"] == 1
    assert s["cells"]["gt-unmapped"] == {
        "k": 0, "n": 1, "rate": None, "wilson": None,
        "note": "counts only; the GT maps to no resolved instruction, so no run can hit it (Amendment 3 A3.2)",
    }, s["cells"]["gt-unmapped"]
    assert s["gt_unmapped"] == ["u-unmapped"]
    assert s["not_fetched"] == ["u-missing"]
    assert s["by_status"]["ok"] == 1
    # B1 rank is the 1-based first matching position, searched over the whole list.
    assert first_hit_rank([miss, hit], unit, set(), None, {}) == 2
    assert first_hit_rank([miss], unit, set(), None, {}) is None
    # Entry-point intersection is a location hit.
    unit_ep = dict(unit, gt_spans=[{"file": "other.rs", "line_start": 1, "line_end": 2}])
    ep_hit = {"id": "x", "generator": "SX01", "mechanism": "account-relation-unchecked", "where": [], "entry_points": ["go"]}
    assert is_hit(ep_hit, unit_ep, {"go"}, {})
    assert not is_hit(ep_hit, unit_ep, set(), {})


def _synthetic_planted_fixture(mapping: dict[str, str]) -> None:
    def h(i, mech, gen="SX01", file="src/lib.rs", s=10, e=12):
        return {"id": i, "generator": gen, "mechanism": mech, "where": [{"file": file, "start": s, "end": e}], "entry_points": []}

    orig = [h("SX06-a", "accounting-desync", "SX06", s=1, e=2)]
    # Specific detection: new SX01 hypothesis of the right class at the edit.
    e1 = {
        "mutant_id": "m1", "operator": "drop_has_one", "class": "account-relation-unchecked",
        "file": "src/lib.rs", "line_start": 10, "line_end": 12,
        "original_hypotheses": orig,
        "mutant_hypotheses": orig + [h("SX01-new", "account-relation-unchecked")],
    }
    # No change: the mutant output is byte-identical to the original.
    e2 = {
        "mutant_id": "m2", "operator": "drop_require_keys_eq", "class": "account-relation-unchecked",
        "file": "src/lib.rs", "line_start": 30, "line_end": 32,
        "original_hypotheses": orig, "mutant_hypotheses": list(orig),
    }
    # A new hypothesis elsewhere is not a detection; a shared one is not either.
    e3 = {
        "mutant_id": "m3", "operator": "drop_require_keys_eq", "class": "account-relation-unchecked",
        "file": "src/lib.rs", "line_start": 10, "line_end": 12,
        "original_hypotheses": orig,
        "mutant_hypotheses": orig + [h("SX01-far", "account-relation-unchecked", s=50, e=52)],
    }
    e4 = {
        "mutant_id": "m4", "operator": "drop_has_one", "class": "account-relation-unchecked",
        "file": "src/lib.rs", "line_start": 10, "line_end": 12,
        "original_hypotheses": [h("SX01-shared", "account-relation-unchecked")],
        "mutant_hypotheses": [h("SX01-shared", "account-relation-unchecked")],
    }
    scored = [score_planted_entry(e, mapping, 25) for e in (e1, e2, e3, e4)]
    assert scored[0]["detected"] and scored[0]["detect_rank"] == 2, scored[0]
    assert not scored[1]["detected"] and scored[1]["no_new_hypothesis"], scored[1]
    assert not scored[2]["detected"] and scored[2]["n_new"] == 1, scored[2]
    assert not scored[3]["detected"] and scored[3]["n_new"] == 0, scored[3]
    agg = summarize_planted([e1, e2, e3, e4], mapping, 25)
    assert agg["n"] == 4
    assert agg["per_operator"]["drop_has_one"]["k"] == 1, agg
    assert agg["no_new_hypothesis"]["k"] == 2, agg  # m2 identical and m4 shared have identical id sets
    assert agg["mutant_specificity"]["with_new_hypothesis"] == 2, agg


def _synthetic_scale_fixture() -> None:
    rows = [
        {"repo_id": "a", "loc": 1000, "hypotheses": 5, "seconds": 10.0, "peak_mb": 100.0,
         "cells_total": 10, "cells_not_examined": 2,
         "unknown_reasons": {"body not resolved": 1}, "deterministic": True, "panic": False},
        {"repo_id": "b", "loc": 2000, "hypotheses": 3, "seconds": 70.0, "peak_mb": 1700.0,
         "cells_total": 20, "cells_not_examined": 0,
         "unknown_reasons": {"body not resolved": 2, "no accounts": 1}, "deterministic": False, "panic": False},
    ]
    s = summarize_scale(rows)
    assert s["n"] == 2
    assert s["loc_total"] == 3000 and s["hypotheses_total"] == 8
    assert abs(s["hypotheses_per_kloc"] - 8 / 3) < 1e-9
    assert s["over_time_budget"] == ["b"] and s["over_mem_budget"] == ["b"]
    assert s["determinism_failures"] == ["b"]
    assert s["not_examined"] == {"cells": 2, "of": 30, "share": 2 / 30}
    assert s["unknown_reasons"] == {"body not resolved": 3, "no accounts": 1}


def _synthetic_vocab_fixtures() -> None:
    """Amendment 3 A3.1: parse_vocab and the vocabulary-at-a-commit loader."""
    text = (
        "priorart_root_causes:\n"
        "  - reentrancy\n"
        "  - access-control\n"
        "solana_extensions:\n"
        "  - id: signer-missing\n"
        '    definition: "A signer is the authority and is not checked."\n'
        "    maps_to: access-control\n"
        "  - id: pda-noncanonical-bump\n"
        '    definition: "A stored bump is accepted."\n'
        "    maps_to: pda-seed-collision\n"
    )
    ids, mapping = parse_vocab(text)
    assert ids == ["reentrancy", "access-control", "signer-missing", "pda-noncanonical-bump"], ids
    assert mapping["signer-missing"] == "access-control", mapping
    assert mapping["pda-noncanonical-bump"] == "pda-seed-collision", mapping
    assert mechanism_matches("signer-missing", "access-control", mapping)
    # A vocabulary as of an earlier commit does not know a later extension.
    try:
        old_ids, old_map = load_vocab_at("b6a1cf9")
    except (subprocess.CalledProcessError, FileNotFoundError) as exc:  # not a git checkout
        print(f"vocabulary-at-commit self-test skipped: {exc}", file=sys.stderr)
        return
    assert "account-mutability" in load_vocab(Path("vocab/mechanisms.yaml"))[0]
    assert "account-mutability" not in old_ids, "b6a1cf9 predates the extension"
    assert not mechanism_matches("access-control", "account-mutability", old_map)
    assert mechanism_matches("access-control", "account-mutability", load_vocab(Path("vocab/mechanisms.yaml"))[1])


def self_test(planted_only: bool = False, scale_only: bool = False) -> int:
    mechanisms, mapping = load_vocab(Path("vocab/mechanisms.yaml"))
    _synthetic_recall_fixtures()
    _synthetic_planted_fixture(mapping)
    _synthetic_scale_fixture()
    _synthetic_vocab_fixtures()

    if planted_only or scale_only:
        print("planted/scale self-tests OK")
        return 0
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


# --------------------------------------------------------------------------
# CLI
# --------------------------------------------------------------------------
def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--planted-check", action="store_true")
    ap.add_argument("--scale-check", action="store_true")
    ap.add_argument("--split", default="DEV")
    ap.add_argument(
        "--inventory",
        action="append",
        help="repeatable; every inventory is measured and reported per corpus and pooled (review R2-D6)",
    )
    ap.add_argument("--labels", action="append", help="repeatable; paired with --inventory order")
    ap.add_argument("--corpus", action="append", help="repeatable; paired with --inventory order")
    ap.add_argument(
        "--vocab-at",
        help="score mechanism hits with vocab/mechanisms.yaml as of this commit (Amendment 3 A3.1)",
    )
    ap.add_argument(
        "--eval-root",
        default="eval",
        help="where the sealed corpora live; every `recall-*/inventory.json` under it must be measured (R3-D2)",
    )
    ap.add_argument(
        "--allow-subset",
        action="store_true",
        help="measure fewer corpora than eval/recall-*/ contains; recorded in the output (R3-D2)",
    )
    ap.add_argument("--binary", default="target/debug/suspect")
    ap.add_argument("--k", type=int, default=25)
    ap.add_argument(
        "--param",
        action="append",
        help="generator parameter override, name=value, passed to every scan (R3 B2 sweeps)",
    )
    ap.add_argument("--out")
    ap.add_argument("--planted")
    ap.add_argument("--scale")
    args = ap.parse_args()
    if args.check:
        return self_test()
    if args.planted_check:
        return self_test(planted_only=True)
    if args.scale_check:
        return self_test(scale_only=True)

    if args.vocab_at:
        mechanisms, mapping = load_vocab_at(args.vocab_at)
    else:
        mechanisms, mapping = load_vocab(Path("vocab/mechanisms.yaml"))

    global EXTRA_BIN_ARGS
    EXTRA_BIN_ARGS = [tok for p in (args.param or []) for tok in ("--param", p)]

    if args.planted:
        manifest = json.loads(Path(args.planted).read_text(encoding="utf-8"))
        entries = planted_from_manifest(manifest, args.binary, args.k)
        result = {
            "schema": "suspect.planted/v1",
            "seed": SEED,
            "k": args.k,
            "notes": [
                "Planted-bug detection, never real-bug recall (prompt 3.4).",
                "A hit is a mutant-specific new hypothesis of the operator's class at the edited span.",
            ],
            "summary": summarize_planted(entries, mapping, args.k),
        }
        _write(result, args.out)
        return 0

    if args.scale:
        manifest = json.loads(Path(args.scale).read_text(encoding="utf-8"))
        rows = []
        for repo in manifest["repos"]:
            try:
                rows.append(measure_repo(args.binary, repo["repo_id"], Path(repo["path"])))
            except Exception as exc:  # a panic or timeout is a result, not a crash
                rows.append({"repo_id": repo["repo_id"], "panic": True, "error": str(exc),
                             "deterministic": False, "unknown_reasons": {}})
        result = {
            "schema": "suspect.scale/v1",
            "seed": SEED,
            "notes": ["Unlabeled scale corpus; aggregates only, hypothesis text is private (prompt 4)."],
            "rows": rows,
            "summary": summarize_scale(rows),
        }
        _write(result, args.out)
        return 0

    invs = args.inventory or ["eval/recall-sol-v1/inventory.json"]
    available = corpus_inventories(Path(args.eval_root))
    missed = missing_inventories(invs, available)
    if missed and not args.allow_subset:
        raise SystemExit(
            "R3-D2: this run measures "
            f"{len(invs)} of {len(available)} sealed corpora; not measured: "
            + ", ".join(missed)
            + ". A committed DEV number must cover every sealed corpus. "
            "Pass --allow-subset to record a deliberate partial run."
        )
    labels = args.labels or []
    if labels and len(labels) != len(invs):
        raise SystemExit("--labels must be given once per --inventory")
    corpora = args.corpus or ["eval/recall-sol-v1/.corpus"]
    if len(corpora) == 1 and len(invs) > 1:
        corpora = corpora * len(invs)
    if len(corpora) != len(invs):
        raise SystemExit("--corpus must be given once per --inventory (or once for all)")
    per_corpus: dict[str, dict] = {}
    pooled_rows: list[dict] = []
    for i, inv_path in enumerate(invs):
        inv = json.loads(Path(inv_path).read_text(encoding="utf-8"))
        corpus_id = inv.get("corpus_id") or Path(inv_path).parent.name
        units = load_units(Path(inv_path), Path(labels[i]) if i < len(labels) else None, args.split)
        rows = [measure_unit(args.binary, u, Path(corpora[i]), mapping, mechanisms, args.k) for u in units]
        per_corpus[corpus_id] = {"inventory": inv_path, "unit_rows": rows, "summary": summarize(rows, args.k)}
        pooled_rows.extend(rows)
    result = {
        "schema": "suspect.measurement/v1",
        "seed": SEED,
        "split": args.split,
        "k": args.k,
        "vocab": ({"at": args.vocab_at} if args.vocab_at else "current"),
        "inventories_measured": list(invs),
        "inventories_available": available,
        "allow_subset": bool(args.allow_subset),
        "inventories_not_measured": missed,
        "per_corpus": per_corpus,
        "unit_rows": pooled_rows,
        "summary": summarize(pooled_rows, args.k),
        "notes": [
            "n<5 cells are counts only (no Wilson interval).",
            "Unsupported-framework and scan-failed units count as misses in the primary n and are also listed separately (Amendment 1 M1.3).",
            "A unit whose GT maps to no resolved instruction is status gt-unmapped: a miss, listed separately (Amendment 3 A3.2).",
            "A not-fetched unit is excluded from n and reported separately: infrastructure, not a miss.",
            "Every number is in-sample for a DEV or already-opened split; never pool with fresh numbers.",
            "All runs use --experimental (Amendment 2 A2.1): the verdict measures every implemented generator.",
            "Per-corpus and pooled rows are both reported; per-corpus rows are never merged with another corpus' numbers in a claim (review R2-D6).",
        ],
    }
    _write(result, args.out)
    return 0


def _write(result: dict, out: str | None) -> None:
    text = json.dumps(result, indent=2)
    if out:
        Path(out).parent.mkdir(parents=True, exist_ok=True)
        Path(out).write_text(text + "\n", encoding="utf-8")
        print(f"wrote {out}")
    else:
        print(text)


if __name__ == "__main__":
    sys.exit(main())
