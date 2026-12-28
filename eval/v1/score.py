import argparse
import json
from collections import Counter
from math import sqrt
from pathlib import Path

from candidates import HERE

LABELS = {"correct", "wrong", "ambiguous"}
Z95 = 1.959963984540054


def wilson_lower(good: int, total: int) -> float:
    share = good / total
    spread = Z95 * sqrt(share * (1 - share) / total + Z95 ** 2 / (4 * total ** 2))
    return (share + Z95 ** 2 / (2 * total) - spread) / (1 + Z95 ** 2 / total)


def quote_is_at(clone: Path, root: str, label: dict) -> bool:
    file, _, line = label["deciding_line"].rpartition(":")
    first = int(line.split("-")[0])
    for base in (clone / root, clone):
        path = base / file
        if path.is_file():
            lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
            return " ".join(label["quote"].split()) in " ".join(" ".join(lines[first - 1:first + 8]).split())
    return False


def main() -> None:
    parser = argparse.ArgumentParser(description="Score one round of G2 from two readers and the written adjudications.")
    parser.add_argument("--round", required=True, type=int)
    parser.add_argument("--labels", required=True, type=Path)
    parser.add_argument("--clones", required=True, type=Path)
    args = parser.parse_args()
    name = f"g2_round{args.round}"
    sample = json.loads((HERE / f"{name}_sample.json").read_text(encoding="utf-8"))["claims"]
    gate = json.loads((HERE / "gates.json").read_text(encoding="utf-8"))["g2"]
    decided_path = HERE / f"{name}_adjudication.json"
    decided = json.loads(decided_path.read_text(encoding="utf-8")) if decided_path.exists() else {}

    readers = {}
    for reader in ("reader_a", "reader_b"):
        rows = json.loads((args.labels / reader / "labels.json").read_text(encoding="utf-8"))
        readers[reader] = {row["id"]: row for row in rows}
        assert set(readers[reader]) == {claim["id"] for claim in sample} and len(rows) == len(sample), reader
        assert {row["label"] for row in rows} <= LABELS, reader
    rows, not_quoted = [], []
    for claim in sample:
        a, b = (readers[r][claim["id"]] for r in ("reader_a", "reader_b"))
        clone = args.clones / claim["repo"].replace("/", "__")
        not_quoted += [claim["id"] for label in (a, b) if not quote_is_at(clone, claim["root"], label)]
        if a["label"] == b["label"]:
            final = a["label"]
        else:
            final = decided[claim["id"]]["label"]
        rows.append({"id": claim["id"], "type": claim["type"], "repo": claim["repo"], "final": final, "reader_a": a, "reader_b": b})

    total = len(rows)
    good = sum(row["final"] == "correct" for row in rows)
    agreed = sum(row["reader_a"]["label"] == row["reader_b"]["label"] for row in rows)
    by_type = {kind: Counter(row["final"] for row in rows if row["type"] == kind) for kind in gate["types"]}
    shares = {kind: counts["correct"] / counts.total() for kind, counts in by_type.items() if counts}
    checks = {
        "strict_share": good / total >= gate["min_strict_share"],
        "wilson_95_lower": wilson_lower(good, total) >= gate["min_wilson_95_lower"],
        "share_per_type": min(shares.values()) >= gate["min_share_per_type"],
        "repositories": len({row["repo"] for row in rows}) >= gate["min_repositories"],
    }
    result = {
        "readers": "ai",
        "note": "Two separate readers of the same model, so agreement does not show that they are right.",
        "claims": total,
        "raw_agreement_before_adjudication": [agreed, total],
        "correct": good,
        "strict_share": round(good / total, 4),
        "wilson_95_lower": round(wilson_lower(good, total), 4),
        "by_type": {kind: dict(sorted(counts.items())) for kind, counts in by_type.items()},
        "checks": checks,
        "passed": all(checks.values()),
        "quotes_not_found_at_their_line": not_quoted,
        "labels": rows,
    }
    (HERE / f"{name}_result.json").write_text(json.dumps(result, indent=1) + "\n", encoding="utf-8", newline="\n")
    print(json.dumps({key: value for key, value in result.items() if key != "labels"}, indent=1))


if __name__ == "__main__":
    main()
