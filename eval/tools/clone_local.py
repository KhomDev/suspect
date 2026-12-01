#!/usr/bin/env python3
"""Clone a local protocol checkout without ever writing inside it (prompt 4).

The local checkouts under the audit workspace are immutable originals. This
tool clones them with `git clone --no-checkout --local <source> <dest>` (git
hardlinks object files, which is read-only on the source) and checks out the
pinned commit in the clone. It refuses a destination inside the source and
asserts the source's `git status` and directory mtime are unchanged.

    clone_local.py --source <path> --dest <path> [--commit <sha>] [--repo-id <id>]
    clone_local.py --self-test

The repo-id is a public-URL hash, never a local path; the local-path map is
kept in `_orchestration/private/` (prompt 4).
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path


def git(repo: Path, *args: str) -> str:
    return subprocess.check_output(
        ["git", "-C", str(repo), *args], text=True, stderr=subprocess.DEVNULL
    ).strip()


def source_state(source: Path) -> dict:
    return {
        "status": git(source, "status", "--porcelain"),
        "head": git(source, "rev-parse", "HEAD"),
        "mtime_ns": source.stat().st_mtime_ns,
    }


def is_inside(child: Path, parent: Path) -> bool:
    try:
        child.resolve().relative_to(parent.resolve())
        return True
    except ValueError:
        return False


def clone(source: Path, dest: Path, commit: str | None = None) -> dict:
    if not (source / ".git").exists():
        raise SystemExit(f"{source}: not a git repository")
    if is_inside(dest, source) or is_inside(source, dest):
        raise SystemExit("destination and source must not contain each other")
    if dest.exists() and any(dest.iterdir()):
        raise SystemExit(f"{dest}: destination exists and is not empty")

    before = source_state(source)
    dest.parent.mkdir(parents=True, exist_ok=True)
    subprocess.check_call(
        ["git", "clone", "--quiet", "--no-checkout", "--local", str(source), str(dest)]
    )
    target = commit or before["head"]
    subprocess.check_call(["git", "-C", str(dest), "checkout", "--quiet", "--detach", target])
    after = source_state(source)
    if before != after:
        raise SystemExit(
            "source changed during clone (this must never happen): "
            f"before={before} after={after}"
        )
    return {
        "source_head": before["head"],
        "commit": git(dest, "rev-parse", "HEAD"),
        "tree_sha1": git(dest, "rev-parse", "HEAD^{tree}"),
        "dest": str(dest).replace("\\", "/"),
    }


def self_test() -> int:
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        src = tmp / "src"
        src.mkdir()
        git(src, "init", "--quiet")
        git(src, "config", "user.email", "test@example.invalid")
        git(src, "config", "user.name", "test")
        (src / "lib.rs").write_text("pub fn one() {}\n", encoding="utf-8")
        git(src, "add", ".")
        git(src, "commit", "--quiet", "-m", "one")
        first = git(src, "rev-parse", "HEAD")
        (src / "lib.rs").write_text("pub fn two() {}\n", encoding="utf-8")
        git(src, "commit", "--quiet", "-am", "two")
        second = git(src, "rev-parse", "HEAD")

        dest = tmp / "clone"
        rec = clone(src, dest, first)
        assert rec["commit"] == first, rec
        assert (dest / "lib.rs").read_text(encoding="utf-8") == "pub fn one() {}\n"
        # The source is untouched and clean.
        assert git(src, "status", "--porcelain") == ""
        assert git(src, "rev-parse", "HEAD") == second

        # A destination inside the source is refused.
        try:
            clone(src, src / "inside", first)
        except SystemExit:
            pass
        else:
            raise AssertionError("clone inside the source was not refused")
        assert not (src / "inside").exists()
    print("clone_local.py --self-test OK")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--source")
    ap.add_argument("--dest")
    ap.add_argument("--commit")
    ap.add_argument("--repo-id")
    ap.add_argument("--out")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()
    if args.self_test:
        return self_test()
    if not args.source or not args.dest:
        ap.error("--source and --dest are required")
    rec = clone(Path(args.source), Path(args.dest), args.commit)
    rec["repo_id"] = args.repo_id or "unassigned"
    # No local source path in the public record.
    rec.pop("dest", None)
    if args.out:
        Path(args.out).parent.mkdir(parents=True, exist_ok=True)
        Path(args.out).write_text(json.dumps(rec, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(json.dumps(rec, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
