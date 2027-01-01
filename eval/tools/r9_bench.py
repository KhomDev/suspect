#!/usr/bin/env python3
import argparse
import json
import platform
import statistics
import subprocess
import sys
from pathlib import Path

SOLANA = [
    ("light-protocol-v1", "github.com/Lightprotocol/light-protocol-v1", "9230a38975f6c6c279781c756f62572bfcfa847c"),
    ("squads-mpl", "github.com/Squads-Protocol/squads-mpl", "3440b7435bd3a57b473b69477e42aa51455e48ad"),
    ("clockwork", "github.com/open-clockwork/clockwork", "84f200aa089a0b1ac95223cb78d96482a9127e23"),
    ("token-vesting", "github.com/Bonfida/token-vesting", "6234f98229196d1c785dfd2198bb58afc60bca10"),
    ("perpetuals", "github.com/solana-labs/perpetuals", "ebfb4972ea5d1cde8580a7e8c7b9dbd1fdb2b002"),
    ("multisig", "github.com/coral-xyz/multisig", "435d6eb15f10c9e99d81323890bc042cfcaa402f"),
    ("quarry", "github.com/QuarryProtocol/quarry", "df6a75aa7fe53236cf41fa8ba7f87657bd9ec7ae"),
]
SKIP_DIRS = {".git", "target", "lib", "node_modules", "out", "cache", "cache_forge"}

CHILD = "\n".join([
    "import json, resource, subprocess, sys, time",
    "t0 = time.perf_counter()",
    "p = subprocess.run(sys.argv[1:], stdout=subprocess.PIPE, stderr=subprocess.PIPE)",
    "ms = (time.perf_counter() - t0) * 1000.0",
    "rss = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss",
    "sys.stderr.write(json.dumps({'ms': ms, 'rss_kb': rss, 'rc': p.returncode, 'err': p.stderr.decode(errors='replace')[-400:]}))",
    "sys.stdout.buffer.write(p.stdout)",
])


def source_loc(root, extensions):
    files = 0
    lines = 0
    nonblank = 0
    for p in sorted(root.rglob("*")):
        if not p.is_file() or p.suffix not in extensions:
            continue
        if SKIP_DIRS & set(p.relative_to(root).parts[:-1]):
            continue
        files += 1
        for line in p.open(encoding="utf-8", errors="replace"):
            lines += 1
            if line.strip():
                nonblank += 1
    return files, lines, nonblank


def git_head(root):
    return subprocess.check_output(["git", "-C", str(root), "rev-parse", "HEAD"], text=True).strip()


def timed_run(binary, cwd):
    proc = subprocess.run([sys.executable, "-c", CHILD, binary, "map", "--json", "."], cwd=cwd, capture_output=True)
    meta = json.loads(proc.stderr.decode())
    if meta["rc"] != 0:
        return meta, None
    return meta, json.loads(proc.stdout)


def bench_repo(binary, root, runs, evm=False):
    timed_run(binary, root)
    times = []
    peaks = []
    doc = None
    error = None
    for _ in range(runs):
        meta, doc = timed_run(binary, root)
        if meta["rc"] != 0:
            error = f"rc {meta['rc']}: {meta['err'].strip()}"
            break
        times.append(meta["ms"])
        peaks.append(meta["rss_kb"])
    if error:
        return {"map_ok": False, "error": error}
    median_ms = statistics.median(times)
    peak_kb = max(peaks)
    return {
        "map_ok": True,
        "framework": doc.get("framework"),
        "map_reported_loc": doc.get("loc"),
        "instructions": doc.get("summary", {}).get("instructions"),
        "accounts": doc.get("summary", {}).get("accounts"),
        "unsupported": any("not supported" in b for b in doc.get("blind_spots", [])) or (
            evm and doc.get("framework") in ("native", "anchor", "pinocchio") and not doc.get("summary", {}).get("instructions")
        ),
        "runs_wall_ms": [round(t, 2) for t in times],
        "runs_peak_rss_kb": peaks,
        "median_wall_ms": round(median_ms, 2),
        "peak_rss_kb": peak_kb,
        "peak_rss_mb": round(peak_kb / 1024.0, 2),
        "_median_ms": median_ms,
        "_peak_mb": peak_kb / 1024.0,
    }


def finish_row(row, loc):
    if not row.get("map_ok"):
        return row
    median_ms = row.pop("_median_ms")
    peak_mb = row.pop("_peak_mb")
    kloc = loc / 1000.0
    row["ms_per_kloc"] = round(median_ms / kloc, 2) if kloc else None
    row["mb_per_kloc"] = round(peak_mb / kloc, 2) if kloc else None
    return row


def totals(rows, loc_key):
    ok = [r for r in rows if r.get("map_ok")]
    total_loc = sum(r[loc_key] for r in ok)
    total_ms = sum(r["median_wall_ms"] for r in ok)
    return {
        "repos": len(rows),
        "repos_map_ok": len(ok),
        loc_key: total_loc,
        "sum_median_wall_ms": round(total_ms, 2),
        "ms_per_kloc": round(total_ms / (total_loc / 1000.0), 2) if total_loc else None,
        "max_peak_rss_mb": max((r["peak_rss_mb"] for r in ok), default=None),
    }


def main():
    ap = argparse.ArgumentParser(description="R9 runtime and peak memory benchmark for suspect map --json across Solana, Foundry and Vyper corpora")
    ap.add_argument("--solana-corpora", default="/workspace/suspect-r7/corpora")
    ap.add_argument("--evm-corpora", default="/workspace/suspect-r9/corpora")
    ap.add_argument("--pins", default="data/public_map_pins.json")
    ap.add_argument("--binary", default="/workspace/suspect-r9/r9-suspect")
    ap.add_argument("--runs", type=int, default=3)
    ap.add_argument("--out", default="eval/r9/runtime_r9.json")
    a = ap.parse_args()
    binary = str(Path(a.binary).resolve())
    pins = json.loads(Path(a.pins).read_text(encoding="utf-8"))["evm_corpora"]
    groups = {}
    sol_rows = []
    for name, repo, pinned in SOLANA:
        root = Path(a.solana_corpora) / name
        head = git_head(root)
        if head != pinned:
            raise SystemExit(f"{name}: HEAD {head} != pinned {pinned}")
        files, loc, nonblank = source_loc(root, {".rs"})
        row = {
            "ecosystem": "solana",
            "program": name,
            "repo": repo,
            "commit": head,
            "rust_files": files,
            "rust_loc_line_count": loc,
        }
        row.update(bench_repo(binary, root, a.runs))
        sol_rows.append(finish_row(row, loc))
    groups["solana"] = sol_rows
    for eco, extensions in (("foundry", {".sol"}), ("vyper", {".vy"})):
        rows = []
        for pin in pins[eco]:
            root = Path(a.evm_corpora) / eco / pin["name"]
            head = git_head(root)
            if head != pin["commit"]:
                raise SystemExit(f"{pin['name']}: HEAD {head} != pinned {pin['commit']}")
            files, loc, nonblank = source_loc(root, extensions)
            src_root = root / pin["source_root"]
            src_files, src_loc, _ = source_loc(src_root, extensions)
            row = {
                "ecosystem": eco,
                "program": pin["name"],
                "repo": pin["url"],
                "commit": head,
                "source_files": files,
                "source_loc_line_count": loc,
                "source_nonblank_line_count": nonblank,
                "source_root": pin["source_root"],
                "source_root_files": src_files,
                "source_root_loc_line_count": src_loc,
            }
            row.update(bench_repo(binary, root, a.runs, evm=True))
            rows.append(finish_row(row, loc))
        groups[eco] = rows
    version = subprocess.run([binary, "--version"], capture_output=True, text=True).stdout.strip()
    result = {
        "schema": "suspect.eval.r9-runtime/v1",
        "binary": binary,
        "binary_version": version,
        "command": " ".join(["python3", "eval/tools/r9_bench.py"] + sys.argv[1:]),
        "map_command": "<binary> map --json .",
        "runs": a.runs,
        "warmup_runs": 1,
        "timing": "wall clock inside a fresh Python child around subprocess.run of the binary, perf_counter; excludes Python child startup",
        "memory": "the fresh Python child reports resource.getrusage(RUSAGE_CHILDREN).ru_maxrss of the binary only, KiB on Linux; peak_rss_kb is the maximum over the timed runs",
        "loc": {
            "solana": "line count of every *.rs file under the repo checkout, excluding target/ and .git/ (same as r7_bench_runtime.py)",
            "foundry": "line count of every *.sol file under the repo checkout, excluding .git/, lib/, node_modules/, out/, cache/ and cache_forge/; ms_per_kloc uses this count",
            "vyper": "line count of every *.vy file under the repo checkout, excluding .git/, lib/ and node_modules/; ms_per_kloc uses this count",
        },
        "host": {"platform": platform.platform(), "python": platform.python_version()},
        "groups": groups,
        "totals": {
            "solana": totals(sol_rows, "rust_loc_line_count"),
            "foundry": totals(groups["foundry"], "source_loc_line_count"),
            "vyper": totals(groups["vyper"], "source_loc_line_count"),
        },
    }
    out = Path(a.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(result, indent=2, sort_keys=True) + "\n")
    for eco, rows in groups.items():
        for r in rows:
            if r.get("map_ok"):
                loc = r.get("rust_loc_line_count", r.get("source_loc_line_count"))
                print(eco, r["program"], r["framework"], loc, r["map_reported_loc"], r["median_wall_ms"], r["peak_rss_mb"], r["ms_per_kloc"], r["runs_wall_ms"], "unsupported" if r["unsupported"] else "")
            else:
                print(eco, r["program"], "MAP FAILED", r["error"])
        print(eco, result["totals"][eco])


if __name__ == "__main__":
    main()
