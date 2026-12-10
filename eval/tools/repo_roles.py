#!/usr/bin/env python3
"""Build and check `eval/repo_roles.json` (prompt 3.2, Amendment 2 A2.3).

Every local repo gets exactly one role, keyed by its normalised public remote
URL. The committed ledger holds URL + commit + role + language + reason only,
never a local path. The local-path map is written to `--private-map`, which
must live under `_orchestration/private/`.

    repo_roles.py --root <dir> [--root <dir> ...] \
        --out eval/repo_roles.json --private-map _orchestration/private/repo_paths.json
    repo_roles.py --check eval/repo_roles.json

Assignment order (fixed in Amendment 2 A2.3):
  1. panel and exposed repos -> TUNE;
  2. Solana repos with audit-fix history -> UNIT-SOURCE;
  3. the rest by int(sha256(salt|url)[:8],16) % 100:
       0-29 GATE, 30-59 PLANT-TEST,
       60-99 UNIT-SOURCE (Solidity) or PLANT-TEST (Solana without history).
Move/Cairo, duplicates, and repos with < 5 commits are OUT.

This tool reads git metadata only; it never writes inside a source repo.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path

# MAP-PUBLIC (R6, Amendment 6): public, licensed, audited, inactive programs whose map may be committed.
ROLES = {"TUNE", "GATE", "PLANT-TEST", "UNIT-SOURCE", "OUT", "MAP-PUBLIC"}
HEX40 = re.compile(r"^[0-9a-f]{40}$")
AUDIT_MSG = re.compile(
    r"\b(audit|advisory|security|vuln|exploit|(?:H|M|C|L)-\d{1,3}|"
    r"OS-[A-Z0-9-]+|critical|high[- ]severity)\b",
    re.IGNORECASE,
)

# Panel programs plus the R1 review's exposed programs (decision 1c).
TUNE_URLS = {
    "github.com/orca-so/whirlpools",
    "github.com/raydium-io/raydium-clmm",
    "github.com/mrgnlabs/marginfi-v2",
    "github.com/squads-protocol/v4",
    "github.com/marinade-finance/liquid-staking-program",
    "github.com/kamino-finance/klend",
    "github.com/tensor-foundation/marketplace",
    "github.com/meteoraag/damm-v2",
    "github.com/solana-labs/solana-program-library",
    "github.com/anza-xyz/pinocchio",
    "github.com/raydium-io/raydium-cp-swap",
    "github.com/onre-finance/onre-sol",
    "github.com/m0-foundation/solana-m-extensions",
}
# Unpinned panel clones with unknown exposure -> TUNE (A2.3).
TUNE_UNKNOWN_EXPOSURE = {
    "github.com/drift-labs/protocol-v2",
    "github.com/meteoraag/dlmm-sdk",
    "github.com/streamflow-finance/streamflow-program",
}
FORCED_DEV_URLS = TUNE_URLS  # any unit from these is DEV (exposure list)


def git(repo: Path, *args: str) -> str | None:
    try:
        return subprocess.check_output(
            ["git", "-C", str(repo), *args], text=True, stderr=subprocess.DEVNULL
        ).strip()
    except (subprocess.CalledProcessError, FileNotFoundError):
        return None


def norm_url(url: str) -> str | None:
    """Normalise a public remote URL, or None when the remote is not public.

    A local origin (a drive path, `file://`, or a bare path) cannot enter the
    committed ledger: it would publish a host path. Such repos are excluded and
    counted in the private map.
    """
    raw = url.strip()
    if re.match(r"^(?:[A-Za-z]:[\/]|/|file:|\\|/Users/|/home/)", raw):
        return None
    if raw.startswith("git@"):
        u = re.sub(r"^git@", "", raw).replace(":", "/", 1).lower()
    elif re.match(r"^(?:https?|ssh)://", raw, re.IGNORECASE):
        u = re.sub(r"^(?:https?|ssh)://(?:git@)?", "", raw, flags=re.IGNORECASE).lower()
    else:
        u = raw
    u = u.rstrip("/").removesuffix(".git")
    if u.startswith("www."):
        u = u[4:]
    # Require a host and at least one path segment; reject anything path-like.
    if "/" not in u or re.match(r"^[A-Za-z]:", u) or "\\" in u:
        return None
    return u


def walk_repos(root: Path) -> list[Path]:
    """Every directory holding a .git entry, without descending into .git."""
    out = []
    for dirpath, dirnames, _files in os.walk(root):
        if ".git" in dirnames:
            out.append(Path(dirpath))
            if (Path(dirpath) / ".git").is_dir():
                dirnames[:] = [d for d in dirnames if d != ".git"]
        dirnames[:] = [d for d in dirnames if d != ".git"]
    return out


def language_of(repo: Path) -> tuple[str, set[str]]:
    counts = {"rs": 0, "sol": 0, "move": 0, "cairo": 0}
    markers: set[str] = set()
    for dirpath, dirnames, files in os.walk(repo):
        dirnames[:] = [d for d in dirnames if d not in {".git", "target", "node_modules", "vendor"}]
        for fn in files:
            ext = fn.rsplit(".", 1)[-1].lower() if "." in fn else ""
            if ext not in counts:
                continue
            counts[ext] += 1
            if ext in {"rs", "sol"} and counts[ext] <= 400:
                try:
                    text = (Path(dirpath) / fn).read_text(encoding="utf-8", errors="ignore")
                except OSError:
                    continue
                if "#[program]" in text or "anchor_lang" in text:
                    markers.add("anchor")
                if "pinocchio" in text:
                    markers.add("pinocchio")
                if "solana_program" in text or "next_account_info" in text:
                    markers.add("native")
                if "pragma solidity" in text:
                    markers.add("solidity")
    if counts["sol"] > 0:
        return "solidity", markers
    if counts["rs"] > 0:
        return "solana", markers
    if counts["move"] > 0:
        return "move", markers
    if counts["cairo"] > 0:
        return "cairo", markers
    return "other", markers


def audit_history(repo: Path, log_messages: str) -> bool:
    for dirpath, dirnames, _files in os.walk(repo):
        dirnames[:] = [d for d in dirnames if d not in {".git", "target", "node_modules"}]
        if any("audit" in d.lower() for d in dirnames):
            return True
        if dirpath.count(os.sep) - str(repo).count(os.sep) > 3:
            dirnames[:] = []
    return bool(AUDIT_MSG.search(log_messages))


def framework_of(language: str, markers: set[str]) -> str:
    if language == "solidity":
        return "solidity"
    if "pinocchio" in markers:
        return "solana-pinocchio"
    if "anchor" in markers:
        return "solana-anchor"
    return "solana-native"


def split_role(url: str, language: str, has_audit: bool, salt: str) -> str:
    h = int(hashlib.sha256(f"{salt}|{url}".encode()).hexdigest()[:8], 16) % 100
    if h < 30:
        return "GATE"
    if h < 60:
        return "PLANT-TEST"
    if language == "solidity":
        return "UNIT-SOURCE"
    return "PLANT-TEST"


def build(roots: list[Path], salt: str) -> tuple[dict, dict]:
    repos: dict[str, dict] = {}
    private: dict[str, str] = {}
    for root in roots:
        for repo in walk_repos(root):
            url = git(repo, "remote", "get-url", "origin")
            commit = git(repo, "rev-parse", "HEAD")
            if not url or not commit:
                continue
            nurl = norm_url(url)
            if nurl is None:
                private[f"_excluded:{str(repo).replace(chr(92), '/')}"] = "no public remote"
                continue
            ncommits = int(git(repo, "rev-list", "--count", "HEAD") or "0")
            prev = repos.get(nurl)
            if prev and prev["commits"] >= ncommits:
                continue
            language, markers = language_of(repo)
            log = git(repo, "log", "--all", "--format=%s", "-n", "4000") or ""
            has_audit = audit_history(repo, log)
            if nurl in TUNE_URLS:
                role, reason = "TUNE", "panel or exposed repo (decision 1c): free to tune on"
            elif nurl in TUNE_UNKNOWN_EXPOSURE:
                role, reason = "TUNE", "unpinned panel clone with unknown exposure (A2.3)"
            elif language in {"move", "cairo", "other"}:
                role, reason = "OUT", f"out of scope language: {language}"
            elif ncommits < 5:
                role, reason = "OUT", f"fewer than 5 commits ({ncommits})"
            elif language == "solana" and has_audit:
                role, reason = "UNIT-SOURCE", "Solana repo with audit-fix history (rule 2)"
            else:
                role = split_role(nurl, language, has_audit, salt)
                reason = "salted hash assignment (rule 3)"
            repos[nurl] = {
                "repo": nurl,
                "commit": commit,
                "role": role,
                "language": language,
                "framework": framework_of(language, markers),
                "commits": ncommits,
                "audit_history": has_audit,
                "reason": reason,
            }
            private[nurl] = str(repo).replace("\\", "/")
    ledger = {
        "schema": "suspect.repo_roles/v1",
        "created": "2026-12-01",
        "salt": salt,
        "assignment": (
            "1) panel and exposed repos -> TUNE; 2) Solana repos with audit-fix history -> "
            "UNIT-SOURCE; 3) otherwise int(sha256(salt|url)[:8],16)%100: 0-29 GATE, "
            "30-59 PLANT-TEST, 60-99 UNIT-SOURCE (Solidity) or PLANT-TEST (Solana without "
            "history). Move/Cairo, duplicates and <5-commit repos are OUT."
        ),
        "forced_dev": sorted(FORCED_DEV_URLS),
        "repos": sorted(repos.values(), key=lambda r: r["repo"]),
    }
    return ledger, private


def check(path: Path) -> int:
    data = json.loads(path.read_text(encoding="utf-8"))
    errors = []
    if data.get("schema") != "suspect.repo_roles/v1":
        errors.append("schema is not suspect.repo_roles/v1")
    if not data.get("salt"):
        errors.append("missing salt")
    seen = set()
    for r in data.get("repos", []):
        url = r.get("repo", "")
        if url in seen:
            errors.append(f"duplicate repo {url}")
        seen.add(url)
        if r.get("role") not in ROLES:
            errors.append(f"{url}: invalid role {r.get('role')!r}")
        if not HEX40.match(str(r.get("commit", ""))):
            errors.append(f"{url}: commit is not 40-hex")
        # No local paths anywhere in the committed ledger.
        for field in ("repo", "reason"):
            v = str(r.get(field, ""))
            if re.search(r"[A-Za-z]:[\\/]|/Users/|/home/", v):
                errors.append(f"{url}: local path in {field}")
        if "\\" in url:
            errors.append(f"{url}: backslash in a URL")
    for e in errors:
        print(f"ERROR {e}", file=sys.stderr)
    print(f"repo_roles.py --check: {len(seen)} repos, {len(errors)} error(s)")
    return 0 if not errors else 1


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", action="append", default=[])
    ap.add_argument("--salt")
    ap.add_argument("--out", default="eval/repo_roles.json")
    ap.add_argument("--private-map", default="_orchestration/private/repo_paths.json")
    ap.add_argument("--check", nargs="?")
    args = ap.parse_args()
    if args.check:
        return check(Path(args.check))
    if not args.root or not args.salt:
        ap.error("--root (repeatable) and --salt are required when building")
    ledger, private = build([Path(r) for r in args.root], args.salt)
    Path(args.out).write_text(json.dumps(ledger, indent=2) + "\n", encoding="utf-8", newline="\n")
    pm = Path(args.private_map)
    pm.parent.mkdir(parents=True, exist_ok=True)
    pm.write_text(json.dumps(private, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(f"wrote {args.out}: {len(ledger['repos'])} repos; private map {pm}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
