#!/usr/bin/env python3
import argparse
import collections
import hashlib
import json
import random
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import r7_map_packet as mp

FRESH_SEED = 20261226
FRESH_N = 40
R7_COMMIT = "b2627de3f11af9f1c9db071b07f9b787a35521b1"


def load_jsonl(path):
    return [json.loads(l) for l in Path(path).read_text().splitlines() if l.strip()]


def write_jsonl(path, rows):
    with Path(path).open("w") as f:
        for row in rows:
            f.write(json.dumps(row, sort_keys=True, ensure_ascii=False) + "\n")


def identity(c):
    if c["claim_type"] == "disagreement":
        d = c.get("disagreement_json") or {}
        return ("disagreement", c["program"], d.get("state_type"), d.get("relation"))
    return (c["program"], c.get("instruction"), c.get("account"), c.get("source_span"), c["claim_type"])


def locus(c):
    if c["claim_type"] == "disagreement":
        d = c.get("disagreement_json") or {}
        return ("disagreement", c["program"], d.get("state_type"), d.get("relation"))
    return (c["program"], c.get("instruction"), c.get("account"), c.get("source_span"))


def build_population(corpora, binary, roles_path):
    roles = json.loads(Path(roles_path).read_text())
    repos = []
    for r in roles["repos"]:
        if r["role"] == "MAP-PUBLIC":
            name = r["repo"].split("/")[-1]
            head = subprocess.check_output(["git", "-C", str(corpora / name), "rev-parse", "HEAD"], text=True).strip()
            if head != r["commit"]:
                raise SystemExit(f"{name}: HEAD {head} != pinned {r['commit']}")
            repos.append({"repo": r["repo"], "dir": name, "commit": head})
    pop = []
    programs = []
    for r in repos:
        cells, meta = mp.extract_cells(corpora, r["dir"], binary)
        for c in cells:
            c["repo"] = r["repo"]
            c["repo_commit"] = r["commit"]
            c["cell_id"] = mp.cell_id(c)
        seen = collections.Counter()
        for c in cells:
            k = c["cell_id"]
            c["occurrence"] = seen[k]
            seen[k] += 1
            if c["occurrence"]:
                c["cell_id"] = hashlib.sha256(f"{k}#{c['occurrence']}".encode()).hexdigest()[:16]
        pop.extend(cells)
        programs.append(dict(r, **meta, cells=len(cells), by_claim_type=dict(collections.Counter(c["claim_type"] for c in cells))))
    ids = collections.Counter(c["cell_id"] for c in pop)
    dup = [k for k, v in ids.items() if v > 1]
    if dup:
        raise SystemExit(f"duplicate cell ids: {dup[:5]}")
    order = {ct: i for i, ct in enumerate(mp.CLAIM_TYPES)}
    pop.sort(key=lambda c: (order[c["claim_type"]], c["framework"], c["program"], c["cell_id"]))
    return pop, programs


def fresh_sample(pop, baseline, rng):
    base_ids = {c["cell_id"] for c in baseline}
    base_ident = {identity(c) for c in baseline}
    base_locus = {locus(c) for c in baseline}
    eligible = []
    excluded = 0
    for c in pop:
        if c["cell_id"] in base_ids or identity(c) in base_ident or locus(c) in base_locus:
            excluded += 1
            continue
        eligible.append(c)
    by_type = collections.defaultdict(list)
    for c in eligible:
        by_type[c["claim_type"]].append(c)
    available_types = [ct for ct in mp.CLAIM_TYPES if by_type[ct]]
    base_quota = FRESH_N // len(available_types)
    extra = FRESH_N - base_quota * len(available_types)
    chosen = []
    plan = {}
    for i, ct in enumerate(mp.CLAIM_TYPES):
        items = sorted(by_type[ct], key=lambda c: c["cell_id"])
        if ct not in available_types:
            plan[ct] = {
                "eligible": 0,
                "sampled": 0,
                "sampled_native": 0,
                "sampled_anchor": 0,
                "note": "no eligible cell remains after excluding the 62 baseline cells",
            }
            continue
        target = min(len(items), base_quota + (1 if i < extra else 0))
        native = [c for c in items if c["framework"] == "native"]
        anchor = [c for c in items if c["framework"] == "anchor"]
        take_native = min(len(native), 4, target)
        take_anchor = min(len(anchor), target - take_native)
        if take_native + take_anchor < target:
            take_native = min(len(native), target - take_anchor)
        picked = rng.sample(native, take_native) + rng.sample(anchor, take_anchor)
        plan[ct] = {
            "eligible": len(items),
            "eligible_native": len(native),
            "eligible_anchor": len(anchor),
            "sampled": len(picked),
            "sampled_native": sum(1 for c in picked if c["framework"] == "native"),
            "sampled_anchor": sum(1 for c in picked if c["framework"] == "anchor"),
        }
        chosen.extend(picked)
    if len(chosen) < FRESH_N:
        picked_ids = {c["cell_id"] for c in chosen}
        rest = [c for c in eligible if c["cell_id"] not in picked_ids]
        rest.sort(key=lambda c: c["cell_id"])
        need = FRESH_N - len(chosen)
        chosen.extend(rng.sample(rest, need))
    order = {ct: i for i, ct in enumerate(mp.CLAIM_TYPES)}
    chosen.sort(key=lambda c: (order[c["claim_type"]], c["framework"], c["program"], c["cell_id"]))
    return chosen, plan, excluded, len(eligible)


def main():
    ap = argparse.ArgumentParser(description="R7 post-fix population and fresh disjoint sample")
    ap.add_argument("--corpora", default="/workspace/suspect-r7/corpora")
    ap.add_argument("--binary", default="/workspace/suspect-r7/r7-suspect")
    ap.add_argument("--roles", default="eval/repo_roles.json")
    ap.add_argument("--out", default="eval/r7")
    ap.add_argument("--seed", type=int, default=FRESH_SEED)
    a = ap.parse_args()
    out = Path(a.out)
    pop, programs = build_population(Path(a.corpora), a.binary, a.roles)
    write_jsonl(out / "map_population_r7.jsonl", pop)
    baseline = load_jsonl(out / "map_packet.jsonl")
    rng = random.Random(a.seed)
    chosen, plan, excluded, eligible_n = fresh_sample(pop, baseline, rng)
    packet = out / "map_packet_fresh.jsonl"
    rows = []
    for i, c in enumerate(chosen):
        row = {"schema": "suspect.eval.r7-map-packet/v1", "packet_index": i, "seed": a.seed, "commit": R7_COMMIT, "binary": a.binary}
        row.update(c)
        rows.append(row)
    write_jsonl(packet, rows)
    digest = hashlib.sha256(packet.read_bytes()).hexdigest()
    (out / "map_packet_fresh.sha256").write_text(f"{digest}  map_packet_fresh.jsonl\n")
    manifest = {
        "schema": "suspect.eval.r7-map-packet-fresh-manifest/v1",
        "seed": a.seed,
        "commit": R7_COMMIT,
        "binary": a.binary,
        "packet_sha256": digest,
        "sampled_cells": len(chosen),
        "population_cells": len(pop),
        "eligible_after_baseline_exclusion": eligible_n,
        "excluded_as_baseline_overlap": excluded,
        "strata": plan,
        "programs": programs,
        "disjoint_rule": "a post-fix cell is excluded when its cell_id is one of the 62 baseline packet cell ids, or its identity matches a baseline cell, or its locus matches a baseline cell. Identity is (program, instruction, account, source_span, claim_type), or for disagreements (program, state_type, relation). Locus drops claim_type, so a baseline cell that changed claim type is still excluded.",
    }
    (out / "map_packet_fresh_manifest.json").write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n")
    print(json.dumps({"sampled": len(chosen), "population": len(pop), "eligible": eligible_n, "excluded": excluded, "sha256": digest, "strata": plan}, indent=1))


if __name__ == "__main__":
    main()
