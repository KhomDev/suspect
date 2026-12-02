# Benchmark

The recall benchmark is the measurement of record. It is preregistered in
`eval/PREREGISTRATION.md` (verdict criteria copied verbatim from the session
prompt §11, frozen before any round) and amended by
`eval/PREREGISTRATION_AMENDMENT_1.md` before any V1 run.

## Corpora

| Corpus | Language | Salt fixed | Units | Status |
|---|---|---|---|---|
| `eval/recall-sol-v1/` | Solana | yes | 15 (3 DEV, 3 V1, 5 V2, 4 FINAL) | 12 sealed as pins+hashes; 3 DEV readable |
| `eval/recall-sol-v2/` | Solana | yes | 26 (8 DEV, 6 V1, 1 V2, 11 FINAL) | 18 sealed; 8 DEV readable; 6 clusters, max 26.9%; 24 units are the late-sealed stratum (`eval/late_sealed_declaration.md`) |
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

### M4 DEV dry run, corrected (in-sample; 2026-12-01, harness fix R2 E0)

`eval/results/dev-dry-run.json`. DEV units only; n = 3, because the unsupported
native unit now counts as a miss in the primary number (Amendment 1 M1.3) and
is also listed separately. n < 5, so these are counts only, no Wilson interval.

| Metric @ K=25 | k/n | Rate |
|---|---|---|
| `suspect` mechanism recall | 0/3 | 0.0% |
| B1 checklist | 1/3 | 33.3% |
| B2 shuffled `suspect` | 0/3 | 0.0% |

`sol-sherlock-orderly-1` (missing `deposit_token` validation) and
`sol-sherlock-orderly-4` (rate-limiter control) are both missed; the native
Metaplex unit is unsupported and counts as a miss. B1's single hit is at rank
25. **This is below B1 in-sample.** No V1 slice is opened from this number.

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

### Panel, R2 E4 (in-sample; 2026-12-02)

Same eight Anchor programs (194k LOC), measured with the R2 E4 binary in
`eval/panel/PANEL.md`. This is DEV/TUNE data, not a recall number.

| generator | R1 | R2 E4 | note |
|---|---|---|---|
| SX01 | 13 | 6 | all 9 previously labelled false items gone; the 5 labelled real items are retained (one under a new id) |
| SX02 | 1 | 1 | unchanged |
| SX06 | 9 | 14 | counts corrected (a swap `update_fee` chain was lost before); five new unlabelled pairs |
| total | 23 | 21 | 0.1 per kLOC |

The five new SX06 pairs and the two new SX01 items of the
authorisation-through-another-account's-field class have **not** been labelled.
The R1 gate numbers in `data/generator_gate.json` are therefore still the only
gate decisions; a fresh GATE-set sample is required (Amendment 2 A2.6). All
three generators stay gated off by default.

### Implemented-generator ceiling (DEV, in-sample)

Share of DEV units whose mechanism equals, or maps one step to, a mechanism an
implemented generator emits: **7/11 = 63.6%** (SX01 account-relation-unchecked,
SX02 account-owner-unchecked and pda-noncanonical-bump, SX06 accounting-desync).
This bounds mechanism-class coverage only; it is not recall. The four
non-emittable DEV classes are rounding-precision, account-mutability,
initialisation and the native signer-missing unit.

### Planted bugs (PLANT-TUNE, secondary, never recall)

`eval/results/plant-tune-squads.json`; public manifest
`eval/planted/plant-tune-squads.json`. 218 single-edit mutants in the TUNE
Squads v4 program (8 Solana operators, structural parse check, hash dedupe).

| slice | n | detections | no new hypothesis |
|---|---|---|---|
| SX01-relevant (`drop_has_one`, `drop_require_keys_eq`, `drop_close`) | 29 | 1 (3.4%, SX02) | 28/29 |
| first 40 by file order | 40 | 0 | 40/40 |

The pre-E4 binary scores the identical 1/29 on the same mutants, so the R2
precision changes did not lower planted detection on this slice. This measures
detection of removed protections, never real-bug recall, and never enters the
section 11 verdict. PLANT-TEST was not generated or read.

### R5: production code (in-sample; 2026-12-02)

Everything here is DEV or TUNE data, never held out. V1, V2, FINAL, GATE and PLANT-TEST were not used.

- **DEV recall@25, pooled n=39** (`eval/results/dev-r5-v5.json`): suspect 5/39 (12.8%), B1 6/39 (15.4%), B2 3/39 (7.7%).
  The 13 `recall-sol-v5` DEV units (six `gamma-swap` units forced DEV by lineage) are all production code and share three
  trees: six units cannot be read as six independent trials. Production stratum: suspect 0/17, B1 3/17.
  Six pooled units are `gt-unmapped`.
- **Planted mutants on production code** (`eval/results/plant-tune-r5-baseline-e2.json`, 320 mutants, 8 programs, 18 operators):
  10/320 detected (3.1%). Seven R5 operators (address, token authority and mint, `require_keys_eq!`, CPI authority swap, boxed
  account, `AccountLoader`) have positive and negative fixtures (`eval/tools/plant.py --self-test`).
- **E2/E3**: CPI callee contracts (`data/cpi_contracts.json`, `tests/cpi_callee.rs`) and field-binding provenance
  (`tests/e3_bindings.rs`) change the *map* (63 public programs re-pinned in `data/public_map_pins.json`) and the panel
  emission by zero (498 before and after).
- **GATE candidates** (`eval/results/gate-candidates-emission-r5.json`): ten fresh production programs, 97 kLOC. Default
  emission 0 (all generators gated off). `--experimental`: 182 hypotheses (SX08 102, SX02 59, SX07 8, SX22 4, SX21 4, SX01 3,
  SX06 2). Only SX08 and SX02 reach a 30-item sample; no five-generator gate set exists, so the T2 target (three generators
  clearing the gate) cannot be met on this set. Counts only; no hypothesis text was read.
- **Labeller construction check** (`eval/results/packet-construction-r5.md`): 22/24 packets read as constructed
  (vuln side 10/12 real-shape, fix side 12/12 false-by-construction). One reader, no kappa.
- Ceiling analysis: `SUSPECT_CEILING_R5.md`.

**Erratum (R5).** R5 added the public label fields `mechanism` and `confirmation` to the 10 `recall-sol-v4` DEV units that
lacked them (DEV labels are readable by rule). The change is additive: no unit, pin, tree hash, ground-truth span or split
was changed, and no sealed unit carries either field. `gamma-swap` stays forced DEV (a fork of a forced-DEV repo);
the salted hash is kept in `split_by_hash`.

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
