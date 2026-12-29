import argparse
import json
import subprocess
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from candidates import HERE, rank
from sample import claims_of, place
from score import LABELS, quote_is_at, wilson_lower

TYPES = ("binding", "disagreement", "unknown", "condition")
PER_TYPE = 20
REPOSITORIES_OF_ROUNDS_1_TO_4 = 62


def conditions_of(program_map: dict):
    for ins in program_map["instructions"]:
        for account in ins["accounts"]:
            for guard in account["guards"]:
                enforcement = guard["enforcement"]
                if enforcement["state"] != "sometimes":
                    continue
                places = [place(span) for span in (guard["span"], *guard.get("also_at", []))]
                yield (
                    "condition",
                    (guard["detail"], enforcement["condition"]),
                    f"In instruction `{ins['name']}` ({place(ins['span'])}), the check `{guard['detail']}` at "
                    f"{' and '.join(places)} is made only sometimes: {enforcement['condition']}.",
                    [*places, place(enforcement["span"])],
                )


def printed(binary: Path, root: Path) -> list[dict]:
    run = subprocess.run([str(binary), "map", "--json", str(root)], capture_output=True, timeout=300, check=True)
    program_map = json.loads(run.stdout)
    return [
        {"type": kind, "claim": text, "key": key, "places": list(dict.fromkeys(places))}
        for kind, key, text, places in (*claims_of(program_map), *conditions_of(program_map))
    ]


def file_of(number: int, what: str) -> Path:
    return HERE / f"new_claims_{number}_{what}.json"


def read_before(number: int) -> set[str]:
    drawn = (json.loads(file_of(earlier, "sample").read_text(encoding="utf-8")) for earlier in range(1, number))
    return {claim["claim"] for sample in drawn for claim in sample["claims"]}


def draw(args: argparse.Namespace) -> None:
    frame = json.loads((HERE / "frame.json").read_text(encoding="utf-8"))["accepted"][:REPOSITORIES_OF_ROUNDS_1_TO_4]

    seen_by_readers = read_before(args.number)
    seed = "new" if args.number == 1 else f"new-{args.number}"

    def new_in(entry: dict) -> list[dict]:
        root = args.clones / entry["repo"].replace("/", "__") / entry["root"]
        before = {(row["type"], row["claim"]) for row in printed(args.old.resolve(), root)}
        source = {name: entry[name] for name in ("repo", "commit", "root")}
        now = [row for row in printed(args.new.resolve(), root) if row["claim"] not in seen_by_readers]
        return [row | source for row in now if (row["type"], row["claim"]) not in before]

    with ThreadPoolExecutor(4) as pool:
        per_repo = dict(zip((entry["repo"] for entry in frame), pool.map(new_in, frame), strict=True))
    found, picked = Counter(), []
    for kind in TYPES:
        queues = {}
        for repo, rows in per_repo.items():
            seen, queue = set(), []
            for row in rows:
                if row["type"] == kind and row["key"] not in seen:
                    seen.add(row["key"])
                    queue.append(row)
            found[kind] += len(queue)
            queues[repo] = sorted(queue, key=lambda row: rank(f"{seed}|{row['repo']}|{row['claim']}"))
        order = sorted(queues, key=lambda repo: rank(f"{seed}|{kind}|{repo}"))
        turns = max(map(len, queues.values()))
        in_turn = [queues[repo][turn] for turn in range(turns) for repo in order if turn < len(queues[repo])]
        picked += in_turn[:PER_TYPE]
    picked.sort(key=lambda row: rank(f"order|{row['claim']}"))
    claims = [{"id": f"n-{i:03}"} | {k: v for k, v in row.items() if k != "key"} for i, row in enumerate(picked, 1)]
    revision = subprocess.run(["git", "rev-parse", "HEAD"], capture_output=True, text=True, check=True).stdout.strip()
    out = {"suspect_commit": revision, "new_distinct": dict(found), "claims": claims}
    file_of(args.number, "sample").write_text(json.dumps(out, indent=1, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
    print(dict(found), Counter(row["type"] for row in claims), len({row["repo"] for row in claims}), "repositories")


def score(args: argparse.Namespace) -> None:
    claims = json.loads(file_of(args.number, "sample").read_text(encoding="utf-8"))["claims"]
    adjudicated = file_of(args.number, "adjudication")
    decided = json.loads(adjudicated.read_text(encoding="utf-8")) if adjudicated.exists() else {}
    readers = [
        {row["id"]: row for row in json.loads((args.labels / name / "labels.json").read_text(encoding="utf-8"))}
        for name in ("reader_a", "reader_b")
    ]
    for reader in readers:
        assert set(reader) == {claim["id"] for claim in claims}
        assert {row["label"] for row in reader.values()} <= LABELS
    rows, not_quoted = [], []
    for claim in claims:
        a, b = (reader[claim["id"]] for reader in readers)
        clone = args.clones / claim["repo"].replace("/", "__")
        not_quoted += [claim["id"] for label in (a, b) if not quote_is_at(clone, claim["root"], label)]
        final = a["label"] if a["label"] == b["label"] else decided[claim["id"]]["label"]
        rows.append({"id": claim["id"], "type": claim["type"], "repo": claim["repo"], "final": final, "reader_a": a, "reader_b": b})
    good = sum(row["final"] == "correct" for row in rows)
    by_type = {kind: dict(sorted(Counter(r["final"] for r in rows if r["type"] == kind).items())) for kind in TYPES}
    result = {
        "readers": "ai",
        "note": "Two separate readers of the same model, so agreement does not show that they are right. Not a gate.",
        "claims": len(rows),
        "raw_agreement_before_adjudication": [sum(r["reader_a"]["label"] == r["reader_b"]["label"] for r in rows), len(rows)],
        "correct": good,
        "strict_share": round(good / len(rows), 4),
        "wilson_95_lower": round(wilson_lower(good, len(rows)), 4),
        "by_type": by_type,
        "quotes_not_found_at_their_line": not_quoted,
        "labels": rows,
    }
    file_of(args.number, "result").write_text(json.dumps(result, indent=1, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
    print({name: value for name, value in result.items() if name != "labels"})


def main() -> None:
    parser = argparse.ArgumentParser(description="Measure what a later engine prints and the engine of G2 round 4 did not.")
    parser.add_argument("--clones", required=True, type=Path)
    parser.add_argument("--number", required=True, type=int, help="1 for the first sample, 2 for the next one")
    steps = parser.add_subparsers(required=True)
    drawing = steps.add_parser("draw", help="draw the sample from two binaries")
    drawing.add_argument("--old", required=True, type=Path)
    drawing.add_argument("--new", required=True, type=Path)
    drawing.set_defaults(run=draw)
    scoring = steps.add_parser("score", help="score the labels of two readers")
    scoring.add_argument("--labels", required=True, type=Path)
    scoring.set_defaults(run=score)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
