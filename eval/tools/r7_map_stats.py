#!/usr/bin/env python3
import argparse
import collections
import hashlib
import json
import math
from pathlib import Path

VERDICTS = ["correct", "incorrect", "ambiguous"]
Z = 1.959963984540054


def wilson(k, n):
    if n == 0:
        return None, None
    p = k / n
    denom = 1 + Z * Z / n
    centre = (p + Z * Z / (2 * n)) / denom
    half = Z * math.sqrt(p * (1 - p) / n + Z * Z / (4 * n * n)) / denom
    return round(centre - half, 4), round(centre + half, 4)


def kappa(pairs):
    n = len(pairs)
    if n == 0:
        return None
    agree = sum(1 for a, b in pairs if a == b) / n
    ca = collections.Counter(a for a, _ in pairs)
    cb = collections.Counter(b for _, b in pairs)
    pe = sum((ca[v] / n) * (cb[v] / n) for v in VERDICTS)
    if pe == 1:
        return 1.0 if agree == 1 else None
    return round((agree - pe) / (1 - pe), 4)


def load(path):
    return [json.loads(l) for l in Path(path).read_text().splitlines() if l.strip()]


def stratum_row(name, rows, command, artifact, kappa_value, extra=None):
    n = len(rows)
    strict = sum(1 for r in rows if r["verdict"] == "correct")
    lenient = sum(1 for r in rows if r["verdict"] in ("correct", "ambiguous"))
    lo, hi = wilson(strict, n)
    llo, lhi = wilson(lenient, n)
    row = {
        "schema": "suspect.eval.r7-metrics/v1",
        "commit": rows[0]["commit"] if rows else None,
        "command": command,
        "stratum": name,
        "numerator": strict,
        "denominator": n,
        "rate": round(strict / n, 4) if n else None,
        "wilson_95_low": lo,
        "wilson_95_high": hi,
        "kappa": kappa_value,
        "reader_kind": "ai",
        "reader_note": "AI readers, not human",
        "artifact": artifact,
        "counts": dict(collections.Counter(r["verdict"] for r in rows)),
        "lenient_numerator_correct_or_ambiguous": lenient,
        "lenient_rate": round(lenient / n, 4) if n else None,
        "lenient_wilson_95_low": llo,
        "lenient_wilson_95_high": lhi,
        "small_n": n < 5,
    }
    if extra:
        row.update(extra)
    return row


def main():
    ap = argparse.ArgumentParser(description="R7 map-cell accuracy statistics")
    ap.add_argument("--dir", default="eval/r7")
    ap.add_argument("--out", default="eval/r7/map_accuracy_baseline.json")
    a = ap.parse_args()
    d = Path(a.dir)
    packet_path = d / "map_packet.jsonl"
    digest = hashlib.sha256(packet_path.read_bytes()).hexdigest()
    recorded = (d / "map_packet.sha256").read_text().split()[0]
    if digest != recorded:
        raise SystemExit(f"packet sha mismatch: {digest} != {recorded}")
    ra = {r["cell_id"]: r for r in load(d / "labels_reader_a.jsonl")}
    rb = {r["cell_id"]: r for r in load(d / "labels_reader_b.jsonl")}
    adj = load(d / "labels_adjudicated.jsonl")
    ids = [r["cell_id"] for r in adj]
    if set(ids) != set(ra) or set(ids) != set(rb):
        raise SystemExit("label files do not cover the same cells")
    pairs = [(ra[i]["verdict"], rb[i]["verdict"]) for i in ids]
    k_all = kappa(pairs)
    agree = sum(1 for x, y in pairs if x == y)
    disagreements = [
        {"cell_id": i, "packet_index": ra[i]["packet_index"], "claim_type": ra[i]["claim_type"], "reader_a": ra[i]["verdict"], "reader_b": rb[i]["verdict"], "adjudicated": next(r["verdict"] for r in adj if r["cell_id"] == i)}
        for i in ids if ra[i]["verdict"] != rb[i]["verdict"]
    ]
    command = "python3 eval/tools/r7_map_stats.py --dir eval/r7 --out eval/r7/map_accuracy_baseline.json"
    artifact = "eval/r7/labels_adjudicated.jsonl"
    strata = [stratum_row("overall", adj, command, artifact, k_all)]
    for ct in ["binding", "unbound", "disagreement", "no_signer", "unknown"]:
        rows = [r for r in adj if r["claim_type"] == ct]
        kp = kappa([(ra[r["cell_id"]]["verdict"], rb[r["cell_id"]]["verdict"]) for r in rows])
        strata.append(stratum_row(f"claim_type:{ct}", rows, command, artifact, kp))
    for fw in ["anchor", "native"]:
        rows = [r for r in adj if r["framework"] == fw]
        kp = kappa([(ra[r["cell_id"]]["verdict"], rb[r["cell_id"]]["verdict"]) for r in rows])
        strata.append(stratum_row(f"framework:{fw}", rows, command, artifact, kp))
    for ct in ["binding", "unbound", "disagreement", "no_signer", "unknown"]:
        for fw in ["anchor", "native"]:
            rows = [r for r in adj if r["claim_type"] == ct and r["framework"] == fw]
            if rows:
                strata.append(stratum_row(f"claim_type:{ct}|framework:{fw}", rows, command, artifact, None))
    raw = {}
    for name, table in (("reader_a", ra), ("reader_b", rb)):
        rows = list(table.values())
        n = len(rows)
        c = sum(1 for r in rows if r["verdict"] == "correct")
        lo, hi = wilson(c, n)
        raw[name] = {"correct": c, "n": n, "rate": round(c / n, 4), "wilson_95_low": lo, "wilson_95_high": hi, "counts": dict(collections.Counter(r["verdict"] for r in rows))}
    root_causes = collections.Counter(r["root_cause"] for r in adj if r["verdict"] != "correct")
    overall = strata[0]
    gate = {
        "target": "overall accuracy >= 90% with Wilson 95% lower bound >= 80% (Amendment 11 section 3)",
        "strict_rate": overall["rate"],
        "strict_wilson_95_low": overall["wilson_95_low"],
        "strict_pass": overall["rate"] >= 0.9 and overall["wilson_95_low"] >= 0.8,
        "lenient_rate": overall["lenient_rate"],
        "lenient_wilson_95_low": overall["lenient_wilson_95_low"],
    }
    result = {
        "schema": "suspect.eval.r7-metrics-report/v1",
        "commit": adj[0]["commit"],
        "seed": 20261225,
        "packet_sha256": digest,
        "reader_kind": "ai",
        "reader_note": "AI readers, not human. Both readers are AI passes by the same R7 research agent: reader A judged from the source lines at the reported span, reader B from the full instruction, helper and Accounts-struct context. They are not independent human auditors.",
        "accuracy_definition": "strict = adjudicated correct / n; lenient = (correct + ambiguous) / n",
        "agreement": {
            "cohen_kappa_raw_before_adjudication": k_all,
            "observed_agreement": round(agree / len(pairs), 4),
            "cells": len(pairs),
            "disagreements": len(disagreements),
            "disagreement_list": disagreements,
            "confusion_reader_a_rows_reader_b_cols": {va: {vb: sum(1 for x, y in pairs if x == va and y == vb) for vb in VERDICTS} for va in VERDICTS},
        },
        "raw_reader_accuracy": raw,
        "precision_gate": gate,
        "root_causes_non_correct": dict(root_causes),
        "strata": strata,
    }
    Path(a.out).write_text(json.dumps(result, indent=2, sort_keys=True) + "\n")
    print(json.dumps({"overall": {k: overall[k] for k in ("numerator", "denominator", "rate", "wilson_95_low", "wilson_95_high", "lenient_rate", "counts")}, "kappa": k_all, "disagreements": len(disagreements), "gate": gate}, indent=1))
    for s in strata:
        print(s["stratum"], s["numerator"], "/", s["denominator"], s["rate"], s["wilson_95_low"], s["wilson_95_high"], "lenient", s["lenient_rate"], s["counts"])


if __name__ == "__main__":
    main()
