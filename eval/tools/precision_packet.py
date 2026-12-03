#!/usr/bin/env python3
"""Persist the R3 TUNE construction-precision sample for a second reader.

The R3 sample in `eval/results/tune-precision-r3.md` has **one** reader
(kappa NOT MEASURED). This tool regenerates it deterministically (seed
`20261203`, 6 items per generator, the `r3-default` setting the first reader
saw), checks that the drawn ids are identical to the first sample, and writes a
reader packet with no truth, no first-reader labels and no generator id inside
the item list:

    _orchestration/private/tune-precision-r3/packet.json
    _orchestration/private/tune-precision-r3/mapping.json   id -> generator
    _orchestration/private/tune-precision-r3/MANIFEST.json  seed, n, commit

The item -> generator mapping stays in `mapping.json` so the published table can
be recomputed; a reader who opens the packet alone does not know which generator
produced an item.

        precision_packet.py --check     # regenerate into .corpus/precision-r3-recheck
"""
from __future__ import annotations

import argparse
import json
import subprocess
import sys
from collections import Counter
from pathlib import Path

SEED = 20261203
PER_GENERATOR = 6
PACKET_DIR = Path("../_orchestration/private/tune-precision-r3")
EXISTING = Path(".corpus/precision-r3/sample.json")
RECHECK = Path(".corpus/precision-r3-recheck")


def git(*args: str) -> str:
    return subprocess.check_output(["git", *args], text=True).strip()


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--check", action="store_true", help="regenerate and compare ids")
    ap.add_argument("--binary", default="target/debug/suspect.exe")
    ap.add_argument("--panel", default=".corpus/panel")
    args = ap.parse_args()

    if args.check:
        subprocess.check_call(
            [
                sys.executable,
                "eval/tools/precision_sample.py",
                "--panel",
                args.panel,
                "--binary",
                args.binary,
                "--out",
                str(RECHECK),
                "--per-generator",
                str(PER_GENERATOR),
            ]
        )

    sample_path = RECHECK / "sample.json" if (RECHECK / "sample.json").exists() else EXISTING
    if not sample_path.exists():
        raise SystemExit(f"no sample at {sample_path}")
    sample = json.loads(sample_path.read_text(encoding="utf-8"))
    items = sample["items"]
    if len(items) != 18:
        print(f"WARNING: {len(items)} items, expected 18", file=sys.stderr)

    same = None
    if EXISTING.exists():
        old = {i["id"] for i in json.loads(EXISTING.read_text(encoding="utf-8"))["items"]}
        new = {i["id"] for i in items}
        same = old == new
        if not same:
            print(
                f"WARNING: regenerated sample differs from the first one: "
                f"{len(old - new)} ids only in the first, {len(new - old)} only in the recheck",
                file=sys.stderr,
            )

    out = Path(__file__).resolve().parents[2] / PACKET_DIR
    out.mkdir(parents=True, exist_ok=True)

    packet_items = {}
    mapping = {}
    for it in sorted(items, key=lambda i: i["id"]):
        where = it["where"][0]
        packet_items[it["id"]] = {
            "mechanism": it["mechanism"],
            "message": it.get("message", ""),
            "program": it["repo"],
            "file": where["file"],
            "lines": [where["start"], where.get("end", where["start"])],
        }
        mapping[it["id"]] = {
            "generator": it["generator"],
            "repo": it["repo"],
            "file": where["file"],
        }

    packet = {
        "schema": "suspect.precision-packet/v1",
        "sample": "tune-precision-r3",
        "seed": SEED,
        "operating_point": "r3-default",
        "readers": 1,
        "instructions": (
            "Label each item `real` or `false`, blind to the other reader and to the "
            "generator. A hypothesis is `real` only when the cited code is wrong or "
            "unchecked in the way the mechanism claims. Write labels to a separate file."
        ),
        "items": packet_items,
    }
    (out / "packet.json").write_text(json.dumps(packet, indent=2) + "\n", encoding="utf-8")
    (out / "mapping.json").write_text(json.dumps(mapping, indent=2) + "\n", encoding="utf-8")

    manifest = {
        "schema": "suspect.precision-manifest/v1",
        "sample": "tune-precision-r3",
        "seed": SEED,
        "per_generator": PER_GENERATOR,
        "n": len(items),
        "counts": dict(sorted(Counter(i["generator"] for i in items).items())),
        "commit": git("rev-parse", "HEAD"),
        "source_sample": str(sample_path),
        "regenerated": bool(args.check),
        "ids_identical_to_first_sample": same,
        "first_reader": "one reader (labels in .corpus/precision-r3/labels-single.json, gitignored)",
        "note": (
            "No labels and no truth are in packet.json. mapping.json holds the "
            "item -> generator mapping for recomputing the table; it must not be "
            "shown to the reader."
        ),
        "result_file": "eval/results/tune-precision-r3.md",
    }
    (out / "MANIFEST.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(f"wrote {out}/packet.json ({len(items)} items), mapping.json, MANIFEST.json")
    return 0


if __name__ == "__main__":
    sys.exit(main())
