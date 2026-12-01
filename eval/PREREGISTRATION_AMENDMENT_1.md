# Preregistration Amendment 1

Written 2026-12-01, after the review `SUSPECT_REVIEW_AND_PLAN_2026-12-01.md` and
before any V1 run. It amends the measurement plan; it does **not** change the
§11 verdict thresholds, which stay verbatim in `eval/PREREGISTRATION.md`.

## M1.1 GT-to-instruction mapping (fixes review D7)

Ground-truth spans come from the fix diff or write-up. A GT span in a handler
file (`instructions/*.rs`) or an `Accounts` struct must map to the instruction
that reaches it, not only to the `#[program]` wrapper.

- A GT span maps to every instruction whose resolved call graph (R1-1) reaches
  it: the instruction's own span, its `handler_spans`, or any account field span
  of the `Accounts` struct it uses.
- A GT span whose enclosing function name equals an instruction name or the
  resolved handler's last path segment also maps to that instruction.
- The mapped set is what the location hit uses; an unmapped instruction cannot
  produce a location hit.

This rule is implemented in `eval/tools/measure.py::gt_instructions`.

## M1.2 Location overlap

A location hit is the hypothesis's `where` spans overlapping the GT span, or
the hypothesis's `entry_points` intersecting the mapped instruction set.
Evidence spans are included in `where` at emission time (generators put the
instruction span and every resolved handler span there), so the union is:

    hypothesis.where  ∪  instruction Accounts-struct span  (via the mapped set)

## M1.3 Strata

- **Framework advisories** (bugs in `anchor-lang` itself, not in a program) are a
  separate, non-primary stratum. They are reported but do not enter the primary
  Solana recall number.
- A unit in a framework the build does not support (currently native and
  Pinocchio) counts as a **miss** in the primary number and is also reported
  separately as "unsupported". Miss-as-miss is the honest choice; excluding it
  would inflate recall.

## M1.4 FINAL size

The split rule and salts are fixed by prompt §0.3 and were committed before
collection. Changing them now would re-split already-sealed units and break the
timestamped commitment.

**Decision: raise the Solana collection target to 200 non-S units**, not the
earlier 150. At the fixed 25% FINAL share that yields ~50 FINAL units, meeting
the §11 minimum (>= 50 from >= 4 clusters, no cluster > 30%). The original
30/15/15/40 option was rejected because it changes the committed split rule.
Existing units keep the splits they were sealed with.

The Solidity target is unchanged pending its own collection round.

## M1.5 Panel gate (prompt review §4.0; operator to confirm)

- A generator is enabled by default only if its **construction precision** on
  the real-code panel has a Wilson lower bound >= 50%.
- Construction precision is measured on a per-generator sample of up to 30
  hypotheses drawn with the committed seed `20261201`; two blinded AI readers
  label each "shape is real in code" or "false by construction". The numbers
  are AI labels, not human labels, and are reported as such.
- A generator below the gate stays off by default, with its number published.
  A generator with n < 5 is reported as counts only and is not enabled by
  default.

## M1.6 No tuning on sealed data

No V1/V2/FINAL unit has been inspected or run. The DEV dry run (M4) uses DEV
units only and is labelled in-sample. This amendment is committed before the
first V1 run; the commit order is the evidence.
