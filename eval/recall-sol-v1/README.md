# recall-sol-v1 - sealed recall benchmark, Solana

One unit is one real, confirmed vulnerability in one codebase (prompt §3.1).
The salt in `inventory.json` was committed before collection ended (scaffold
commit e103572, before any unit was added). The split is salted-hash,
deterministic and re-computable by `eval/tools/split.py`.

## Tiers and targets (prompt §3.2)

| Tier | Meaning | Target |
|---|---|---|
| J | judged in a contest or bounty (H/M valid) | >= 40 |
| A | auditor finding, sponsor status fixed/resolved, fix commit found | >= 80 |
| ADV | public advisory with a patch commit (framework bugs kept as a separate stratum) | all in-domain |
| X | real incident with a public post-mortem and a locatable vulnerable commit | >= 15 |
| S | synthetic insecure/secure pairs | DEV only |
| N | negative controls | one per fix-bearing unit; >= 20 clean programs |

Solana total: >= 150 non-S units from >= 6 clusters, no cluster > 30%.

## First-pass status (2026-12-01)

This is a bounded first pass: 15 verified units from 5 clusters.

| cluster | tier | units | sources |
|---|---|---|---|
| anchor-advisories | ADV | 2 | GHSA-c6rc-8jpp-2fgc, GHSA-429q-fhh4-r6hj (solana-foundation/anchor) |
| metaplex-advisories | ADV | 3 | GHSA-5233-j5mj-qxww, GHSA-9v25-r5q2-2p6w, GHSA-8r76-fr72-j32w (metaplex-program-library) |
| sherlock-2024-08-woofi | J | 4 | issues 025, 066, 073, 084 (judging repo) |
| sherlock-2024-09-orderly | J | 4 | issues 018, 099, 166, 002/004 (judging repo) |
| sec3-uxd | A | 2 | UXD v3.0.1 C-1 (Critical), UXD v3.1.0 M-1 (Medium) |

Tier X and the remaining Tier A sources are not yet mined; reasons are in
`SEARCH_LOG.md` (WebSearch unavailable, Medium 403, official incident-report
URLs not locatable, PDF reports deferred). The corpus is sealed at 15 units for
this pass; adding units later requires a new commit and a re-run of --check.

## Label visibility (seal policy)

The public inventory is the sealed commitment: ids, pins, tree hashes, split,
cluster, tier, language, framework, licence and `gt_source`. Mechanism,
`gt_spans`, confirmation text and per-unit notes are carried in the repository
only for DEV units, which are readable and tunable by rule (prompt §0.3).

Every non-DEV unit is committed with `labels_sealed: true`. Its labels live in
the private per-unit notes file outside the repository and are published only
when that split is opened. `fetch.py --check` enforces the distinction: an
unsealed unit outside DEV is an error, and a sealed unit may not claim DEV.
The policy exists because `SEARCH_LOG.md` and the inventory are builder-readable;
publishing a sealed unit's mechanism would invalidate it (prompt §0.3).

## Conventions used in the inventory

- `cluster` is one engagement: `sherlock-<contest>` for a judged contest,
  `sec3-<client>` for an audit relationship, `*-advisories` for an advisory set.
  This makes the 30% cap enforceable across sources.
- `vuln_commit` is the pinned vulnerable tree. For ADV/A units with a fix it is
  the fix commit's parent; for J units it is the contest snapshot commit.
- `fix_commit` is present for ADV and A units and absent for J units (the
  contest snapshot is static; sponsors' post-contest fixes are not public).
- `gt_spans` are `eval/tools/gt_from_fix.py` output for ADV units and for the
  UXD v3.0.1 unit (filtered to the files the finding names). For writeup units
  they are the enclosing-function spans of the finding's cited lines, computed
  with the same `find_symbols`/`enclosing` helpers. `gt_source` is `fix` or
  `writeup` accordingly.
- `loc` is the line count, at `vuln_commit`, of the distinct non-test source
  files containing the unit's `gt_spans`. It is a search-space metric, not the
  whole-repo size.
- Confirmation quotes are <= 15 words from the original advisory, report or
  judging file, with the URL. No third-party text or code is copied here.

## Rules

- Hash over git blob / raw upstream bytes, never a Windows working-tree file.
- Third-party code is pinned by repo+commit and cloned at run time into the
  gitignored `.corpus/`; it is never vendored here.
- Third-party text is pointer + sha256 only unless its licence allows copying.
- Every candidate gets a row in `SEARCH_LOG.md`, including dead ends.
- Ground-truth spans come from the fix diff via `eval/tools/gt_from_fix.py`.
- Nobody runs `suspect` or reads tool output on V/FINAL units before their round.
