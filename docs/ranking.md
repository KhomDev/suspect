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

## Caps (review R1-8)

After sorting, the ranker applies a per-generator cap of `max(2, K/3)` and a
per-(generator, entry point) cap of 2. Capped hypotheses stay in the output with
`within_budget=false` and a `rank_position`; nothing is silently dropped. This
stops one generator (SX06 on a program with small write sets) from flooding the
top-K. The parked list is separate from `hypotheses` in `suspect.run/v1`.
