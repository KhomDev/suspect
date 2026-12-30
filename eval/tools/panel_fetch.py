#!/usr/bin/env python3
from __future__ import annotations

import argparse
import json
import subprocess
import sys
from pathlib import Path


def run(cmd: list[str]) -> str:
    return subprocess.check_output(cmd, text=True).strip()


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--pins", default="eval/panel/pins.json")
    ap.add_argument("--dest", default=".corpus/panel")
    args = ap.parse_args()
    pins = json.loads(Path(args.pins).read_text(encoding="utf-8"))
    dest_root = Path(args.dest)
    dest_root.mkdir(parents=True, exist_ok=True)
    failed = 0
    for p in pins["programs"]:
        name = p.get("clone_dir", p["name"])
        dest = dest_root / name
        if (dest / ".git").is_dir():
            print(f"{name}: exists")
            continue
        if gone := p.get("not_on_github_since"):
            print(f"::warning::{name}: {p['repo']} is not on GitHub since {gone}; it is not measured here")
            continue
        try:
            subprocess.check_call(
                ["git", "clone", "--quiet", "--depth", "1", "--single-branch",
                 p["repo"], str(dest)]
            )
            head = run(["git", "-C", str(dest), "rev-parse", "HEAD"])
            if head != p["commit"]:
                subprocess.check_call(
                    ["git", "-C", str(dest), "fetch", "--quiet", "--depth", "1",
                     "origin", p["commit"]]
                )
                subprocess.check_call(
                    ["git", "-C", str(dest), "checkout", "--quiet", p["commit"]]
                )
            print(f"{name}: {p['commit']}")
        except subprocess.CalledProcessError as exc:
            failed += 1
            print(f"{name}: FETCH FAILED ({exc})", file=sys.stderr)
    return 0 if failed == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
