#!/usr/bin/env python3
import argparse
import collections
import hashlib
import json
import random
from pathlib import Path

SEED = 2026122625
CLAIM_TYPES = ["binding", "unbound", "disagreement", "no_signer", "unknown"]
BASELINE_COMMIT = "55c4695d259bbe31f9695b6396b9a6a4377aad34"


def load_jsonl(path):
    return [json.loads(l) for l in Path(path).read_text(encoding="utf-8").splitlines() if l.strip()]


def read_excerpt(corpora, program, span, pad_before=6, pad_after=14):
    if not span:
        return None
    parts = span.rsplit(":", 1)
    if len(parts) != 2:
        return None
    rel_file, line_part = parts
    if "-" in line_part:
        s_str, e_str = line_part.split("-", 1)
        start, end = int(s_str), int(e_str)
    else:
        start = end = int(line_part)
    p = Path(corpora) / program / rel_file
    if not p.is_file():
        return None
    lines = p.read_text(encoding="utf-8", errors="replace").splitlines()
    lo = max(1, start - pad_before)
    hi = min(len(lines), end + pad_after)
    out = [f"{i:4d} | {lines[i - 1]}" for i in range(lo, hi + 1)]
    return f"{rel_file}:{lo}-{hi}", "\n".join(out)


def sample_25(pop, unseen_ids, rng):
    by_type = collections.defaultdict(list)
    for c in pop:
        by_type[c["claim_type"]].append(c)
    for ct in CLAIM_TYPES:
        # Prefer cells from the R8 unseen packet where available, deterministic tie-break by cell_id
        by_type[ct].sort(key=lambda c: (0 if c["cell_id"] in unseen_ids else 1, c["cell_id"]))
    avail = {ct: len(by_type[ct]) for ct in CLAIM_TYPES}
    quotas = {ct: min(5, avail[ct]) for ct in CLAIM_TYPES}
    rem = 25 - sum(quotas.values())
    while rem > 0:
        progressed = False
        for ct in CLAIM_TYPES:
            if rem > 0 and quotas[ct] < avail[ct]:
                quotas[ct] += 1
                rem -= 1
                progressed = True
        if not progressed:
            break
    chosen = []
    plan = {}
    for ct in CLAIM_TYPES:
        items = by_type[ct]
        target = quotas[ct]
        # Prefer unseen cells first for calibration overlap with R8 unseen packet
        unseen_items = [c for c in items if c["cell_id"] in unseen_ids]
        pool = unseen_items if len(unseen_items) >= target else items
        native = [c for c in pool if c["framework"] == "native"]
        anchor = [c for c in pool if c["framework"] == "anchor"]
        take_native = min(len(native), max(2, round(target * len(native) / len(pool)))) if native and pool else 0
        take_native = min(take_native, target)
        take_anchor = min(len(anchor), target - take_native)
        if take_native + take_anchor < target:
            take_native = min(len(native), target - take_anchor)
        picked = rng.sample(native, take_native) + rng.sample(anchor, take_anchor)
        plan[ct] = {"target": target, "native": take_native, "anchor": take_anchor, "from_unseen": sum(1 for c in picked if c["cell_id"] in unseen_ids)}
        chosen.extend(picked)
    order = {ct: i for i, ct in enumerate(CLAIM_TYPES)}
    chosen.sort(key=lambda c: (order[c["claim_type"]], c["framework"], c["program"], c["cell_id"]))
    return chosen, plan


def main():
    ap = argparse.ArgumentParser(description="Generate 25-cell blind human-auditor calibration packet")
    ap.add_argument("--corpora", default="/workspace/suspect-r7/corpora")
    ap.add_argument("--population", default="eval/r8/map_population_baseline.jsonl")
    ap.add_argument("--unseen", default="eval/r8/map_packet_unseen.jsonl")
    ap.add_argument("--out-md", default="eval/r8/human_calibration_packet.md")
    ap.add_argument("--out-sheet", default="eval/r8/human_calibration_sheet.jsonl")
    ap.add_argument("--seed", type=int, default=SEED)
    a = ap.parse_args()
    pop = load_jsonl(a.population)
    unseen = load_jsonl(a.unseen)
    unseen_ids = {c["cell_id"] for c in unseen}
    rng = random.Random(a.seed)
    chosen, plan = sample_25(pop, unseen_ids, rng)
    sheet_rows = []
    md_lines = [
        "# R8 Blind Human-Auditor Calibration Packet (25 Cells)",
        "",
        f"- Tool commit: `{BASELINE_COMMIT}`",
        f"- Sampling seed: `{a.seed}` (stratified across Anchor + Native and all 5 claim types)",
        "- Purpose: Independent human security-auditor calibration against AI readers (Amendment 11 section 3).",
        "- Blinding: This packet contains `suspect`'s emitted map claims and the corresponding Rust source excerpts ONLY. No AI verdicts, reader labels, or root causes are included.",
        "",
        "## Scoring Rubric",
        "",
        "For each cell (`calibration_index` 0..24), inspect the claim against the full Rust source at the pinned commit and record one verdict in `eval/r8/human_calibration_sheet.jsonl`:",
        "",
        "- `correct`: The claim accurately reflects the program's source code (account mutability/signer/constraints/guards/bindings for `binding`; genuinely no cross-account binding for `unbound`; both enforced and missing writer sides accurate for `disagreement`; instruction mutates/sinks state with no signer check for `no_signer`; call/receiver genuinely unresolved or ambiguous for `unknown`).",
        "- `incorrect`: The claim makes a factually false statement (wrong mutability/signer, misattributed constraint, fabricated line span, missed helper PDA check on an `unbound` account, or misnamed stdlib/trait method on an `unknown`).",
        "- `ambiguous`: The claim is syntactically true or defensible, but semantic equivalence (e.g., indirect signer seeds, `has_one` + stored seed, or conditional branch equality/inequality) makes a binary judgment unclear.",
        "",
        "For any non-`correct` verdict, set `root_cause` to one of: `frontend_gap`, `rendering`, `source_ambiguous`, `other`, and cite exact `file:line` evidence in `notes`.",
        "",
        "## Stratification Summary",
        "",
        "| Claim Type | Total | Anchor | Native |",
        "|---|---:|---:|---:|",
    ]
    for ct in CLAIM_TYPES:
        p = plan[ct]
        md_lines.append(f"| `{ct}` | {p['target']} | {p['anchor']} | {p['native']} |")
    md_lines.append("")
    for i, c in enumerate(chosen):
        sheet_rows.append({
            "schema": "suspect.eval.r8-human-calibration-sheet/v1",
            "calibration_index": i,
            "cell_id": c["cell_id"],
            "program": c["program"],
            "repo": c["repo"],
            "repo_commit": c["repo_commit"],
            "framework": c["framework"],
            "claim_type": c["claim_type"],
            "instruction": c["instruction"],
            "account": c["account"],
            "source_span": c["source_span"],
            "instruction_span": c["instruction_span"],
            "auditor_id": None,
            "verdict": None,
            "root_cause": None,
            "notes": "",
        })
        md_lines.append(f"---")
        md_lines.append(f"")
        md_lines.append(f"### Cell {i:02d} — `{c['claim_type']}` | `{c['program']}` ({c['framework']})")
        md_lines.append(f"")
        md_lines.append(f"- **Cell ID:** `{c['cell_id']}`")
        md_lines.append(f"- **Repo:** `{c['repo']}` @ `{c['repo_commit'][:12]}`")
        if c["instruction"]:
            md_lines.append(f"- **Instruction:** `{c['instruction']}` (`{c['instruction_span']}`)")
        if c["account"]:
            md_lines.append(f"- **Account:** `{c['account']}`")
        if c["source_span"]:
            md_lines.append(f"- **Reported Span:** `{c['source_span']}`")
        md_lines.append("")
        md_lines.append("**Claim under audit:**")
        md_lines.append("```text")
        md_lines.append(c["claim_text"])
        md_lines.append("```")
        ex = read_excerpt(a.corpora, c["program"], c["source_span"])
        if ex:
            hdr, body = ex
            md_lines.append("")
            md_lines.append(f"**Source Excerpt (`{hdr}`):**")
            md_lines.append("```rust")
            md_lines.append(body)
            md_lines.append("```")
        elif c["claim_type"] == "disagreement" and c.get("instruction_spans"):
            md_lines.append("")
            md_lines.append("**Referenced Instruction Spans:**")
            for ins_name, spans in sorted(c["instruction_spans"].items()):
                md_lines.append(f"- `{ins_name}`: {', '.join(f'`{s}`' for s in spans)}")
        md_lines.append("")
    Path(a.out_md).write_text("\n".join(md_lines) + "\n", encoding="utf-8")
    Path(a.out_sheet).write_text("\n".join(json.dumps(r, sort_keys=True) for r in sheet_rows) + "\n", encoding="utf-8")
    md_sha = hashlib.sha256(Path(a.out_md).read_bytes()).hexdigest()
    sheet_sha = hashlib.sha256(Path(a.out_sheet).read_bytes()).hexdigest()
    print(json.dumps({"sampled": len(chosen), "plan": plan, "md_sha256": md_sha, "sheet_sha256": sheet_sha}, indent=2))


if __name__ == "__main__":
    main()
