#!/usr/bin/env python3
"""Draw the R3 B5 GATE samples: one seeded packet per generator (2026-12-02).

For each generator at its **`default`** operating point (from
`data/operating_points.json`) this scans the four Solana `GATE` programs pinned
in `eval/repo_roles.json`, collects that generator's hypotheses, and writes a
seeded sample of at most 30 items as a reader packet. The packet carries the
hypothesis text, its ids, the repo-relative location and the code excerpt: no
labels, no ground truth, no generator id inside the item list.

It does NOT label anything and does NOT decide a gate. A separate top-level
labeller reads the packets and applies the 50 % Wilson-lower-bound rule.

        gate_sample.py --fetch           # clone the pinned GATE programs first
        gate_sample.py                   # draw the packets + manifest

Outputs (never in the repo):
    _orchestration/private/gate-r3/packets/<GEN>.json   one packet per generator
    _orchestration/private/gate-r3/MANIFEST.json        seed, n, gate set, commit
    eval/results/gate-r3-samples.json                   the same manifest, public

A generator that emits nothing on the GATE set is recorded with `n: 0` and
`emitted: 0`; nothing is invented to fill a packet.
"""
from __future__ import annotations

import argparse
import json
import random
import subprocess
import sys
from collections import Counter
from pathlib import Path

SEED = 20261204
GATE_SET_ID = "gate-sol-r3"
GENERATORS = ["SX01", "SX02", "SX06", "SX08", "SX21"]
PER_GENERATOR = 30
PACKET_DIR = Path("../_orchestration/private/gate-r3")
MANIFEST_PUBLIC = Path("eval/results/gate-r3-samples.json")
CORPUS = Path(".corpus/gate-r3")


def git(*args: str) -> str:
    return subprocess.check_output(["git", *args], text=True).strip()


def gate_repos() -> list[dict]:
    data = json.loads(Path("eval/repo_roles.json").read_text(encoding="utf-8"))
    rows = data["repos"]
    out = []
    for r in rows:
        if r.get("role") != "GATE" or r.get("language") != "solana":
            continue
        out.append(
            {
                "repo": r["repo"],
                "url": "https://" + r["repo"],
                "commit": r["commit"],
                "framework": r.get("framework"),
                "name": r["repo"].split("/")[-1],
            }
        )
    out.sort(key=lambda r: r["name"])
    return out


def fetch(repos: list[dict]) -> int:
    CORPUS.mkdir(parents=True, exist_ok=True)
    failed = 0
    for r in repos:
        dest = CORPUS / r["name"]
        if (dest / ".git").is_dir():
            print(f"{r['name']}: exists")
            continue
        try:
            subprocess.check_call(
                ["git", "clone", "--quiet", "--depth", "1", "--single-branch",
                 r["url"], str(dest)]
            )
            head = git("-C", str(dest), "rev-parse", "HEAD")
            if head != r["commit"]:
                subprocess.check_call(
                    ["git", "-C", str(dest), "fetch", "--quiet", "--depth", "1",
                     "origin", r["commit"]]
                )
                subprocess.check_call(
                    ["git", "-C", str(dest), "checkout", "--quiet", r["commit"]]
                )
            print(f"{r['name']}: {r['commit'][:12]}")
        except subprocess.CalledProcessError as exc:
            failed += 1
            print(f"{r['name']}: FETCH FAILED ({exc})", file=sys.stderr)
    return 0 if failed == 0 else 1


def default_params() -> dict[str, dict[str, float]]:
    data = json.loads(Path("data/operating_points.json").read_text(encoding="utf-8"))
    out = {}
    for g in data["generators"]:
        out[g["id"]] = dict(g["default"]["params"])
    return out


def scan(binary: str, target: Path, params: dict[str, float]) -> dict:
    args = [binary, "scan", str(target), "--json", "--budget", "50", "--experimental"]
    for k, v in sorted(params.items()):
        args += ["--param", f"{k}={v}"]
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
    ap.add_argument("--binary", default="target/debug/suspect.exe")
    ap.add_argument("--fetch", action="store_true")
    ap.add_argument("--seed", type=int, default=SEED)
    ap.add_argument("--per-generator", type=int, default=PER_GENERATOR)
    args = ap.parse_args()

    repos = gate_repos()
    if not repos:
        raise SystemExit("no Solana GATE programs in eval/repo_roles.json")
    if args.fetch:
        rc = fetch(repos)
        if rc:
            return rc

    params = default_params()
    present = [r for r in repos if (CORPUS / r["name"]).is_dir()]
    if not present:
        raise SystemExit(f"no GATE clone in {CORPUS}; run with --fetch first")

    # Scan once per program; a scan is generator-independent, the filters are
    # applied afterwards by generator id. Every generator's `default` parameters
    # are independent keys, so one scan can carry the union of them.
    all_params: dict[str, float] = {}
    for gen in GENERATORS:
        all_params.update(params[gen])
    per_program: dict[str, dict] = {}
    for r in present:
        run = scan(args.binary, CORPUS / r["name"], all_params)
        per_program[r["name"]] = run
        print(
            f"{r['name']}: {len(run.get('hypotheses', []))} ranked, "
            f"{len(run.get('parked', []))} parked, loc {run.get('loc')}"
        )

    out_root = Path(__file__).resolve().parents[2] / PACKET_DIR
    packets = out_root / "packets"
    packets.mkdir(parents=True, exist_ok=True)

    rng = random.Random(args.seed)
    manifest: dict = {
        "schema": "suspect.gate-samples/v1",
        "gate_set": GATE_SET_ID,
        "commit": git("rev-parse", "HEAD"),
        "seed": args.seed,
        "operating_point": "default",
        "operating_points_file": "data/operating_points.json",
        "generators": {},
        "gate_programs": [
            {k: r[k] for k in ("name", "repo", "commit", "framework")} for r in present
        ],
        "note": (
            "Hypothesis packets only. No labels, no truth and no decisions are in this "
            "file or in the packets; a separate labeller applies the 50% Wilson-lower-bound "
            "rule. Packets live under _orchestration/private/gate-r3/packets/."
        ),
    }

    for gen in GENERATORS:
        items = []
        emitted_per_program: Counter = Counter()
        for r in present:
            run = per_program[r["name"]]
            hyps = run.get("hypotheses", []) + run.get("parked", [])
            mine = [h for h in hyps if h.get("generator") == gen]
            emitted_per_program[r["name"]] = len(mine)
            for h in mine:
                where = h["where"][0]
                items.append(
                    {
                        "id": f"{r['name']}:{h['id']}",
                        "program": r["name"],
                        "generator": gen,
                        "mechanism": h["mechanism"],
                        "message": h.get("message", ""),
                        "entry_points": h.get("entry_points", []),
                        "file": where["file"],
                        "lines": [where["start"], where.get("end", where["start"])],
                        "code": excerpt(CORPUS / r["name"], where),
                    }
                )
        items.sort(key=lambda i: i["id"])
        rng.shuffle(items)
        sample = items[: args.per_generator]
        # The reader sees no generator id inside the item list.
        blind_items = {}
        for it in sample:
            blind_items[it["id"]] = {k: v for k, v in it.items() if k != "generator"}
        packet = {
            "schema": "suspect.gate-packet/v1",
            "gate_set": GATE_SET_ID,
            "generator": gen,
            "seed": args.seed,
            "operating_point": "default",
            "n_emitted": len(items),
            "n_sampled": len(sample),
            "instructions": (
                "Label each item `real` or `false` for the True/False question below, blind "
                "to the generator, the rank and any other reader. A hypothesis is `real` "
                "only when the cited code is wrong or unchecked in the way the mechanism "
                "claims. Write your labels to a separate file; do not edit this packet."
            ),
            "question": (
                "Is the described weakness real in this code: does the cited instruction "
                "actually leave the named assumption unguarded?"
            ),
            "items": blind_items,
        }
        (packets / f"{gen}.json").write_text(
            json.dumps(packet, indent=2) + "\n", encoding="utf-8"
        )
        manifest["generators"][gen] = {
            "emitted": len(items),
            "n": len(sample),
            "emitted_per_program": dict(sorted(emitted_per_program.items())),
            "packet": f"_orchestration/private/gate-r3/packets/{gen}.json",
            "params": params[gen],
        }
        print(f"{gen}: emitted {len(items)}, packet n={len(sample)}")

    (out_root / "MANIFEST.json").write_text(
        json.dumps(manifest, indent=2) + "\n", encoding="utf-8"
    )
    MANIFEST_PUBLIC.parent.mkdir(parents=True, exist_ok=True)
    MANIFEST_PUBLIC.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(f"wrote {out_root}/MANIFEST.json and {MANIFEST_PUBLIC}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
