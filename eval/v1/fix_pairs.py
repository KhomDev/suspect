import argparse
import json
import subprocess
import time
from pathlib import Path

from candidates import HERE, TEACHING, rank

QUERIES = [
    'anchor "missing signer"',
    'anchor "signer check"',
    'solana "missing has_one"',
    'anchor "add has_one"',
    'solana "missing owner check"',
    'anchor "add constraint" authority',
    'solana "account validation" fix',
    'anchor "access control" fix',
]
MAX_PER_REPOSITORY = 2


def api(path: str, *fields: str) -> dict:
    command = ["gh", "api", "-X", "GET", path]
    for field in fields:
        command += ["-f", field]
    for wait in (0, 20, 60, 90):
        time.sleep(wait)
        run = subprocess.run(command, capture_output=True, encoding="utf-8")
        if run.returncode == 0:
            return json.loads(run.stdout)
        if "HTTP 404" in run.stderr or "HTTP 422" in run.stderr:
            return {}
    raise SystemExit(f"{' '.join(command)}: {run.stderr.strip()[:300]}")


def main() -> None:
    parser = argparse.ArgumentParser(description="List candidate fix commits for G4 in seeded order, with their patches.")
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)

    frame = json.loads((HERE / "frame.json").read_text(encoding="utf-8"))["accepted"][:36]
    sweep = json.loads((HERE / "sweep.json").read_text(encoding="utf-8"))["repositories"]
    taken = set((HERE / "used_repos.txt").read_text(encoding="utf-8").split())
    taken |= {entry["repo"].lower() for entry in frame}
    taken |= {entry["url"].removeprefix("https://github.com/").lower() for entry in sweep}

    hits = {}
    for query in QUERIES:
        found = api("search/commits", f"q={query}", "sort=committer-date", "per_page=100").get("items", [])
        print(len(found), query, flush=True)
        for item in found:
            hits.setdefault(item["sha"], {
                "repo": item["repository"]["full_name"],
                "commit": item["sha"],
                "message": item["commit"]["message"][:300],
                "merge": len(item["parents"]) != 1,
                "fork": item["repository"]["fork"],
            })
        time.sleep(3)
    ordered = sorted(hits.values(), key=lambda hit: rank(f"G4|{hit['commit']}"))
    rows, messages = [], set()
    for hit in ordered:
        if hit["repo"].lower() in taken or hit["merge"] or hit["fork"] or TEACHING.search(hit["repo"]):
            continue
        if hit["message"] in messages:
            continue
        detail = api(f"repos/{hit['repo']}/commits/{hit['commit']}")
        files = [f for f in detail.get("files", []) if f["filename"].endswith(".rs") and f.get("patch")]
        text = "\n".join(f"--- {f['filename']}\n{f['patch']}" for f in files)
        if not any(token in text for token in ("#[account", "Signer<", "require", "has_one", "Context<")):
            continue
        messages.add(hit["message"])
        number = len(rows) + 1
        rows.append({"number": number, "repo": hit["repo"], "commit": hit["commit"], "parent": detail["parents"][0]["sha"]})
        body = f"repo: {hit['repo']}\ncommit: {hit['commit']}\nmessage: {hit['message']}\n\n{text}"
        (args.out / f"{number:03}.patch").write_text(body, encoding="utf-8")
    summary = {"queries": QUERIES, "hits": len(hits), "candidates": rows}
    (HERE / "g4_candidates.json").write_text(json.dumps(summary, indent=1) + "\n", encoding="utf-8", newline="\n")
    print(len(hits), "hits,", len(rows), "candidates")


if __name__ == "__main__":
    main()
