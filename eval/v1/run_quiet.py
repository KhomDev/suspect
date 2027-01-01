import argparse
import json
import subprocess
from pathlib import Path

from candidates import HERE


def main() -> None:
    parser = argparse.ArgumentParser(description="Run the diff on the neutral commits of G5 and count the empty ones.")
    parser.add_argument("--clones", required=True, type=Path)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--run", required=True, help="Name of this run, for example 1.")
    args = parser.parse_args()
    gate = json.loads((HERE / "gates.json").read_text(encoding="utf-8"))["g5"]
    commits = {row["number"]: row for row in json.loads((HERE / "g5_candidates.json").read_text(encoding="utf-8"))}
    labels = json.loads((HERE / "g5_labels.json").read_text(encoding="utf-8"))
    chosen = [commits[row["number"]] for row in labels if row["label"] == "neutral"][: gate["commits"]]
    rows = []
    for commit in chosen:
        folder = args.clones / commit["repo"].replace("/", "__") / commit["root"]
        command = [str(args.binary.resolve()), "diff", "--json", f"--git={commit['commit']}~1..{commit['commit']}", str(folder)]
        run = subprocess.run(command, capture_output=True, timeout=300)
        row = {**commit, "exit": run.returncode}
        if run.returncode == 0:
            row["changes"] = json.loads(run.stdout)["changes"]
        else:
            row["error"] = run.stderr.decode(errors="replace").strip()[:300]
        row["passed"] = row.get("changes") == []
        rows.append(row)
        print(commit["number"], commit["repo"], commit["commit"][:8], "ok" if row["passed"] else row.get("error") or len(row["changes"]), flush=True)
    empty = sum(row["passed"] for row in rows)
    repositories = len({row["repo"] for row in rows})
    revision = subprocess.run(["git", "rev-parse", "HEAD"], capture_output=True, text=True, check=True).stdout.strip()
    result = {
        "suspect_commit": revision,
        "readers": "ai",
        "commits": len(rows),
        "repositories": repositories,
        "empty": empty,
        "passed": len(rows) >= gate["commits"] and repositories >= gate["min_repositories"] and empty / len(rows) >= gate["min_empty_share"],
        "rows": rows,
    }
    (HERE / f"g5_run{args.run}_result.json").write_text(json.dumps(result, indent=1) + "\n", encoding="utf-8", newline="\n")
    print(empty, "of", len(rows), "empty, from", repositories, "repositories; passed:", result["passed"])


if __name__ == "__main__":
    main()
