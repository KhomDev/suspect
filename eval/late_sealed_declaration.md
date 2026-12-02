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

## Counting rule

- Primary number: includes these units by their salted split.
- Every results table that uses them also prints the same measure restricted to
  this stratum, so a reader can recompute the primary number without it.
- If a later session reads a unit's write-up in a way that changes a generator,
  that unit is burned and moves to DEV (prompt 0.3); none has been.
