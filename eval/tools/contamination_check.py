#!/usr/bin/env python3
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


def _tokens(text: str) -> set[str]:
    return {t for t in re.split(r"[^a-z0-9]+", text.lower()) if len(t) >= 4}


def sensitive_repo_tokens(root: Path) -> dict[str, str]:
    out: dict[str, str] = {}
    pins = root / "eval/panel/pins.json"
    if pins.is_file():
        for p in json.loads(pins.read_text(encoding="utf-8")).get("programs", []):
            label = p.get("id") or p.get("repo", "")
            for phrase in (p.get("id", ""), p.get("repo", "").rstrip("/").split("/")[-1]):
                phrase = phrase.lower().removesuffix(".git")
                if len(phrase) >= 5:
                    out[phrase] = f"panel:{label}"
    roles_path = root / "eval/repo_roles.json"
    if roles_path.is_file():
        for r in json.loads(roles_path.read_text(encoding="utf-8")).get("repos", []):
            if r.get("role") == "GATE":
                phrase = r.get("repo", "").rstrip("/").split("/")[-1].lower().removesuffix(".git")
                if len(phrase) >= 5:
                    out[phrase] = f"GATE:{r.get('repo')}"
    return out


# A backticked identifier that looks like an instruction, a field path or a
# call: `set_admin`, `Obligation.owner`, `update_fee()`.
CODEISH = re.compile(r"`([A-Za-z_][A-Za-z0-9_]*(?:\.[A-Za-z_][A-Za-z0-9_]*)+|[a-z][a-z0-9_]*_[a-z0-9_]+\(?|[a-z][a-z0-9_]*\(\))`")

# R3-D8: the same leak without a backticked identifier. A count of suspect's own
# output next to a live program's name is still hypothesis information about that
# program ("the two new <program> SX01 items"), even at the class level. The
# count phrase is deliberately narrow so ordinary prose about a program does not
# trip it.
OUTPUT_COUNT = re.compile(
    r"\b(?:\d+|two|three|four|five|six|seven|eight|nine|ten|several|both)\b"
    r"[^.|]{0,60}?\b(?:items?|hypothes[ie]s?|findings?|pairs?|emissions?)\b",
    re.IGNORECASE,
)


def names_the_repo(line: str, phrase: str) -> bool:
    inside_an_identifier = "[a-z0-9_]"
    whole_name = rf"(?<!{inside_an_identifier}){re.escape(phrase)}(?!{inside_an_identifier})"
    return re.search(whole_name, line) is not None


def check_output_counts_on_sensitive_repos(root: Path, errors: list[str]) -> None:
    phrases = sensitive_repo_tokens(root)
    if not phrases:
        return
    for base_name in ("eval", "docs"):
        base = root / base_name
        if not base.is_dir():
            continue
        for p in base.rglob("*"):
            if not p.is_file() or p.suffix not in {".md", ".yaml", ".yml"}:
                continue
            if ".corpus" in p.parts:
                continue
            try:
                lines = p.read_text(encoding="utf-8", errors="replace").splitlines()
            except OSError:
                continue
            for lineno, line in enumerate(lines, 1):
                low = line.lower()
                hit = next((ph for ph in phrases if names_the_repo(low, ph)), None)
                if hit is None:
                    continue
                if OUTPUT_COUNT.search(line):
                    errors.append(
                        f"{p}:{lineno}: counts suspect output next to the "
                        f"sensitive repo {hit!r} ({phrases[hit]})"
                    )


def check_named_code_on_sensitive_repos(root: Path, errors: list[str]) -> None:
    phrases = sensitive_repo_tokens(root)
    if not phrases:
        return
    for base_name in ("eval", "docs"):
        base = root / base_name
        if not base.is_dir():
            continue
        for p in base.rglob("*"):
            if not p.is_file() or p.suffix not in {".md", ".yaml", ".yml", ".json"}:
                continue
            if ".corpus" in p.parts:
                continue
            try:
                lines = p.read_text(encoding="utf-8", errors="replace").splitlines()
            except OSError:
                continue
            for lineno, line in enumerate(lines, 1):
                low = line.lower()
                hit = next((ph for ph in phrases if names_the_repo(low, ph)), None)
                if hit is None:
                    continue
                code = CODEISH.search(line)
                if code:
                    errors.append(
                        f"{p}:{lineno}: names `{code.group(1)}` next to the "
                        f"sensitive repo {hit!r} ({phrases[hit]})"
                    )


def check_privacy(root: Path, errors: list[str]) -> None:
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
    check_named_code_on_sensitive_repos(root, errors)
    check_output_counts_on_sensitive_repos(root, errors)
    for e in errors:
        print(f"ERROR {e}", file=sys.stderr)
    print(f"contamination_check: {len(errors)} error(s)")
    return 0 if not errors else 1


if __name__ == "__main__":
    sys.exit(main())
