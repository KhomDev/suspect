# Panel construction precision - result (R1)

Sample: all 23 hypotheses the R1 binary emits on the 8-program Anchor panel
(fewer than 30 per generator). Seed `20261202` for the draw. Two independent
blinded AI readers (C and D), no rank, no generator id in the packet. These are
AI labels, not human labels.

| generator | n | real | rate | Wilson 95% | gate (lower >= 50%) |
|---|---|---|---|---|---|
| SX01 | 13 | 4 | 30.8% | [12.7%, 57.6%] | **FAIL** |
| SX02 | 1 | 1 | 100.0% | n<5: counts only | not enabled (n<5) |
| SX06 | 9 | 7 | 77.8% | [45.3%, 93.7%] | **FAIL** |

- Raw agreement: 18/20 on the original packet plus 3/3 on the delta.
- Cohen's kappa: **0.802** (n=20, 3 categories); delta 1.000 (n=3).
- Disagreements: two SX06 counts on one panel program. One reader said the
  counts are right; the other said the swap path writes the second field through
  a fee-update helper. The source shows the helper writes both fields and the
  swap path reaches it, so the second reader is right and **the count is wrong**.
  Counted as not-real (conservative). This is the known call-graph gap: a
  struct-literal argument and a nested `RefMut` chain lose the account mapping,
  so SX06 under-counts writers.

## Gate decision

Proposed gate (operator to confirm): a generator is enabled by default only if
the Wilson lower bound of its construction precision is >= 50%. On this sample:

- **SX01: OFF** (30.8%; 7 of 13 false positives are direction-dependent vault
  constraints the relation parser still misses).
- **SX02: counts only, not enabled** (n=1).
- **SX06: OFF** (77.8%, lower 45.3%; the two wrong counts are a real generator
  defect, not a labelling dispute).

No generator passes the gate. The scan still runs all three, prints their
numbers and marks the panel result; the default-enabled set is empty until a
later round fixes the call-graph and constraint gaps and re-samples.

## What the false positives are (class level)

- SX01: direction-dependent constraints (`if zero_for_one { vault0 == x } else
  { vault1 == x }`) and helper authorization (`is_allowed_to_update_*`) that the
  relation lattice does not normalise.
- SX06: co-update counts under-count writers because a helper receives a
  struct literal / `RefMut` chain and the account mapping is lost.
- SX02: the single item is a real shape; n=1 is not enough to enable it.

## R2 E4 note (2026-12-02)

The gate numbers above are the **R1 sample** (seed 20261202, milestone `9774d22`).
R2 E4 changed SX01 and SX06 output substantially (see `PANEL.md`, R2 E4):

- SX01: 13 -> 6 hypotheses on the same panel. All 9 previously labelled
  false-by-construction SX01 items are gone; 4 of the 5 labelled real items are
  retained (one is retained under a new id and does not appear in the id
  comparison). Two new items are unlabelled and likely false: an authority
  check that delegates to `require_*` methods defined in another crate, which
  the frontend cannot read.
- SX06: 9 -> 14 hypotheses; counts are now correct (a swap-path fee-update
  chain was previously lost): the fee-collection items read "5 of 6 writers"
  instead of "3 of 4". New pairs on epoch and liquidity fields are unlabelled.

This note does **not** replace a gate decision. The enable gate still uses the
R1 sample, all three generators stay `enabled: false`, and a fresh GATE-set
sample (Amendment 2 A2.6: at most 30 per generator, two blinded readers,
rotation after two decisions) is required before any R2 gate decision.
