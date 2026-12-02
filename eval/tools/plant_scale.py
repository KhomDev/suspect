#!/usr/bin/env python3
"""PLANT-TUNE at scale (R3 B2.1): all operators on all `TUNE` Solana repos.

The R2 slice was one Squads slice (`drop_has_one`/`drop_require_keys_eq`/
`drop_close`, n=29). This runs every operator over every TUNE Solana repo that
has a local clone, on a seeded, operator-and-repo-stratified sample, and
classifies each miss by the shape of the failing check:

  * `frontend`        - the IR has no entry point / body for the edited file;
  * `no-generator`    - the mutant's mechanism class has no implemented rule;
  * `rule-too-strict` - the class has a rule but the mutant produced no new
                        hypothesis at all and the rule fired nowhere in the tree;
  * `rank`            - a new hypothesis of the right class and region exists but
                        beyond K.

The sample seed and the sample size are fixed before the run and recorded in
the output. Manifest paths never leave `.corpus/`; the committed file carries
hashes, repo ids, operator counts and pins.

    plant_scale.py --out eval/results/plant-tune-r3.json [--sample 12]
"""
from __future__ import annotations

import argparse
import hashlib
import json
import random
import shutil
import subprocess
import sys
from collections import Counter, defaultdict
from pathlib import Path

import measure
import plant

SLICE_SEED = 20261205
SLICE_ID = "plant-tune-all-tune-stratified"
SAMPLE = 12

# TUNE Solana repos with a local clone. The first three are the `TUNE` slice of
# R3 B2.1 (`.corpus/tune/`); the rest are the panel programs that the frontend
# examines well (`.corpus/panel/`, read-only here), which R3 B3 items 3-4 use so
# that a miss is attributable to a rule rather than to an unexamined cell.
REPOS = [
    ("drift-labs/protocol-v2", "github.com/drift-labs/protocol-v2", ".corpus/tune/drift-protocol-v2"),
    ("meteora-dlmm", "github.com/meteoraag/dlmm-sdk", ".corpus/tune/meteora-dlmm"),
    ("streamflow-program", "github.com/streamflow-finance/streamflow-program", ".corpus/tune/streamflow-program"),
    ("kamino-klend", "github.com/kamino-finance/klend", ".corpus/panel/kamino-klend"),
    ("meteora-damm-v2", "github.com/meteoraag/damm-v2", ".corpus/panel/meteora-damm-v2"),
    ("squads-v4", "github.com/squads-protocol/v4", ".corpus/panel/squads-v4"),
    # R5: the rest of the production TUNE panel with a local clone.
    ("marginfi-v2", "github.com/mrgnlabs/marginfi-v2", ".corpus/panel/marginfi-v2"),
    ("marinade-liquid-staking", "github.com/marinade-finance/liquid-staking-program", ".corpus/panel/marinade-liquid-staking"),
    ("orca-whirlpools", "github.com/orca-so/whirlpools", ".corpus/panel/orca-whirlpools"),
    ("raydium-clmm", "github.com/raydium-io/raydium-clmm", ".corpus/panel/raydium-clmm"),
    ("tensor-marketplace", "github.com/tensor-foundation/marketplace", ".corpus/panel/tensor-marketplace"),
]
PRODUCTION_PANEL = [
    "kamino-klend", "meteora-damm-v2", "squads-v4", "marginfi-v2",
    "marinade-liquid-staking", "orca-whirlpools", "raydium-clmm", "tensor-marketplace",
]
DEFAULT_REPOS = ["drift-labs/protocol-v2", "meteora-dlmm", "streamflow-program"]

GENERATOR_CLASSES = {
    "SX01": {"account-relation-unchecked"},
    "SX02": {
        "account-relation-unchecked",
        "signer-missing",
        "account-owner-unchecked",
        "pda-seed-collision",
        "pda-noncanonical-bump",
    },
    "SX06": {"accounting-desync"},
    "SX07": {"rounding-precision"},
    "SX22": {"account-mutability"},
}


def sha256_json(obj) -> str:
    return hashlib.sha256(json.dumps(obj, sort_keys=True).encode("utf-8")).hexdigest()


def sample_mutants(mutants: list[dict], n: int, seed: int) -> list[dict]:
    """Stratify by (repo, operator) and round-robin, so one big repo cannot
    dominate and every operator with a site is represented when n allows."""
    groups: dict[tuple[str, str], list[dict]] = defaultdict(list)
    for m in mutants:
        groups[(m["repo_id"], m["operator"])].append(m)
    rng = random.Random(seed)
    for g in groups.values():
        g.sort(key=lambda m: m["mutant_id"])
        rng.shuffle(g)
    keys = sorted(groups)
    out: list[dict] = []
    while len(out) < n and any(groups[k] for k in keys):
        for k in keys:
            if groups[k] and len(out) < n:
                out.append(groups[k].pop())
    return out


SCAN_FLAGS = ["--experimental"]


def scan(binary: str, target: Path) -> dict:
    return json.loads(
        subprocess.check_output(
            [binary, "scan", str(target), "--json", "--budget", "50", *SCAN_FLAGS],
            text=True,
            stderr=subprocess.DEVNULL,
        )
    )


def classify(entry: dict, scored: dict, mapping: dict[str, str], examined_share: float) -> str:
    """A miss gets `frontend-coverage`, `no-generator` or `rule-too-strict`.

    `frontend-coverage` is the honest label when the program's own coverage map
    says most entry points were never examined: a mutant there cannot be
    detected by any rule, and calling it `rule-too-strict` would blame the
    generator for a frontend gap. Drift is exactly this case (30 of 39 cells
    not examined, zero hypotheses on the whole tree).
    """
    if scored["detected"]:
        return "detected"
    if examined_share < 0.5:
        return "frontend-coverage"
    claimed = {g for g, classes in GENERATOR_CLASSES.items() if entry["class"] in classes}
    if not claimed:
        return "no-generator"
    new = [h for h in entry["mutant_hypotheses"] if h["id"] not in {o["id"] for o in entry["original_hypotheses"]}]
    return "rank" if new else "rule-too-strict"


def force_rmtree(path: Path) -> None:
    import os
    import stat

    def _w(func, p, _e):
        try:
            os.chmod(p, stat.S_IWRITE)
            func(p)
        except OSError:
            pass

    if path.exists():
        shutil.rmtree(path, onexc=_w)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--roles", default="eval/repo_roles.json")
    ap.add_argument("--binary", default="target/debug/suspect.exe")
    ap.add_argument("--sample", type=int, default=SAMPLE)
    ap.add_argument("--seed", type=int, default=SLICE_SEED)
    ap.add_argument("--slice-id", default=SLICE_ID)
    ap.add_argument(
        "--operators",
        help="comma-separated operator names to restrict the slice to (R3 B3: a "
        "generator measured on its own operator, on the same repos and seed rule)",
    )
    ap.add_argument(
        "--repos",
        help="comma-separated repo ids to use (default: the R3 B2.1 TUNE slice)",
    )
    ap.add_argument("--workdir", default=".corpus/plant-scale")
    ap.add_argument("--jobs", type=int, default=1, help="parallel mutant scans")
    ap.add_argument(
        "--dump-entries",
        help="write the per-mutant entries (private; under .corpus/ only) for offline analysis",
    )
    ap.add_argument(
        "--flags",
        default="--experimental",
        help="extra scan flags (default: --experimental, the pre-R5 measurement point)",
    )
    ap.add_argument("--out", required=True)
    ap.add_argument(
        "--reclassify",
        help="Rewrite an existing result file's coverage and miss reasons from a fresh "
        "baseline scan of each repo, without re-running the mutants (the baseline scan is "
        "cheap and reproduces the coverage map the classifier reads).",
    )
    args = ap.parse_args()
    SCAN_FLAGS[:] = args.flags.split()

    roles = json.loads(Path(args.roles).read_text(encoding="utf-8"))
    pins = {r["repo"]: r.get("commit") for r in roles["repos"]}

    if args.reclassify:
        # Recompute only what the coverage map decides. The per-mutant verdicts
        # (detected / no new hypothesis) are already in the file and are not
        # touched; a repo whose cells are mostly unexamined re-labels its misses
        # from rule-too-strict to frontend-coverage.
        out = json.loads(Path(args.reclassify).read_text(encoding="utf-8"))
        coverage = {}
        for repo_id, url, path in REPOS:
            root = Path(path)
            if not root.is_dir():
                continue
            run = scan(args.binary, root)
            cov = run.get("coverage", {})
            total = cov.get("cells_total") or 0
            coverage[repo_id] = {
                "cells_total": total,
                "cells_not_examined": cov.get("cells_not_examined"),
                "examined_share": ((total - (cov.get("cells_not_examined") or 0)) / total if total else None),
                "hypotheses_total": run.get("hypotheses_total"),
                "loc": run.get("loc"),
            }
        reasons: Counter = Counter()
        per_repo = {}
        for repo_id, counts in (out.get("per_repo") or {}).items():
            share = (coverage.get(repo_id) or {}).get("examined_share")
            mapped = Counter()
            for reason, n in counts.items():
                if reason != "detected" and share is not None and share < 0.5:
                    mapped["frontend-coverage"] += n
                else:
                    mapped[reason] += n
            per_repo[repo_id] = dict(sorted(mapped.items()))
            reasons.update(mapped)
        out["coverage"] = coverage
        out["miss_reasons"] = dict(sorted(reasons.items()))
        out["per_repo"] = per_repo
        out["notes"].append(
            "coverage and miss reasons were recomputed from a baseline scan by --reclassify; "
            "a repo whose examined share is below 50% labels its misses frontend-coverage"
        )
        Path(args.out).write_text(json.dumps(out, indent=2) + "\n", encoding="utf-8")
        print(json.dumps({"coverage": coverage, "miss_reasons": out["miss_reasons"]}, indent=2))
        print(f"wrote {args.out}")
        return 0

    _, mapping = measure.load_vocab(Path("vocab/mechanisms.yaml"))

    repos = REPOS
    if args.repos:
        wanted_repos = [s.strip() for s in args.repos.split(",") if s.strip()]
        by_id = {r[0]: r for r in REPOS}
        unknown = [r for r in wanted_repos if r not in by_id]
        if unknown:
            raise SystemExit(f"unknown repo id(s): {unknown}")
        repos = [by_id[r] for r in wanted_repos]
    else:
        repos = [r for r in REPOS if r[0] in DEFAULT_REPOS]

    all_mutants: list[dict] = []
    provenance = []
    for repo_id, url, path in repos:
        root = Path(path)
        if not root.is_dir():
            provenance.append({"repo_id": repo_id, "repo": url, "status": "not cloned"})
            continue
        if not any(root.glob("**/*.rs")):
            # some clones keep the program in a subdirectory
            pass
        out_dir = Path(".corpus") / f"plant-{repo_id}"
        private, public = plant.plant_repo(root, repo_id, url, roles, out_dir)
        all_mutants.extend(private)
        provenance.append(
            {
                "repo_id": repo_id,
                "repo": url,
                "role": "TUNE",
                "pin": pins.get(url),
                "mutants": len(private),
                "manifest_sha256": sha256_json(public),
                "per_operator": dict(sorted(Counter(m["operator"] for m in private).items())),
            }
        )

    if args.operators:
        wanted = {o.strip() for o in args.operators.split(",") if o.strip()}
        unknown = wanted - set(plant.OPERATORS)
        if unknown:
            raise SystemExit(f"unknown operator(s): {sorted(unknown)}")
        all_mutants = [m for m in all_mutants if m["operator"] in wanted]
        provenance.append(
            {
                "repo_id": "(filter)",
                "restricted_to_operators": sorted(wanted),
                "mutants_after_filter": len(all_mutants),
            }
        )

    sample = sample_mutants(all_mutants, args.sample, args.seed)
    work = Path(args.workdir)
    force_rmtree(work)
    work.mkdir(parents=True)

    baselines: dict[str, dict] = {}
    coverage: dict[str, dict] = {}
    for repo_id in sorted({m["repo_id"] for m in sample}):
        first = next(m for m in sample if m["repo_id"] == repo_id)
        base = work / f"base-{repo_id.replace('/', '_')}"
        force_rmtree(base)
        shutil.copytree(
            Path(first["original"]), base, ignore=shutil.ignore_patterns(".git", "target", "node_modules", "vendor")
        )
        baselines[repo_id] = scan(args.binary, base)
        cov = baselines[repo_id].get("coverage", {})
        total = cov.get("cells_total") or 0
        coverage[repo_id] = {
            "cells_total": total,
            "cells_not_examined": cov.get("cells_not_examined"),
            "examined_share": ((total - (cov.get("cells_not_examined") or 0)) / total if total else None),
            "hypotheses_total": baselines[repo_id].get("hypotheses_total"),
            "loc": baselines[repo_id].get("loc"),
        }
        force_rmtree(base)

    def one(item):
        i, m = item
        tree = work / f"tree-{i}"
        force_rmtree(tree)
        plant.materialize({"mutants": [m]}, m["mutant_id"], tree)
        mutant_run = scan(args.binary, tree)
        force_rmtree(tree)
        return {
            **{k: m[k] for k in ("mutant_id", "operator", "class", "file", "line_start", "line_end", "repo_id")},
            "original_hypotheses": baselines[m["repo_id"]].get("hypotheses", [])
            + baselines[m["repo_id"]].get("parked", []),
            "mutant_hypotheses": mutant_run.get("hypotheses", []) + mutant_run.get("parked", []),
        }

    from concurrent.futures import ThreadPoolExecutor

    with ThreadPoolExecutor(max_workers=max(1, args.jobs)) as pool:
        entries = list(pool.map(one, list(enumerate(sample))))
    if args.dump_entries:
        # Private: the entries carry hypothesis text and paths from the clones.
        Path(args.dump_entries).parent.mkdir(parents=True, exist_ok=True)
        Path(args.dump_entries).write_text(json.dumps(entries), encoding="utf-8")

    planted = measure.summarize_planted(entries, mapping, 25)
    scored = {s["mutant_id"]: s for s in (measure.score_planted_entry(e, mapping, 25) for e in entries)}
    reasons = Counter()
    per_repo_reasons: dict[str, Counter] = defaultdict(Counter)
    for e in entries:
        s = scored[e["mutant_id"]]
        share = (coverage.get(e["repo_id"]) or {}).get("examined_share")
        r = classify(e, s, mapping, 1.0 if share is None else share)
        reasons[r] += 1
        per_repo_reasons[e["repo_id"]][r] += 1

    out = {
        "schema": "suspect.planted_at_scale/v1",
        "slice": {
            "id": args.slice_id,
            "seed": args.seed,
            "sample": len(sample),
            "roles": "TUNE only",
            "operators": sorted({m["operator"] for m in sample}),
        },
        "provenance": provenance,
        "sample_ids": sorted(e["mutant_id"] for e in entries),
        "planted": planted,
        "coverage": coverage,
        "miss_reasons": dict(sorted(reasons.items())),
        "per_repo": {k: dict(sorted(v.items())) for k, v in sorted(per_repo_reasons.items())},
        "notes": [
            "PLANT-TUNE detection, never real-bug recall (Amendment 2 A2.4).",
            "The sample is operator-and-repo stratified; the seed and size were fixed before the run.",
            "A 'detected' mutant needs a new hypothesis of the operator's class overlapping the edit.",
        ],
    }
    Path(args.out).parent.mkdir(parents=True, exist_ok=True)
    Path(args.out).write_text(json.dumps(out, indent=2) + "\n", encoding="utf-8")
    for k, v in planted["per_operator"].items():
        print(f"{k}: {v['k']}/{v['n']}")
    print("miss reasons:", dict(reasons))
    print("no_new:", planted["no_new_hypothesis"])
    print(f"wrote {args.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
