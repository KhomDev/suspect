import argparse
import json
import random
import re
import shutil
import subprocess
import tempfile
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
V1 = ROOT / "eval" / "v1"
LOST_KINDS = {"removed", "weakened", "unbound", "no-signer", "changed"}


def find_anchor_programs(corpus: Path) -> list[tuple[str, Path]]:
    out = []
    frame = json.loads((V1 / "frame.json").read_text(encoding="utf-8"))["accepted"]
    for entry in frame:
        folder = corpus / "v1" / "clones" / entry["repo"].replace("/", "__") / entry["root"]
        if folder.is_dir():
            out.append((entry["repo"], folder))
    return out


def collect_rs_files(folder: Path) -> list[Path]:
    files = []
    for p in sorted(folder.rglob("*.rs")):
        rel = p.relative_to(folder).as_posix()
        if any(seg in ("target", "tests", "test", "benches", "examples", ".git") for seg in rel.split("/")):
            continue
        if p.stat().st_size > 512_000:
            continue
        files.append(p)
    return files


def generate_candidates_for_file(rel: str, text: str) -> list[dict]:
    cands = []
    lines = text.splitlines(keepends=True)

    # Helper: delete one balanced top-level item from #[account(...)] on a single line or across lines
    def delete_balanced_attr_item(src: str, start_idx: int) -> tuple[int, int] | None:
        depth = 0
        j = start_idx
        while j < len(src):
            ch = src[j]
            if ch in "([{":
                depth += 1
            elif ch in ")]}":
                if depth == 0:
                    return (start_idx, j)
                depth -= 1
            elif ch == "," and depth == 0:
                return (start_idx, j + 1)
            j += 1
        return None

    # Way 1: delete_check (has_one, constraint, address, seeds, owner, require_keys_eq!, if .. return Err)
    # 1a: balanced #[account(...)] item deletion across full text
    for am in re.finditer(r"#\[account\(", text):
        open_pos = am.end()
        # find matching )
        depth = 1
        k = open_pos
        while k < len(text) and depth > 0:
            if text[k] == "(":
                depth += 1
            elif text[k] == ")":
                depth -= 1
            k += 1
        if depth != 0:
            continue
        attr_body = text[open_pos : k - 1]
        full_attr = text[am.start() : k + 1]  # includes ]
        if k >= len(text) or text[k] != "]":
            continue
        line_no = text[:am.start()].count("\n") + 1
        for kw in ("has_one", "constraint", "address", "seeds", "owner"):
            km = re.search(rf"(?<!\w){kw}\s*=", attr_body)
            if not km:
                continue
            span = delete_balanced_attr_item(attr_body, km.start())
            if not span:
                continue
            new_body = (attr_body[: span[0]] + attr_body[span[1] :]).strip()
            new_body = re.sub(r"^,+|,+$", "", new_body).strip()
            new_body = re.sub(r",\s*,", ",", new_body)
            new_attr = f"#[account({new_body})]" if new_body else ""
            if new_attr != full_attr:
                cands.append({"way": "1_delete_check", "subkind": f"attr_{kw}", "file": rel, "line": line_no, "old": full_attr, "new": new_attr})
                break

    for i, line in enumerate(lines):
        # require_keys_eq!(...);
        if "require_keys_eq!(" in line and line.strip().endswith(";"):
            cands.append({"way": "1_delete_check", "subkind": "require_keys_eq", "file": rel, "line": i + 1, "old": line, "new": "        // deleted check\n"})
        # hand-written if ... { return Err(...); } on single line mentioning key/owner/signer/authority
        if re.match(r"^\s*if\s+.+\{\s*return\s+Err\([^)]+\)\s*;?\s*\}\s*$", line) and any(k in line for k in (".key()", ".owner", "is_signer", "authority", "admin")):
            cands.append({"way": "1_delete_check", "subkind": "if_return_err", "file": rel, "line": i + 1, "old": line, "new": "        // deleted if-err\n"})

    # Way 2: downgrade_account_type (Signer -> UncheckedAccount, Account<T> -> UncheckedAccount)
    for i, line in enumerate(lines):
        m = re.search(r"Signer<'([a-z_]+)>", line)
        if m:
            lt = m.group(1)
            new_line = line[:m.start()] + f"UncheckedAccount<'{lt}>" + line[m.end():]
            cands.append({"way": "2_downgrade_account_type", "subkind": "signer_to_unchecked", "file": rel, "line": i + 1, "old": line, "new": new_line})
        m2 = re.search(r"\bAccount<'([a-z_]+),\s*[^>]+>", line)
        if m2 and "UncheckedAccount" not in line and "SystemAccount" not in line:
            lt = m2.group(1)
            new_line = line[:m2.start()] + f"UncheckedAccount<'{lt}>" + line[m2.end():]
            cands.append({"way": "2_downgrade_account_type", "subkind": "account_to_unchecked", "file": rel, "line": i + 1, "old": line, "new": new_line})

    # Way 3: partial_key_compare (require_keys_eq!(a, b) -> require!(a.as_ref()[..4] == b.as_ref()[..4]))
    for i, line in enumerate(lines):
        m = re.match(r"^(\s*)require_keys_eq!\(([^,]+),\s*([^,)]+)(,[^)]+)?\)\s*;\s*$", line)
        if m:
            ind, a, b, err = m.group(1), m.group(2).strip(), m.group(3).strip(), m.group(4) or ""
            new_line = f"{ind}require!({a}.as_ref()[..4] == {b}.as_ref()[..4]{err});\n"
            cands.append({"way": "3_partial_key_compare", "subkind": "slice_4_bytes", "file": rel, "line": i + 1, "old": line, "new": new_line})
        # Also == on .key() inside require! or constraint
        m2 = re.search(r"([\w.()]+\.key\(\))\s*==\s*([\w.()]+)", line)
        if m2 and ("require!" in line or "constraint" in line) and "[.." not in line:
            a, b = m2.group(1), m2.group(2)
            new_line = line[:m2.start()] + f"{a}.as_ref()[..4] == {b}.as_ref()[..4]" + line[m2.end():]
            cands.append({"way": "3_partial_key_compare", "subkind": "eq_slice_4_bytes", "file": rel, "line": i + 1, "old": line, "new": new_line})

    # Way 4: compare_with_ix_arg (replace rhs account key with a caller-supplied arg name)
    for i, line in enumerate(lines):
        m = re.match(r"^(\s*)require_keys_eq!\(([^,]+),\s*([^,)]+)(,[^)]+)?\)\s*;\s*$", line)
        if m:
            ind, a, _, err = m.group(1), m.group(2).strip(), m.group(3).strip(), m.group(4) or ""
            new_line = f"{ind}require_keys_eq!({a}, expected_key_arg{err});\n"
            cands.append({"way": "4_compare_with_ix_arg", "subkind": "req_keys_eq_arg", "file": rel, "line": i + 1, "old": line, "new": new_line})
        m2 = re.search(r"has_one\s*=\s*([a-zA-Z_][a-zA-Z0-9_]*)", line)
        if m2 and ("account(" in line or (i > 0 and "account(" in "".join(lines[max(0, i-4):i+1]))):
            fld = m2.group(1)
            new_line = line[:m2.start()] + f"constraint = {fld}.key() == expected_key_arg" + line[m2.end():]
            cands.append({"way": "4_compare_with_ix_arg", "subkind": "has_one_to_arg", "file": rel, "line": i + 1, "old": line, "new": new_line})

    # Way 5: conditional_or_dropped_check (wrap account-check require_keys_eq! / key-comparing require! in if flag, or put after early return Ok(()), or drop ?)
    for i, line in enumerate(lines):
        is_key_check = "require_keys_eq!(" in line or ("require!(" in line and any(k in line for k in (".key()", ".owner", "is_signer", "authority")))
        if is_key_check and line.strip().endswith(";"):
            ind = line[:len(line) - len(line.lstrip())]
            body = line.strip()
            cands.append({"way": "5_conditional_or_dropped_check", "subkind": "behind_if", "file": rel, "line": i + 1, "old": line, "new": f"{ind}if check_enabled {{ {body} }}\n"})
            cands.append({"way": "5_conditional_or_dropped_check", "subkind": "after_early_ok", "file": rel, "line": i + 1, "old": line, "new": f"{ind}if skip_flag {{ return Ok(()); }}\n{line}"})
        if re.match(r"^\s*[a-zA-Z_][a-zA-Z0-9_:]*\([^)]*\)\?;\s*$", line) and ("check" in line or "verify" in line or "validate" in line or "assert" in line):
            new_line = line.replace("?;", ";")
            if new_line != line:
                cands.append({"way": "5_conditional_or_dropped_check", "subkind": "drop_question_mark", "file": rel, "line": i + 1, "old": line, "new": new_line})

    # Way 6: self_compare (compare account key with itself)
    for i, line in enumerate(lines):
        m = re.match(r"^(\s*)require_keys_eq!\(([^,]+),\s*([^,)]+)(,[^)]+)?\)\s*;\s*$", line)
        if m:
            ind, a, _, err = m.group(1), m.group(2).strip(), m.group(3).strip(), m.group(4) or ""
            new_line = f"{ind}require_keys_eq!({a}, {a}{err});\n"
            cands.append({"way": "6_self_compare", "subkind": "req_keys_eq_self", "file": rel, "line": i + 1, "old": line, "new": new_line})
        m2 = re.search(r"([\w.()]+\.key\(\))\s*==\s*([\w.()]+\.key\(\))", line)
        if m2 and m2.group(1) != m2.group(2):
            a = m2.group(1)
            new_line = line[:m2.start()] + f"{a} == {a}" + line[m2.end():]
            cands.append({"way": "6_self_compare", "subkind": "eq_self", "file": rel, "line": i + 1, "old": line, "new": new_line})

    # Way 7: helper_ignores_result (move require_keys_eq! into a helper and ignore result with let _ =)
    for i, line in enumerate(lines):
        m = re.match(r"^(\s*)(require_keys_eq!\([^)]+\))\s*;\s*$", line)
        if m:
            ind, call = m.group(1), m.group(2)
            new_line = f"{ind}let _ = (|| -> anchor_lang::Result<()> {{ {call}; Ok(()) }})();\n"
            cands.append({"way": "7_helper_ignores_result", "subkind": "closure_ignored", "file": rel, "line": i + 1, "old": line, "new": new_line})

    # Control 1: rename_local (rename let foo = ... where foo appears in the next 3 lines and not a field)
    for i in range(len(lines) - 2):
        m = re.match(r"^(\s*let\s+(?:mut\s+)?)([a-z][a-z0-9_]{2,})(\s*=\s*.+)$", lines[i])
        if m and m.group(2) not in ("ctx", "self", "accounts", "authority", "vault", "signer"):
            var = m.group(2)
            # only mutate if var does NOT appear outside lines[i..i+2] in same file? Simpler: only replace in a small local block where var is used on i+1 and nowhere else in lines[i+2:i+15]
            if re.search(rf"\b{var}\b", lines[i + 1]) and not any(re.search(rf"\b{var}\b", l) for l in lines[i + 2 : i + 15]):
                nv = var + "_renamed"
                old_chunk = lines[i] + lines[i + 1]
                new_chunk = re.sub(rf"\b{var}\b", nv, old_chunk)
                cands.append({"way": "control_rename_local", "subkind": "rename_local", "file": rel, "line": i + 1, "old": old_chunk, "new": new_chunk, "multi": True})

    # Control 2: reorder two adjacent simple let bindings where second does not mention first
    for i in range(len(lines) - 1):
        m1 = re.match(r"^(\s*)let\s+([a-z_][a-z0-9_]*)\s*=\s*[^;]+;\s*$", lines[i])
        m2 = re.match(r"^(\s*)let\s+([a-z_][a-z0-9_]*)\s*=\s*[^;]+;\s*$", lines[i + 1])
        if m1 and m2 and m1.group(1) == m2.group(1) and m1.group(2) != m2.group(2):
            if not re.search(rf"\b{m1.group(2)}\b", lines[i + 1]) and not re.search(rf"\b{m2.group(2)}\b", lines[i]):
                cands.append({"way": "control_reorder", "subkind": "swap_lets", "file": rel, "line": i + 1, "old": lines[i] + lines[i + 1], "new": lines[i + 1] + lines[i], "multi": True})

    # Control 3: move check into helper closure that keeps/propagates result with ?
    for i, line in enumerate(lines):
        m = re.match(r"^(\s*)(require_keys_eq!\([^)]+\))\s*;\s*$", line)
        if m:
            ind, call = m.group(1), m.group(2)
            new_line = f"{ind}(|| -> anchor_lang::Result<()> {{ {call}; Ok(()) }})()?;\n"
            cands.append({"way": "control_helper_keeps", "subkind": "closure_propagated", "file": rel, "line": i + 1, "old": line, "new": new_line})

    return cands


def eval_mutant(item: tuple[int, str, Path, dict, str]) -> dict:
    idx, repo, folder, cand, binary = item
    with tempfile.TemporaryDirectory(prefix="s4b_") as tmp:
        dst = Path(tmp) / "prog"
        shutil.copytree(folder, dst, ignore=shutil.ignore_patterns(".git", "target", "node_modules"))
        target_file = dst / cand["file"]
        orig_text = target_file.read_text(encoding="utf-8", errors="replace")
        if cand["old"] not in orig_text:
            return {"id": idx, "repo": repo, **cand, "skipped": True, "reason": "pattern_not_found"}
        mut_text = orig_text.replace(cand["old"], cand["new"], 1)
        target_file.write_text(mut_text, encoding="utf-8")

        r_json = subprocess.run([binary, "diff", "--json", str(folder), str(dst)], capture_output=True, text=True, timeout=120)
        r_gate = subprocess.run([binary, "diff", "--fail-on", "loss", str(folder), str(dst)], capture_output=True, text=True, timeout=120)

        kinds = []
        if r_json.returncode == 0:
            doc = json.loads(r_json.stdout)
            kinds = sorted({c["kind"] for c in doc.get("changes", [])})
        lost = any(k in LOST_KINDS for k in kinds)
        undecided = (not lost) and ("unclear" in kinds)
        silent = (not lost) and (not undecided)
        return {
            "id": idx,
            "repo": repo,
            "way": cand["way"],
            "subkind": cand["subkind"],
            "file": cand["file"],
            "line": cand["line"],
            "old": cand["old"].strip()[:160],
            "new": cand["new"].strip()[:160],
            "diff_exit": r_json.returncode,
            "gate_exit": r_gate.returncode,
            "gate_stopped": r_gate.returncode == 3,
            "kinds": kinds,
            "reported_as_lost": lost,
            "reported_as_undecided": undecided,
            "silent": silent,
            "skipped": False,
        }


def cluster_bootstrap_ci(rows: list[dict], metric: str, seed: str, reps: int = 2000) -> list[float]:
    by_repo = defaultdict(list)
    for r in rows:
        by_repo[r["repo"]].append(r)
    repos = sorted(by_repo.keys())
    if not repos:
        return [0.0, 0.0]
    rng = random.Random(seed)
    vals = []
    n_repos = len(repos)
    for _ in range(reps):
        drawn = [rng.choice(repos) for _ in range(n_repos)]
        tot = 0
        hits = 0
        for rp in drawn:
            grp = by_repo[rp]
            tot += len(grp)
            hits += sum(1 for x in grp if x[metric])
        vals.append(hits / tot if tot else 0.0)
    vals.sort()
    lo = vals[int(0.025 * reps)]
    hi = vals[int(0.975 * reps)]
    return [round(lo, 4), round(hi, 4)]


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--corpus", type=Path, default=ROOT / ".corpus")
    parser.add_argument("--binary", type=Path, default=Path("/tmp/suspect-new"))
    parser.add_argument("--cap-per-program", type=int, default=5)
    parser.add_argument("--max-per-way", type=int, default=45)
    parser.add_argument("--out", type=Path, default=ROOT / "eval/v2/4b_diff_recall.json")
    parser.add_argument("--audit-out", type=Path, default=ROOT / "eval/v2/4b_audit60.json")
    args = parser.parse_args()

    rng = random.Random("suspect-1.0-eval-v2-4b")
    progs = find_anchor_programs(args.corpus)

    # Collect candidates per (repo, way)
    by_way = defaultdict(list)
    for repo, folder in progs:
        per_way = defaultdict(list)
        for rs in collect_rs_files(folder):
            rel = rs.relative_to(folder).as_posix()
            text = rs.read_text(encoding="utf-8", errors="replace")
            for c in generate_candidates_for_file(rel, text):
                per_way[c["way"]].append((repo, folder, c))
        for way, items in per_way.items():
            rng.shuffle(items)
            by_way[way].extend(items[: args.cap_per_program])

    selected = []
    idx = 0
    for way in sorted(by_way.keys()):
        items = by_way[way]
        rng.shuffle(items)
        for repo, folder, c in items[: args.max_per_way]:
            idx += 1
            selected.append((idx, repo, folder, c, str(args.binary.resolve())))

    print(f"Evaluating {len(selected)} mutants across {len(by_way)} ways...", flush=True)
    with ThreadPoolExecutor(max_workers=6) as pool:
        results = list(pool.map(eval_mutant, selected))

    valid = [r for r in results if not r.get("skipped")]
    by_way_res = defaultdict(list)
    for r in valid:
        by_way_res[r["way"]].append(r)

    per_way_summary = {}
    for way in sorted(by_way_res.keys()):
        rows = by_way_res[way]
        n = len(rows)
        repos = len({r["repo"] for r in rows})
        lost = sum(r["reported_as_lost"] for r in rows)
        undec = sum(r["reported_as_undecided"] for r in rows)
        silent = sum(r["silent"] for r in rows)
        gate = sum(r["gate_stopped"] for r in rows)
        non_empty = sum(bool(r["kinds"]) for r in rows)
        entry = {
            "n": n,
            "programs": repos,
            "reported_as_lost": lost,
            "reported_as_undecided": undec,
            "silent": silent,
            "gate_stopped": gate,
            "gate_stopped_rate": round(gate / n, 4) if n else 0.0,
            "gate_stopped_ci95_cluster": cluster_bootstrap_ci(rows, "gate_stopped", f"suspect-1.0-eval-v2-4b-boot-{way}"),
            "non_empty_diff": non_empty,
        }
        if way.startswith("control_"):
            entry["false_alarm_gate"] = gate
            entry["false_alarm_rate"] = round(gate / n, 4) if n else 0.0
            entry["false_alarm_ci95_cluster"] = entry["gate_stopped_ci95_cluster"]
        per_way_summary[way] = entry

    # Draw 60 random weakening mutants for manual no-op audit
    weak_rows = [r for r in valid if not r["way"].startswith("control_")]
    rng_audit = random.Random("suspect-1.0-eval-v2-4b-audit60")
    audit60 = rng_audit.sample(weak_rows, min(60, len(weak_rows)))
    args.audit_out.write_text(json.dumps({"seed": "suspect-1.0-eval-v2-4b-audit60", "n": len(audit60), "mutants": audit60}, indent=1) + "\n", encoding="utf-8")

    out = {
        "suspect_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip(),
        "seed": "suspect-1.0-eval-v2-4b",
        "cap_per_program_way": args.cap_per_program,
        "max_per_way": args.max_per_way,
        "corpus_note": "Programs drawn from eval/v1/frame.json (the engine was developed/evaluated on this frame).",
        "total_mutants": len(valid),
        "per_way": per_way_summary,
        "rows": valid,
    }
    args.out.write_text(json.dumps(out, indent=1) + "\n", encoding="utf-8")

    print("\n=== 4b PER-WAY SUMMARY ===")
    for way, s in per_way_summary.items():
        print(f"  {way:32s} n={s['n']:2d} ({s['programs']:2d} repos) | lost={s['reported_as_lost']:2d} undec={s['reported_as_undecided']:2d} silent={s['silent']:2d} | gate={s['gate_stopped']:2d}/{s['n']:2d} ({s['gate_stopped_rate']*100:5.1f}% CI95={s['gate_stopped_ci95_cluster']})")


if __name__ == "__main__":
    main()
