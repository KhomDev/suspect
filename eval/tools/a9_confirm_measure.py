#!/usr/bin/env python3
"""A9 Phase B: fixture emit-only smoke + record what is not measured yet.

    python3 eval/tools/a9_confirm_measure.py --out eval/results/confirm-a9-r6.json
"""
from __future__ import annotations

import argparse
import json
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    bound = json.loads((ROOT / "eval/results/confirm-b-r6.json").read_text())
    binary = ROOT / "target/debug/suspect"
    fixture_rows = []
    for label, path in (
        ("insecure", ROOT / "examples/sx08-lifecycle"),
        ("secure", ROOT / "examples/sx08-lifecycle-fixed"),
    ):
        if not binary.is_file():
            fixture_rows.append(
                {
                    "twin": label,
                    "status": "unconfirmed",
                    "reason": "toolchain-unavailable",
                    "note": "suspect binary not built",
                }
            )
            continue
        scan = subprocess.run(
            [str(binary), "scan", str(path), "--json", "--experimental", "--budget", "50"],
            capture_output=True,
            text=True,
            check=False,
        )
        if scan.returncode != 0:
            fixture_rows.append(
                {
                    "twin": label,
                    "status": "unconfirmed",
                    "reason": "build-failed",
                    "note": scan.stderr[-200:],
                }
            )
            continue
        data = json.loads(scan.stdout)
        hid = next(
            (h["id"] for h in data["hypotheses"] if h["mechanism"] == "initialisation"),
            None,
        )
        if not hid:
            fixture_rows.append(
                {
                    "twin": label,
                    "status": "unconfirmed",
                    "reason": "no-suitable-test",
                    "note": "no initialisation hypothesis",
                }
            )
            continue
        with tempfile.TemporaryDirectory() as td:
            out = subprocess.run(
                [
                    str(binary),
                    "confirm",
                    hid,
                    "--program",
                    str(path),
                    "--emit",
                    td,
                    "--location",
                    "local",
                    "--emit-only",
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            if out.returncode != 0:
                fixture_rows.append(
                    {
                        "twin": label,
                        "status": "unconfirmed",
                        "reason": "toolchain-unavailable",
                        "note": out.stderr[-200:],
                    }
                )
                continue
            res = json.loads(out.stdout)
            fixture_rows.append(
                {
                    "twin": label,
                    "status": res["status"],
                    "reason": res.get("reason"),
                    "mechanism": res.get("mechanism"),
                    "hypothesis_id": res.get("hypothesis_id"),
                    "gate": res.get("gate"),
                    "harness_written": (Path(td) / "route_l_initialisation.rs").is_file(),
                    "note": "emit-only; polarity NOT MEASURED without a .so + realism-gate",
                }
            )

    doc = {
        "schema": "suspect.confirm-a9/v1",
        "preregistration": "eval/PREREGISTRATION_AMENDMENT_9_ROUTE_L.md",
        "D_fix": {
            "k": None,
            "n": 2,
            "note": "NOT MEASURED: no LiteSVM run with program .so; emit-only smoke only",
            "rows": fixture_rows,
        },
        "polarity": "NOT MEASURED",
        "D_dev_upper_from_a8": bound["D_upper"],
        "decision": (
            "A9.6: fixture polarity not measured; do not trust DEV confirmed. "
            "Amendment 8 bound still holds: D_dev <= 1/13 < 30%. Phase B R6 remains a miss "
            "pending Route L execution + polarity."
        ),
        "not_measured": [
            "fixture polarity (needs .so build + LiteSVM + realism-gate)",
            "D_dev under executed Route L",
            "confirmed precision (human reader)",
            "refutation share of addressable K=25",
            "recall@5 confirmed-first after confirm runs",
        ],
    }
    Path(a.out).write_text(json.dumps(doc, indent=1) + "\n")
    print(json.dumps({"polarity": doc["polarity"], "fixtures": fixture_rows}, indent=1)[:2000])


if __name__ == "__main__":
    main()
