# Ranking (SX-R)

Round 1 uses hand-set weights committed here with a rationale. The score is a
deterministic function of the features a generator recorded; there is no ML at
runtime.

| Feature | Weight | Rationale |
|---|---|---|
| `sink_reach` | +2.0 | a hypothesis that reaches a value sink matters most |
| `sibling_strength` | +0.5 | a relation many siblings enforce is a strong signal (capped at 10) |
| `co_update_confidence` | +1.5 | a high-confidence co-update rule is strong |
| `git_prior` | +0.3 | (reserved; SX16 not yet wired) |
| `fork_prior` | +0.3 | (reserved; SX15 not yet wired) |
| `test_demote` | -1.0 | a test that pins the behaviour as intended pushes down |
| `dossier_demote` | -0.8 | a dossier exclusion or below-floor impact pushes down |
| `unknown_penalty` | -0.7 | an `Unknown` IR on the path pushes down |

Score is rounded to 6 decimal places so it is byte-stable in JSON. The ranked
list is sorted by score descending, then id ascending, a total order independent
of generation order. The default budget is K = 25; a run reports at K = 10, 25
and 50 in the benchmark harness.

Demotion never deletes a hypothesis: it lowers the score and moves the item down
or into the parked list (which is still printed).

# Caps (review R1-8)

After sorting, the ranker applies a per-generator cap of `max(2, K/3)` and a
per-(generator, entry point) cap of 2. Capped hypotheses stay in the output with
`within_budget=false` and a `rank_position`; nothing is silently dropped. This
stops one generator (SX06 on a program with small write sets) from flooding the
top-K. The parked list is separate from `hypotheses` in `suspect.run/v1`.

## R4: features with variance, and the measured tie share

R3 measured the ranking as flat: **48 of the top 50** hypotheses on the arena
tree scored `2.0`, so the order was the id tie-break (R3 review §1). The cause is
that every generator set `sink_reach = 1.0` and almost nothing else.

`rank::enrich` now computes two features from the IR, for every hypothesis, so
hypotheses from the same generator can differ:

| feature | weight | definition |
|---|---|---|
| `guard_count` | -0.25 | mean number of checks and bound relations on the accounts of the hypothesis' path. More checks ⇒ more likely deliberate ⇒ lower |
| `input_variance` | -0.05 | how many hypotheses in this program share the generator and mechanism. A shape that fires once is sharper |

Both are **demotions**: they reorder, and never delete or park a hypothesis.

Measured, in-sample, on `eval/recall-sol-v2/.corpus/sol-arena-franksol-140`
(`--experimental --budget 50`, same target for both binaries):

| statistic | before | after |
|---|---|---|
| top-25 largest single-score share | **23/25 = 92%** | **4/25 = 16%** |
| top-50 largest single-score share | 48/50 = 96% | 5/50 = 10% |
| distinct scores in the top 25 | 3 | **14** |

Other targets, after: squads-v4 3/21 (14.3%), target-07 4/25 (16%), panel
pooled 9/25 (36% → see `eval/results/panel-counts-r4-after.json`). Files:
`eval/results/rank-tie-r4.json`.

**What this does not show.** The weights are hand-set, not fitted. The redesign
memo's §3.3 fit (logistic regression on DEV + PLANT-TUNE with a committed seed
and script) is **not implemented**; with 16 DEV units it would be a 6-parameter
fit on 16 events. A lower tie share means the ranker *orders* by evidence rather
than by hash; it does not by itself mean the order is right — the DEV recall
number is the test of that, and it is 3/16 against B1 2/16.

## Reconciliation with `docs/benchmark.md`

`docs/benchmark.md` describes the ranking as "a learned score over features with
variance". That wording is wrong for this build. `src/rank.rs` scores each
hypothesis as a weighted sum with the hand-set `DEFAULT` weights above, plus the
two R4 demotion features `guard_count` and `input_variance`. No weights are
fitted or learned: the logistic fit named in the R4 section is not implemented.
The features have variance, which is what lowered the tie share; the weights
themselves are constants.
