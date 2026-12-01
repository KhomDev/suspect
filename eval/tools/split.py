#!/usr/bin/env python3
"""Salted-hash split for a suspect recall corpus.

The rule is fixed by the session prompt (§0.3 / §3.4) and must not change:

    h = int(sha256((salt + '|' + unit_id).encode()).hexdigest()[:8], 16) % 100
    0-39  DEV
    40-59 V1
    60-74 V2
    75-99 FINAL

Usage:
    split.py --inventory eval/recall-sol-v1/inventory.json      # table
    split.py --inventory ... --unit sol-x-y                      # one unit
    split.py --self-test                                          # offline check
"""
from __future__ import annotations

import argparse
import hashlib
import json
import sys

BUCKETS = [
    (0, 39, "DEV"),
    (40, 59, "V1"),
    (60, 74, "V2"),
    (75, 99, "FINAL"),
]


def bucket(h: int) -> str:
    for lo, hi, name in BUCKETS:
        if lo <= h <= hi:
            return name
    raise AssertionError(f"hash out of range: {h}")


def split_of(salt: str, unit_id: str) -> tuple[int, str]:
    digest = hashlib.sha256(f"{salt}|{unit_id}".encode("utf-8")).hexdigest()
    h = int(digest[:8], 16) % 100
    return h, bucket(h)


def load(path: str) -> dict:
    with open(path, "r", encoding="utf-8") as fh:
        return json.load(fh)


def cmd_table(path: str) -> int:
    inv = load(path)
    salt = inv["salt"]
    rows = []
    for unit in inv.get("units", []):
        h, b = split_of(salt, unit["unit_id"])
        rows.append((unit["unit_id"], h, b, unit.get("tier", "?")))
    for uid, h, b, tier in rows:
        print(f"{uid:48s} h={h:03d}  {b:6s}  tier={tier}")
    if not rows:
        print("(no units yet)")
    return 0


def cmd_unit(path: str, unit_id: str) -> int:
    inv = load(path)
    h, b = split_of(inv["salt"], unit_id)
    print(f"{unit_id} h={h:03d} {b}")
    return 0


def cmd_self_test() -> int:
    # Fixed vectors: recomputed here, not recalled.
    cases = [
        ("abc", "unit-1"),
        ("", "unit-2"),
        ("s" * 64, "sol-zz-0"),
    ]
    for salt, uid in cases:
        digest = hashlib.sha256(f"{salt}|{uid}".encode()).hexdigest()
        want = int(digest[:8], 16) % 100
        got, _ = split_of(salt, uid)
        assert got == want, (salt, uid, got, want)
    # Bucket boundaries are exhaustive and non-overlapping over 0..99.
    seen = {}
    for h in range(100):
        b = bucket(h)
        assert b not in seen or seen[b][1] + 1 == h, "non-contiguous bucket"
        seen.setdefault(b, [h, h])
        seen[b][1] = h
    assert bucket(0) == "DEV" and bucket(39) == "DEV"
    assert bucket(40) == "V1" and bucket(59) == "V1"
    assert bucket(60) == "V2" and bucket(74) == "V2"
    assert bucket(75) == "FINAL" and bucket(99) == "FINAL"
    print("split.py self-test OK")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--inventory")
    ap.add_argument("--unit")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()
    if args.self_test:
        return cmd_self_test()
    if not args.inventory:
        ap.error("--inventory or --self-test required")
    if args.unit:
        return cmd_unit(args.inventory, args.unit)
    return cmd_table(args.inventory)


if __name__ == "__main__":
    sys.exit(main())
