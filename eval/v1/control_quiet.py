import argparse
import json
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from candidates import HERE


def main() -> None:
    parser = argparse.ArgumentParser(description="Control for G5: does the diff speak on commits that do change checks?")
    parser.add_argument("--clones", required=True, type=Path)
    parser.add_argument("--binary", required=True, type=Path)
    args = parser.parse_args()
    commits = {row["number"]: row for row in json.loads((HERE / "g5_candidates.json").read_text(encoding="utf-8"))}
    labels = json.loads((HERE / "g5_labels.json").read_text(encoding="utf-8"))

    def changes(label: dict) -> dict:
        commit = commits[label["number"]]
        folder = args.clones / commit["repo"].replace("/", "__") / commit["root"]
        command = [str(args.binary.resolve()), "diff", "--json", f"--git={commit['commit']}~1..{commit['commit']}", str(folder)]
        found = json.loads(subprocess.run(command, capture_output=True, check=True, timeout=300).stdout)
        return {
            "number": label["number"],
            "repo": commit["repo"],
            "commit": commit["commit"],
            "instructions": found["new"]["instructions"],
            "changes": len(found["changes"]),
            "reader": label["reason"],
        }

    with ThreadPoolExecutor(4) as pool:
        rows = list(pool.map(changes, (label for label in labels if label["label"] == "changes_checks")))
    result = {"note": "Not a gate.", "commits": len(rows), "with_changes": sum(row["changes"] > 0 for row in rows), "rows": rows}
    (HERE / "g5_control.json").write_text(json.dumps(result, indent=1) + "\n", encoding="utf-8", newline="\n")
    print(result["with_changes"], "of", len(rows), "have changes; fewest instructions read:", min(r["instructions"] for r in rows))


if __name__ == "__main__":
    main()
