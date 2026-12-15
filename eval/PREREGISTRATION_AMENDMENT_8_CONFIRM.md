# PREREGISTRATION AMENDMENT 8: Phase B, `suspect confirm` (approved by KhomDev on 2026-12-15; merged in #14 before any Phase B run)

Completes the A6.5 placeholder of Amendment 6. It is committed before any
`suspect confirm` code runs on a DEV unit. Until this file is on `main`, no
Phase B number exists. Decisions marked **(operator)** are the defaults proposed
in `docs/confirm.md` section 9; KhomDev approved them unchanged on 2026-12-15.

## A8.1 Hypothesis

For the DEV units whose own test suite runs end to end in public CI (A1), a
generated experiment that reuses one of the repo's own tests with one account
substituted (Route R, `docs/confirm.md` section 4) reaches a decision
(`confirmed` or `refuted`) on at least 30% of those units.

## A8.2 Unit, denominator, split, location

- **Unit.** A DEV unit's ground-truth hypothesis: the hypothesis suspect ranks for
  the unit's labelled bug site, or, if suspect emits none there, the unit counts
  as `unconfirmed` with reason `no-checkable-effect`.
- **Denominator (operator).** The 13 public-benchmark DEV units with
  `tests_run = true` in `eval/results/c0-exec-r6.json`; n = 13. The 10
  deferred-live units are not run in R6 (A6.1: public runners only for public
  bugs; WSL is unavailable). The 2 infrastructure-failed A1 units are not added.
- **Split.** DEV only. No V1, V2, FINAL, GATE or PLANT-TEST unit is opened.
- **Where.** Public CI (A6.1). No live or private input is run, logged or committed.

## A8.3 Gate before `confirmed` (operator: definition of "harness-only finding")

A result may be `confirmed` only if `realism-gate check` on the generated
harness file reports:
- no `error` or `warn` finding from RG01-RG07 or RG19;
- no `error` finding from any other rule.
`note` findings are recorded and do not block. A harness that fails this is
`unconfirmed` with reason `harness-gate-failed`.

## A8.4 Metrics

- **D** = units with `confirmed` or `refuted` / 13, Wilson 95%. Strata with
  n < 5 are counts.
- `confirmed`, `refuted` and each `unconfirmed` reason, reported as counts.
- **Precision of `confirmed`** needs two readers with at least one human. A6.4
  contacts no human reader in R6, so it is reported as **not measured**. Two AI
  readers do not satisfy it; any AI reading is tagged `ai` and kept apart.
- **Refutation share** (secondary): with `--experimental`, of the K=25
  hypotheses per runnable unit, the share `refuted`, pooled and per unit.
- **recall@5** (secondary): ranking `confirmed` first vs B1 on the 13 units.

## A8.5 Predictions (written before any run)

- D is between 3/13 and 6/13 (23% to 46%) [Guessing]. Route R depends on a test
  that already reaches the instruction at the bug site; A1 shows only that some
  test runs, not which.
- 0 or 1 unit is `confirmed` [Guessing].
- recall@5 with `confirmed` first does not differ from B1 by more than one unit
  out of 13 [Guessing].

## A8.6 Decision rule

- D >= 30% (point estimate): Route R is kept as the default and Route L
  (LiteSVM/Mollusk from IDL plus binary) is built only for fixtures.
- D < 30%: Route L is built for the runnable units before any further Phase B
  measurement, under a new amendment.
- The prompt's precision target (>= 80% with a human reader) is reported as not
  measured, never as met.

## A8.7 What this amendment does not change

No rule, matcher, generator, ranking or finding behaviour of `suspect scan` or
`suspect map`. `confirm` is a new subcommand; its output never says
"vulnerable", "bug" or a severity.
