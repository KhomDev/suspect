# recall-sol-v4 — strata, counts and shares

Computed from the four inventories at the R4 head: v1 15 + v2 26 + v3 16 + **v4 18 = 75 units**,
**71 primary** (`judged-unconfirmed` 4, `below-threshold` 0).

## Totals, against the round's targets

| quantity | R4 target | achieved | delta |
|---|---|---|---|
| primary Solana units, v1-v4 | ≥ 120 | **71** | **−49** |
| DEV primary | ≥ 30 | **25** | **−5** |
| DEV clusters | ≥ 5, none > 30 % | **10 clusters**, largest 5 (20.0 %) | met |
| FINAL primary | ≥ 50 | **22** | **−28** |
| FINAL clusters | ≥ 4 | **12** | met |
| new units this round | — | **18** | — |

## By split

| split | all | primary |
|---|---|---|
| DEV | 26 | 25 |
| V1 | 15 | 14 |
| V2 | 11 | 10 |
| FINAL | 23 | 22 |
| **total** | **75** | **71** |

## By tier

| tier | n | of which new in v4 |
|---|---|---|
| J | 38 | 14 |
| A | 32 | 4 |
| ADV | 5 | 0 |

## By cluster (primary, pooled)

| cluster | n | share | new this round |
|---|---|---|---|
| gmx-zenith | 14 | 19.7 % | 0 (blocked by R4-R1) |
| arena-franksol | 12 | 16.9 % | 5 |
| sec3-helium | 6 | 8.5 % | 0 |
| codehawks-2025-05-ssswap | 5 | 7.0 % | 5 |
| sherlock-2024-08-woofi | 4 | 5.6 % | 0 |
| pashov-pumpscience | 4 | 5.6 % | 0 |
| c4-2025-01-pump-science | 4 | 5.6 % | 0 |
| codehawks-2025-03-rustfund | 4 | 5.6 % | 4 |
| metaplex-advisories | 3 | 4.2 % | 0 |
| c4-2026-02-jupiter-lend | 3 | 4.2 % | 0 |
| m0-m-extensions | 3 | 4.2 % | 3 |
| anchor-advisories | 2 | 2.8 % | 0 |
| sec3-uxd | 2 | 2.8 % | 0 |
| sherlock-2024-09-orderly | 2 | 2.8 % | 0 |
| sec3-keel-psm | 2 | 2.8 % | 0 |
| m0-solana-m-portal | 1 | 1.4 % | 1 |

16 clusters. Largest 19.7 %, under the 25 % global cap proposed in
`_orchestration/SUSPECT_R4_REQUESTS.md` R4-R1. The largest new cluster is 5 units, under the
"no new cluster above 8 this round" rule.

### Caps

| cap | rule | value today | state |
|---|---|---|---|
| global, per cluster | ≤ 25 % of primary | `gmx-zenith` 19.7 % | pass |
| DEV, per cluster | ≤ 30 % of primary DEV (25) | `gmx-zenith` 5 = 20.0 %, `arena-franksol` 5 = 20.0 % | pass |
| new cluster, this round | ≤ 8 units | 5 (`codehawks-2025-05-ssswap`) | pass |
| `arena-franksol`, retired R3 rule | ≤ 15 % | 16.9 % | **fails only the rule R4-R1 proposes to retire** |

If the build session keeps the 15 % arena rule instead of the global 25 % cap, **two of the five new
arena units have to go**, which puts DEV at 24. The research session took them under its own
proposal, not silently.

## By split and cluster (primary)

| split | n | clusters |
|---|---|---|
| DEV (25) | | gmx-zenith 5, arena-franksol 5, m0-m-extensions 3, codehawks-2025-05-ssswap 3, codehawks-2025-03-rustfund 2, sec3-helium 2, m0-solana-m-portal 1, c4-2025-01-pump-science 1, metaplex-advisories 1, pashov-pumpscience 1, sherlock-2024-09-orderly 1 |
| V1 (14) | | c4-2025-01-pump-science 2, c4-2026-02-jupiter-lend 2, sherlock-2024-08-woofi 2, arena-franksol 2, gmx-zenith 2, anchor-advisories 1, sec3-helium 1, codehawks-2025-03-rustfund 1, codehawks-2025-05-ssswap 1 |
| V2 (10) | | sec3-uxd 2, gmx-zenith 2, arena-franksol 1, metaplex-advisories 1, sec3-keel-psm 1, sherlock-2024-08-woofi 1, sherlock-2024-09-orderly 1, pashov-pumpscience 1, codehawks-2025-05-ssswap 1 |
| FINAL (22) | | gmx-zenith 5, arena-franksol 4, sec3-helium 3, pashov-pumpscience 2, anchor-advisories 1, metaplex-advisories 1, c4-2026-02-jupiter-lend 1, sherlock-2024-08-woofi 1, c4-2025-01-pump-science 1, sec3-keel-psm 1, codehawks-2025-03-rustfund 1, codehawks-2025-05-ssswap 1 |

FINAL is 12 clusters, so the "FINAL from ≥ 4 clusters" condition is met; the **count** (22 of 50) is
the shortfall.

## The four m0 units are forced to DEV

`eval/repo_roles.json` marks the m0 extensions repository `TUNE` and lists it in `forced_dev`: it is
exposed, so by the R2-D3 rule every unit from it is in-sample **DEV**, whatever the salt gave. The
portal repository is the same organisation and family and is treated the same way, conservatively.
Each row keeps `split_by_hash` (what the salt returned) and an `exposure` string. Effect: DEV 25
instead of 22, FINAL 22 instead of 23, V2 10 instead of 12.

A hit on those four units is **not** evidence of generalisation, and the build session should report
DEV with and without them.

## By framework and framework variant

| framework | n |
|---|---|
| solana-anchor | 70 |
| solana-native | 5 |

| framework_variant | n (all) | share | DEV |
|---|---|---|---|
| anchor-v1 | 58 | 77.3 % | 19 |
| anchor-v2 | 12 | 16.0 % | 5 |
| native | 5 | 6.7 % | 1 |
| pinocchio | 0 | — | 0 |

Anchor v1 is 77.3 % of the corpus, above the 60 % the brief aims for. v4 adds 18 `anchor-v1` units
and **no** native units: the reachable native sources (xorca, dexalot, Paxos) all failed on GT or
threshold — `SEARCH_LOG.md` §B.

## By `program_kind` (new field in v4)

| program_kind | n | DEV | V1 | V2 | FINAL |
|---|---|---|---|---|---|
| training | 14 | 6 | 4 | 1 | 3 |
| production | 4 | 4 (all forced DEV) | 0 | 0 | 0 |
| (unrecorded, v1-v3) | 57 | | | | |

The v1-v3 rows predate the field and are **not** back-filled. Counting them would be an inference, so
the table shows them as unrecorded. The honest reading: of the 18 new units, **14 are training code
and 4 are production code, and the 4 production ones all had to be forced into DEV** because their
repository is a TUNE target. That is the number the R3 review's `program_kind` request was meant to
expose, and it is not flattering.

## Stratum

| stratum | n |
|---|---|
| primary | 71 |
| `judged-unconfirmed` | 4 (v1: `orderly-3`, `orderly-4`, `woofi-1`, `woofi-3`) |
| `below-threshold` | 0 |
| `gt-shared-helper` (proposed, unused) | 0 |

## `loc` definition for v4 rows

`loc` = lines of Rust at `vuln_commit` in the files the unit's GT spans live in (summed). For a tier-A
unit whose fix touches only those files this matches the v3 definition; for the tier-J units there is
no fix commit, so it is the cited file(s), not the program. Hypotheses-per-kLOC pooled across corpora
must be read with that caveat, exactly as v3 says.
