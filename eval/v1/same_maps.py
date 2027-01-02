import argparse
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from robust import programs


def main() -> None:
    parser = argparse.ArgumentParser(description="Compare the JSON maps of two builds byte by byte on every program of this protocol.")
    parser.add_argument("--corpus", required=True, type=Path)
    parser.add_argument("--old", required=True, type=Path)
    parser.add_argument("--new", required=True, type=Path)
    parser.add_argument("--allow-missing", action="store_true", help="Proceed when documented upstream repos could not be fetched.")
    args = parser.parse_args()

    def read(binary: Path, folder: Path) -> tuple[int, bytes]:
        done = subprocess.run([str(binary.resolve()), "map", "--json", str(folder)], capture_output=True)
        return done.returncode, done.stdout

    all_programs = programs(args.corpus)
    missing = [name for name, folder in all_programs if not folder.exists()]
    found = [(name, folder) for name, folder in all_programs if folder.exists()]
    if missing:
        print(f"missing {len(missing)} of {len(all_programs)} programs:")
        for name in missing:
            print("missing:", name)
        if not args.allow_missing:
            raise SystemExit(2)
    if not found:
        print("error: 0 programs found under", args.corpus)
        raise SystemExit(2)
    with ThreadPoolExecutor(3) as pool:
        same = list(pool.map(lambda item: read(args.old, item[1]) == read(args.new, item[1]), found))
    print(sum(same), "of", len(found), "maps are the same bytes")
    for (name, _), equal in zip(found, same):
        if not equal:
            print("differs:", name)
    raise SystemExit(0 if all(same) else 1)


if __name__ == "__main__":
    main()
