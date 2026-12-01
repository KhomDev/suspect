#!/usr/bin/env python3
"""CI smoke: score a slice of planted mutants from a synthetic fixture.

Never reads real PLANT-TEST data (the fixture is committed and synthetic).
Materializes each mutant into a temp tree (hardlinks plus one edited file),
runs `suspect --experimental` on the original and the mutant, and scores with
measure.py's planted rules.

    plant_smoke.py --manifest <private.json> --binary target/debug/suspect --limit 50
"""
from __future__ import annotations

import argparse
import json
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure  # noqa: E402
import plant  # noqa: E402


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--manifest", required=True)
    ap.add_argument("--binary", default="target/debug/suspect")
    ap.add_argument("--limit", type=int, default=50)
    args = ap.parse_args()

    manifest = json.loads(Path(args.manifest).read_text(encoding="utf-8"))
    _, mapping = measure.load_vocab(Path("vocab/mechanisms.yaml"))
    mutants = manifest["mutants"][: args.limit]
    entries = []
    originals: dict[str, list[dict]] = {}
    for m in mutants:
        orig = m["original"]
        if orig not in originals:
            run = measure.run_binary(args.binary, Path(orig))[0]
            originals[orig] = run.get("hypotheses", []) + run.get("parked", [])
        with tempfile.TemporaryDirectory() as tmp:
            dest = Path(tmp) / "mutant"
            plant.materialize(manifest, m["mutant_id"], dest)
            run = measure.run_binary(args.binary, dest)[0]
            entries.append(
                {
                    **m,
                    "original_hypotheses": originals[orig],
                    "mutant_hypotheses": run.get("hypotheses", []) + run.get("parked", []),
                }
            )
    summary = measure.summarize_planted(entries, mapping)
    print(json.dumps(summary, indent=2))
    assert summary["n"] == len(mutants), summary
    print(f"plant smoke OK: {summary['n']} mutants scored")
    return 0


if __name__ == "__main__":
    sys.exit(main())
