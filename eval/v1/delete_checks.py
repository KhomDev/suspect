import argparse
import json
import random
import re
import shutil
import subprocess
import tempfile
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Iterator

from candidates import HERE
from robust import programs

SEED = 7
SITES_PER_PROGRAM = 4
SITES_PER_MACRO = 120
KEY_CHECKS = ["require_keys_eq!"]
AMOUNT_CHECKS = ["require_gt!", "require_gte!"]
NOT_SOURCE = (".git", "target", "node_modules")


def end_of_call(text: str, opening: int) -> int:
    depth = 0
    for at in range(opening, len(text)):
        depth += (text[at] == "(") - (text[at] == ")")
        if depth == 0:
            return at + 1
    return len(text)


def statements(folder: Path, macro: str) -> Iterator[tuple[Path, int, int]]:
    for file in sorted(folder.rglob("*.rs")):
        inside = file.relative_to(folder)
        if "test" in inside.as_posix().lower() or any(part in NOT_SOURCE for part in inside.parts):
            continue
        text = file.read_text(encoding="utf-8", errors="strict")
        for found in re.finditer(rf"(?m)^[ \t]*{re.escape(macro)}\(", text):
            end = end_of_call(text, found.end() - 1)
            if text[end : end + 1] == ";":
                yield file, found.start(), end + 1


def main() -> None:
    parser = argparse.ArgumentParser(description="Not a gate. Delete one check at a time from real programs and see whether the diff lists it.")
    parser.add_argument("--corpus", required=True, type=Path)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--allow-missing", action="store_true", help="Proceed when documented upstream repos could not be fetched.")
    args = parser.parse_args()
    binary = str(args.binary.resolve())
    all_folders = [(name, folder) for name, folder in programs(args.corpus) if "whole repository" not in name]
    missing = [name for name, folder in all_folders if not folder.exists()]
    if missing and not args.allow_missing:
        raise SystemExit(f"missing {len(missing)} program folders (pass --allow-missing if documented): {missing[:5]}")
    folders = [(name, folder) for name, folder in all_folders if folder.exists()]
    if not folders:
        raise SystemExit("0 program folders found")

    def without(site: tuple[str, Path, str, Path, int, int]) -> dict:
        name, folder, macro, file, start, end = site
        text = file.read_text(encoding="utf-8")
        with tempfile.TemporaryDirectory() as made:
            new = Path(made) / "new"
            shutil.copytree(folder, new, ignore=shutil.ignore_patterns(*NOT_SOURCE))
            kept_lines = re.sub(r"[^\n]", "", text[start:end])
            (new / file.relative_to(folder)).write_text(text[:start] + kept_lines + text[end:], encoding="utf-8")
            run = subprocess.run([binary, "diff", "--json", str(folder), str(new)], capture_output=True, check=True)
        return {
            "program": name,
            "file": file.relative_to(folder).as_posix(),
            "line": text[:start].count("\n") + 1,
            "macro": macro,
            "kinds": sorted({change["kind"] for change in json.loads(run.stdout)["changes"]}),
        }

    result: dict = {"note": "Not a gate."}
    for group, macros in (("key_checks", KEY_CHECKS), ("amount_checks", AMOUNT_CHECKS)):
        chosen = []
        for macro in macros:
            sites = [(name, folder, macro, *place) for name, folder in folders for place in statements(folder, macro)]
            random.Random(SEED).shuffle(sites)
            taken: Counter = Counter()
            few = [site for site in sites if (taken.update([site[0]]) or taken[site[0]]) <= SITES_PER_PROGRAM]
            chosen += few[:SITES_PER_MACRO]
        with ThreadPoolExecutor(4) as pool:
            rows = list(pool.map(without, chosen))
        result[group] = {
            "deleted": len(rows),
            "programs": len({row["program"] for row in rows}),
            "listed": sum(bool(row["kinds"]) for row in rows),
            "rows": rows,
        }
        print(group, {key: value for key, value in result[group].items() if key != "rows"}, flush=True)
    revision = subprocess.run(["git", "rev-parse", "HEAD"], capture_output=True, text=True, check=True).stdout.strip()
    result["suspect_commit"] = revision
    (HERE / "delete_checks_result.json").write_text(json.dumps(result, indent=1) + "\n", encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
