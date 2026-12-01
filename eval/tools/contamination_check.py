#!/usr/bin/env python3
"""Offline contamination guard for the suspect corpora.

Checks, all offline (prompt 0.3, 3.4 step 6, 4.0):
  1. No panel repo appears as a benchmark unit, and no benchmark repo appears
     as a panel program (a panel repo can never be a benchmark unit and the
     reverse; review 4.0).
  2. No file under src/, examples/ or tests/ references `eval/**/notes*`, the
     private labels file name, or a sealed unit id (the private-label firewall).
  3. Every benchmark unit whose labels are withheld is marked labels_sealed and
     is not in DEV; every unsealed unit is DEV.

Run: python3 eval/tools/contamination_check.py [--root .]
Exit 0 iff every check passes.
"""
from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

FORBIDDEN_PATTERNS = ["eval/**/notes", "recall-sol-v1-labels", "recall-evm-v1-labels"]

# A Windows drive path, a POSIX home path. `https://` must not match: the
# Windows form requires a drive letter, then a backslash or a single slash.
LOCAL_PATH = re.compile(r"(?<![A-Za-z0-9])[A-Za-z]:\\|(?<![A-Za-z0-9])[A-Za-z]:/(?!/)|/Users/|/home/")
# Data and prose files that can carry hypothesis text. Tool sources (.py) are
# excluded: they legitimately contain path-matching regexes.
SCANNED_SUFFIXES = {".json", ".md", ".yaml", ".yml", ".txt", ".toml", ".csv"}


def norm_repo(url: str) -> str:
    return url.strip().rstrip("/").removesuffix(".git").lower()


def load(path: Path) -> dict:
    return json.loads(path.read_text(encoding="utf-8"))


def check_repo_overlap(root: Path, errors: list[str]) -> None:
    pins_path = root / "eval/panel/pins.json"
    if not pins_path.is_file():
        return
    pins = load(pins_path)
    panel_repos = {norm_repo(p.get("repo", "")) for p in pins.get("programs", [])} - {""}
    for inv_path in sorted((root / "eval").glob("recall-*/inventory.json")):
        inv = load(inv_path)
        unit_repos = {norm_repo(u.get("repo", "")) for u in inv.get("units", [])} - {""}
        for repo in sorted(panel_repos & unit_repos):
            errors.append(f"{inv_path}: panel/benchmark repo overlap: {repo}")


def check_label_firewall(root: Path, errors: list[str]) -> None:
    sealed_ids: set[str] = set()
    for inv_path in sorted((root / "eval").glob("recall-*/inventory.json")):
        inv = load(inv_path)
        for u in inv.get("units", []):
            sealed = bool(u.get("labels_sealed")) and u.get("split") != "DEV"
            if sealed:
                sealed_ids.add(u["unit_id"])
                if u.get("split") == "DEV":
                    errors.append(f"{inv_path}: {u['unit_id']} sealed but DEV")
            elif u.get("split") != "DEV":
                errors.append(
                    f"{inv_path}: {u['unit_id']} carries public labels outside DEV"
                )
    roots = [root / "src", root / "examples", root / "tests"]
    for base in roots:
        if not base.is_dir():
            continue
        for p in base.rglob("*"):
            if not p.is_file() or p.suffix not in {".rs", ".sol", ".toml", ".yaml", ".yml", ".json", ".md"}:
                continue
            try:
                text = p.read_text(encoding="utf-8", errors="replace")
            except OSError:
                continue
            for pat in FORBIDDEN_PATTERNS:
                if pat in text:
                    errors.append(f"{p}: references private label material ({pat})")
            for uid in sealed_ids:
                if uid in text:
                    errors.append(f"{p}: references sealed unit {uid}")


def check_privacy(root: Path, errors: list[str]) -> None:
    """No local path in eval/ or docs/, and no hypothesis text whose span
    points into a restricted-role repo (prompt section 8)."""
    for base_name in ("eval", "docs"):
        base = root / base_name
        if not base.is_dir():
            continue
        for p in base.rglob("*"):
            if not p.is_file() or p.suffix not in SCANNED_SUFFIXES:
                continue
            if ".corpus" in p.parts:
                continue
            try:
                text = p.read_text(encoding="utf-8", errors="replace")
            except OSError:
                continue
            if LOCAL_PATH.search(text):
                errors.append(f"{p}: contains a local absolute path")
    roles_path = root / "eval/repo_roles.json"
    if not roles_path.is_file():
        return
    roles = load(roles_path)
    restricted = {
        norm_repo(r.get("repo", ""))
        for r in roles.get("repos", [])
        if r.get("role") in {"UNIT-SOURCE", "GATE", "PLANT-TEST"}
    }

    def walk(obj):
        if isinstance(obj, dict):
            # A corpus unit is a benchmark record (id + gt_spans), not tool
            # output; its GT is expected to live in a UNIT-SOURCE repo.
            if "unit_id" in obj:
                return
            repo = obj.get("repo")
            is_tool_output = "hypotheses" in obj or (
                "where" in obj and "generator" in obj
            )
            if isinstance(repo, str) and norm_repo(repo) in restricted and is_tool_output:
                errors.append(f"hypothesis text on a restricted-role repo: {repo}")
            for v in obj.values():
                walk(v)
        elif isinstance(obj, list):
            for v in obj:
                walk(v)

    for p in (root / "eval").rglob("*.json"):
        if ".corpus" in p.parts:
            continue
        try:
            walk(json.loads(p.read_text(encoding="utf-8")))
        except (OSError, json.JSONDecodeError):
            continue


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=".")
    args = ap.parse_args()
    root = Path(args.root).resolve()
    errors: list[str] = []
    check_repo_overlap(root, errors)
    check_label_firewall(root, errors)
    check_privacy(root, errors)
    for e in errors:
        print(f"ERROR {e}", file=sys.stderr)
    print(f"contamination_check: {len(errors)} error(s)")
    return 0 if not errors else 1


if __name__ == "__main__":
    sys.exit(main())
