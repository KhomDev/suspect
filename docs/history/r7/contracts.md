# R7 Shared Contracts

All R7 worktrees (`s/r7-research`, `s/r7-eng`, `s/r7-test`) adhere to these schemas and the repo coding rules (no docstrings or doc comments in code, tests, or scripts).

## 1. Map-Cell Label Schema (`suspect.eval.mapcell-label/v1`)

Each line in a JSONL label file is one independently audited map claim:

```json
{
  "schema": "suspect.eval.mapcell-label/v1",
  "commit": "<git-sha>",
  "seed": 20261225,
  "program": "<repo-or-program-id>",
  "framework": "anchor | native",
  "instruction": "<instruction-name>",
  "account": "<account-name-or-null>",
  "claim_type": "binding | unbound | disagreement | no_signer | unknown",
  "claim_text": "<verbatim map claim>",
  "source_span": "<path:line>",
  "reader_id": "<reader-a | reader-b>",
  "reader_kind": "ai | human",
  "verdict": "correct | incorrect | ambiguous",
  "root_cause": "none | frontend_gap | relation_norm | implicit_check | rendering | source_ambiguous",
  "evidence": "<short verbatim source quote or line reference>"
}
```

## 2. R7 Metrics Schema (`suspect.eval.r7-metrics/v1`)

```json
{
  "schema": "suspect.eval.r7-metrics/v1",
  "commit": "<git-sha>",
  "command": "<exact reproducible command>",
  "stratum": "<claim_type or framework or overall>",
  "numerator": 0,
  "denominator": 0,
  "rate": 0.0,
  "wilson_95_low": 0.0,
  "wilson_95_high": 0.0,
  "kappa": null,
  "reader_kind": "ai | human",
  "artifact": "<relative path>"
}
```

## 3. Code, Schema, and Invariant Rules

- `suspect.map/v1` JSON schema changes must be **additive only** (no removed or renamed fields).
- Every unresolved construct remains an explicit `Unknown(reason)` — never silently dropped.
- Determinism: two runs on identical inputs must produce byte-identical text, JSON, and SARIF output.
- No verdict vocabulary: `map` (text, JSON, SARIF) emits `note`-level structural facts only, never severity ratings or vulnerability verdicts.
- Agents-first code rule (`AGENTS.md`): zero docstrings or doc comments (`///`, `//!`, Python `"""..."""`) in new or edited code, tests, and scripts.
- Sealed splits (`V1`, `V2`, `FINAL`) must never be opened or read. `python3 eval/tools/contamination_check.py` must return 0 errors.
