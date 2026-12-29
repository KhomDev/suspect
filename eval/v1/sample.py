import argparse
import json
import subprocess
from pathlib import Path

from candidates import HERE, rank

GATES = json.loads((HERE / "gates.json").read_text(encoding="utf-8"))["g2"]
ROUNDS = {1: (0, 12), 2: (12, 24), 3: (24, 36)}


def place(span: dict) -> str:
    return f"{span['file']}:{span['start']}" + (f"-{span['end']}" if span["end"] != span["start"] else "")


def how_often(enforcement: dict) -> str:
    state = enforcement["state"]
    if state == "always":
        return "always (on every path that succeeds)"
    if state == "sometimes":
        return f"only sometimes: {enforcement['condition']}"
    return f"unknown: {enforcement.get('reason', '')}"


def claims_of(program_map: dict):
    for ins in program_map["instructions"]:
        at = f"instruction `{ins['name']}` ({place(ins['span'])})"
        for account in ins["accounts"]:
            field = (account["name"], place(account["span"]))
            for bound in account["bound_to"]:
                checking = [place(span) for span in (bound["span"], *bound.get("also_at", []))]
                places = " and ".join(checking)
                yield (
                    "binding",
                    (*field, bound["account"], bound["via"], place(bound["span"])),
                    f"In {at}, account `{account['name']}` is tied to account `{bound['account']}` by "
                    f"{bound['via']}, at {places}. Enforced {how_often(bound['enforcement'])}.",
                    [place(account["span"]), *checking],
                )
            if account["unbound"]:
                weak = [c["detail"] for c in account["constraints"] if c["kind"] in ("constraint", "other")]
                weak += [guard["detail"] for guard in account["guards"]]
                tests = [test["detail"] for test in account.get("compared", [])]
                found = (
                    f"no check that rejects account `{account['name']}` ({place(account['span'])}) was found; it only "
                    + "takes part in "
                    + ", ".join(f"`{test}`" for test in tests)
                    + ", which picks a branch and rejects nothing by itself."
                    if tests and not weak
                    else f"the only checks found for account `{account['name']}` ({place(account['span'])}) are "
                    + ", ".join(f"`{detail}`" for detail in weak)
                    + ", and none of them says which account it must be."
                    if weak
                    else f"no check was found for account `{account['name']}` ({place(account['span'])})."
                )
                yield (
                    "unbound",
                    field,
                    f"In {at}, {found}",
                    [place(account["span"]), *account.get("examined", [])],
                )
        if signer := ins.get("no_signer"):
            yield (
                "no_signer",
                (ins["name"], place(ins["span"])),
                f"In {at}, tokens or lamports move ({signer['sink']} at {place(signer['span'])}) and no account "
                "is declared or checked as a signer.",
                [place(signer["span"]), *signer.get("examined", [])],
            )
        for gap in ins["unresolved"]:
            if gap["leaves_a_question"] or gap.get("accounts"):
                about = ", ".join(f"`{a}`" for a in gap.get("accounts", [])) or "the instruction"
                yield (
                    "unknown",
                    (gap["reason"], place(gap["span"])),
                    f"In {at}, the tool could not follow this place, which may hold a check on {about}: "
                    f"{gap['reason']} ({place(gap['span'])}).",
                    [place(gap["span"])],
                )
    for rule in program_map["disagreements"]:
        enforcing = "; ".join(
            f"`{s['instruction']}` (account `{s['account']}`"
            + (f" with `{s['partner']}`" if s.get("partner") else "")
            + f", {place(s['span'])})"
            for s in rule["enforced_in"]
        )
        for kind in ("missing_in", "sometimes_in"):
            for site in rule[kind]:
                how = (
                    "does not enforce it"
                    if kind == "missing_in"
                    else f"enforces it only sometimes: {site.get('condition', '')}"
                )
                yield (
                    "disagreement",
                    (rule["state_type"], rule["relation"], site["instruction"], site["account"]),
                    f"State type `{rule['state_type']}`, relation `{rule['relation']}`. Always enforced in {enforcing}. "
                    f"Instruction `{site['instruction']}` also takes this state type as writable (account `{site['account']}`, "
                    f"{place(site['span'])}) and {how}.",
                    [place(site["span"]), *(place(s["span"]) for s in rule["enforced_in"][:3])],
                )


def draw(maps: dict[str, dict], round_name: str) -> dict[str, list[dict]]:
    drawn = {}
    for kind in GATES["types"]:
        queues = {}
        for repo, program_map in maps.items():
            seen, rows = set(), []
            for claim_kind, key, text, places in claims_of(program_map):
                if claim_kind == kind and key not in seen:
                    seen.add(key)
                    rows.append({"repo": repo, "type": kind, "claim": text, "places": list(dict.fromkeys(places))})
            rows.sort(key=lambda row: rank(f"{round_name}|{repo}|{row['claim']}"))
            queues[repo] = rows
        order = sorted(maps, key=lambda repo: rank(f"{round_name}|{kind}|{repo}"))
        picked = []
        while len(picked) < GATES["per_type"] and any(queues.values()):
            for repo in order:
                if queues[repo] and len(picked) < GATES["per_type"]:
                    picked.append(queues[repo].pop(0))
        drawn[kind] = picked
    return drawn


def main() -> None:
    parser = argparse.ArgumentParser(description="Draw the G2 sample for one round.")
    parser.add_argument("--round", required=True, type=int, choices=ROUNDS)
    parser.add_argument("--clones", required=True, type=Path)
    parser.add_argument("--binary", required=True, type=Path)
    args = parser.parse_args()

    first, last = ROUNDS[args.round]
    frame = json.loads((HERE / "frame.json").read_text(encoding="utf-8"))["accepted"][first:last]
    maps, commits = {}, {}
    for entry in frame:
        root = args.clones / entry["repo"].replace("/", "__") / entry["root"]
        run = subprocess.run([str(args.binary.resolve()), "map", "--json", str(root)], capture_output=True, timeout=300)
        if run.returncode:
            raise SystemExit(f"{entry['repo']}: exit {run.returncode}: {run.stderr.decode(errors='replace')[:300]}")
        maps[entry["repo"]] = json.loads(run.stdout)
        commits[entry["repo"]] = {"commit": entry["commit"], "root": entry["root"]}
    drawn = draw(maps, f"G2-{args.round}")
    rows = sorted((row for kind in drawn.values() for row in kind), key=lambda row: rank(f"order|{row['claim']}"))
    for number, row in enumerate(rows, 1):
        row["id"] = f"r{args.round}-{number:03}"
        row.update(commits[row["repo"]])
    revision = subprocess.run(["git", "rev-parse", "HEAD"], capture_output=True, text=True, check=True).stdout.strip()
    out = {
        "suspect_commit": revision,
        "drawn_per_type": {kind: len(picked) for kind, picked in drawn.items()},
        "claims": rows,
    }
    target = HERE / f"g2_round{args.round}_sample.json"
    target.write_text(json.dumps(out, indent=1, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
    print(out["drawn_per_type"], "from", len({row["repo"] for row in rows}), "repositories")


if __name__ == "__main__":
    main()
