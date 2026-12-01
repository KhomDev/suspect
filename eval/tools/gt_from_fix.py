#!/usr/bin/env python3
"""Derive ground-truth spans from a fix diff, mechanically.

Given a repository and a (vuln_commit, fix_commit) pair, map the fix diff's
changed hunks -- expressed on the vulnerable side -- to the enclosing function,
Anchor instruction handler, or `#[derive(Accounts)]` struct. The result is the
`gt_spans` set a unit is scored against (prompt §3.4 step 3).

    gt_from_fix.py --repo PATH --vuln-commit C --fix-commit F --lang rust --json
    gt_from_fix.py --self-test

The self-test builds a throwaway git repo offline and asserts the span set on a
known one-line fix, for both a Rust handler and a Solidity function.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import tempfile

HUNK = re.compile(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@")


def git(repo: str, *args: str) -> str:
    return subprocess.check_output(
        ["git", "-C", repo, *args], text=True, stderr=subprocess.DEVNULL
    )


def line_of(text: str, idx: int) -> int:
    return text.count("\n", 0, idx) + 1


def find_symbols(text: str, lang: str) -> list[tuple[str, int, int]]:
    """Return (name, start_line, end_line) for every brace-delimited symbol."""
    if lang == "rust":
        pat = re.compile(
            r"(?m)^[ \t]*(?:pub(?:\([^)]*\))?[ \t]+)?(?:async[ \t]+)?"
            r"(?:unsafe[ \t]+)?fn[ \t]+(\w+)"
        )
    elif lang in ("sol", "solidity"):
        pat = re.compile(r"(?m)^[ \t]*(?:function|modifier)[ \t]+(\w+)")
    else:
        raise ValueError(f"unknown lang {lang!r}")

    out: list[tuple[str, int, int]] = []
    for m in pat.finditer(text):
        name = m.group(1)
        brace = text.find("{", m.end())
        semi = text.find(";", m.end())
        if brace == -1:
            continue
        # a signature ending in ';' before the next '{' is a declaration only
        if semi != -1 and semi < brace:
            continue
        depth = 0
        i = brace
        end = len(text) - 1
        while i < len(text):
            c = text[i]
            if c == "{":
                depth += 1
            elif c == "}":
                depth -= 1
                if depth == 0:
                    end = i
                    break
            i += 1
        out.append((name, line_of(text, m.start()), line_of(text, end)))
    return out


def enclosing(symbols: list[tuple[str, int, int]], line: int) -> tuple[str, int, int] | None:
    best = None
    for name, start, end in symbols:
        if start <= line <= end:
            if best is None or start >= best[1]:  # innermost
                best = (name, start, end)
    return best


def spans_from_diff(repo: str, vuln: str, fix: str, lang: str) -> list[dict]:
    diff = git(repo, "diff", "--unified=0", vuln, fix)
    spans: dict[tuple[str, str, int, int], dict] = {}
    cur_file = None
    changed: dict[str, list[tuple[int, int]]] = {}
    for line in diff.splitlines():
        if line.startswith("+++ b/"):
            cur_file = line[len("+++ b/"):]
            changed.setdefault(cur_file, [])
        elif line.startswith("@@") and cur_file:
            m = HUNK.match(line)
            if m:
                a = int(m.group(1))
                b = int(m.group(2)) if m.group(2) is not None else 1
                changed[cur_file].append((a, b))
    for path, ranges in changed.items():
        try:
            content = git(repo, "show", f"{vuln}:{path}")
        except subprocess.CalledProcessError:
            continue  # file added by the fix: nothing in the vuln tree
        syms = find_symbols(content, lang)
        for a, b in ranges:
            lines = [a] if b == 0 else list(range(a, a + b))
            for ln in lines:
                sym = enclosing(syms, ln)
                if sym is None:
                    continue
                name, s, e = sym
                spans[(path, name, s, e)] = {
                    "file": path,
                    "function": name,
                    "line_start": s,
                    "line_end": e,
                }
    return sorted(spans.values(), key=lambda d: (d["file"], d["line_start"]))


def self_test() -> int:
    with tempfile.TemporaryDirectory() as d:
        repo = os.path.join(d, "r")
        os.makedirs(os.path.join(repo, "src"))
        subprocess.check_call(["git", "init", "-q", repo])
        subprocess.check_call(["git", "-C", repo, "config", "user.email", "t@t"])
        subprocess.check_call(["git", "-C", repo, "config", "user.name", "t"])
        subprocess.check_call(["git", "-C", repo, "config", "core.autocrlf", "false"])
        rs = os.path.join(repo, "src", "lib.rs")
        with open(rs, "w", encoding="utf-8", newline="\n") as fh:
            fh.write(
                "fn handler(amount: u64) -> u64 {\n"
                "    let x = amount;\n"
                "    let _ = x;\n"
                "    amount\n"
                "}\n\n"
                "fn other() {}\n"
            )
        sol = os.path.join(repo, "Vault.sol")
        with open(sol, "w", encoding="utf-8", newline="\n") as fh:
            fh.write(
                "contract V {\n"
                "    function deposit(uint a) external {\n"
                "        x = a;\n"
                "    }\n"
                "    function noop() external {}\n"
                "}\n"
            )
        subprocess.check_call(["git", "-C", repo, "add", "-A"])
        subprocess.check_call(["git", "-C", repo, "commit", "-q", "-m", "vuln"])
        vuln = git(repo, "rev-parse", "HEAD").strip()
        # fix: add a guard line inside handler and inside deposit
        with open(rs, "w", encoding="utf-8", newline="\n") as fh:
            fh.write(
                "fn handler(amount: u64) -> u64 {\n"
                "    require!(amount > 0);\n"
                "    let x = amount;\n"
                "    let _ = x;\n"
                "    amount\n"
                "}\n\n"
                "fn other() {}\n"
            )
        with open(sol, "w", encoding="utf-8", newline="\n") as fh:
            fh.write(
                "contract V {\n"
                "    function deposit(uint a) external {\n"
                "        require(a > 0);\n"
                "        x = a;\n"
                "    }\n"
                "    function noop() external {}\n"
                "}\n"
            )
        subprocess.check_call(["git", "-C", repo, "add", "-A"])
        subprocess.check_call(["git", "-C", repo, "commit", "-q", "-m", "fix"])
        fix = git(repo, "rev-parse", "HEAD").strip()

        rspans = spans_from_diff(repo, vuln, fix, "rust")
        assert any(s["function"] == "handler" for s in rspans), rspans
        assert all(s["function"] != "other" for s in rspans), rspans
        solspans = spans_from_diff(repo, vuln, fix, "sol")
        assert any(s["function"] == "deposit" for s in solspans), solspans
        assert all(s["function"] != "noop" for s in solspans), solspans
    print("gt_from_fix.py self-test OK")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--repo")
    ap.add_argument("--vuln-commit")
    ap.add_argument("--fix-commit")
    ap.add_argument("--lang", choices=["rust", "sol", "solidity"])
    ap.add_argument("--json", action="store_true")
    args = ap.parse_args()
    if args.self_test:
        return self_test()
    if not (args.repo and args.vuln_commit and args.fix_commit and args.lang):
        ap.error("--repo, --vuln-commit, --fix-commit, --lang required")
    spans = spans_from_diff(args.repo, args.vuln_commit, args.fix_commit, args.lang)
    if args.json:
        print(json.dumps(spans, indent=2))
    else:
        for s in spans:
            print(f"{s['file']}:{s['line_start']}-{s['line_end']}  {s['function']}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
