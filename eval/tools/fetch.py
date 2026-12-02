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

Sealed slices (VALIDATION/FINAL) are committed as ids, pins, tree hashes, split
and cluster only (prompt 3.4 step 6). Their mechanism/confirmation labels live in
the private labels file until the slice opens; --check therefore requires those
fields only for opened (DEV, or labels_sealed=false) units.

Nothing is written to the inventory by --check. --fetch rewrites tree_sha1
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
    "repo",
    "vuln_commit",
]
LABEL_FIELDS = ["mechanism", "confirmation"]

# Amendment 4 A4.1/A4.2: the strata excluded from the primary n.
EXCLUDED_FROM_PRIMARY = {"gt-shared-helper"}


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
    # Amendment 4 A4.3: the cap is global, per language, on the primary unit set.
    primary_clusters: dict[str, int] = {}
    dev_clusters: dict[str, int] = {}
    for u in units:
        uid = u.get("unit_id", "<missing>")
        for field in REQUIRED:
            if field not in u:
                errors.append(f"{uid}: missing required field {field!r}")
        # R5 §3.1 / Amendment 4 A4.4: a unit whose labels live in the private
        # labels file (`labels_sealed`) needs no public label fields, in any
        # split; and a unit from an exposed repo is forced to DEV, recording what
        # the salt gave in `split_by_hash` (the recompute is checked against that).
        sealed = bool(u.get("labels_sealed")) and u.get("split") != "DEV"
        labels_private = bool(u.get("labels_sealed"))
        if not labels_private:
            for field in LABEL_FIELDS:
                if field not in u:
                    errors.append(f"{uid}: missing label field {field!r} (unit is not sealed)")
        if uid in seen_ids:
            errors.append(f"{uid}: duplicate unit_id")
        seen_ids.add(uid)

        # split recompute
        if "unit_id" in u:
            h = split_h(salt, uid)
            want = bucket(h)
            got = u.get("split")
            forced = (
                got == "DEV"
                and want != "DEV"
                and u.get("split_by_hash") == want
                and u.get("exposure") not in (None, "", "none")
            )
            if got is not None and got != want and not forced:
                errors.append(f"{uid}: recorded split {got} != recomputed {want} (h={h})")
            if u.get("split_by_hash") is not None and u.get("split_by_hash") != want:
                errors.append(
                    f"{uid}: split_by_hash {u.get('split_by_hash')} != recomputed {want} (h={h})"
                )
            if sealed and want == "DEV":
                errors.append(f"{uid}: labels_sealed but split is DEV")
            if not labels_private and want != "DEV" and got is not None and not forced:
                errors.append(
                    f"{uid}: unsealed unit is in {want}; only DEV units may carry public labels"
                )

        # hash well-formedness
        vc = u.get("vuln_commit")
        if vc is not None and not HEX40.match(str(vc)):
            errors.append(f"{uid}: vuln_commit is not 40-hex: {vc!r}")
        th = u.get("tree_sha1")
        if th is not None and not HEX40.match(str(th)):
            errors.append(f"{uid}: tree_sha1 is not 40-hex: {th!r}")
        th64 = u.get("tree_sha256")
        if th64 is not None and not HEX64.match(str(th64)):
            errors.append(f"{uid}: tree_sha256 is not 64-hex: {th64!r}")

        clusters[u.get("cluster", "?")] = clusters.get(u.get("cluster", "?"), 0) + 1
        # Amendment 4 A4.1/A4.2: the strata that are excluded from the primary n.
        if u.get("gt_status") not in EXCLUDED_FROM_PRIMARY and u.get("split"):
            primary_clusters[u.get("cluster", "?")] = primary_clusters.get(u.get("cluster", "?"), 0) + 1
        if u.get("split") == "DEV" and u.get("gt_status") != "gt-shared-helper":
            dev_clusters[u.get("cluster", "?")] = dev_clusters.get(u.get("cluster", "?"), 0) + 1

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
        cap = 30.0 if inv.get("language") == "solana" else 25.0
        # Amendment 4 A4.3: per-corpus shares are reported, never enforced; a
        # corpus that is one archive is a stratum, not a sample (R3-D6).
        for c, k in sorted(clusters.items(), key=lambda kv: -kv[1]):
            if 100.0 * k / n > cap:
                print(
                    f"share: cluster {c!r} is {k}/{n} = {100.0 * k / n:.1f}% of this corpus "
                    f"(> {cap:.0f}%): reported as a stratum, not enforced per corpus"
                )
        # The cap that governs is global (A4.3) and is enforced by
        # `global_cap()`; here the per-corpus primary share is only printed.
        np = sum(primary_clusters.values())
        if np:
            for c, k in sorted(primary_clusters.items(), key=lambda kv: -kv[1]):
                print(f"primary cluster {c!r}: {k}/{np} = {100.0 * k / np:.1f}% (this corpus only)")
        # The DEV split carries the same cap once it is large enough to carry it
        # (A4.3: enforced at n >= 20, reported below that), also globally.
        nd = sum(dev_clusters.values())
        if nd:
            worst = max(dev_clusters.items(), key=lambda kv: kv[1])
            print(f"DEV cluster {worst[0]!r}: {worst[1]}/{nd} = {100.0 * worst[1] / nd:.1f}% (this corpus only)")

    # A panel repo can never be a benchmark unit, and the reverse (prompt 4.0).
    panel_path = os.path.join(
        os.path.dirname(os.path.dirname(os.path.abspath(inv_path))), "panel", "pins.json"
    )
    if os.path.isfile(panel_path):
        panel = load(panel_path)
        panel_repos = {norm_repo(p.get("repo", "")) for p in panel.get("programs", [])}
        unit_repos = {norm_repo(u.get("repo", "")) for u in units}
        overlap = sorted(panel_repos & unit_repos - {""})
        for r in overlap:
            errors.append(f"panel/benchmark repo overlap: {r}")

    for e in errors:
        print(f"ERROR {e}", file=sys.stderr)
    print(f"fetch.py --check: {n} units, {len(errors)} error(s)")
    return 0 if not errors else 1


def norm_repo(url: str) -> str:
    return url.strip().rstrip("/").removesuffix(".git").lower()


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
            u["tree_sha1"] = th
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


def global_cap(paths: list[str]) -> int:
    """Amendment 4 A4.3: the cap that governs is global, per language, on the
    primary unit set. Per-corpus shares are reported by `check()`; this function
    is the one that can fail a run.

    It must see every sealed corpus, which is why it takes a list.
    """
    errors: list[str] = []
    per_lang: dict[str, dict[str, int]] = {}
    dev_per_lang: dict[str, dict[str, int]] = {}
    for inv_path in paths:
        inv = load(inv_path)
        lang = inv.get("language", "?")
        for u in inv.get("units", []):
            if not u.get("split"):
                continue
            if u.get("gt_status") in EXCLUDED_FROM_PRIMARY:
                continue
            per_lang.setdefault(lang, {})[u.get("cluster", "?")] = (
                per_lang.setdefault(lang, {}).get(u.get("cluster", "?"), 0) + 1
            )
            if u.get("split") == "DEV":
                dev_per_lang.setdefault(lang, {})[u.get("cluster", "?")] = (
                    dev_per_lang.setdefault(lang, {}).get(u.get("cluster", "?"), 0) + 1
                )
    for lang, clusters in sorted(per_lang.items()):
        n = sum(clusters.values())
        cap = 30.0 if lang == "solana" else 25.0
        for c, k in sorted(clusters.items(), key=lambda kv: -kv[1]):
            print(f"global[{lang}] cluster {c!r}: {k}/{n} = {100.0 * k / n:.1f}%")
        for c, k in clusters.items():
            if 100.0 * k / n > cap:
                errors.append(
                    f"global cap: cluster {c!r} is {k}/{n} = {100.0 * k / n:.1f}% of primary "
                    f"{lang} units (> {cap:.0f}%)"
                )
        dev = dev_per_lang.get(lang, {})
        nd = sum(dev.values())
        if nd:
            worst_c, worst_k = max(dev.items(), key=lambda kv: kv[1])
            print(
                f"global[{lang}] DEV: worst cluster {worst_c!r} {worst_k}/{nd} = "
                f"{100.0 * worst_k / nd:.1f}%"
            )
            if nd >= 20:
                for c, k in dev.items():
                    if 100.0 * k / nd > cap:
                        errors.append(
                            f"DEV cap: cluster {c!r} is {k}/{nd} of primary DEV (> {cap:.0f}%)"
                        )
    for e in errors:
        print(f"ERROR {e}", file=sys.stderr)
    print(f"fetch.py global cap: {len(paths)} corpora, {len(errors)} error(s)")
    return 0 if not errors else 1


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--inventory", action="append", default=[])
    ap.add_argument("--all", action="store_true", help="every eval/recall-*/inventory.json under --root")
    ap.add_argument("--root", default="eval")
    g = ap.add_mutually_exclusive_group(required=True)
    g.add_argument("--check", action="store_true")
    g.add_argument("--fetch", action="store_true")
    args = ap.parse_args()
    paths: list[str] = list(args.inventory)
    if args.all:
        import glob

        paths += sorted(glob.glob(os.path.join(args.root, "recall-*", "inventory.json")))
    if not paths:
        ap.error("give --inventory (repeatable) or --all")
    if args.fetch:
        rc = 0
        for p in paths:
            rc |= fetch(p)
        return rc
    rc = 0
    for p in paths:
        rc |= check(p)
    if args.check:
        rc |= global_cap(paths)
    return rc


if __name__ == "__main__":
    sys.exit(main())
