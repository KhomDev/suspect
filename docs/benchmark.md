# Benchmark

The recall benchmark is the measurement of record. It is preregistered in
`eval/PREREGISTRATION.md` (verdict criteria copied verbatim from the session
prompt §11, frozen before any round).

## Corpora

| Corpus | Language | Salt fixed | Units | Status |
|---|---|---|---|---|
| `eval/recall-sol-v1/` | Solana | yes | 0 | scaffold sealed; collection in progress |
| `eval/recall-evm-v1/` | Solidity | yes | 0 | scaffold sealed |

Splits are the fixed salted hash: `int(sha256((salt + '|' + unit_id))[:8],16) %
100` -> DEV 0-39, V1 40-59, V2 60-74, FINAL 75-99. `eval/tools/split.py`
recomputes them.

## Offline checks

- `eval/tools/split.py --self-test` passes.
- `eval/tools/gt_from_fix.py --self-test` passes (maps a fix diff to enclosing
  functions on a throwaway git repo).
- `eval/tools/fetch.py --check` passes for both corpora (0 units, 0 errors).

## Results

None yet. No round has been run. Every table below is **NOT RUN**, not zero:

| Round | Slice | Status |
|---|---|---|
| Round 0 (DEV smoke) | DEV + S | NOT RUN |
| Round 1 | V1 (Solana) | NOT RUN |
| Round 2 | V2 | NOT RUN |
| Final | FINAL | NOT RUN |

## Baselines

B1 (checklist), B2 (shuffled `suspect`), B3 (Radar/L3X; Slither/Aderyn): **NOT
RUN**. B3 tools are not installed on the build host; they belong in Linux CI.

## Verdict

Not measurable yet: FINAL has minimum-n requirements (Solana >= 50 units,
Solidity >= 80) that no collected corpus meets. The honest verdict is
**NOT YET**, with no number claimed.
