import argparse
import json
import subprocess
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from candidates import HERE
from sample import ROUNDS, claims_of


def printed_claims(binary: Path, root: Path) -> set[tuple[str, str]]:
    run = subprocess.run([str(binary), "map", "--json", str(root)], capture_output=True, timeout=300, check=True)
    return {(kind, text) for kind, _, text, _ in claims_of(json.loads(run.stdout))}


def main() -> None:
    parser = argparse.ArgumentParser(description="Which claims labelled in G2 does this binary still print, word for word?")
    parser.add_argument("--clones", required=True, type=Path)
    parser.add_argument("--binary", required=True, type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve()

    rounds = {}
    labelled = [number for number in ROUNDS if (HERE / f"g2_round{number}_result.json").exists()]
    for number in labelled:
        sample = json.loads((HERE / f"g2_round{number}_sample.json").read_text(encoding="utf-8"))["claims"]
        labels = json.loads((HERE / f"g2_round{number}_result.json").read_text(encoding="utf-8"))["labels"]
        roots = {c["repo"]: args.clones / c["repo"].replace("/", "__") / c["root"] for c in sample}
        with ThreadPoolExecutor(4) as pool:
            printed = dict(zip(roots, pool.map(lambda root: printed_claims(binary, root), roots.values()), strict=True))
        final = {row["id"]: row["final"] for row in labels} if isinstance(labels, list) else labels
        tally, changed = Counter(), []
        for claim in sample:
            label = final[claim["id"]]
            label = label["final"] if isinstance(label, dict) else label
            same = (claim["type"], claim["claim"]) in printed[claim["repo"]]
            tally[f"{label}, {'still printed' if same else 'no longer printed'}"] += 1
            if same != (label == "correct"):
                changed.append({"id": claim["id"], "repo": claim["repo"], "label": label, "claim": claim["claim"]})
        rounds[number] = {"tally": dict(sorted(tally.items())), "correct_but_gone_or_wrong_but_there": changed}
    revision = subprocess.run(["git", "rev-parse", "HEAD"], capture_output=True, text=True, check=True).stdout.strip()
    out = {"suspect_commit": revision, "rounds": rounds}
    (HERE / "g2_still_printed.json").write_text(
        json.dumps(out, indent=1, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n"
    )
    for number, row in rounds.items():
        print(number, row["tally"])


if __name__ == "__main__":
    main()
