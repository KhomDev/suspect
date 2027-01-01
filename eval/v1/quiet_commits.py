import argparse
import json
import subprocess
from pathlib import Path

from candidates import HERE, rank

FIRST, LAST = 36, 50
MAX_CHANGED_LINES = 400


def git(clone: Path, *command: str) -> str:
    run = subprocess.run(["git", "-c", "core.longpaths=true", *command], cwd=clone, capture_output=True)
    return run.stdout.decode("utf-8", errors="replace") if run.returncode == 0 else ""


def changed_lines(numstat: str) -> int:
    return sum(int(n) for line in numstat.splitlines() for n in line.split("\t")[:2] if n.isdigit())


def main() -> None:
    parser = argparse.ArgumentParser(description="List commits for G5 in seeded order, one repository after the other.")
    parser.add_argument("--clones", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--want", required=True, type=int)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)

    queues = []
    for entry in json.loads((HERE / "frame.json").read_text(encoding="utf-8"))["accepted"][FIRST:LAST]:
        clone = args.clones / entry["repo"].replace("/", "__")
        if (clone / ".git" / "shallow").exists():
            git(clone, "fetch", "-q", "--unshallow", f"https://github.com/{entry['repo']}", entry["commit"])
        source = f"{entry['root']}/**/*.rs"
        listed = git(clone, "log", "--no-merges", "--min-parents=1", "--format=%H", entry["commit"], "--", f":(glob){source}")
        commits = sorted(listed.split(), key=lambda commit: rank(f"G5|{commit}"))
        print(entry["repo"], len(commits), flush=True)
        queues.append((entry, clone, source, commits))
    rows = []
    while len(rows) < args.want and any(commits for *_, commits in queues):
        for entry, clone, source, commits in queues:
            while commits and len(rows) < args.want:
                commit = commits.pop(0)
                pathspec = f":(glob){source}"
                size = changed_lines(git(clone, "show", "--numstat", "--format=", commit, "--", pathspec))
                if not 0 < size <= MAX_CHANGED_LINES:
                    continue
                number = len(rows) + 1
                rows.append({"number": number, "repo": entry["repo"], "root": entry["root"], "commit": commit, "changed_lines": size})
                patch = git(clone, "show", "--format=", "-U6", commit, "--", pathspec)
                (args.out / f"{number:03}.patch").write_text(patch, encoding="utf-8")
                break
    (HERE / "g5_candidates.json").write_text(json.dumps(rows, indent=1) + "\n", encoding="utf-8", newline="\n")
    print(len(rows), "commits,", sum(r["changed_lines"] for r in rows), "changed lines")


if __name__ == "__main__":
    main()
