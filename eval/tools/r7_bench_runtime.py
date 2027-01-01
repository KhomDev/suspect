#!/usr/bin/env python3
import argparse
import json
import platform
import statistics
import subprocess
import sys
from pathlib import Path

PROGRAMS = [
    ("light-protocol-v1", "github.com/Lightprotocol/light-protocol-v1"),
    ("squads-mpl", "github.com/Squads-Protocol/squads-mpl"),
    ("clockwork", "github.com/open-clockwork/clockwork"),
    ("token-vesting", "github.com/Bonfida/token-vesting"),
    ("perpetuals", "github.com/solana-labs/perpetuals"),
    ("multisig", "github.com/coral-xyz/multisig"),
    ("quarry", "github.com/QuarryProtocol/quarry"),
]

CHILD = "\n".join([
    "import json, resource, subprocess, sys, time",
    "t0 = time.perf_counter()",
    "p = subprocess.run(sys.argv[1:], stdout=subprocess.PIPE, stderr=subprocess.PIPE)",
    "ms = (time.perf_counter() - t0) * 1000.0",
    "rss = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss",
    "sys.stderr.write(json.dumps({'ms': ms, 'rss_kb': rss, 'rc': p.returncode}))",
    "sys.stdout.buffer.write(p.stdout)",
])


def rust_loc(root):
    files = 0
    lines = 0
    for p in sorted(root.rglob("*.rs")):
        if "target" in p.parts or ".git" in p.parts:
            continue
        files += 1
        lines += sum(1 for _ in p.open(encoding="utf-8", errors="replace"))
    return files, lines


def timed_run(binary, cwd):
    proc = subprocess.run([sys.executable, "-c", CHILD, binary, "map", "--json", "."], cwd=cwd, capture_output=True)
    meta = json.loads(proc.stderr.decode())
    if meta["rc"] != 0:
        raise SystemExit(f"map failed on {cwd}")
    return meta["ms"], meta["rss_kb"], json.loads(proc.stdout)


def main():
    ap = argparse.ArgumentParser(description="R7 runtime and peak memory benchmark for suspect map --json")
    ap.add_argument("--corpora", default="/workspace/suspect-r7/corpora")
    ap.add_argument("--binary", default="/workspace/suspect-r7/baseline-suspect")
    ap.add_argument("--runs", type=int, default=3)
    ap.add_argument("--out", default="eval/r7/runtime_baseline.json")
    a = ap.parse_args()
    corpora = Path(a.corpora)
    rows = []
    for name, repo in PROGRAMS:
        root = corpora / name
        commit = subprocess.check_output(["git", "-C", str(root), "rev-parse", "HEAD"], text=True).strip()
        files, loc = rust_loc(root)
        timed_run(a.binary, root)
        times = []
        peaks = []
        doc = None
        for _ in range(a.runs):
            ms, rss, doc = timed_run(a.binary, root)
            times.append(ms)
            peaks.append(rss)
        median_ms = statistics.median(times)
        peak_kb = max(peaks)
        peak_mb = peak_kb / 1024.0
        kloc = loc / 1000.0
        rows.append({
            "program": name,
            "repo": repo,
            "commit": commit,
            "framework": doc["framework"],
            "rust_files": files,
            "rust_loc_line_count": loc,
            "map_reported_loc": doc["loc"],
            "instructions": doc["summary"]["instructions"],
            "accounts": doc["summary"]["accounts"],
            "runs_wall_ms": [round(t, 2) for t in times],
            "runs_peak_rss_kb": peaks,
            "median_wall_ms": round(median_ms, 2),
            "peak_rss_kb": peak_kb,
            "peak_rss_mb": round(peak_mb, 2),
            "ms_per_kloc": round(median_ms / kloc, 2) if kloc else None,
            "mb_per_kloc": round(peak_mb / kloc, 2) if kloc else None,
        })
    total_loc = sum(r["rust_loc_line_count"] for r in rows)
    total_ms = sum(r["median_wall_ms"] for r in rows)
    result = {
        "schema": "suspect.eval.r7-runtime/v1",
        "commit": "3a81a32717267cd4f05eb764d4068212ce49571c",
        "binary": a.binary,
        "command": "python3 eval/tools/r7_bench_runtime.py --corpora /workspace/suspect-r7/corpora --binary /workspace/suspect-r7/baseline-suspect --runs 3 --out eval/r7/runtime_baseline.json",
        "map_command": "<binary> map --json .",
        "runs": a.runs,
        "warmup_runs": 1,
        "timing": "wall clock inside a fresh Python child around subprocess.run of the binary, perf_counter; excludes Python child startup",
        "memory": "the fresh Python child reports resource.getrusage(RUSAGE_CHILDREN).ru_maxrss of the binary only, KiB on Linux; peak_rss_kb is the maximum over the timed runs",
        "loc": "line count of every *.rs file under the repo checkout, excluding target/ and .git/",
        "host": {"platform": platform.platform(), "python": platform.python_version()},
        "programs": rows,
        "totals": {
            "rust_loc_line_count": total_loc,
            "sum_median_wall_ms": round(total_ms, 2),
            "ms_per_kloc": round(total_ms / (total_loc / 1000.0), 2),
            "max_peak_rss_mb": max(r["peak_rss_mb"] for r in rows),
        },
    }
    Path(a.out).write_text(json.dumps(result, indent=2, sort_keys=True) + "\n")
    for r in rows:
        print(r["program"], r["framework"], r["rust_loc_line_count"], r["map_reported_loc"], r["median_wall_ms"], r["peak_rss_mb"], r["ms_per_kloc"], r["mb_per_kloc"], r["runs_wall_ms"])
    print(result["totals"])


if __name__ == "__main__":
    main()
