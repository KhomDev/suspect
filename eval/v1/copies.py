import argparse
import hashlib
import json
from pathlib import Path

HERE = Path(__file__).parent
MIN_CHARACTERS = 400
SHARE_THAT_MAKES_A_COPY = 0.3
MIN_LINE = 25


def contents(root: Path) -> set[str]:
    found = set()
    for path in root.rglob("*.rs"):
        text = "".join(path.read_text(encoding="utf-8", errors="replace").split())
        if len(text) >= MIN_CHARACTERS:
            found.add(hashlib.sha256(text.encode()).hexdigest())
    return found


def lines(root: Path) -> set[str]:
    stripped = (
        line.strip()
        for path in root.rglob("*.rs")
        for line in path.read_text(encoding="utf-8", errors="replace").splitlines()
    )
    return {line for line in stripped if len(line) >= MIN_LINE and not line.startswith(("//", "use "))}


def main() -> None:
    parser = argparse.ArgumentParser(
        description="List programs whose source files largely repeat those of a program drawn or read earlier."
    )
    parser.add_argument("--clones", required=True, type=Path)
    parser.add_argument("--also", action="append", default=[], type=Path)
    args = parser.parse_args()
    accepted = json.loads((HERE / "frame.json").read_text(encoding="utf-8"))["accepted"]
    programs = [(f"{e['repo']} {e['root']}", args.clones / e["repo"].replace("/", "__") / e["root"]) for e in accepted]
    earlier = [(str(root), contents(root), lines(root)) for parent in args.also for root in sorted(parent.iterdir()) if root.is_dir()]
    for position, (name, root) in enumerate(programs, 1):
        own_files, own_lines = contents(root), lines(root)
        for other, files, their_lines in earlier:
            for what, own, theirs in (("files", own_files, files), ("lines", own_lines, their_lines)):
                share = len(own & theirs) / max(1, len(own))
                if share >= SHARE_THAT_MAKES_A_COPY:
                    print(f"{position} {name}: {share:.0%} of {len(own)} {what} are also in {other}")
        earlier.append((name, own_files, own_lines))


if __name__ == "__main__":
    main()
