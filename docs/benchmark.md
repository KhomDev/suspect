# Benchmark

The recall benchmark is the measurement of record. It is preregistered in
`eval/PREREGISTRATION.md` (verdict criteria copied verbatim from the session
prompt §11, frozen before any round) and amended by
`eval/PREREGISTRATION_AMENDMENT_1.md` before any V1 run.

## Corpora

| Corpus | Language | Salt fixed | Units | Status |
|---|---|---|---|---|
| `eval/recall-sol-v1/` | Solana | yes | 15 (3 DEV, 3 V1, 5 V2, 4 FINAL) | 12 sealed as pins+hashes; 3 DEV readable |
| `eval/recall-evm-v1/` | Solidity | yes | 0 | scaffold sealed |

Splits are the fixed salted hash: `int(sha256((salt + '|' + unit_id))[:8],16) %
100` -> DEV 0-39, V1 40-59, V2 60-74, FINAL 75-99. `eval/tools/split.py`
recomputes them. Sealed VALIDATION/FINAL units are committed as ids, pins, tree
hashes, split and cluster only; their mechanism/gt_spans/confirmation live in a
private labels file until the slice opens (prompt §3.4 step 6).

The Solana total target is **200** units (Amendment 1.4), so the fixed 25%
FINAL share yields ~50 units, meeting the §11 FINAL minimum.

## Offline checks

- `eval/tools/split.py --self-test` passes.
- `eval/tools/gt_from_fix.py --self-test` passes.
- `eval/tools/fetch.py --check` passes: 15 units, 0 errors, tree hashes verified
  against the local clones.
- `eval/tools/contamination_check.py --root .` passes: no panel/benchmark repo
  overlap, no sealed unit id or private-label reference under `src/`, `examples/`
  or `tests/`.
- `eval/tools/measure.py --check` passes on the committed S-tier pair
  (`examples/vault-anchor` vs its fixed twin).

## Results

### M4 DEV dry run (in-sample; 2026-12-01)

`eval/results/dev-dry-run.json`. DEV units only; n = 2 Anchor units (the third
DEV unit is native Metaplex and is reported unsupported). n < 5, so these are
counts only, no Wilson interval.

| Metric @ K=25 | k/n | Rate |
|---|---|---|
| `suspect` mechanism recall | 0/2 | 0.0% |
| B1 checklist | 1/2 | 50.0% |
| B2 shuffled `suspect` | 0/2 | 0.0% |

`sol-sherlock-orderly-1` (missing `deposit_token` validation) and
`sol-sherlock-orderly-4` (rate-limiter control) are both missed. The
unsupported native unit counts as a miss in the primary number under Amendment
1.3 and is listed separately, so the all-DEV count is 0/3.

**This is below B1 in-sample.** Per the review's M4 stopping rule, no V1 slice
is opened and no new generator (SX03-SX20) is started this round. The result is
the headline, not a reason to tune against the DEV labels.

### Panel (DEV only, construction, not recall)

`eval/panel/PANEL.md`. Eight public Anchor programs, 434 entry points:

| | before R1 (`c60114f`) | after R1 |
|---|---|---|
| body-resolved entry points | 2 (0.5%) | 434 (100%) |
| accounts classified `Other` | 21.1% | 0.0% |
| entry points with writes / sinks | 0 / 0 | 273 / 200 |
| hypotheses | 1872 | 23 |
| cells not examined | 1.4% | 14.1% |

The panel carries no ground truth and is never a recall number. The
construction-precision sample (up to 30 per generator, seed `20261201`, two
blinded AI readers) is in `_orchestration/private/suspect/panel-precision/`.

### Rounds

| Round | Slice | Status |
|---|---|---|
| Round 0 (DEV smoke) | DEV + S | RUN: see M4 above (below B1) |
| Round 1 | V1 (Solana) | NOT RUN — blocked by the M4 stopping rule |
| Round 2 | V2 | NOT RUN |
| Final | FINAL | NOT RUN |

## Baselines

B1 is implemented in `eval/tools/measure.py` and ran on DEV. B2 is implemented
and ran on DEV. B3 (Radar/L3X; Slither/Aderyn) is **NOT RUN**: the tools are not
installed on this host and belong in Linux CI.

## Verdict

**NOT YET.** No V1/V2/FINAL round has run; the FINAL minimum (50 Solana units)
is not met, and the in-sample DEV dry run misses B1. No recall number is
claimed.
