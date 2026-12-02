"""Offline canonical-name check (and one-time application) for eval/repo_roles.json.

    roles_check.py                 # check only; exit 1 on any defect
    roles_check.py --apply         # write the canonical names and merged roles back
    roles_check.py --canonical-cache FILE   # use a different cache

Nothing here touches the network: the cache `eval/repo_roles.canonical.json` is the committed
output of `gh api repos/<owner>/<name> --jq .full_name` (10 requests/min, 7 s apart, R3 brief 1.1).

Rules checked (R3 brief 1.1, R2-D3):
  1. every row resolves to a canonical name, or is recorded as 404/error;
  2. aliases of one repository take the STRICTEST role among them (TUNE beats everything);
  3. a repository exposed by a review or used as a panel program is TUNE, whatever the ledger says;
  4. no benchmark unit is sourced from a TUNE repository;
  5. every unit source in the corpus inventories appears in the ledger.
"""
from __future__ import annotations

import argparse
import json
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
STRICTNESS = {"OUT": 1, "UNIT-SOURCE": 2, "GATE": 3, "PLANT-TEST": 4, "TUNE": 5}
EXPOSED = {
    "github.com/raydium-io/raydium-clmm",      # R1 review ran suspect on it; panel program
    "github.com/raydium-io/raydium-cp-swap",
    "github.com/orca-so/whirlpools",
    "github.com/onre-finance/onre-sol",
    "github.com/m0-platform/solana-m-extensions",
    "github.com/kamino-finance/klend",
    "github.com/mrgnlabs/marginfi-v2",
    "github.com/0dotxyz/marginfi-v2",
    "github.com/marinade-finance/liquid-staking-program",
    "github.com/meteoraag/damm-v2",
    "github.com/squads-protocol/v4",
    "github.com/tensor-foundation/marketplace",
    "github.com/solana-labs/solana-program-library",
    "github.com/anza-xyz/pinocchio",
    "github.com/drift-labs/protocol-v2",
    "github.com/velocity-exchange/protocol-v2",
}
ALIAS_OVERRIDES = {"github.com/raydium-io/raydium-amm-v3": "TUNE"}


def load(p):
    return json.loads(p.read_text(encoding="utf-8"))


def unit_repos():
    out = {}
    for inv in sorted(ROOT.glob("eval/recall-sol-*/inventory.json")):
        d = load(inv)
        for u in d.get("units", []):
            out.setdefault(u["repo"].lower().replace("https://", "").rstrip("/"), []).append(u["unit_id"])
    return out


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--apply", action="store_true")
    ap.add_argument("--canonical-cache", default=str(ROOT / "eval/repo_roles.canonical.json"))
    a = ap.parse_args()

    roles = load(ROOT / "eval/repo_roles.json")
    cache = load(pathlib.Path(a.canonical_cache))["entries"]
    problems: list[str] = []

    # 1. canonical names
    unresolved, not_found = [], []
    for row in roles["repos"]:
        ent = cache.get(row["repo"])
        if ent is None:
            unresolved.append(row["repo"])
            continue
        if ent["status"] == "404":
            row["canonical"] = None
            row["canonical_status"] = "404"
            not_found.append(row["repo"])
        elif ent["status"] == "not-github":
            # gitlab remotes: no canonical-name resolution is possible or needed
            row["canonical"] = None
            row["canonical_status"] = "not-github"
        elif ent["status"] != "ok":
            row["canonical"] = None
            row["canonical_status"] = ent["status"]
            unresolved.append(row["repo"])
        else:
            row["canonical"] = ent["canonical"]
            row["canonical_status"] = "ok"
    if unresolved:
        problems.append(f"{len(unresolved)} rows never resolved (error/not fetched): {unresolved}")

    # 2/3. merge roles by canonical
    by_canon: dict[str, list[dict]] = {}
    for row in roles["repos"]:
        key = row.get("canonical") or row["repo"]
        by_canon.setdefault(key, []).append(row)
    changes = []
    for canon, rows in by_canon.items():
        merged = max((r["role"] for r in rows), key=lambda r: STRICTNESS.get(r, 0))
        for r in rows:
            if r["role"] != merged:
                changes.append({"repo": r["repo"], "canonical": canon, "from": r["role"], "to": merged})
            r["role"] = merged
        if canon in EXPOSED and merged != "TUNE":
            problems.append(f"exposed/panel repo {canon} has role {merged}, must be TUNE")
        for alias, forced in ALIAS_OVERRIDES.items():
            if canon == cache.get(alias, {}).get("canonical") or canon == alias:
                if merged != forced:
                    problems.append(f"alias {alias} resolves to {canon} with role {merged}, must be {forced}")
                for r in rows:
                    r["role"] = forced

    # 4. no unit from a TUNE repo
    tune = {c for c, rows in by_canon.items() if rows[0]["role"] == "TUNE"}
    alias_of_tune = {}
    for alias, ent in cache.items():
        if ent.get("canonical") in tune:
            alias_of_tune[alias] = ent["canonical"]
    for repo, units in unit_repos().items():
        key = cache.get(repo, {}).get("canonical") or repo
        if key in tune or repo in tune:
            problems.append(f"unit(s) {units} are sourced from TUNE repo {repo}")

    # 5. every unit repo is in the ledger (import missing ones as UNIT-SOURCE on --apply)
    imported = []
    ledger_repos = {r["repo"] for r in roles["repos"]}
    for repo, units in unit_repos().items():
        if repo in ledger_repos:
            continue
        if repo in EXPOSED:
            problems.append(f"unit source {repo} is exposed/panel and must be TUNE: units {units} must move to DEV")
            continue
        if a.apply:
            inv = None
            for invp in sorted(ROOT.glob("eval/recall-sol-*/inventory.json")):
                d = load(invp)
                for u in d.get("units", []):
                    if u["repo"].lower().replace("https://", "").rstrip("/") == repo:
                        inv = u
                        break
                if inv:
                    break
            row = {"repo": repo, "commit": inv["vuln_commit"], "role": "UNIT-SOURCE",
                   "language": "solana", "framework": inv.get("framework", "solana-anchor"),
                   "commits": None, "audit_history": True,
                   "reason": "online unit source, imported by roles_check.py in R3 (units: "
                             + ", ".join(units) + ")"}
            roles["repos"].append(row)
            by_canon.setdefault(cache.get(repo, {}).get("canonical") or repo, []).append(row)
            imported.append(repo)
        else:
            problems.append(f"unit source {repo} is not in the ledger")

    roles["canonicalised"] = {
        "date": "2026-12-02",
        "method": "gh api repos/<owner>/<name> --jq .full_name, <=10 req/min, 7 s apart; cache in eval/repo_roles.canonical.json",
        "strictness_order": list(STRICTNESS),
        "aliases": {k: v["canonical"] for k, v in cache.items()
                    if v.get("canonical") and v["canonical"] != k},
        "role_changes": changes,
        "exposed_set": sorted(EXPOSED),
        "unresolved": unresolved, "not_found": not_found,
    }

    if a.apply:
        (ROOT / "eval/repo_roles.json").write_text(
            json.dumps(roles, indent=2, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
        print(f"applied: {len(roles['repos'])} rows, {len(changes)} role changes")

    print(f"rows={len(roles['repos'])} canon_groups={len(by_canon)} aliases="
          f"{sum(1 for r in roles['repos'] if r.get('canonical') and r['canonical'] != r['repo'])}")
    for c in changes:
        print(f"  role change {c['repo']}: {c['from']} -> {c['to']}")
    if problems:
        print("PROBLEMS:")
        for p in problems:
            print("  -", p)
        return 1
    print("CHECK OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())

