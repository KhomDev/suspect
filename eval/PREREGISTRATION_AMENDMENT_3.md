# Preregistration Amendment 3

Written 2026-12-02 (Round R3), after the R2 review `SUSPECT_REVIEW_R2_2026-12-02.md`
and before the R3 measurements it governs. It amends the measurement plan. It
does **not** change the §11 verdict thresholds, which stay verbatim in
`eval/PREREGISTRATION.md` (§11 is copied in A3.8 for convenience).

Operator decisions already on record (R2 §2): "yes to all three, 50% gate
confirmed" — the gate is a Wilson lower bound ≥ 50% on the gate set; late-sealed
units count in the §11 primary number and are reported as their own stratum;
hypothesis text from runs on live code is private and never pushed.

## A3.0 Commit order and what this amendment governs

This file is committed before: the corrected DEV dry run (`eval/results/dev-dry-run.json`),
the PLANT-TUNE sweep and operating-point choice, the first fresh GATE decision of
R3, and every later V1, V2, FINAL or PLANT-TEST run. The commit order is the
evidence.

One run precedent is recorded rather than hidden: the R3 build session executed
a first DEV dry run with the corrected `measure.py` a few minutes before this
file was committed. It is DEV-only (in-sample, freely tunable by rule, prompt
§0.3), no V1, V2, FINAL or PLANT-TEST data was touched, and the committed
`eval/results/dev-dry-run.json` is re-run **after** this commit so that the
committed number is governed by A3.1-A3.4.

## A3.1 Vocabulary after the seal (review R2-D1)

**Rule.** Mechanism hits for every **V1, V2 and FINAL** unit in
`eval/recall-sol-v2` (and any later corpus) are scored with the vocabulary
**as of `b6a1cf9`**, the last commit before the R2 collection round began. The
reason is that `vocab/mechanisms.yaml` gained `account-mutability` and
`stale-state` in `cc7b391`, after the late-sealed units were read; `maps_to`
decides mechanism hits, so a label-driven vocabulary change must not change how
a sealed unit is scored.

- A unit whose sealed label is not in the `b6a1cf9` vocabulary is **relabelled**
  from its confirmation text by two blinded readers who see only that
  vocabulary, and the relabelled value is what the private labels file supplies.
  Cohen's kappa is reported with the labels.
- **DEV units may use the current vocabulary.** They are in-sample by rule.
- **Implementation:** `eval/tools/measure.py --vocab-at <commit>` reads the
  vocabulary from `git show <commit>:vocab/mechanisms.yaml`. The result file
  records the commit in its `vocab` field. A self-test covers both parse paths
  (`_synthetic_vocab_fixtures`): the current vocabulary maps
  `account-mutability` to `access-control`, the `b6a1cf9` vocabulary does not
  contain it at all.
- A hypothesis whose mechanism is not in the scoring vocabulary never matches a
  sealed unit. That is conservative in the direction of fewer hits, and the
  generator attribution row shows it.

The late-sealed declaration's sentence "no vocabulary change was written after
reading any of these units" was false; the erratum at its end records the fact
and this clause. The declaration is not rewritten.

## A3.2 `gt-unmapped` status (review R2-D5)

A unit whose GT span maps to no resolved instruction (`mapped_instructions` is
empty) cannot produce a location hit in any run. It gets the status
`gt-unmapped`, **counts as a miss in the primary n**, and is listed as its own
row (`summary.cells["gt-unmapped"]`, `summary.gt_unmapped`) so the frontend gap
stays visible. It is never silently excluded, and it is never counted as a
clean pass. A unit that was never fetched remains the only excluded status
(infrastructure failure). A self-test covers the row.

The R2-D5 unit is `sol-arena-franksol-150`; the cause is the Anchor-v2 frontend
gap (R2-D7), fixed in R3 B1. If B1 fixes it, the status is `ok` again and the
unit is scored normally.

## A3.3 Several inventories, per corpus and pooled (review R2-D6)

`measure.py` accepts `--inventory` and `--corpus` more than once and reports
**per corpus** (`per_corpus.<corpus_id>`) and **pooled** (`unit_rows`,
`summary`). A claim names the corpus it comes from. Pooling across corpora is
allowed only for Solana Anchor in-sample DEV numbers, and the per-corpus rows
are printed next to it. The R2 report's ceiling claim used 11 DEV units while
its recall number used 3; from R3 on the recall number covers every DEV unit in
every Solana corpus (n = 11 today), and any subset is reported as a subset.

## A3.4 Shape-level ceiling replaces the class-level ceiling (DEV only)

The R2 "implemented-generator ceiling" of 63.6% counted a unit as reachable
whenever an implemented generator's *class* matched the unit's mechanism. That
overstates reach: a unit can carry a class no generator's *shape* can express
(e.g. a wrong key written into a dedupe set: no constraint is missing, so SX01
and SX02 cannot see it). R3 reports the **shape-level ceiling**: the share of
DEV units whose actual code shape some implemented generator's rule expresses.
The per-unit reason is in `eval/results/dev-miss-taxonomy.md` with one of:
`frontend`, `no-generator`, `rule-too-strict`, `rank`, `gt-unmapped`,
`unsupported`. DEV only; it is not a recall number and never enters §11.

## A3.5 Operating points (B2.4)

Every generator has two named operating points, recorded in
`data/operating_points.json`:

- **`experimental`** — the setting the §11 verdict measures (Amendment 2 A2.1).
  It maximises PLANT-TUNE detection subject to (a) TUNE construction precision
  ≥ 30% point estimate and (b) the per-program budget (≤ 25 ranked hypotheses
  per program; the rest are marked beyond budget).
- **`default`** — the setting a GATE sample must pass: Wilson lower bound of
  construction precision ≥ 50%. A generator is default-enabled only at this
  point, and only after a fresh GATE decision.

`data/operating_points.json` carries, per generator and per point: the named
parameter values, the PLANT-TUNE slice id, the sample seed, the numbers that
justify the choice (PLANT-TUNE detection, no-new-hypothesis rate, TUNE
construction precision with Wilson interval, hypotheses per kLOC), the
commit of the file itself and the commit of the sweep result. Its `provenance`
field names the run that produced each number.

This clause is committed **before the next V1 freeze**. The file and its commit
are named in `data/operating_points.json` (`provenance.commit`) and in
`_orchestration/SUSPECT_STATUS.md`; a later edit to the file records its own new
commit in the same field, so the provenance chain never depends on memory.

## A3.6 Fixed before the sweep

- **PLANT-TUNE slice:** mutants generated from the `TUNE` repos only, all
  operators, manifest committed as hashes and pins; the slice id is recorded in
  `data/operating_points.json` and in `eval/results/plant-tune-r3.json`.
- **Sample seeds:** TUNE construction-precision samples use seed `20261203`
  (drawn after the sweep's parameter grid was fixed); the DEV dry run keeps seed
  `20261201`; the R3 GATE sample uses seed `20261204`.
- **Budget:** per-program ranked cap 25 (default scan budget K = 25; the verdict
  reads K = 10, 25, 50).

## A3.7 What this amendment does not change

All §11 thresholds, the hit rules (§8.1), the baselines B1/B2/B3, the
late-sealed counting rule (Amendment 2 A2.2), the gate procedure (A2.6) and the
three-tier data separation (base §0.3) stand unchanged.

## A3.8 §11 verdict thresholds (verbatim; unchanged)

**Solana** (FINAL minimum: ≥ 50 units from ≥ 4 clusters, no cluster > 30%):

| Criterion | Requirement |
|---|---|
| Mechanism recall@25 | ≥ 40% point; Wilson lower bound ≥ 25% |
| Against B1 (checklist) at K = 25 | paired difference ≥ +15 points; bootstrap 95% interval excludes 0 |
| Against B2 (shuffled) at K = 25 | paired bootstrap interval excludes 0 (the ranker adds value) |
| Fix sensitivity | ≥ 60% point, Wilson lower bound ≥ 45% |
| Budget | median ranked list ≤ 25; hypotheses per kLOC reported |
| Coverage honesty | reported; a miss in an "examined" cell counts as a miss |

**Solidity** (FINAL minimum: ≥ 80 units from ≥ 5 clusters, no cluster > 25%):
the same rows, with recall@25 ≥ 35% point (lower bound ≥ 25%). B3 results are
reported but are not a pass condition.

**Engineering** (must all hold): CI green as in §10, coverage ≥ 85%, zero
unexplained mutants, weekly fuzz green, the three-tool integration green, the
offline and deterministic default, and no severity field anywhere in the output.
