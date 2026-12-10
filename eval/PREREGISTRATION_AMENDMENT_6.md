# PREREGISTRATION AMENDMENT 6

Drafted 2026-12-10 on `r6/amendment-6`, **before any R6 measurement it governs**.
At this commit there is no R6 execution census, no `suspect confirm` result, no
MAP-PUBLIC golden and no R6 generator number. It amends nothing in
`eval/PREREGISTRATION.md` (§11 thresholds, verbatim and unchanged) or in
Amendments 1-5. The §11 verdict is **not** changed and is **not** a round target.

Only A6.0-A6.4 are fixed by this amendment. Phases B, C and D are **placeholders**
(A6.5-A6.7). Each must be completed by a later amendment committed before that
phase's first measurement. A placeholder is never a pre-registration.

## A6.0 Operator decisions recorded for R6

| # | decision | status |
|---|---|---|
| 1 | merge the R5 final-docs branch via PR | approved; prepared locally, not pushed |
| 2 | merge the R5 research branch via PR so the DEV 5/39 result reproduces from `main` | approved; prepared locally, not pushed |
| 3 | fix the CI mutants job so `main` can run the full 12-shard job | approved; prepared locally, not pushed |
| 4 | **where execution and confirmation may run** | answered; see A6.1 |
| 5 | Amendment 6 and later | approved (this file) |
| 6 | MAP-PUBLIC = public programs that are **not** live bounty targets, assigned before reading | answered; see A6.6 and `eval/repo_roles.json` |
| 7 | no human readers are contacted in R6; human ground truth comes from existing labels and public contest verdicts | answered; see A6.3, A6.4 |

The realism-gate 1.6.0 "removed" row stays at the committed **1 TP / 6 FP**. The
6 TP / 1 FP figure came from an unlabelled probe. It may replace the committed
figure only if the probe is re-labelled blind under a rule committed before the
re-labelling starts.

## A6.1 Where execution and confirmation may run (decision 4)

- **Public CI runners**: only public benchmark bugs, meaning units in this repo's
  benchmark whose bug, fix commit and report are already public, plus fixtures
  and MAP-PUBLIC programs.
- **Anything touching a live or private target** (a program in an ongoing bounty
  or engagement, or any private code): **WSL or the operator's own machine only**.
  It never runs on a public runner, and its inputs, logs, harnesses and results
  are never committed to this repository.
- A unit whose status is unclear is treated as live.
- R5's §2.1 handling ("nowhere") is superseded only to the extent of this rule.

## A6.2 Phase 0 checks (pass/fail, no statistics)

| id | check | pass condition |
|---|---|---|
| P0.1 | R5 final docs merged or closed with a reason | merge commit or closing note on `main` |
| P0.2 | README, `docs/benchmark.md` and the 0.1.0 release notes match the R5 ceiling report on every number | a scripted diff of every number with zero mismatches, committed |
| P0.3 | DEV 5/39 reproduces from `main` | re-running the committed DEV command from a `main` checkout, using only inventories in the repo, gives exactly 5/39 with the same unit ids. If it does not, the difference is reported and R5's 5/39 is labelled "not reproducible from main" |
| P0.4 | one complete mutants verdict on `main` | all 12 shards finish in `full` mode; every survivor is killed by a test or pinned with a reason |

## A6.3 Phase A1: execution census (fixed)

- **Hypothesis.** The R5 grep census (17 yes / 9 no / 13 unknown) overstates how many
  DEV units can run their own tests end to end.
- **Unit and denominator.** The 39 DEV units at their pinned commits; n = 39. No
  unit is dropped. A unit that cannot be fetched or built counts in the
  denominator as `builds = false`.
- **Split.** DEV only. No V1, V2, FINAL, GATE or PLANT-TEST unit is built, run or
  read in A1.
- **Where.** Public CI or WSL, per A6.1 (all DEV units are public benchmark bugs).
- **Recorded per unit.** `builds`, `tests_run`, `tests_pass`, wall time, toolchain
  (Solana/Anchor/Rust versions) and failure reason. Results go in
  `eval/results/c0-exec-r6.json`, next to the grep census.
- **Metric.** E = (units where at least one test runs end to end) / 39, with a
  Wilson 95% interval. `builds` and `tests_pass` are reported the same way.
- **Prediction (before running).** E is between 20% and 45%, and below the grep
  census "yes" share (17/39 = 43.6%).
- **Decision rule.** If E < 30% (point estimate), Phase B targets LiteSVM/Mollusk
  harnesses built from the IDL and program binary, not the repos' own tests.
  Otherwise Phase B may use the repos' own tests where they run. Both outcomes are
  reported. The rule is not re-tuned after seeing E.
- **Small strata.** Any stratum (e.g. production vs training, Anchor vs native) with
  n < 5 is reported as a count ("2 of 3"), never as a percentage or an interval.

## A6.4 Ground truth for R6 (decision 7)

No new human reader is recruited or contacted in R6. Human ground truth comes from:

1. **L19 labels.** One human reader's TP/FP labels on 15 realism-gate PoC
   flags. They cover **realism-gate only**, not `suspect`. They may be used for
   realism-gate precision statements and for checking the A2/B rule that a
   `confirmed` harness passes `realism-gate check`. They are never used as
   `suspect` hypothesis labels.
2. **Public contest verdicts.** Judged outcomes from public audit contests
   (valid, duplicate, invalid), used as labels only for units whose data role
   allows reading them:
   - DEV, TUNE, PLANT-TUNE: may be read and used.
   - GATE: may be read only in the GATE pass the existing amendments define.
   - V1, V2, FINAL, PLANT-TEST and any sealed set: **stay sealed**. Their verdicts
     are not looked up, joined or summarised before that set's own pre-registered
     unseal.
   - MAP-PUBLIC: no contest verdicts are expected; maps are checked against source
     (A6.6).
   - A verdict is a human label for "this finding was judged valid/invalid in that
     contest". It is not a label for a `suspect` hypothesis unless the hypothesis
     names the same root cause and location. That matching is itself a judgement,
     and it is listed below as needing a human.

**Still needs a human reader (not met in R6 by the sources above):**

- B: the two-reader precision of `confirmed` results, which needs at least one human.
- C2: map-cell accuracy and kappa on MAP-PUBLIC, which needs at least one human.
- D: the generator's 50% Wilson-lower-bound precision gate, which needs a human in
  the sample.
- Matching a contest verdict to a `suspect` hypothesis (same root cause and site).
- Any realism-gate 1.6.0 re-label (see A6.0).

Until a human reader is available, these are reported as **not measured** (with
model-reader numbers shown separately, if any, and labelled as such). They are
never reported as met.

## A6.5 Phase B: `suspect confirm` (PLACEHOLDER)

Hypothesis, metric, denominator (DEV units A1 found runnable), prediction and
decision rule to be fixed before the first `confirm` run. The prompt's targets
(decision on ≥ 30% of A1-runnable DEV units; `confirmed` two-reader precision
≥ 80% with at least one human) are carried forward as **proposed**. Wilson 95%
intervals; n < 5 as counts. Location rule A6.1 applies.

## A6.6 Phase C: MAP-PUBLIC (PLACEHOLDER, assignment fixed)

Fixed now: the MAP-PUBLIC role and its 10 programs are assigned in
`eval/repo_roles.json`, with pinned commits, chosen on public metadata only and
**before any source was read**. None is a live bounty target. Not fixed yet: the
seeded sample size of map cells, the cell types, the accuracy metric per cell
type, kappa, the prediction, and whether teaching or defunct code is accepted as
the prompt's "fixed or audited code". C2 needs a human reader (A6.4).

## A6.7 Phase D: one generator experiment (PLACEHOLDER)

The mechanism class, the PLANT-TUNE T1 prediction and the precision-cost
prediction are fixed before the first run. The class is chosen from the R5 miss
taxonomy. The PLANT-TEST run happens once, under a freeze. The generator stays
gated off unless it passes the 50% Wilson-lower-bound gate with a human reader in
the sample.

## A6.8 Reporting

Every rate is given with its numerator, denominator and Wilson 95% interval.
Strata with n < 5 are given as counts. A target whose n is not reached is reported
as **not measurable**, with the n that exists.
