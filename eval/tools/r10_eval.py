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

DEFAULT_SEED = 2026122610
STRATA = ("binding", "unbound", "disagreement", "no_signer")

SOLANA_REPOS = [
    ("light-protocol-v1", "github.com/Lightprotocol/light-protocol-v1", "9230a38975f6c6c279781c756f62572bfcfa847c"),
    ("squads-mpl", "github.com/Squads-Protocol/squads-mpl", "3440b7435bd3a57b473b69477e42aa51455e48ad"),
    ("clockwork", "github.com/open-clockwork/clockwork", "84f200aa089a0b1ac95223cb78d96482a9127e23"),
    ("token-vesting", "github.com/Bonfida/token-vesting", "6234f98229196d1c785dfd2198bb58afc60bca10"),
    ("perpetuals", "github.com/solana-labs/perpetuals", "ebfb4972ea5d1cde8580a7e8c7b9dbd1fdb2b002"),
    ("multisig", "github.com/coral-xyz/multisig", "435d6eb15f10c9e99d81323890bc042cfcaa402f"),
    ("quarry", "github.com/QuarryProtocol/quarry", "df6a75aa7fe53236cf41fa8ba7f87657bd9ec7ae"),
]


def run_json(binary, args, cwd):
    out = subprocess.run([binary] + args, cwd=cwd, check=True, capture_output=True)
    return json.loads(out.stdout)


def git_head(root):
    return subprocess.check_output(["git", "-C", str(root), "rev-parse", "HEAD"], text=True).strip()


def span_text(span):
    if not span:
        return None
    if span["start"] == span["end"]:
        return f"{span['file']}:{span['start']}"
    return f"{span['file']}:{span['start']}-{span['end']}"


def fact_text(prefix, fact):
    return f"{prefix}: {fact['detail']} [{span_text(fact['span'])}] at {fact['enforced_at']}"


def account_header(acc):
    flags = ["writable" if acc["writable"] else "read-only"]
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


def extract_cells(repo_dir, program, binary, extra=(), target=None):
    scan_target = target if target is not None else program
    m = run_json(binary, ["map", "--json"] + list(extra) + [scan_target], repo_dir)
    ir = run_json(binary, ["scan", "--dump-ir"] + list(extra) + [scan_target], repo_dir)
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
            "claim_text": f"IR Unknown (program): {u['reason']} [{span_text(u.get('span'))}]",
        })
    for c in cells:
        c["cell_id"] = cell_id(c)
    unsupported = any("not supported" in b for b in m.get("blind_spots", []))
    return cells, m, ir_unknown_total, unsupported


def stratified_sample(cells, per_stratum, seed):
    rng = random.Random(seed)
    by_type = collections.defaultdict(list)
    for c in cells:
        by_type[c["claim_type"]].append(c)
    chosen = []
    shortfalls = {}
    for st in STRATA:
        pool = sorted(by_type.get(st, []), key=lambda c: c["cell_id"])
        by_prog = collections.defaultdict(list)
        for c in pool:
            by_prog[c["program"]].append(c)
        progs = sorted(by_prog.keys())
        for p in progs:
            rng.shuffle(by_prog[p])
        picked = []
        idx = 0
        while len(picked) < per_stratum and any(by_prog.values()):
            p = progs[idx % len(progs)]
            if by_prog[p]:
                picked.append(by_prog[p].pop())
            idx += 1
            if idx > len(pool) * 4 + 16:
                break
        if len(picked) < per_stratum:
            shortfalls[st] = per_stratum - len(picked)
        chosen.extend(picked)
    chosen.sort(key=lambda c: (STRATA.index(c["claim_type"]), c["program"], c["cell_id"]))
    return chosen, shortfalls


def write_jsonl(path, rows):
    path.parent.mkdir(parents=True, exist_ok=True)
    text = "".join(json.dumps(r, sort_keys=True) + "\n" for r in rows)
    path.write_text(text, encoding="utf-8")
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def load_jsonl(path):
    return [json.loads(line) for line in Path(path).read_text(encoding="utf-8").splitlines() if line.strip()]


def move_pins(pins):
    mc = pins["move_corpora"]
    return list(mc["sui"]) + list(mc["aptos"])


def cosmwasm_pins(pins):
    return list(pins["cosmwasm_corpora"]["repos"])


def build_ecosystem(eco, repo_pins, corpora_root, binary, frontend, seed, per_stratum, out_dir, label):
    all_cells = []
    repo_meta = []
    for pin in repo_pins:
        name = pin["name"]
        root = corpora_root / eco / name
        head = git_head(root)
        if head != pin["commit"]:
            raise SystemExit(f"{eco}/{name}: HEAD {head} != pinned {pin['commit']}")
        extra = ["--frontend", frontend] if frontend and frontend != "auto" else []
        target = pin["source_root"] if eco == "move" and name == "deepbookv3" else "."
        cells, m, ir_unk, unsupported = extract_cells(root, name, binary, extra=extra, target=target)
        for c in cells:
            c["ecosystem"] = eco
            c["repo_url"] = pin["url"]
            c["commit"] = head
            if "dialect" in pin:
                c["dialect"] = pin["dialect"]
        all_cells.extend(cells)
        counts = collections.Counter(c["claim_type"] for c in cells)
        repo_meta.append({
            "name": name,
            "url": pin["url"],
            "commit": head,
            "licence": pin["licence"],
            "dialect": pin.get("dialect", eco),
            "scan_target": target,
            "framework": m.get("framework"),
            "unsupported": unsupported,
            "instructions": m.get("summary", {}).get("instructions"),
            "accounts": m.get("summary", {}).get("accounts"),
            "cells": len(cells),
            "ir_unknown_total": ir_unk,
            "by_claim_type": dict(counts),
        })
    pop_path = out_dir / f"map_population_{eco}_{label}.jsonl"
    pop_sha = write_jsonl(pop_path, all_cells)
    packet, shortfalls = stratified_sample(all_cells, per_stratum, seed)
    pkt_path = out_dir / f"map_packet_{eco}.jsonl"
    pkt_sha = write_jsonl(pkt_path, packet)
    (out_dir / f"map_packet_{eco}.sha256").write_text(f"{pkt_sha}  {pkt_path.name}\n", encoding="utf-8")
    manifest = {
        "schema": "suspect.eval.r10-map-packet/v1",
        "ecosystem": eco,
        "binary": str(Path(binary).resolve()),
        "frontend_flag": frontend,
        "seed": seed,
        "per_stratum_target": per_stratum,
        "population_file": pop_path.name,
        "population_sha256": pop_sha,
        "population_cells": len(all_cells),
        "population_by_claim_type": dict(collections.Counter(c["claim_type"] for c in all_cells)),
        "packet_file": pkt_path.name,
        "packet_sha256": pkt_sha,
        "packet_cells": len(packet),
        "packet_by_claim_type": dict(collections.Counter(c["claim_type"] for c in packet)),
        "packet_by_program": dict(collections.Counter(c["program"] for c in packet)),
        "shortfalls": shortfalls,
        "repos": repo_meta,
    }
    (out_dir / f"map_packet_{eco}_manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    return manifest


def compare_population(baseline_rows, current_rows):
    b_map = {r["cell_id"]: r["claim_text"] for r in baseline_rows}
    c_map = {r["cell_id"]: r["claim_text"] for r in current_rows}
    only_b = sorted(set(b_map) - set(c_map))
    only_c = sorted(set(c_map) - set(b_map))
    changed = sorted(k for k in (set(b_map) & set(c_map)) if b_map[k] != c_map[k])
    return {
        "baseline_cells": len(baseline_rows),
        "current_cells": len(current_rows),
        "only_in_baseline": len(only_b),
        "only_in_current": len(only_c),
        "changed_claim_text": len(changed),
        "identical": len(only_b) == 0 and len(only_c) == 0 and len(changed) == 0,
    }


def compare_packet(packet_path, current_map, baseline_map=None):
    rows = load_jsonl(packet_path)
    identical = 0
    missing_both = 0
    missing_current = 0
    missing_baseline = 0
    for r in rows:
        cid = r["cell_id"]
        cur = current_map.get(cid)
        if baseline_map is None:
            if cur is None:
                missing_current += 1
            elif cur == r["claim_text"]:
                identical += 1
        else:
            base = baseline_map.get(cid)
            if cur is None and base is None:
                missing_both += 1
            elif cur is None:
                missing_current += 1
            elif base is None:
                missing_baseline += 1
            elif cur == base:
                identical += 1
    all_identical = (
        missing_both == 0
        and missing_current == 0
        and missing_baseline == 0
        and identical == len(rows)
    )
    return {
        "total": len(rows),
        "byte_identical": identical,
        "missing_both": missing_both,
        "missing_current": missing_current,
        "missing_baseline": missing_baseline,
        "all_identical": all_identical,
    }


def run_zero_regression(args):
    pins = json.loads(Path(args.pins).read_text(encoding="utf-8"))
    binary = str(Path(args.binary).resolve())
    version = subprocess.run([binary, "--version"], capture_output=True, text=True, check=True).stdout.strip()

    sol_cells = []
    sol_root = Path(args.solana_corpora)
    for name, _, pinned in SOLANA_REPOS:
        head = git_head(sol_root / name)
        if head != pinned:
            raise SystemExit(f"solana/{name}: HEAD {head} != pinned {pinned}")
        cells, _, _, _ = extract_cells(sol_root, name, binary)
        sol_cells.extend(cells)
    sol_map = {c["cell_id"]: c["claim_text"] for c in sol_cells}
    r8_pop = load_jsonl(args.r8_population)
    r8_map = {r["cell_id"]: r["claim_text"] for r in r8_pop}
    sol_pop_cmp = compare_population(r8_pop, sol_cells)
    sol_packets = {
        "r7_original_62": compare_packet(args.r7_original, sol_map, r8_map),
        "r7_fresh_40": compare_packet(args.r7_fresh, sol_map, r8_map),
        "r8_unseen_60": compare_packet(args.r8_unseen, sol_map, r8_map),
    }
    sol_combined_total = sum(v["total"] for v in sol_packets.values())
    sol_combined_ident = sum(v["byte_identical"] for v in sol_packets.values())
    sol_combined_missing_both = sum(v["missing_both"] for v in sol_packets.values())
    sol_packets["combined_162"] = {
        "total": sol_combined_total,
        "byte_identical": sol_combined_ident,
        "missing_both": sol_combined_missing_both,
        "all_identical": sol_combined_missing_both == 0 and sol_combined_ident == sol_combined_total,
    }

    evm_root = Path(args.evm_corpora)
    evm_results = {}
    for eco, r9_pop_path, r9_pkt_path in (
        ("foundry", args.r9_foundry_population, args.r9_foundry_packet),
        ("vyper", args.r9_vyper_population, args.r9_vyper_packet),
    ):
        eco_cells = []
        for pin in pins["evm_corpora"][eco]:
            name = pin["name"]
            head = git_head(evm_root / eco / name)
            if head != pin["commit"]:
                raise SystemExit(f"{eco}/{name}: HEAD {head} != pinned {pin['commit']}")
            fw = "foundry" if eco == "foundry" else "vyper"
            cells, _, _, _ = extract_cells(evm_root, f"{eco}/{name}", binary, extra=["--framework", fw])
            eco_cells.extend(cells)
        eco_map = {c["cell_id"]: c["claim_text"] for c in eco_cells}
        evm_results[eco] = {
            "population": compare_population(load_jsonl(r9_pop_path), eco_cells),
            "packet_40": compare_packet(r9_pkt_path, eco_map),
        }

    evm_80_total = evm_results["foundry"]["packet_40"]["total"] + evm_results["vyper"]["packet_40"]["total"]
    evm_80_ident = evm_results["foundry"]["packet_40"]["byte_identical"] + evm_results["vyper"]["packet_40"]["byte_identical"]
    all_ok = (
        sol_pop_cmp["identical"]
        and sol_packets["combined_162"]["all_identical"]
        and evm_results["foundry"]["population"]["identical"]
        and evm_results["foundry"]["packet_40"]["all_identical"]
        and evm_results["vyper"]["population"]["identical"]
        and evm_results["vyper"]["packet_40"]["all_identical"]
    )
    report = {
        "schema": "suspect.eval.r10-zero-regression/v1",
        "binary": binary,
        "binary_version": version,
        "solana": {
            "population": sol_pop_cmp,
            "packets": sol_packets,
        },
        "evm": {
            "foundry": evm_results["foundry"],
            "vyper": evm_results["vyper"],
            "combined_80": {
                "total": evm_80_total,
                "byte_identical": evm_80_ident,
                "all_identical": evm_80_ident == evm_80_total,
            },
        },
        "zero_regression_verified": all_ok,
    }
    out_path = Path(args.out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, indent=2))
    return 0 if all_ok else 1


def main():
    ap = argparse.ArgumentParser(description="R10 Move and CosmWasm packet generation and multi-ecosystem zero-regression verification")
    sub = ap.add_subparsers(dest="cmd", required=True)

    p_pkt = sub.add_parser("packets", help="Generate R10 Move and CosmWasm populations and locked 40-cell stratified packets")
    p_pkt.add_argument("--pins", default="data/public_map_pins.json")
    p_pkt.add_argument("--corpora", default="/workspace/suspect-r10/corpora")
    p_pkt.add_argument("--binary", default="/workspace/suspect-r10/r10-suspect")
    p_pkt.add_argument("--ecosystem", choices=["move", "cosmwasm", "both"], default="both")
    p_pkt.add_argument("--frontend", default="auto")
    p_pkt.add_argument("--seed", type=int, default=DEFAULT_SEED)
    p_pkt.add_argument("--per-stratum", type=int, default=10)
    p_pkt.add_argument("--label", default="r10")
    p_pkt.add_argument("--out", default="eval/r10")

    p_zr = sub.add_parser("zero-regression", help="Verify byte-identical zero-regression across 162 Solana cells and 80 R9 EVM cells")
    p_zr.add_argument("--pins", default="data/public_map_pins.json")
    p_zr.add_argument("--binary", default="/workspace/suspect-r10/r10-suspect")
    p_zr.add_argument("--solana-corpora", default="/workspace/suspect-r7/corpora")
    p_zr.add_argument("--evm-corpora", default="/workspace/suspect-r9/corpora")
    p_zr.add_argument("--r8-population", default="eval/r8/map_population_r8.jsonl")
    p_zr.add_argument("--r7-original", default="eval/r7/map_packet.jsonl")
    p_zr.add_argument("--r7-fresh", default="eval/r7/map_packet_fresh.jsonl")
    p_zr.add_argument("--r8-unseen", default="eval/r8/map_packet_unseen.jsonl")
    p_zr.add_argument("--r9-foundry-population", default="eval/r9/map_population_foundry_r9.jsonl")
    p_zr.add_argument("--r9-foundry-packet", default="eval/r9/map_packet_foundry.jsonl")
    p_zr.add_argument("--r9-vyper-population", default="eval/r9/map_population_vyper_r9.jsonl")
    p_zr.add_argument("--r9-vyper-packet", default="eval/r9/map_packet_vyper.jsonl")
    p_zr.add_argument("--out", default="eval/r10/zero_regression_r10.json")

    args = ap.parse_args()
    if args.cmd == "zero-regression":
        sys.exit(run_zero_regression(args))

    pins = json.loads(Path(args.pins).read_text(encoding="utf-8"))
    out_dir = Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)
    corpora = Path(args.corpora)
    summary = {}
    if args.ecosystem in ("move", "both"):
        fw = args.frontend if args.frontend != "auto" else "auto"
        summary["move"] = build_ecosystem("move", move_pins(pins), corpora, args.binary, fw, args.seed, args.per_stratum, out_dir, args.label)
    if args.ecosystem in ("cosmwasm", "both"):
        fw = args.frontend if args.frontend != "auto" else "auto"
        summary["cosmwasm"] = build_ecosystem("cosmwasm", cosmwasm_pins(pins), corpora, args.binary, fw, args.seed, args.per_stratum, out_dir, args.label)
    print(json.dumps({eco: {k: v for k, v in m.items() if k != "repos"} for eco, m in summary.items()}, indent=2))
    for eco, m in summary.items():
        for r in m["repos"]:
            print(eco, r["name"], r["commit"][:12], r["framework"], "cells", r["cells"], r["by_claim_type"])


if __name__ == "__main__":
    main()
