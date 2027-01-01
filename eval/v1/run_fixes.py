import argparse
import io
import json
import re
import subprocess
import tarfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from candidates import HERE

MEANS_MORE_IS_CHECKED = ("added", "strengthened")


def git(folder: Path, *args: str) -> bytes:
    return subprocess.run(["git", "-C", str(folder), *args], capture_output=True, check=True, timeout=600).stdout


def fetch(pair: dict, clones: Path) -> Path:
    folder = clones / f"{pair['number']:03}"
    if not (folder / ".git").is_dir():
        folder.mkdir(parents=True, exist_ok=True)
        git(folder, "init", "-q")
        git(folder, "remote", "add", "origin", f"https://github.com/{pair['repo']}.git")
        git(folder, "fetch", "-q", "--depth", "2", "origin", pair["commit"])
    return folder


def extract(folder: Path, revision: str, path: str, target: Path) -> Path:
    if not target.is_dir():
        with tarfile.open(fileobj=io.BytesIO(git(folder, "archive", "--format=tar", revision, "--", path))) as archive:
            archive.extractall(target, filter="data")
    return target / path


def shows(change: dict, pair: dict) -> bool:
    names_account = change.get("account") == pair["account"] or re.search(
        rf"\b{re.escape(pair['account'])}\b", change.get("now") or ""
    )
    return bool(change["kind"] in MEANS_MORE_IS_CHECKED and pair["instruction"] in change["instructions"] and names_account)


def measure(pair: dict, clones: Path, binary: Path) -> dict:
    folder = fetch(pair, clones)
    new = extract(folder, pair["commit"], pair["program_path"], clones / f"{pair['number']:03}-new")
    old = extract(folder, f"{pair['commit']}~1", pair["old_program_path"], clones / f"{pair['number']:03}-old")
    run = subprocess.run([str(binary.resolve()), "diff", "--json", str(old), str(new)], capture_output=True, timeout=300)
    row = {key: pair[key] for key in ("number", "repo", "commit", "instruction", "account", "check")} | {"exit": run.returncode}
    if run.returncode != 0:
        return row | {"found": False, "error": run.stderr.decode(errors="replace").strip()[:300]}
    changes = json.loads(run.stdout)["changes"]
    here = [change for change in changes if pair["instruction"] in change["instructions"]]
    shown = [change for change in here if shows(change, pair)]
    return row | {"found": bool(shown), "shown_by": shown, "other_changes_at_the_instruction": [c for c in here if c not in shown]}


def main() -> None:
    parser = argparse.ArgumentParser(description="Run the diff on the fix commits of G4 and count the fixes it shows.")
    parser.add_argument("--clones", required=True, type=Path)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--run", required=True, help="Name of this run, for example 1.")
    args = parser.parse_args()
    gate = json.loads((HERE / "gates.json").read_text(encoding="utf-8"))["g4"]
    pairs = json.loads((HERE / "g4_pairs.json").read_text(encoding="utf-8"))["accepted"]
    clones = args.clones.resolve()
    with ThreadPoolExecutor(max_workers=4) as pool:
        rows = list(pool.map(lambda pair: measure(pair, clones, args.binary), pairs))
    for row in rows:
        print(row["number"], row["repo"], row["instruction"], row["account"], "FOUND" if row["found"] else row.get("error") or "missed")
    found = sum(row["found"] for row in rows)
    revision = subprocess.run(["git", "rev-parse", "HEAD"], capture_output=True, text=True, check=True).stdout.strip()
    result = {
        "suspect_commit": revision,
        "readers": "ai",
        "pairs": len(rows),
        "found": found,
        "passed": len(rows) >= gate["min_pairs"] and found / len(rows) >= gate["min_found_share"],
        "rows": rows,
    }
    (HERE / f"g4_run{args.run}_result.json").write_text(json.dumps(result, indent=1) + "\n", encoding="utf-8", newline="\n")
    print(found, "of", len(rows), "found; passed:", result["passed"])


if __name__ == "__main__":
    main()
