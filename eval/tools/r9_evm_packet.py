#!/usr/bin/env python3
import argparse
import collections
import hashlib
import json
import random
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from r8_map_packet import cell_id


def run_json(binary, args, cwd):
    out = subprocess.run([binary] + args, cwd=cwd, check=True, capture_output=True)
    return json.loads(out.stdout)


def span_text(span):
    if not span:
        return None
    if span["start"] == span["end"]:
        return f"{span['file']}:{span['start']}"
    return f"{span['file']}:{span['start']}-{span['end']}"


def fact_text(prefix, fact):
    return f"{prefix}: {fact['detail']} [{span_text(fact['span'])}] at {fact['enforced_at']}"


def account_header(acc):
    flags = []
    flags.append("writable" if acc["writable"] else "read-only")
    if acc["signer"]:
        flags.append("signer")
    if acc["optional"]:
        flags.append("optional")
    return f"{acc['name']} {acc['kind']} {', '.join(flags)} [{span_text(acc['span'])}]"


def binding_claim(acc):
    lines = [account_header(acc)]
    for c in acc["constraints"]:
        lines.append(fact_text("constraint", c))
    for g in acc["guards"]:
        lines.append(fact_text("guard", g))
    if acc["bound_to"]:
        lines.append("bound to: " + "; ".join(f"{b['account']} ({b['via']})" for b in acc["bound_to"]))
    else:
        lines.append("bound to: nothing")
    return "\n".join(lines)


def unbound_claim(acc):
    lines = [account_header(acc)]
    for c in acc["constraints"]:
        lines.append(fact_text("constraint", c))
    for g in acc["guards"]:
        lines.append(fact_text("guard", g))
    lines.append(f"accounts with no binding to anything: includes {acc['name']}")
    return "\n".join(lines)


def disagreement_claim(d):
    return (
        f"state type {d['state_type']}; relation {d['relation']}; "
        f"enforced in: {', '.join(d['enforced_in'])}; "
        f"missing in: {', '.join(d['missing_in'])}; {d['note']}"
    )


def extract_cells(repo_dir, program, binary, extra=()):
    m = run_json(binary, ["map", "--json"] + list(extra) + [program], repo_dir)
    ir = run_json(binary, ["scan", "--dump-ir", program], repo_dir)
    fw = m["framework"]
    cells = []
    instr_spans = {}
    for ins in m["instructions"]:
        instr_spans.setdefault(ins["name"], []).append(span_text(ins["span"]))
        for acc in ins["accounts"]:
            base = {
                "program": program,
                "framework": fw,
                "instruction": ins["name"],
                "instruction_span": span_text(ins["span"]),
                "body_resolved": ins["body_resolved"],
                "account": acc["name"],
                "source_span": span_text(acc["span"]),
            }
            if acc["unbound"]:
                cells.append(dict(base, claim_type="unbound", claim_text=unbound_claim(acc), account_json=acc))
            elif acc["constraints"] or acc["guards"] or acc["bound_to"]:
                cells.append(dict(base, claim_type="binding", claim_text=binding_claim(acc), account_json=acc))
        if ins.get("no_signer"):
            ns = ins["no_signer"]
            cells.append({
                "program": program,
                "framework": fw,
                "instruction": ins["name"],
                "instruction_span": span_text(ins["span"]),
                "body_resolved": ins["body_resolved"],
                "account": None,
                "source_span": span_text(ns["span"]),
                "claim_type": "no_signer",
                "claim_text": f"no signer: {ns['note']} [{span_text(ns['span'])}]; sinks: {', '.join(ins['sinks'])}",
                "accounts_in_instruction": [account_header(a) for a in ins["accounts"]],
            })
    for d in m["disagreements"]:
        cells.append({
            "program": program,
            "framework": fw,
            "instruction": None,
            "instruction_span": None,
            "account": None,
            "source_span": None,
            "claim_type": "disagreement",
            "claim_text": disagreement_claim(d),
            "disagreement_json": d,
            "instruction_spans": {n: instr_spans.get(n, []) for n in sorted(set(d["enforced_in"]) | set(d["missing_in"]))},
        })
    ir_unknown_total = len(ir.get("unknowns", []))
    for ep in ir["entry_points"]:
        ir_unknown_total += len(ep.get("unknowns", []))
        for u in ep.get("unknowns", []):
            cells.append({
                "program": program,
                "framework": fw,
                "instruction": ep["name"],
                "instruction_span": span_text(ep["span"]),
                "account": None,
                "source_span": span_text(u.get("span")),
                "claim_type": "unknown",
                "claim_text": f"IR Unknown in {ep['name']}: {u['reason']} [{span_text(u.get('span'))}]",
            })
    for u in ir.get("unknowns", []):
        cells.append({
            "program": program,
            "framework": fw,
            "instruction": None,
            "instruction_span": None,
            "account": None,
            "source_span": span_text(u.get("span")),
            "claim_type": "unknown",
            "claim_text": f"IR Unknown (program level): {u['reason']} [{span_text(u.get('span'))}]",
        })
    footer = [b for b in m["blind_spots"] if "IR Unknown" in b]
    return cells, {
        "framework": fw,
        "loc": m["loc"],
        "summary": m["summary"],
        "ir_unknowns": ir_unknown_total,
        "map_footer_unknowns": footer[0] if footer else None,
        "coverage": m["coverage"]["summary"],
    }


SEED = 2026122609
CLAIM_TYPES = ["binding", "unbound", "disagreement", "no_signer", "unknown"]
ECOSYSTEMS = ["foundry", "vyper"]
BASELINE_COMMIT = "65ca0e3"
UNSUPPORTED_MARKERS = ["not supported in this build", "is not supported"]


def git_head(path):
    return subprocess.check_output(["git", "-C", str(path), "rev-parse", "HEAD"], text=True).strip()


def binary_commit(binary):
    proc = subprocess.run([binary, "--version"], capture_output=True, text=True)
    return proc.stdout.strip() or proc.stderr.strip()


def frontend_args(binary, ecosystem, override):
    if override == "none":
        return []
    helptext = subprocess.run([binary, "map", "--help"], capture_output=True, text=True)
    text = helptext.stdout + helptext.stderr
    flag = "--frontend" if "--frontend" in text else "--framework"
    if override != "auto":
        return [flag, override]
    return [flag, "foundry" if ecosystem == "foundry" else "vyper"] if flag == "--frontend" else []


def run_map(binary, repo_dir, extra):
    proc = subprocess.run([binary, "map", "--json"] + extra + ["."], cwd=repo_dir, capture_output=True)
    if proc.returncode != 0:
        raise SystemExit(f"map failed on {repo_dir} (rc {proc.returncode}): {proc.stderr.decode(errors='replace')[:400]}")
    return json.loads(proc.stdout)


def unsupported_reasons(m):
    spots = [b for b in m.get("blind_spots", []) if any(k in b for k in UNSUPPORTED_MARKERS)]
    if m.get("framework") in ("native", "anchor", "pinocchio") and not m.get("instructions"):
        spots.append(f"framework reported as {m.get('framework')} with 0 instructions on an EVM repository")
    return spots


def repo_cells(corpora, eco, pin, binary, extra):
    repo_dir = corpora / eco / pin["name"]
    head = git_head(repo_dir)
    if head != pin["commit"]:
        raise SystemExit(f"{pin['name']}: HEAD {head} != pinned {pin['commit']}")
    probe = run_map(binary, repo_dir, extra)
    cells, meta = extract_cells(corpora, f"{eco}/{pin["name"]}", binary, extra)
    for c in cells:
        c["ecosystem"] = eco
        c["repo"] = pin["url"].replace("https://", "")
        c["repo_commit"] = head
        c["cell_id"] = cell_id(c)
    seen = collections.Counter()
    for c in cells:
        k = c["cell_id"]
        c["occurrence"] = seen[k]
        seen[k] += 1
        if c["occurrence"]:
            c["cell_id"] = hashlib.sha256(f"{k}#{c['occurrence']}".encode()).hexdigest()[:16]
    reasons = unsupported_reasons(probe)
    info = {
        "repo": pin["url"],
        "dir": f"{eco}/{pin['name']}",
        "commit": head,
        "frontend_args": extra,
        "unsupported": bool(reasons),
        "unsupported_reasons": reasons,
        "cells": len(cells),
        "by_claim_type": dict(collections.Counter(c["claim_type"] for c in cells)),
    }
    info.update(meta)
    return cells, info


def allocate_round_robin(avail, order, total):
    quotas = {k: 0 for k in order}
    rem = min(total, sum(avail.values()))
    while rem > 0:
        eligible = [k for k in order if quotas[k] < avail[k]]
        if not eligible:
            break
        for k in eligible:
            if rem == 0:
                break
            quotas[k] += 1
            rem -= 1
    return quotas


def stratified_sample(pop, total_target, rng):
    by_type = collections.defaultdict(list)
    for c in pop:
        by_type[c["claim_type"]].append(c)
    types = CLAIM_TYPES + sorted(t for t in by_type if t not in CLAIM_TYPES)
    for ct in types:
        by_type[ct].sort(key=lambda c: c["cell_id"])
    quotas = allocate_round_robin({ct: len(by_type[ct]) for ct in types}, types, total_target)
    chosen = []
    plan = {}
    for ct in types:
        items = by_type[ct]
        by_repo = collections.defaultdict(list)
        for c in items:
            by_repo[c["repo"]].append(c)
        repos = sorted(by_repo)
        repo_quota = allocate_round_robin({r: len(by_repo[r]) for r in repos}, repos, quotas[ct])
        picked = []
        for r in repos:
            picked.extend(rng.sample(by_repo[r], repo_quota[r]))
        plan[ct] = {
            "eligible_population": len(items),
            "eligible_by_repo": {r: len(by_repo[r]) for r in repos},
            "sampled": len(picked),
            "sampled_by_repo": {r: repo_quota[r] for r in repos},
            "census": len(picked) == len(items),
        }
        chosen.extend(picked)
    return chosen, plan, types


def write_jsonl(path, rows):
    with path.open("w", encoding="utf-8") as f:
        for r in rows:
            f.write(json.dumps(r, sort_keys=True) + "\n")


def build_ecosystem(eco, pins, corpora, binary, override, seed, target, out, label, population_only, allow_unsupported):
    extra = frontend_args(binary, eco, override)
    pop = []
    repos = []
    for pin in pins:
        cells, info = repo_cells(corpora, eco, pin, binary, extra)
        pop.extend(cells)
        repos.append(info)
    ids = collections.Counter(c["cell_id"] for c in pop)
    dup = [k for k, v in ids.items() if v > 1]
    if dup:
        raise SystemExit(f"{eco}: duplicate cell ids: {dup[:5]}")
    unsupported = [r["dir"] for r in repos if r["unsupported"]]
    pop_path = out / f"map_population_{eco}_{label}.jsonl"
    write_jsonl(pop_path, pop)
    summary = {
        "ecosystem": eco,
        "population": len(pop),
        "population_by_claim_type": dict(collections.Counter(c["claim_type"] for c in pop)),
        "population_file": str(pop_path),
        "population_sha256": hashlib.sha256(pop_path.read_bytes()).hexdigest(),
        "unsupported_repos": unsupported,
        "repos": repos,
    }
    if population_only:
        return summary
    if unsupported and not allow_unsupported:
        raise SystemExit(f"{eco}: frontend unsupported on {unsupported}; refusing to lock a packet (use --population-only or --allow-unsupported)")
    if len(pop) < target and not allow_unsupported:
        raise SystemExit(f"{eco}: population {len(pop)} < target {target}; refusing to lock a short packet")
    rng = random.Random(f"{seed}:{eco}")
    chosen, plan, types = stratified_sample(pop, target, rng)
    order = {ct: i for i, ct in enumerate(types)}
    chosen.sort(key=lambda c: (order[c["claim_type"]], c["repo"], c["program"], c["cell_id"]))
    packet = out / f"map_packet_{eco}.jsonl"
    rows = []
    for i, c in enumerate(chosen):
        row = {
            "schema": "suspect.eval.r9-evm-map-packet/v1",
            "packet_index": i,
            "seed": seed,
            "baseline_commit": BASELINE_COMMIT,
        }
        row.update(c)
        rows.append(row)
    write_jsonl(packet, rows)
    digest = hashlib.sha256(packet.read_bytes()).hexdigest()
    (out / f"map_packet_{eco}.sha256").write_text(f"{digest}  {packet.name}\n", encoding="utf-8")
    manifest = {
        "schema": "suspect.eval.r9-evm-map-packet-manifest/v1",
        "ecosystem": eco,
        "seed": seed,
        "rng": "random.Random(f'{seed}:{ecosystem}')",
        "binary": binary,
        "binary_version": binary_commit(binary),
        "target": target,
        "population": len(pop),
        "sampled_total": len(chosen),
        "packet_sha256": digest,
        "stratification": "round-robin equal allocation across claim types, then round-robin equal allocation across repositories within each claim type, spilling overflow to strata with remaining capacity",
        "plan": plan,
        "repos": repos,
    }
    (out / f"map_packet_{eco}_manifest.json").write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    summary.update({"sampled": len(chosen), "packet_sha256": digest, "plan": plan})
    return summary


def main():
    ap = argparse.ArgumentParser(description="R9 Foundry and Vyper map-cell population and seeded stratified adjudication packets")
    ap.add_argument("--corpora", default="/workspace/suspect-r9/corpora")
    ap.add_argument("--binary", default="/workspace/suspect-r9/r9-suspect")
    ap.add_argument("--pins", default="data/public_map_pins.json")
    ap.add_argument("--out", default="eval/r9")
    ap.add_argument("--label", default="r9")
    ap.add_argument("--seed", type=int, default=SEED)
    ap.add_argument("--target", type=int, default=40)
    ap.add_argument("--ecosystem", choices=ECOSYSTEMS + ["both"], default="both")
    ap.add_argument("--frontend", default="auto")
    ap.add_argument("--population-only", action="store_true")
    ap.add_argument("--allow-unsupported", action="store_true")
    a = ap.parse_args()
    pins = json.loads(Path(a.pins).read_text(encoding="utf-8"))["evm_corpora"]
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    corpora = Path(a.corpora)
    result = {}
    for eco in ECOSYSTEMS:
        if a.ecosystem in (eco, "both"):
            result[eco] = build_ecosystem(eco, pins[eco], corpora, a.binary, a.frontend, a.seed, a.target, out, a.label, a.population_only, a.allow_unsupported)
    print(json.dumps({eco: {k: v for k, v in s.items() if k != "repos"} for eco, s in result.items()}, indent=2))
    for eco, s in result.items():
        for r in s["repos"]:
            print(eco, r["dir"], r["commit"][:12], r["framework"], "cells", r["cells"], r["by_claim_type"], "unsupported" if r["unsupported"] else "supported")


if __name__ == "__main__":
    main()
