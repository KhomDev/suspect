# PREREGISTRATION AMENDMENT 4

Committed 2026-12-02 on `s/integration`, **before any V1 use** and before any
PLANT-TEST read in R4. It amends `eval/PREREGISTRATION.md` (§11 thresholds,
verbatim and unchanged), `PREREGISTRATION_AMENDMENT_1.md` (M1.3 unsupported
units), `_AMENDMENT_2.md` (A2.1-A2.7) and `_AMENDMENT_3.md` (A3.1-A3.5). It
resolves R3-D5 (gt-unmapped) and R3-D6 (cap ambiguity), and the R4 research
question R4-R5.

The §11 thresholds are **not** changed. Nothing here moves a target.

## A4.1 `gt-unmapped` units stay misses in the primary number

A unit whose ground-truth span maps to no resolved instruction is a **miss in the
primary n**. It is also reported as its own `gt-unmapped` row, and the row is
labelled *not hittable by any run of this build*.

The reviewer recommended this (R3 review §3, R3-D5) and the research session
confirmed that all three spans are correct — the defect is the mapping, not the
data (`eval/recall-sol-v3/GT_UNMAPPED_RECHECK.md`). Excluding a unit because our
mapping cannot reach it would make the primary number easier by our own defect.

Consequences, stated now so they cannot be read as a later convenience:

| unit | why unmapped | status under A4.1 |
|---|---|---|
| `sol-arena-franksol-150` | two handler spans in a multi-program tree; the Anchor-v2 frontend gap was closed in R3 B1 but the mapping still does not resolve at this build | **miss in primary n**, own row |
| `sol-zenith-gmx-2503-m12` | GT is a library helper shared by most trading instructions; any call-graph mapping is broad | **`gt-shared-helper`**: excluded from the primary n as its own stratum, and reported beside it. A broad mapping would let one helper hit many instructions and inflate recall |
| `sol-zenith-gmx-2503-m19` | GT is a helper reachable from one instruction (`execute_glv_shift`) | **miss in primary n** at this build (the one-hop call-graph mapping is accepted in principle — A4.2 — but did not resolve it in this build) |

## A4.2 The mapping rule: a GT span maps through the call graph

A ground-truth span maps to an entry point when it overlaps, in order of
preference:

1. the entry point's own span, or an account span of its `#[derive(Accounts)]`;
2. any span in the entry point's resolved `handler_spans` (the functions the
   frontend walked from that instruction — a **one-hop-or-more call-graph
   mapping**, not a same-file heuristic);
3. the handler's own name, with the two guards already in `gt_instructions()`
   (a generic handler name must match the GT file).

A unit whose mapped set is **broad** — the GT function is a shared helper called
from more than three entry points — is `gt-shared-helper`, its own stratum,
excluded from the primary n. This is the only exclusion this amendment creates,
and it is defined by the caller count written down in the unit's record, not by
judgement after seeing a result.

## A4.3 The cluster cap: one cap, one denominator

**The cap is global, per language, on the *primary* unit set — the units that are
scored.** No cluster may exceed **30%** of primary Solana units or **25%** of
primary Solidity units (§11 verbatim). The denominator is the primary set: all
sealed units of the language, minus the strata that are already excluded from the
primary n (`gt-shared-helper`, and infrastructure rows that never count).

The same cap applies to the **DEV split** when DEV holds **20 or more** units.
Below 20 the DEV share is reported and not enforced, because a 30% cap over 16
units is 4.8 units and one added unit moves it by 6 points; enforcing it there
rewards removing units.

**Per-corpus shares are reported, never enforced.** R3-D6: `recall-sol-v3` is
14/16 gmx-zenith (87.5%) under a per-corpus reading, and 14/57 = 24.6% globally.
A corpus that is one audit archive is a **stratum**, not a sample: its units are
counted in the global cap and are never pooled into one claim with another
corpus' numbers. That rule is what `measure.py` already prints per corpus.

`eval/tools/fetch.py --check` implements exactly this: the global primary-unit
cap is an error, the DEV cap is an error only at DEV ≥ 20, and a per-corpus share
above the cap is printed as a `share` line, not an error. CI runs `--check` on
every sealed corpus.

## A4.4 A unit from an exposed repo is DEV (R4-R5)

`roles_check.py` rule 4 reads "no unit may come from a `TUNE` repo". R2-D3 reads
"a unit from an exposed repo moves to DEV and is recorded as burned". **R2-D3
governs**: rule 4 is restated as *no unit from a `TUNE` repo outside `DEV`*. The
three affected v4 units (`sol-m0ext-adv00`, `adv01`, `setfee`) stay, are `DEV`,
carry their exposure record, and are never in V1, V2 or FINAL.

The research session's recommendation (option (a)) is adopted. The check is not
weakened in any other way.

## A4.5 What this amendment does not do

- It does not open V1, V2 or FINAL. V1 remains closed this round: condition (a)
  is not met (see the R4 build report).
- It does not change any §11 threshold, any hit rule, or any generator's gate.
- It creates no new exclusion other than `gt-shared-helper`, whose definition is
  the caller count in A4.2.
