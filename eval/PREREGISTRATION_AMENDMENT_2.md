# Preregistration Amendment 2

Written 2026-12-01 (R2), after the R1 review `SUSPECT_REVIEW_R1_2026-12-01.md`
and before any V1 run and before any PLANT-TEST read. It amends the measurement
plan. It does **not** change the §11 verdict thresholds, which stay verbatim in
`eval/PREREGISTRATION.md`.

Operator decisions recorded on 2026-12-01: "yes to all three, 50% gate
confirmed" — decision 1 (gate = Wilson lower bound >= 50% on the gate set),
decision 2 (late-sealed units count in the §11 primary number and are also
reported as their own stratum), decision 3 (private leads only, never pushed).

## A2.1 Which generator set the §11 verdict measures (decision 1a)

The §11 verdict measures **all implemented generators**, run with
`--experimental`. Rationale: the research question is whether the generator
approach finds real bugs, not whether the current enable gate happens to pass.

The **default-enabled set** is reported as a second row with the same hit rules
and the same units. The verdict is read only from the `--experimental` row. The
two rows are never pooled.

A hypothesis emitted by a generator that is not default-enabled carries
`experimental: true` and its gate numbers (`data/generator_gate.json`). A
default scan emits nothing from a gated-off generator (E1).

## A2.2 Late-sealed stratum (decision 2)

Units from sources that **no `suspect` session has read** may be sealed now and
counted in the §11 primary number. A late-sealed unit enters by written
declaration in this file plus grep evidence that no `suspect` artefact
references its repo, commit or finding:

- sources eligible: local public-repo history (audit-fix commits), protocol
  `audits/` folders, and the realism-gate lead lists (`solidity-poc-v1`,
  `solidity-poc-v3`, `solana-poc-v3`, `solana-poc-v6`), used only to locate a
  GT span at the original public source;
- evidence: `eval/late_sealed_declaration.md` lists each source and the grep
  commands and their results; the declaration is committed before the units are
  measured;
- reporting: late-sealed units also appear as their own stratum in every
  results table, so a reader can recompute the primary number without them;
- a source that any `suspect` artefact names, or that a builder read, is not
  late-sealed: its units keep the ordinary salted split and are DEV.

`suspect` is deterministic and no R2 builder reads unit sources. The shape
library SX17, which could leak famous bugs, does not exist in this build.

## A2.3 Repo-role ledger and exposure list (decision 1c)

Every local repo gets exactly one role in `eval/repo_roles.json`, keyed by its
normalised public remote URL, with the URL and commit only (never a local path):

| Role | Use | Rule |
|---|---|---|
| `TUNE` | panel metrics, planted-tune, debugging | the 8 panel programs and every exposed repo |
| `GATE` | construction-precision samples for the enable gate | never tuned on; at most two gate decisions per generator, then rotates to `TUNE` |
| `PLANT-TEST` | planted-bug recall, aggregate reads only | never tuned on |
| `UNIT-SOURCE` | real-bug benchmark units | `suspect` runs only through `measure.py` on sealed units in their round |
| `OUT` | out of scope (Move/Cairo, duplicates, < 5 commits) | — |

Assignment order is fixed in `eval/repo_roles.json`:

1. panel repos and exposed repos -> `TUNE`;
2. Solana repos with audit-fix history -> `UNIT-SOURCE` (Solana real bugs are
   the scarcest resource);
3. the rest by `int(sha256(salt | url)[:8], 16) % 100`: 0-29 `GATE`,
   30-59 `PLANT-TEST`, 60-99 `UNIT-SOURCE` (Solidity) or `PLANT-TEST` (Solana
   without history). The salt was committed in the ledger's first commit.

**Exposure list (forced DEV for any unit; never V/FINAL):** Raydium cp-swap,
OnRe (`onre-finance/onre-sol`), M extensions (`m0-foundation/solana-m-extensions`),
Orca whirlpools (`orca-so/whirlpools`), Raydium CLMM (`raydium-io/raydium-clmm`).
The R1 review ran a `suspect` binary on all five.

**Unscanned panel clones.** `.corpus/panel/` holds `drift-protocol-v2`,
`meteora-dlmm` and `streamflow-program`, which are not in `pins.json`. The
session logs contain no scan of them. They may be pinned as `GATE` only if a
grep of the session artefacts confirms no `suspect` run; otherwise they are
`TUNE`.

## A2.4 Planted bugs and scale are secondary (decision 1d)

- Planted-bug detection (§3.4) is **never** reported as real-bug recall and
  never enters §11. It measures detection of removed protections at a known
  location.
- Scale metrics (§3.5: time, peak memory, volume per kLOC, not-examined share,
  Unknown histogram, determinism) are secondary. They are reported per repo id;
  hypothesis text from scale runs is private and never committed.
- The `--experimental` verdict row uses only §11's hit rules.

## A2.5 Writeup-permalink and unconfirmed strata (decision 1e)

- `gt_source: fix` — GT spans from the fix diff (`gt_from_fix.py`). Primary.
- `gt_source: writeup` and `gt_source: writeup-permalink` — the unit has no fix
  commit, or its GT is a judged issue's "Lines of code" permalink. Reported as
  their own stratum, never pooled into the primary number without the stratum
  row alongside it.
- `unconfirmed` — a security-fix commit with no public confirmation. DEV-only;
  never a unit in a verdict slice.

Framework advisories (bugs in `anchor-lang` itself) are their own non-primary
stratum (Amendment 1 M1.3).

## A2.6 Gate procedure (decision 1f)

A generator is default-enabled only when the **Wilson lower bound of its
construction precision on the gate set is >= 50%**.

- **Gate set.** Pitch 4-6 fresh online Anchor programs as `GATE`, none named by
  any `suspect` artefact, none a panel or exposed repo. Each gate set serves at
  most **two** gate decisions per generator; after that it moves to `TUNE` and
  a fresh gate set is drawn. A gate number is never quoted from a `TUNE` repo.
- **Sampling.** Seeded draw (committed seed), up to **30 hypotheses per
  generator**, stratified by hypothesis id order within the run. The seed and
  the gate-set commit are recorded in `data/generator_gate.json`.
- **Readers.** Two independent AI readers, the second blind to the first and to
  the generator id/rank, answer "shape is real in code" or "false by
  construction" with a one-line reason. Raw agreement and Cohen's kappa are
  reported; disagreements are adjudicated against the source with a written
  reason, and the conservative call is taken. These are AI labels, not human
  labels; every gate entry says so.
- **n < 5** is counts only and never enables a generator.
- **Rotation.** Two decisions per (generator, gate set); the third sample uses
  a fresh set. A gate decision is recorded with its set id, commit, seed,
  sample size, kappa and Wilson interval.

## A2.7 §11 verdict thresholds (verbatim; unchanged)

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

The verdict is one of: **USEFUL** (every Solana row holds, and Solidity holds or
is reported PARTIAL); **PARTIAL** (list the rows that hold and those that
don't); **NOT YET** (Solana recall@25 or the B1 comparison misses).

## A2.8 Commit order

This amendment is committed before the first V1 run and before any PLANT-TEST
read. The commit order is the evidence. No V1/V2/FINAL unit has been inspected
or run at the time of this commit.
