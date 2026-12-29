#!/usr/bin/env python3
import json
import subprocess
import sys
from pathlib import Path

if len(sys.argv) != 2 or sys.argv[1].startswith("-"):
    sys.exit("usage: fetch_public.py DEST")
dest = Path(sys.argv[1])
pins = json.loads(Path("data/public_map_pins.json").read_text(encoding="utf-8"))
dest.mkdir(parents=True, exist_ok=True)
for r in pins["repos"]:
    d = dest / r["name"]
    if not (d / ".git").is_dir():
        subprocess.check_call(["git", "init", "-q", str(d)])
        subprocess.check_call(["git", "-C", str(d), "config", "core.longpaths", "true"])
        subprocess.check_call(["git", "-C", str(d), "remote", "add", "origin", r["url"]])
    subprocess.check_call(["git", "-C", str(d), "fetch", "-q", "--depth", "1", "origin", r["commit"]])
    subprocess.check_call(["git", "-C", str(d), "checkout", "-q", "--detach", r["commit"]])
    head = subprocess.check_output(["git", "-C", str(d), "rev-parse", "HEAD"], text=True).strip()
    assert head == r["commit"], (r["name"], head)
    print(f"{r['name']}: {head}")
