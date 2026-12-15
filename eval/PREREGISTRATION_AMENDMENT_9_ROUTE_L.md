# PREREGISTRATION AMENDMENT 9: Route L and `suspect confirm` (approved by KhomDev on 2026-12-15 via "go on with all"; merged before any measurement it governs)

Completes the Phase B path opened by Amendment 8 A8.6: D ≤ 1/13 under Route R, so Route L (LiteSVM/Mollusk from IDL plus binary) is built before any further Phase B measurement. This file is on `main` before any `confirm` run that it covers.

## A9.1 What is built (engineering, not a measurement)

1. A new `suspect confirm <hypothesis-id> --program <dir>` subcommand. Additive: it does not change `scan`, `map`, `falsify`, ranking, generators, matchers or finding output of existing commands.
2. A Route L harness builder that writes a local LiteSVM (or Mollusk) harness next to the result, from the program IR, the hypothesis and a program binary (`.so` or equivalent). Route R (repos' own tests) stays unimplemented in R6.
3. The harness gate from A8.3: a `confirmed` is allowed only when `realism-gate check` reports no error/warn from RG01-RG07 or RG19 and no error from any other rule. When realism-gate is not installed, the result is `unconfirmed` with reason `harness-gate-failed` and a note that the gate was unavailable; it is never promoted to `confirmed`.

## A9.2 Mechanisms Route L covers in R6

Route L emits a harness only for mechanisms it knows how to execute:

| mechanism | experiment |
|---|---|
| `initialisation` (SX08 pre-funded `init`) | control: call the init entry with an empty PDA; attack: send 1 lamport to the PDA, then call the same init. Predicted effect (confirmed): control succeeds and attack fails because the account already exists (griefing). Refuted: attack also succeeds, or fails with an explicit lamports constraint the program checked. |
| `account-revival` (SX08 close/re-init) | not built in R6: `unconfirmed` / `no-suitable-test`. |
| every other mechanism | `unconfirmed` / `no-suitable-test`. |

A mechanism not in the table is never guessed at. Expanding the table needs a new amendment.

## A9.3 Units, denominators, split, location

- **Fixture stratum (primary for the builder).** The committed twins `examples/sx08-lifecycle` (insecure) and `examples/sx08-lifecycle-fixed` (secure). n_fix = 2. Roles: fixtures, public, may be built and run on the box and in public CI.
- **DEV stratum (A8.2, secondary).** The 13 public-benchmark DEV units with `tests_run = true` in `eval/results/c0-exec-r6.json`. Deferred-live units are not run (A6.1). No V1/V2/FINAL/GATE/PLANT-TEST unit is opened.
- **Where.** Public CI and the orchestrator's box for fixtures and public-benchmark DEV units only. Never a live or private target.
- **Program binary.** Required for Route L. If the binary cannot be built at the pinned commit with the pinned toolchain, the unit is `unconfirmed` / `build-failed` or `toolchain-unavailable`.

## A9.4 Metrics

- **D_fix** = units among the 2 fixtures that reach `confirmed` or `refuted` / 2. Reported as a count (n < 5).
- **Polarity on fixtures** [Certain once measured]: insecure twin must be `confirmed` (or the builder is wrong); secure twin must be `refuted` (or the builder is wrong). Both must hold before any DEV `confirmed` is trusted.
- **D_dev** = (confirmed + refuted) / 13 on the A8.2 set, Wilson 95%. Same decision rule as A8.6: ≥ 30% keeps measuring on Route L; < 30% stops further Phase B measurement in R6 and reports the miss.
- **Confirmed count** on DEV: a count. Precision of `confirmed` needs a human reader (A6.4 / A8.4) and is reported **not measured**.
- **Refutation share** (secondary): among the K ≤ 25 hypotheses of each DEV unit that Route L can address (mechanism in A9.2), the share `refuted`. Units with 0 addressable hypotheses are excluded from this denominator and listed.
- **recall@5 confirmed-first** (secondary): re-rank each unit's hypothesis list with `confirmed` first, then `unconfirmed`, then `refuted` (docs/confirm.md §7), and count DEV hits at K=5 against B1. Prediction below.

## A9.5 Predictions (written before any confirm run)

- D_fix = 2/2 and polarity holds (insecure confirmed, secure refuted) [Likely].
- Of the 13 DEV units, at most 5 have any `initialisation` hypothesis Route L can address (from `dev-r5-v5.json` SX08 presence) [Guessing].
- D_dev is between 0/13 and 3/13 (0% to 23%) [Guessing]. The A8.6 30% bar is likely missed again.
- recall@5 confirmed-first equals the pre-confirm baseline (suspect 1, B1 0 on the 13) [Guessing], because confirmed results will be rare.
- 0 DEV `confirmed` survive a realism-gate install; if realism-gate is unavailable every would-be confirmed is `unconfirmed` / `harness-gate-failed` [Guessing].

## A9.6 Decision rules

1. If fixture polarity fails, stop: do not run DEV confirm; open a fix PR; re-measure fixtures under this amendment's same rules.
2. If D_dev ≥ 30%: keep Route L as the Phase B default; report numbers.
3. If D_dev < 30%: Phase B in R6 is complete as a miss; further confirm work needs a new amendment (more mechanisms, or Route R, or both).
4. Precision ≥ 80% with a human reader is reported not measured, never met.

## A9.7 What this amendment does not change

No rule, matcher, generator, ranking or finding behaviour of `suspect scan` or `suspect map`. `confirm` never says "vulnerable", "bug" or a severity. Private leads stay private.
