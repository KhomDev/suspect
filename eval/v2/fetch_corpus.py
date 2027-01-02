import argparse
import json
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
V1 = ROOT / "eval" / "v1"


def clone_at(url: str, commit: str, dest: Path, full_history: bool = False) -> dict:
    if (dest / ".git").is_dir():
        return {"url": url, "commit": commit, "dest": str(dest), "status": "existing"}
    dest.parent.mkdir(parents=True, exist_ok=True)
    try:
        subprocess.run(["git", "init", "-q", str(dest)], check=True, capture_output=True, timeout=60)
        subprocess.run(["git", "-C", str(dest), "remote", "add", "origin", url], check=True, capture_output=True, timeout=60)
        fetch_cmd = ["git", "-C", str(dest), "fetch", "-q", "origin", commit] if full_history else ["git", "-C", str(dest), "fetch", "-q", "--depth", "1", "origin", commit]
        r = subprocess.run(fetch_cmd, capture_output=True, text=True, timeout=300)
        if r.returncode != 0:
            # Fallback: shallow clone default branch then fetch commit
            r2 = subprocess.run(["git", "-C", str(dest), "fetch", "-q", "origin"], capture_output=True, text=True, timeout=300)
            if r2.returncode != 0:
                return {"url": url, "commit": commit, "dest": str(dest), "status": "failed", "error": (r.stderr or r2.stderr).strip()[:300]}
        co = subprocess.run(["git", "-C", str(dest), "checkout", "-q", commit], capture_output=True, text=True, timeout=120)
        if co.returncode != 0:
            return {"url": url, "commit": commit, "dest": str(dest), "status": "failed", "error": co.stderr.strip()[:300]}
        return {"url": url, "commit": commit, "dest": str(dest), "status": "ok"}
    except Exception as exc:
        return {"url": url, "commit": commit, "dest": str(dest), "status": "failed", "error": str(exc)[:300]}


def main() -> None:
    parser = argparse.ArgumentParser(description="Rebuild .corpus/ clones from frame.json, sweep.json, and eval/panel/pins.json.")
    parser.add_argument("--corpus", type=Path, default=ROOT / ".corpus")
    parser.add_argument("--out", type=Path, default=ROOT / "eval" / "v2" / "corpus_rebuild.json")
    parser.add_argument("--workers", type=int, default=6)
    args = parser.parse_args()

    # Repos needed with history for G5 (neutral commits + control)
    g5_repos = set()
    g5_cand_path = V1 / "g5_candidates.json"
    if g5_cand_path.exists():
        for row in json.loads(g5_cand_path.read_text(encoding="utf-8")):
            g5_repos.add(row["repo"])

    jobs: list[tuple[str, str, Path, bool]] = []
    seen: set[Path] = set()

    for entry in json.loads((V1 / "frame.json").read_text(encoding="utf-8"))["accepted"]:
        dest = args.corpus / "v1" / "clones" / entry["repo"].replace("/", "__")
        if dest not in seen:
            seen.add(dest)
            jobs.append((f"https://github.com/{entry['repo']}.git", entry["commit"], dest, entry["repo"] in g5_repos))

    for entry in json.loads((V1 / "sweep.json").read_text(encoding="utf-8"))["repositories"]:
        name = entry["url"].rsplit("/", 1)[-1]
        dest = args.corpus / "sweep" / name
        if dest not in seen:
            seen.add(dest)
            jobs.append((entry["url"] + ("" if entry["url"].endswith(".git") else ".git"), entry["commit"], dest, False))

    for entry in json.loads((ROOT / "eval/panel/pins.json").read_text(encoding="utf-8"))["programs"]:
        dest = args.corpus / "panel" / entry.get("clone_dir", entry["name"])
        if dest not in seen:
            seen.add(dest)
            url = entry["repo"]
            if not url.startswith("http"):
                url = f"https://github.com/{url}.git"
            elif not url.endswith(".git"):
                url += ".git"
            jobs.append((url, entry["commit"], dest, False))

    with ThreadPoolExecutor(max_workers=args.workers) as pool:
        results = list(pool.map(lambda j: clone_at(*j), jobs))

    ok = [r for r in results if r["status"] in ("ok", "existing")]
    failed = [r for r in results if r["status"] == "failed"]
    summary = {
        "total_repos": len(results),
        "fetched": len(ok),
        "failed_count": len(failed),
        "failed": failed,
        "rows": results,
    }
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(summary, indent=1) + "\n", encoding="utf-8", newline="\n")
    print(f"Fetched {len(ok)}/{len(results)} repos ({len(failed)} failed)")
    for row in failed:
        print("FAILED:", row["url"], row["commit"][:10], row.get("error", ""))


if __name__ == "__main__":
    main()
