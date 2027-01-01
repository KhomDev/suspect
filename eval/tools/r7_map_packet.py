#!/usr/bin/env python3
import argparse
import collections
import hashlib
import json
import random
import subprocess
from pathlib import Path

SEED = 20261225
CLAIM_TYPES = ["binding", "unbound", "disagreement", "no_signer", "unknown"]
FRAMEWORKS = ["anchor", "native"]
TARGET_PER_TYPE = 14
MIN_PER_TYPE = 10
MIN_NATIVE_PER_TYPE = 4
BASELINE_COMMIT = "3a81a32717267cd4f05eb764d4068212ce49571c"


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


def extract_cells(repo_dir, program, binary):
    m = run_json(binary, ["map", "--json", program], repo_dir)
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
                "source_span": span_text(u["span"]),
                "claim_type": "unknown",
                "claim_text": f"IR Unknown in {ep['name']}: {u['reason']} [{span_text(u['span'])}]",
            })
    for u in ir.get("unknowns", []):
        cells.append({
            "program": program,
            "framework": fw,
            "instruction": None,
            "instruction_span": None,
            "account": None,
            "source_span": span_text(u["span"]),
            "claim_type": "unknown",
            "claim_text": f"IR Unknown (program level): {u['reason']} [{span_text(u['span'])}]",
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


def cell_id(c):
    raw = "|".join(str(c.get(k)) for k in ("program", "claim_type", "instruction", "instruction_span", "account", "source_span", "claim_text"))
    return hashlib.sha256(raw.encode()).hexdigest()[:16]


def stratified_sample(pop, rng):
    by_type = collections.defaultdict(list)
    for c in pop:
        by_type[c["claim_type"]].append(c)
    chosen = []
    plan = {}
    for ct in CLAIM_TYPES:
        items = sorted(by_type[ct], key=lambda c: c["cell_id"])
        n_pop = len(items)
        target = min(n_pop, max(MIN_PER_TYPE, TARGET_PER_TYPE)) if n_pop >= MIN_PER_TYPE else n_pop
        native = [c for c in items if c["framework"] == "native"]
        anchor = [c for c in items if c["framework"] == "anchor"]
        take_native = min(len(native), max(MIN_NATIVE_PER_TYPE, round(target * len(native) / n_pop)) if n_pop else 0)
        take_anchor = min(len(anchor), target - take_native)
        if take_native + take_anchor < target:
            take_native = min(len(native), target - take_anchor)
        picked = rng.sample(native, take_native) + rng.sample(anchor, take_anchor)
        plan[ct] = {
            "population": n_pop,
            "population_native": len(native),
            "population_anchor": len(anchor),
            "sampled": len(picked),
            "sampled_native": take_native,
            "sampled_anchor": take_anchor,
            "census": len(picked) == n_pop,
        }
        chosen.extend(picked)
    return chosen, plan


def main():
    ap = argparse.ArgumentParser(description="R7 MAP-PUBLIC map-cell sampling packet")
    ap.add_argument("--corpora", default="/workspace/suspect-r7/corpora")
    ap.add_argument("--binary", default="/workspace/suspect-r7/baseline-suspect")
    ap.add_argument("--roles", default="eval/repo_roles.json")
    ap.add_argument("--out", default="eval/r7")
    ap.add_argument("--seed", type=int, default=SEED)
    a = ap.parse_args()
    corpora = Path(a.corpora)
    roles = json.loads(Path(a.roles).read_text())
    repos = []
    for r in roles["repos"]:
        if r["role"] == "MAP-PUBLIC":
            name = r["repo"].split("/")[-1]
            head = subprocess.check_output(["git", "-C", str(corpora / name), "rev-parse", "HEAD"], text=True).strip()
            if head != r["commit"]:
                raise SystemExit(f"{name}: HEAD {head} != pinned {r['commit']}")
            repos.append({"repo": r["repo"], "dir": name, "commit": head})
    pop = []
    programs = []
    for r in repos:
        cells, meta = extract_cells(corpora, r["dir"], a.binary)
        for c in cells:
            c["repo"] = r["repo"]
            c["repo_commit"] = r["commit"]
            c["cell_id"] = cell_id(c)
        seen = collections.Counter()
        for c in cells:
            k = c["cell_id"]
            c["occurrence"] = seen[k]
            seen[k] += 1
            if c["occurrence"]:
                c["cell_id"] = hashlib.sha256(f"{k}#{c['occurrence']}".encode()).hexdigest()[:16]
        pop.extend(cells)
        programs.append(dict(r, **meta, cells=len(cells), by_claim_type=dict(collections.Counter(c["claim_type"] for c in cells))))
    ids = collections.Counter(c["cell_id"] for c in pop)
    dup = [k for k, v in ids.items() if v > 1]
    if dup:
        raise SystemExit(f"duplicate cell ids: {dup[:5]}")
    rng = random.Random(a.seed)
    chosen, plan = stratified_sample(pop, rng)
    order = {ct: i for i, ct in enumerate(CLAIM_TYPES)}
    chosen.sort(key=lambda c: (order[c["claim_type"]], c["framework"], c["program"], c["cell_id"]))
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    packet = out / "map_packet.jsonl"
    with packet.open("w") as f:
        for i, c in enumerate(chosen):
            row = {"schema": "suspect.eval.r7-map-packet/v1", "packet_index": i, "seed": a.seed, "baseline_commit": BASELINE_COMMIT}
            row.update(c)
            f.write(json.dumps(row, sort_keys=True, ensure_ascii=False) + "\n")
    digest = hashlib.sha256(packet.read_bytes()).hexdigest()
    (out / "map_packet.sha256").write_text(f"{digest}  map_packet.jsonl\n")
    with (out / "map_population.jsonl").open("w") as f:
        for c in sorted(pop, key=lambda c: (order[c["claim_type"]], c["framework"], c["program"], c["cell_id"])):
            f.write(json.dumps(c, sort_keys=True, ensure_ascii=False) + "\n")
    manifest = {
        "schema": "suspect.eval.r7-map-packet-manifest/v1",
        "seed": a.seed,
        "baseline_commit": BASELINE_COMMIT,
        "binary": a.binary,
        "packet_sha256": digest,
        "sampled_cells": len(chosen),
        "population_cells": len(pop),
        "strata": plan,
        "programs": programs,
        "cell_definitions": {
            "binding": "one (instruction, account) whose map entry is not unbound and lists at least one constraint, guard or bound_to relation; claim = the account header plus every listed constraint, guard and bound_to",
            "unbound": "one (instruction, account) with unbound=true; claim = the account is listed under 'accounts with no binding to anything'",
            "disagreement": "one entry of disagreements[]; claim = state type, relation, enforced_in and missing_in",
            "no_signer": "one instruction with a no_signer object; claim = the no_signer note",
            "unknown": "one IR Unknown recorded on an entry point (or program level) in suspect scan --dump-ir; map --json reports these only as a footer count ('N IR Unknown(s)'), and that count equals the number of extracted unknowns per program",
        },
        "not_sampled": "accounts that are neither unbound nor carry any constraint, guard or bound_to (implicitly bound by kind: Signer, typed Account<T>, token accounts, programs, sysvars) are outside the five claim types",
    }
    (out / "map_packet_manifest.json").write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n")
    print(json.dumps({"sampled": len(chosen), "population": len(pop), "sha256": digest, "strata": plan}, indent=1))


if __name__ == "__main__":
    main()
