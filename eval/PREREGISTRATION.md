# Preregistration - suspect recall benchmark

Committed before any measurement round it governs. The commit order is the
evidence (prompt §0.3). Any change to the verdict criteria below is forbidden
after this file is committed; they are copied verbatim from the session prompt
§11.

## Verdict criteria (verbatim from prompt §11; do not edit after sealing)

The operator accepted these thresholds on 2026-12-01. They are fixed: copy them
verbatim into the preregistration, and do not change them afterwards.

**Solana** (FINAL minimum: >= 50 units from >= 4 clusters, no cluster > 30%):

| Criterion | Requirement |
|---|---|
| Mechanism recall@25 | >= 40% point; Wilson lower bound >= 25% |
| Against B1 (checklist) at K = 25 | paired difference >= +15 points; bootstrap 95% interval excludes 0 |
| Against B2 (shuffled) at K = 25 | paired bootstrap interval excludes 0 (the ranker adds value) |
| Fix sensitivity | >= 60% point, Wilson lower bound >= 45% |
| Budget | median ranked list <= 25; hypotheses per kLOC reported |
| Coverage honesty | reported; a miss in an "examined" cell counts as a miss |

**Solidity** (FINAL minimum: >= 80 units from >= 5 clusters, no cluster > 25%):
the same rows, with recall@25 >= 35% point (lower bound >= 25%). B3 results are
reported but are not a pass condition.

**Engineering** (must all hold): CI green as in §10, coverage >= 85%, zero
unexplained mutants, weekly fuzz green, the three-tool integration green, the
offline and deterministic default, and no severity field anywhere in the output.

The verdict is one of:
- **USEFUL:** every row holds for Solana, and Solidity holds or is reported PARTIAL;
- **PARTIAL:** list the rows that hold and those that don't;
- **NOT YET:** Solana recall@25 or the B1 comparison misses.

Report the verdict with every number, its n, interval and bootstrap. Write the
dev-to-final gap: when in-sample recall rose but FINAL did not, that is the
headline.

## Per-round targets (plan; see §9 of the prompt)

- Round 0 (DEV smoke): SX-A0..A4, SX-V, SX01, SX02, SX06, SX-F text-only, and
  the renderers, on DEV and S-tier only. No held-out data.
- Round 1: all Anchor generators, SX-F full, SX-C, SX-R hand weights. Freeze,
  then measure on V1 (Solana).
- Round 2: native/Pinocchio, Solidity frontend and generators, SX15-SX18, SX-M,
  SX-L, optional fitted ranker. Freeze, then measure on V2.
- Final: freeze the final binary, write FINAL_PREREGISTRATION.md, open FINAL
  once and measure.

## Hit definitions (verbatim from prompt §8.1)

For a unit and a run's ranked list truncated at K:
- **Location hit:** some hypothesis's `where` or `entry_points` overlaps a
  `gt_spans` function or instruction.
- **Mechanism hit (primary):** a location hit whose `mechanism` equals the
  unit's mechanism, or maps to it through the committed vocabulary table.
- **Judged hit (secondary):** two blinded AI readers, shown the unit's
  confirmation text and one hypothesis at a time (in randomised order, without
  the rank), say whether that hypothesis describes the root cause. Report kappa.

## Metrics (prompt §8.2)

- Recall@K (mechanism hit; primary at K = 25), per language, per tier, per
  framework and per `gt_source` stratum.
- Budget: hypotheses per kLOC and the median ranked-list length per unit.
- Fix sensitivity: on units with a fix commit, run `suspect` at `fix_commit`;
  among the hypotheses that hit at `vuln_commit`, the share that disappear or
  drop out of the top K.
- Clean-program load: hypothesis count and the top-K list on the N-tier clean
  programs, read at the class level.
- Coverage honesty: the share of GT spans that fall in cells the run marked
  "not examined", reported separately.
- Generator attribution: which SX ids produced the hits.

## Baselines (prompt §8.3; pre-registered)

- **B1 Checklist baseline:** every (entry point x applicable mechanism class)
  pair, ordered by a fixed trivial rule (entry points by number of sinks
  reached, then file order). If `suspect` does not beat B1, the tool does not
  justify itself.
- **B2 Shuffled `suspect`:** the same hypothesis set in a seeded random order
  (isolates the ranker's value).
- **B3 Existing open tools, where they install and run in Linux CI:** Solana,
  Radar and L3X; Solidity, Slither and Aderyn. Map their output to the
  location/mechanism hit rule; record versions. A tool that cannot run is
  recorded as not run, with the reason, and never estimated.

## Label protocol (prompt §0.3)

- Ground truth comes from the source and the fix diff, not tool output.
- Where a human-style judgement is needed (mechanism class, whether a hypothesis
  matches a root cause), use two independent AI readers; the second is blind to
  the first and to the tool's rank. Report raw agreement and Cohen's kappa, and
  adjudicate with a written reason.
- Produce a blind human label packet for every FINAL sample, with a scorer. The
  orchestrator cannot produce human labels; every number that depends on AI
  labels says so.

## Analysis plan

- Every number is k/n with a Wilson 95% interval. Cells with n < 5 are counts
  only.
- Pooled numbers also get a source-clustered bootstrap (10,000 draws). Pairwise
  comparisons against B1/B2 use a paired, cluster bootstrap on the same units.
- Never pool numbers from different binaries or languages, nor in-sample with
  fresh numbers.
- Bootstrap seed: committed in `eval/tools/measure.py` and printed in every
  results file.

## Stopping rule (prompt §9.4)

There is no round after FINAL. If a validation round misses, at most one extra
round (V3) may be run, carved from FINAL only if FINAL still meets its minimum n
afterwards; preregister this before carving. If Round 1 shows `suspect` below B1
on V1 with the paired interval wholly below zero, stop building generators and
spend the rest of the session on error analysis at the class level.

## Data tiers

- DEV: free to read, label and tune on.
- VALIDATION V1, V2: each opened once, by one frozen binary, after one round of
  fixes.
- FINAL: opened exactly once, at the very end, by the final frozen binary.
- Split assignment: `int(sha256((salt + '|' + unit_id).encode()).hexdigest()[:8],
  16) % 100`: 0-39 DEV, 40-59 V1, 60-74 V2, 75-99 FINAL. Salts are fixed in
  `eval/recall-*/inventory.json` and were committed before collection ended.
