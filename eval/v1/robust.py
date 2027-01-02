import argparse
import json
import statistics
import subprocess
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from candidates import HERE

ROOT = HERE.parent.parent
RUNS_FOR_SPEED = 5
LINES_BEFORE_START_UP_TIME_IS_SMALL = 2_000


def programs(corpus: Path) -> list[tuple[str, Path]]:
    found = []
    for entry in json.loads((HERE / "frame.json").read_text(encoding="utf-8"))["accepted"]:
        found.append((entry["repo"], corpus / "v1" / "clones" / entry["repo"].replace("/", "__") / entry["root"]))
    for entry in json.loads((HERE / "sweep.json").read_text(encoding="utf-8"))["repositories"]:
        name = entry["url"].rsplit("/", 1)[-1]
        found.append((f"sweep/{name}", corpus / "sweep" / name))
    for entry in json.loads((ROOT / "eval/panel/pins.json").read_text(encoding="utf-8"))["programs"]:
        folder = corpus / "panel" / entry.get("clone_dir", entry["name"])
        found.append((f"panel/{entry['name']}", folder / entry["path"]))
        found.append((f"panel/{entry['name']} (whole repository)", folder))
    return found


def main() -> None:
    parser = argparse.ArgumentParser(description="G6: no crash, no hang, equal bytes on two runs, and speed.")
    parser.add_argument("--corpus", required=True, type=Path)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--allow-missing", action="store_true", help="Proceed when documented upstream repos could not be fetched.")
    args = parser.parse_args()
    gate = json.loads((HERE / "gates.json").read_text(encoding="utf-8"))["g6"]
    binary = str(args.binary.resolve())

    def run(folder: Path) -> tuple[int | None, bytes, bytes, float]:
        started = time.monotonic()
        try:
            done = subprocess.run([binary, "map", "--json", str(folder)], capture_output=True, timeout=gate["timeout_seconds"])
        except subprocess.TimeoutExpired:
            return None, b"", b"", time.monotonic() - started
        return done.returncode, done.stdout, done.stderr, time.monotonic() - started

    def check(item: tuple[str, Path]) -> dict:
        name, folder = item
        if not folder.exists():
            return {"program": name, "fetched": False}
        code, out, err, took = run(folder)
        again = run(folder)
        good = code in (0, 2) and b"panicked" not in err and (code, out, err) == again[:3]
        lines = json.loads(out)["loc"] if code == 0 else None
        return {"program": name, "fetched": True, "exit": code, "lines": lines, "seconds": round(took, 2), "passed": good}

    with ThreadPoolExecutor(3) as pool:
        rows = list(pool.map(check, programs(args.corpus)))
    fetched = [row for row in rows if row["fetched"]]
    missing = [row["program"] for row in rows if not row["fetched"]]
    if missing and not args.allow_missing:
        raise SystemExit(f"missing {len(missing)} of {len(rows)} programs (pass --allow-missing if documented): {missing[:5]}")
    if not fetched:
        raise SystemExit("0 programs fetched under corpus")
    nearest = min((row for row in fetched if row["lines"]), key=lambda row: abs(row["lines"] - 25_000))
    folders = dict(programs(args.corpus))

    def timed_alone(row: dict) -> dict:
        median = statistics.median(run(folders[row["program"]])[3] for _ in range(RUNS_FOR_SPEED))
        return {"program": row["program"], "lines": row["lines"], "median_seconds": round(median, 3), "seconds_for_25000_lines": round(median * 25_000 / row["lines"], 3)}

    speed = timed_alone(nearest)
    big_enough = [row for row in fetched if (row["lines"] or 0) >= LINES_BEFORE_START_UP_TIME_IS_SMALL]
    revision = subprocess.run(["git", "rev-parse", "HEAD"], capture_output=True, text=True, check=True).stdout.strip()
    result = {
        "suspect_commit": revision,
        "programs": len(fetched),
        "not_fetched": [row["program"] for row in rows if not row["fetched"]],
        "failed": [row["program"] for row in fetched if not row["passed"]],
        "speed": speed,
        "slowest_for_its_size": timed_alone(max(big_enough, key=lambda row: row["seconds"] / row["lines"])),
        "largest": timed_alone(max(big_enough, key=lambda row: row["lines"])),
        "slowest": max(fetched, key=lambda row: row["seconds"]),
        "rows": rows,
    }
    result["passed_without_fuzzing"] = not result["failed"] and speed["seconds_for_25000_lines"] < gate["max_seconds_for_25000_lines"]
    (HERE / "g6_result.json").write_text(json.dumps(result, indent=1) + "\n", encoding="utf-8", newline="\n")
    print(json.dumps({key: value for key, value in result.items() if key != "rows"}, indent=1))


if __name__ == "__main__":
    main()
