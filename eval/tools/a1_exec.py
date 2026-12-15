#!/usr/bin/env python3
"""R6 Phase A1 execution census (Amendment 6 A6.3 and its A1 addendum).

    a1_exec.py plan [--github-output]
        List the public-benchmark DEV units to run (deferred-live units are
        excluded, per eval/a1_live_exclusion.json) as a CI matrix.
    a1_exec.py detect --unit ID --repo-dir DIR
        Print the toolchain the unit pins (offline; no build).
    a1_exec.py run --unit ID --workdir DIR --out FILE [--dry-run]
        Clone the unit at its pinned commit, install the pinned toolchain (best
        effort), build the program, run its tests with timeouts, and write one
        result row.
    a1_exec.py aggregate --rows DIR --out FILE
        Merge the rows with the deferred-live units into the census
        (n = every DEV unit), with E and a Wilson 95% interval, next to the
        grep census recorded in the inventories.

Uses no secrets and no private labels. Never run on a live unit.
"""
from __future__ import annotations

import argparse
import glob
import json
import math
import os
import re
import shutil
import subprocess
import sys
import time

CORPORA = ["recall-sol-v1", "recall-sol-v2", "recall-sol-v3", "recall-sol-v4", "recall-sol-v5"]
EXCLUSION = "eval/a1_live_exclusion.json"
BUILD_TIMEOUT = 25 * 60
TEST_TIMEOUT = 15 * 60
# Solana CLI used when the repo pins none, keyed by the anchor-lang minor (best effort).
ANCHOR_TO_SOLANA = {"0.31": "2.1.21", "0.30": "1.18.26", "0.29": "1.18.26", "0.28": "1.18.26",
                    "0.27": "1.18.26", "0.26": "1.18.26", "0.25": "1.18.26"}
DEFAULT_SOLANA = "1.18.26"
# Latest patch per minor, used when a pin names only a minor (e.g. "~1.18").
LATEST_PATCH = {"1.14": "1.14.29", "1.16": "1.16.27", "1.17": "1.17.34", "1.18": "1.18.26",
                "2.0": "2.0.25", "2.1": "2.1.21", "2.2": "2.2.20"}


def dev_units() -> list[dict]:
    out = []
    for c in CORPORA:
        inv = json.load(open(f"eval/{c}/inventory.json", encoding="utf-8"))
        for u in inv["units"]:
            if u.get("split") == "DEV":
                u = dict(u)
                u["corpus"] = c
                out.append(u)
    return out


def classes() -> dict[str, str]:
    ex = json.load(open(EXCLUSION, encoding="utf-8"))
    return {u["unit_id"]: u["class"] for u in ex["units"]}


def wilson(k: int, n: int, z: float = 1.959964) -> list[float] | None:
    if n == 0:
        return None
    p = k / n
    d = 1 + z * z / n
    c = (p + z * z / (2 * n)) / d
    h = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / d
    return [max(0.0, c - h), min(1.0, c + h)]


def sh(cmd, cwd=None, timeout=None, env=None):
    t0 = time.time()
    try:
        p = subprocess.run(cmd, cwd=cwd, timeout=timeout, env=env, shell=isinstance(cmd, str),
                           capture_output=True, text=True, errors="replace")
        return p.returncode, (p.stdout or "") + (p.stderr or ""), time.time() - t0, False
    except subprocess.TimeoutExpired as e:
        out = (e.stdout or b"").decode("utf-8", "replace") if isinstance(e.stdout, bytes) else (e.stdout or "")
        return 124, out, time.time() - t0, True


def _ver(s: str | None) -> str | None:
    if not s:
        return None
    m = re.search(r"(\d+\.\d+(?:\.\d+)?)", str(s))
    if not m:
        return None
    v = m.group(1)
    return v if v.count(".") == 2 else LATEST_PATCH.get(v, v + ".0")


def detect(unit: dict, repo: str) -> dict:
    tc = {"rust": None, "solana": None, "anchor": None, "source": {}}
    at = os.path.join(repo, "Anchor.toml")
    if os.path.isfile(at):
        t = open(at, encoding="utf-8", errors="replace").read()
        for key, name in (("anchor_version", "anchor"), ("solana_version", "solana")):
            m = re.search(rf'^\s*{key}\s*=\s*"([^"]+)"', t, re.M)
            if m:
                tc[name] = _ver(m.group(1))
                tc["source"][name] = "Anchor.toml"
    for f in ("rust-toolchain.toml", "rust-toolchain"):
        p = os.path.join(repo, f)
        if os.path.isfile(p):
            t = open(p, encoding="utf-8", errors="replace").read()
            m = re.search(r'channel\s*=\s*"([^"]+)"', t) or re.match(r"\s*([0-9][0-9.]*|stable|nightly\S*)", t)
            if m:
                tc["rust"] = m.group(1).strip()
                tc["source"]["rust"] = f
            break
    hint = unit.get("toolchain_hint") or {}
    if not tc["anchor"] and hint.get("anchor_version"):
        tc["anchor"] = _ver(hint["anchor_version"]); tc["source"]["anchor"] = "inventory hint"
    if not tc["solana"]:
        for k in ("solana_version", "solana_program", "solana_program_test"):
            if hint.get(k):
                tc["solana"] = _ver(hint[k]); tc["source"]["solana"] = f"inventory hint {k}"
                break
    if not tc["rust"] and hint.get("rust"):
        tc["rust"] = hint["rust"]; tc["source"]["rust"] = "inventory hint"
    if not tc["solana"]:
        al = _ver(hint.get("anchor_lang"))
        key = ".".join(al.split(".")[:2]) if al else None
        tc["solana"] = ANCHOR_TO_SOLANA.get(key, DEFAULT_SOLANA)
        tc["source"]["solana"] = "default (repo pins none)"
    tc["anchor_lang"] = _ver(hint.get("anchor_lang"))
    tc["has_anchor_toml"] = os.path.isfile(at)
    tc["has_package_json"] = os.path.isfile(os.path.join(repo, "package.json"))
    return tc


def count_cargo(out: str) -> tuple[int, int]:
    passed = failed = 0
    for m in re.finditer(r"test result: \w+\. (\d+) passed; (\d+) failed", out):
        passed += int(m.group(1)); failed += int(m.group(2))
    return passed, failed


def count_mocha(out: str) -> tuple[int, int]:
    p = sum(int(x) for x in re.findall(r"^\s*(\d+) passing", out, re.M))
    f = sum(int(x) for x in re.findall(r"^\s*(\d+) failing", out, re.M))
    return p, f


def install_solana(ver: str) -> tuple[bool, str]:
    home = os.path.expanduser("~/.local/share/solana/install/active_release/bin")
    for url in (f"https://release.anza.xyz/v{ver}/install", f"https://release.solana.com/v{ver}/install"):
        rc, out, _, _ = sh(f'sh -c "$(curl -sSfL {url})"', timeout=900)
        if rc == 0 and os.path.isdir(home):
            os.environ["PATH"] = home + os.pathsep + os.environ["PATH"]
            return True, url.split("/")[2]
    return False, f"solana {ver} installer not available"


def run_unit(uid: str, workdir: str, out_path: str, dry: bool) -> int:
    cls = classes()
    if cls.get(uid) != "public-benchmark":
        raise SystemExit(f"{uid}: not a public-benchmark unit; refusing to run (A1 addendum)")
    unit = next(u for u in dev_units() if u["unit_id"] == uid)
    row = {"unit_id": uid, "corpus": unit["corpus"], "class": "public-benchmark", "builds": False,
           "tests_run": False, "tests_pass": False, "tests_passed": 0, "tests_failed": 0,
           "reason": None, "steps": [], "wall_s": 0.0}
    t0 = time.time()
    repo = os.path.join(workdir, uid)

    def step(name, rc, out, dt, to):
        row["steps"].append({"step": name, "rc": rc, "seconds": round(dt, 1), "timed_out": to,
                             "tail": out[-1500:]})

    try:
        os.makedirs(workdir, exist_ok=True)
        if not os.path.isdir(os.path.join(repo, ".git")):
            for c in (["git", "init", "-q", repo], ["git", "-C", repo, "remote", "add", "origin", unit["repo"]]):
                subprocess.check_call(c)
        rc, out, dt, to = sh(["git", "-C", repo, "fetch", "-q", "--depth", "1", "origin", unit["vuln_commit"]], timeout=900)
        if rc != 0:
            rc, out, dt, to = sh(["git", "-C", repo, "fetch", "-q", "origin"], timeout=1800)
        step("fetch", rc, out, dt, to)
        rc, out, dt, to = sh(["git", "-C", repo, "-c", "advice.detachedHead=false", "checkout", "-q", "--force", unit["vuln_commit"]])
        step("checkout", rc, out, dt, to)
        if rc != 0:
            row["reason"] = "fetch/checkout failed"
            return _finish(row, t0, out_path)
        tc = detect(unit, repo)
        row["toolchain"] = tc
        if dry:
            row["reason"] = "dry-run: no install, build or test"
            return _finish(row, t0, out_path)
        if tc["rust"] and tc["rust"] not in ("stable",):
            rc, out, dt, to = sh(["rustup", "toolchain", "install", tc["rust"], "--profile", "minimal"], timeout=900)
            step("rustup", rc, out, dt, to)
        ok, src = install_solana(tc["solana"])
        row["steps"].append({"step": "solana-install", "rc": 0 if ok else 1, "note": src})
        if not ok:
            row["reason"] = src
        else:
            v = tuple(int(x) for x in tc["solana"].split(".")[:2])
            build_cmd = ["cargo", "build-sbf"] if v >= (1, 14) else ["cargo", "build-bpf"]
            rc, out, dt, to = sh(build_cmd, cwd=repo, timeout=BUILD_TIMEOUT)
            step(" ".join(build_cmd), rc, out, dt, to)
            row["builds"] = rc == 0
            if rc != 0:
                row["reason"] = "build timed out" if to else "build failed"
        # Rust tests: host-side test runners (program-test, litesvm, mollusk) and SBF tests.
        tried = []
        if row["builds"] and shutil.which("cargo-test-sbf"):
            tried.append(["cargo", "test-sbf"])
        tried.append(["cargo", "test", "--workspace"])
        for cmd in tried:
            rc, out, dt, to = sh(cmd, cwd=repo, timeout=TEST_TIMEOUT)
            step(" ".join(cmd), rc, out, dt, to)
            p, f = count_cargo(out)
            if p + f > 0 and not to:
                row["tests_run"] = True
                row["tests_passed"], row["tests_failed"] = p, f
                row["tests_pass"] = rc == 0 and f == 0
                break
        if not row["tests_run"] and tc["has_anchor_toml"] and tc["has_package_json"] and (tc["anchor"] or tc["anchor_lang"]):
            rc, out, dt, to = sh(["cargo", "install", "--git", "https://github.com/coral-xyz/anchor", "--tag",
                                  "v" + (tc["anchor"] or tc["anchor_lang"]), "anchor-cli", "--locked"], timeout=1500)
            step("install anchor-cli", rc, out, dt, to)
            if rc == 0:
                for cmd in (["yarn", "install", "--frozen-lockfile"] if os.path.isfile(os.path.join(repo, "yarn.lock")) else ["npm", "install"],
                            ["anchor", "test"]):
                    rc, out, dt, to = sh(cmd, cwd=repo, timeout=TEST_TIMEOUT)
                    step(" ".join(cmd), rc, out, dt, to)
                p, f = count_mocha(out)
                if p + f > 0 and not to:
                    row["tests_run"] = True
                    row["tests_passed"], row["tests_failed"] = p, f
                    row["tests_pass"] = rc == 0 and f == 0
        if not row["tests_run"] and not row["reason"]:
            row["reason"] = "no test executed end to end"
    except Exception as e:  # a crash is a recorded result, not a dropped unit
        row["reason"] = f"runner error: {type(e).__name__}: {e}"[:300]
    return _finish(row, t0, out_path)


def _finish(row, t0, out_path) -> int:
    row["wall_s"] = round(time.time() - t0, 1)
    os.makedirs(os.path.dirname(os.path.abspath(out_path)), exist_ok=True)
    json.dump(row, open(out_path, "w", encoding="utf-8"), indent=1)
    print(json.dumps({k: row[k] for k in ("unit_id", "builds", "tests_run", "tests_pass", "reason", "wall_s")}))
    return 0


def aggregate(rows_dir: str, out: str) -> int:
    cls = classes()
    got = {}
    for f in glob.glob(os.path.join(rows_dir, "**", "*.json"), recursive=True):
        r = json.load(open(f, encoding="utf-8"))
        got[r["unit_id"]] = r
    units = dev_units()
    rows = []
    for u in units:
        uid = u["unit_id"]
        if cls[uid] == "live":
            r = {"unit_id": uid, "corpus": u["corpus"], "class": "live", "status": "deferred-live",
                 "builds": False, "tests_run": False, "tests_pass": False,
                 "reason": "deferred-live: not run on public CI (A1 addendum)"}
        else:
            r = got.get(uid) or {"unit_id": uid, "corpus": u["corpus"], "class": "public-benchmark",
                                 "builds": False, "tests_run": False, "tests_pass": False,
                                 "reason": "no result row (CI job failed or missing)"}
            r = dict(r); r["status"] = "executed" if r.get("tests_run") else "not-executed"
            r.pop("steps", None)
        r["grep_census"] = u.get("runnable_tests")
        rows.append(r)
    n = len(rows)
    n_pub = sum(1 for r in rows if r["class"] != "live")
    k = sum(1 for r in rows if r.get("tests_run"))
    b = sum(1 for r in rows if r.get("builds"))
    tp = sum(1 for r in rows if r.get("tests_pass"))
    grep = {g: sum(1 for r in rows if r["grep_census"] == g) for g in ("yes", "no", "unknown")}
    res = {
        "schema": "suspect.c0-exec/v1",
        "preregistration": ["eval/PREREGISTRATION_AMENDMENT_6.md A6.3", "eval/PREREGISTRATION_AMENDMENT_6_ADDENDUM_A1.md"],
        "n": n, "n_public_benchmark": n_pub, "n_deferred_live": n - n_pub,
        "E": {"k": k, "n": n, "rate": k / n if n else None, "wilson95": wilson(k, n)},
        "E_public_secondary": {"k": k, "n": n_pub, "rate": k / n_pub if n_pub else None, "wilson95": wilson(k, n_pub)},
        "builds": {"k": b, "n": n, "wilson95": wilson(b, n)},
        "tests_pass": {"k": tp, "n": n, "wilson95": wilson(tp, n)},
        "decision_rule": "E < 30% -> Phase B targets LiteSVM/Mollusk harnesses (A6.3)",
        "decision": None if not n else ("LiteSVM/Mollusk harnesses" if k / n < 0.30 else "repos' own tests where they run"),
        "grep_census": grep,
        "rows": rows,
    }
    os.makedirs(os.path.dirname(os.path.abspath(out)), exist_ok=True)
    json.dump(res, open(out, "w", encoding="utf-8"), indent=1)
    print(json.dumps({k2: res[k2] for k2 in ("n", "n_deferred_live", "E", "E_public_secondary", "builds", "tests_pass", "decision", "grep_census")}))
    return 0


def main() -> int:
    ap = argparse.ArgumentParser()
    sp = ap.add_subparsers(dest="cmd", required=True)
    p = sp.add_parser("plan"); p.add_argument("--github-output", action="store_true")
    d = sp.add_parser("detect"); d.add_argument("--unit", required=True); d.add_argument("--repo-dir", required=True)
    r = sp.add_parser("run"); r.add_argument("--unit", required=True); r.add_argument("--workdir", required=True)
    r.add_argument("--out", required=True); r.add_argument("--dry-run", action="store_true")
    a = sp.add_parser("aggregate"); a.add_argument("--rows", required=True); a.add_argument("--out", required=True)
    args = ap.parse_args()
    if args.cmd == "plan":
        cls = classes()
        ids = [u["unit_id"] for u in dev_units() if cls.get(u["unit_id"]) == "public-benchmark"]
        assert len(cls) == len(dev_units()), "exclusion file does not cover every DEV unit"
        if args.github_output:
            with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as fh:
                fh.write("units=" + json.dumps(ids) + "\n")
        print(json.dumps({"public_benchmark": len(ids), "deferred_live": len(cls) - len(ids), "units": ids}))
        return 0
    if args.cmd == "detect":
        unit = next(u for u in dev_units() if u["unit_id"] == args.unit)
        print(json.dumps(detect(unit, args.repo_dir)))
        return 0
    if args.cmd == "run":
        return run_unit(args.unit, args.workdir, args.out, args.dry_run)
    return aggregate(args.rows, args.out)


if __name__ == "__main__":
    sys.exit(main())