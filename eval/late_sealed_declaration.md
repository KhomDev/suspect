# Late-sealed declaration (Amendment 2 A2.2)

Round R2, 2026-12-02. This file is committed before any measurement that uses
the units it covers, per operator decision 2.2.

## Declaration

The following clusters in `eval/recall-sol-v2/` were collected from sources no
`suspect` artefact had read before the R2 collection round. Their units count in
the section 11 primary number and are also reported as the **late-sealed
stratum**:

| cluster | units | source |
|---|---|---|
| sec3-helium | 6 | Sec3 report PDF for Helium program library |
| pashov-pumpscience | 4 | Pashov audit PDF in code-423n4/2025-01-pump-science |
| c4-2025-01-pump-science | 4 | Code4rena 2025-01 report |
| arena-franksol | 7 | Solana Audit Arena issues 140-162 |
| c4-2026-02-jupiter-lend | 3 | Code4rena 2026-02 report, Instadapp repo |

24 units. The `sherlock-2024-08-woofi` cluster (2 units) is **not** late-sealed:
it continues a cluster already present in `recall-sol-v1`, even though these
two specific issues were not read before.

No generator, fixture, ranking weight or vocabulary change was written after
reading any of these units. `suspect` is deterministic; the shape library
SX17 that could leak famous bugs does not exist in this build.

## Evidence (grep at the pre-collection commit `b6a1cf9`)

Command, run in the repo:

    for p in helium-program-library pump-science Solana-Audit-Arena \
             fluid-solana-programs 522cc2a310e9 768ef5847872 81eaf902d971 626b177f2352; do
      git grep -i -c "$p" b6a1cf9 -- src vocab examples tests data schemas
    done

Result: **0 matches for every pattern.** The code, vocabulary, fixtures, tests,
schemas and data file at the last commit before collection do not mention any
of these repos or commits. The panel and the R1 review's exposed programs
(Orca whirlpools, Raydium CLMM, Raydium cp-swap, OnRe, M extensions) are a
disjoint set.

## Erratum 1 (R3, 2026-12-02): true count, and the vocabulary change of `cc7b391`

Two statements above are wrong or incomplete. Both are corrected here; nothing above is
rewritten, because the declaration is a sealed record.

**(a) The count.** The true number of late-sealed units is **24**, as the table above adds up
(6 + 4 + 4 + 7 + 3). `SUSPECT_R2_REPORT.md` §2 says "Late-sealed 0 (none collected under A2.2
yet)". That sentence is false and contradicts this file. The declaration is the correct record:
24 units were collected from sources no `suspect` artefact had read, sealed under A2.2, and they
count in the §11 primary number as well as in their own stratum.

**(b) The vocabulary sentence.** "No generator, fixture, ranking weight or vocabulary change was
written after reading any of these units" is **false**. Commit `cc7b391` (2026-12-02 00:42)
added two ids to `vocab/mechanisms.yaml` — `account-mutability` (maps_to `access-control`) and
`stale-state` (maps_to `accounting-desync`) — after the late-sealed units were collected
(23:35 onward). Two labels from late-sealed clusters use them: `sol-arena-franksol-141`
(`account-mutability`) and `sol-sec3-helium-m61` (`stale-state`). Precisely stated:

- Both of those units are **DEV** at their salted split, so no VALIDATION or FINAL label was read
  to write the change.
- The change was still made after reading labels from late-sealed clusters, and since `maps_to`
  decides mechanism hits, a label-driven vocabulary change can move hit outcomes on V/FINAL units
  whose label maps through it. R2-D1 of `SUSPECT_REVIEW_R2_2026-12-02.md` is correct.
- The build session's Amendment 3 answers it by scoring with the vocabulary **as of `b6a1cf9`**
  (the commit before collection ended, with neither id present).
- R3 adds `eval/recall-sol-v3/relabel-packet/`: every V/FINAL unit in v1 and v2 whose sealed
  label is not an id in the `b6a1cf9` vocabulary was relabelled by two blinded readers from the
  confirmation text only, with kappa. The private result is
  `_orchestration/private/suspect-labels/relabel-r3.json`; the public side is a hash list and the
  kappa, in `eval/results/labels-kappa-r3.md` and the packet README.

**(c) A related defect this erratum records.** `cc7b391`'s message says every label was
normalised one-to-one to the vocabulary. It did normalise the DEV labels, but the private labels
for **sealed** v2 units still carry 11 ids that are not in `vocab/mechanisms.yaml` at all
(`incomplete-transfer`, `invariant-mismatch`, `price-cap`, `missing-field-update`,
`fee-miscalculation`, `ratio-conversion`, `accounting-sign-inversion`, `timing-dependence`,
`input-validation`, `ata-creation-dos`, `share-accounting`). Those are the units the R3 relabel
packet covers. Claiming the normalisation was complete would be a second false statement in the
same record, so it is recorded here instead.

## Counting rule

- Primary number: includes these units by their salted split.
- Every results table that uses them also prints the same measure restricted to
  this stratum, so a reader can recompute the primary number without it.
- If a later session reads a unit's write-up in a way that changes a generator,
  that unit is burned and moves to DEV (prompt 0.3); none has been.

## Erratum 1 (R3 build, 2026-12-02) - the vocabulary sentence was false

Review R2-D1, verified in R3: the sentence above, "No generator, fixture,
ranking weight or vocabulary change was written after reading any of these
units", is **false**. `vocab/mechanisms.yaml` changed in `cc7b391`
(2026-12-02 00:42), after the late-sealed units were collected from 23:35
onward, and it added `account-mutability` (maps to `access-control`) and
`stale-state` (maps to `accounting-desync`). Two labels of late-sealed units are
exactly those two ids. `maps_to` decides mechanism hits, so the change could
have moved hit outcomes on V1, V2 and FINAL units.

The declaration is not rewritten. The rule that repairs the measurement
validity is `eval/PREREGISTRATION_AMENDMENT_3.md` A3.1: mechanism hits for every
V1, V2 and FINAL unit are scored with the vocabulary **as of `b6a1cf9`**, the
last commit before this collection began; a unit whose sealed label is not in
that vocabulary is relabelled from its confirmation text by two blinded readers
limited to that vocabulary, with kappa reported. `measure.py --vocab-at <commit>`
implements it. DEV units may use the current vocabulary.

## Erratum 2 (R3 build, 2026-12-02) - the declared count is 24

Review R2-D2: `_orchestration/research/SUSPECT_R2_REPORT.md` said "Late-sealed 0
(none collected under A2.2 yet)" while this file declares **24** units in five
clusters (sec3-helium 6, pashov-pumpscience 4, c4-2025-01-pump-science 4,
arena-franksol 7, c4-2026-02-jupiter-lend 3). The declared count, 24, is the
correct one; the report and `_orchestration/SUSPECT_STATUS.md` carry an erratum
line saying so. Nothing else in this file changes.

