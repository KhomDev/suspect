#!/usr/bin/env python3
"""Fetch and verify the pinned codebases of a recall corpus.

    fetch.py --inventory eval/recall-sol-v1/inventory.json --fetch
        Clone each unit's repo at its vuln_commit (and fix_commit) into the
        gitignored eval/<corpus>/.corpus/<unit_id>/ and record tree hashes.
        Requires network on the first run only.

    fetch.py --inventory ... --check
        OFFLINE. Validate structure, recompute the salted split for every unit,
        check hash well-formedness, detect duplicates and cluster-cap breaches,
        and -- for any unit already fetched -- verify the local clone's git tree
        hash against the recorded one. Exit 0 iff every check passes.

Nothing is written to the inventory by --check. --fetch rewrites tree_sha256
fields when it learns them, which must then be committed as a new seal.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys

HEX40 = re.compile(r"^[0-9a-f]{40}$")
HEX64 = re.compile(r"^[0-9a-f]{64}$")

REQUIRED = [
    "unit_id",
    "tier",
    "cluster",
    "licence",
    "language",
    "framework",
    "mechanism",
    "repo",
    "vuln_commit",
    "confirmation",
]


def split_h(salt: str, unit_id: str) -> int:
    return int(hashlib.sha256(f"{salt}|{unit_id}".encode()).hexdigest()[:8], 16) % 100


def bucket(h: int) -> str:
    if h <= 39:
        return "DEV"
    if h <= 59:
        return "V1"
    if h <= 74:
        return "V2"
    return "FINAL"


def load(path: str) -> dict:
    with open(path, "r", encoding="utf-8") as fh:
        return json.load(fh)


def git(repo: str, *args: str) -> str:
    return subprocess.check_output(
        ["git", "-C", repo, *args], text=True, stderr=subprocess.DEVNULL
    ).strip()


def tree_hash(repo: str, commit: str) -> str:
    return git(repo, "rev-parse", f"{commit}^{{tree}}")


def check(inv_path: str) -> int:
    inv = load(inv_path)
    salt = inv["salt"]
    errors: list[str] = []
    units = inv.get("units", [])
    corpus_dir = os.path.join(os.path.dirname(os.path.abspath(inv_path)), ".corpus")

    seen_ids: set[str] = set()
    clusters: dict[str, int] = {}
    for u in units:
        uid = u.get("unit_id", "<missing>")
        for field in REQUIRED:
            if field not in u:
                errors.append(f"{uid}: missing required field {field!r}")
        if uid in seen_ids:
            errors.append(f"{uid}: duplicate unit_id")
        seen_ids.add(uid)

        # split recompute
        if "unit_id" in u:
            h = split_h(salt, uid)
            want = bucket(h)
            got = u.get("split")
            if got is not None and got != want:
                errors.append(f"{uid}: recorded split {got} != recomputed {want} (h={h})")

        # hash well-formedness
        vc = u.get("vuln_commit")
        if vc is not None and not HEX40.match(str(vc)):
            errors.append(f"{uid}: vuln_commit is not 40-hex: {vc!r}")
        th = u.get("tree_sha256")
        if th is not None and not HEX64.match(str(th)):
            errors.append(f"{uid}: tree_sha256 is not 64-hex: {th!r}")

        clusters[u.get("cluster", "?")] = clusters.get(u.get("cluster", "?"), 0) + 1

        # offline tree-hash verification for already-fetched units
        local = os.path.join(corpus_dir, uid)
        if os.path.isdir(os.path.join(local, ".git")):
            try:
                actual = tree_hash(local, str(vc))
            except subprocess.CalledProcessError:
                errors.append(f"{uid}: local clone cannot resolve {vc}")
                continue
            if th is not None and actual != th:
                errors.append(f"{uid}: tree hash mismatch local={actual} recorded={th}")

    n = len(units)
    if n:
        for c, k in sorted(clusters.items(), key=lambda kv: -kv[1]):
            share = 100.0 * k / n
            print(f"cluster {c!r}: {k}/{n} = {share:.1f}%")
        # cap: Solana 30%, Solidity 25%
        cap = 30.0 if inv.get("language") == "solana" else 25.0
        for c, k in clusters.items():
            if 100.0 * k / n > cap:
                errors.append(f"cluster {c!r} exceeds {cap:.0f}% cap ({k}/{n})")

    for e in errors:
        print(f"ERROR {e}", file=sys.stderr)
    print(f"fetch.py --check: {n} units, {len(errors)} error(s)")
    return 0 if not errors else 1


def fetch(inv_path: str) -> int:
    inv = load(inv_path)
    corpus_dir = os.path.join(os.path.dirname(os.path.abspath(inv_path)), ".corpus")
    os.makedirs(corpus_dir, exist_ok=True)
    failed = 0
    for u in inv.get("units", []):
        uid = u["unit_id"]
        dest = os.path.join(corpus_dir, uid)
        try:
            if not os.path.isdir(os.path.join(dest, ".git")):
                subprocess.check_call(
                    ["git", "clone", "--quiet", "--no-checkout", u["repo"], dest]
                )
            for ref in (u["vuln_commit"], u.get("fix_commit")):
                if ref:
                    subprocess.check_call(
                        ["git", "-C", dest, "fetch", "--quiet", "--depth", "1",
                         "origin", ref], stderr=subprocess.DEVNULL
                    )
            subprocess.check_call(
                ["git", "-C", dest, "checkout", "--quiet", u["vuln_commit"]]
            )
            th = tree_hash(dest, u["vuln_commit"])
            u["tree_sha256"] = th
            print(f"{uid}: {u['vuln_commit']} tree {th}")
        except subprocess.CalledProcessError as exc:
            failed += 1
            print(f"{uid}: FETCH FAILED ({exc})", file=sys.stderr)
    if failed == 0:
        with open(inv_path, "w", encoding="utf-8") as fh:
            json.dump(inv, fh, indent=2)
            fh.write("\n")
    print(f"fetch.py --fetch: {len(inv.get('units', [])) - failed} ok, {failed} failed")
    return 0 if failed == 0 else 1


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--inventory", required=True)
    g = ap.add_mutually_exclusive_group(required=True)
    g.add_argument("--check", action="store_true")
    g.add_argument("--fetch", action="store_true")
    args = ap.parse_args()
    return check(args.inventory) if args.check else fetch(args.inventory)


if __name__ == "__main__":
    sys.exit(main())
