# PREREGISTRATION AMENDMENT 5

Committed 2026-12-02 on `s/build-r5`, **before any R5 measurement it governs**
(no DEV, PLANT-TUNE, GATE, V or FINAL number produced by R5 code exists at this
commit). It amends nothing in `eval/PREREGISTRATION.md` (§11 thresholds, verbatim
and unchanged) or in Amendments 1-4. The §11 verdict is **not** changed and is
**not** a round target.

## A5.0 Operator status of this amendment

The R5 build prompt (§2) asks the operator three questions at session start.
**No answer was available to this session**, so each is recorded as it was handled,
not as an approval:

| decision | status in this session | consequence |
|---|---|---|
| 2.1 where confirmation may run on live bug-bounty code | **not answered; treated as (c) "nowhere"** | confirmation runs only on fixtures, training repos and benchmark units; never on current live code |
| 2.2 accept the §7 targets as preregistered round targets | **not answered; the targets below are PROPOSED** | they are written down before measurement so the commit order is the evidence; the operator's acceptance line is still required for them to count as preregistered round targets |
| 2.3 merge to `main` and tag `v0.1.0` | **not answered; treated as NO** | nothing is merged to `main` or tagged; the hardening pass is prepared and stops before the merge |

## A5.1 R5 round targets (proposed under 2.2)

"Production" means `program_kind = production` and the production `TUNE`/`GATE`
programs.

| id | target | measured on |
|---|---|---|
| T1 | planted detection ≥ **60%**, and no-new-hypothesis ≤ 25%, for the operators whose class an implemented generator covers | production PLANT-TUNE (≥ 300 mutants from ≥ 4 production programs) |
| T2 | ≥ **3 generators pass** the 50% Wilson-lower-bound gate at their default point, two readers, kappa ≥ 0.6 | a fresh production GATE set, chosen by emission count |
| T3 | DEV recall@25 on the **production stratum** (n ≥ 15) beats B1 by ≥ 15 points, paired bootstrap lower bound > 0; overall DEV ≥ 35% | DEV, in-sample |
| T4 | **confirmed** hypotheses: two-reader precision ≥ 80%; confirmation rate ≥ 30% of DEV units with a runnable test | DEV runnable set and fixtures |
| T5 | default volume ≤ 1.0 hypotheses per kLOC on production TUNE, with T1 held | production TUNE |

A target for which the unit count is not reached is reported as **not measurable**
with the n that exists, never as met.

## A5.2 Confirmation statuses

`suspect confirm` records one of `confirmed`, `refuted`, `unconfirmed`:

- **confirmed**: the substituted/exercised run executed and the value or state
  change the hypothesis names happened (C1), or the exact-rational comparison
  shows the rounding direction favours the caller by more than one unit at
  realistic magnitudes (C2);
- **refuted**: the run executed and failed with a constraint or ownership error
  (the error code is recorded);
- **unconfirmed**: no suitable test, the build failed, the environment was not
  allowed (decision 2.1), or anything else. It is **never** upgraded to either
  of the other two.

A confirmation is an **executed fact, not a verdict**. It never carries a
severity, an exploitability score or a "vulnerable" label. Ranking: `confirmed`
first, `unconfirmed` next, `refuted` in a separate list.

## A5.3 The production stratum is the primary development metric

From R5 on, the primary DEV number is recall@25 on the **production stratum**
(`program_kind = production`), reported beside the all-DEV number and beside the
training-code stratum. Training code (the arena tree, CodeHawks First Flight)
is written to contain bugs in the shapes the rules look for, so a rise there is
not evidence of production strength. Every primary number is also reported with and
without the `gt-shared-helper` stratum (R4-D7), and with `gt-unmapped` as misses
(A4.1).

## A5.4 What may not be used for tuning

No R5 change may be chosen, tuned or stopped by looking at V1, V2, FINAL, any
production GATE set or PLANT-TEST data. GATE sets are scanned for **aggregate
emission counts only**, to be chosen by count (≥ 15 emissions of a candidate
generator). Error analysis on DEV is at class level only.

## A5.5 Stop rules (from the R5 prompt, recorded verbatim in effect)

- If, after Phase 1, T1 is under 30% on production PLANT-TUNE: write
  `SUSPECT_CEILING_R5.md` (which conjunct fails most, and whether it is a frontend
  limit or a model limit) and move effort to Phase 2.
- If C0 shows confirmation is infeasible for more than 70% of DEV units: report
  that, and keep C1 for fixtures and the runnable subset only.
- V1 opens only if T3 holds and the R4 §7 V1 conditions hold. FINAL stays closed
  until it holds ≥ 50 primary units.
