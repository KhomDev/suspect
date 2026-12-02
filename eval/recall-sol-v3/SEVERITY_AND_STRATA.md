# v3 strata, counts and shares

Computed from the three inventories at the R3 head. `primary` excludes the `judged-unconfirmed`
stratum (see `../recall-sol-v1/ERRATA.md`).

## Totals

| quantity | value |
|---|---|
| units in v1+v2+v3 | 43 |
| primary (non-S, non-below-threshold) | 39 |
| target for R3 | 120 (**shortfall 81**) |
| `below-threshold` | 0 |
| `judged-unconfirmed` | 4 |
| S-tier units | 0 |

## By split (all units)

| split | n |
|---|---|
| FINAL | 15 |
| DEV | 11 |
| V1 | 9 |
| V2 | 8 |

## By split (primary only)

| split | n |
|---|---|
| FINAL | 14 |
| DEV | 10 |
| V1 | 8 |
| V2 | 7 |

## By tier

| tier | n |
|---|---|
| J | 24 |
| A | 14 |
| ADV | 5 |

## By cluster and share

| cluster | n | share of all |
|---|---|---|
| arena-franksol | 7 | 16.3% |
| sherlock-2024-08-woofi | 6 | 14.0% |
| sec3-helium | 6 | 14.0% |
| sherlock-2024-09-orderly | 4 | 9.3% |
| pashov-pumpscience | 4 | 9.3% |
| c4-2025-01-pump-science | 4 | 9.3% |
| metaplex-advisories | 3 | 7.0% |
| c4-2026-02-jupiter-lend | 3 | 7.0% |
| anchor-advisories | 2 | 4.7% |
| sec3-uxd | 2 | 4.7% |
| sec3-keel-psm | 2 | 4.7% |

Caps: no cluster above 25% of all Solana units; `arena-franksol` at most 15%.

- `arena-franksol` is **16.3%**,
  which **breaches its 15% cap**; the largest cluster (`arena-franksol`) is under the 25% general
  cap. The breach is a consequence of the small total: 7 arena units were 17.1% of 41 before R3.
- `c4-2025-01-pump-science` and `pashov-pumpscience` are two clusters on the **same repository**;
  pooled they are 18.6% of the
  corpus and should be read as one source family in a bootstrap.

## By framework and framework variant

| framework | n |
|---|---|
| solana-anchor | 38 |
| solana-native | 5 |

| framework_variant | n |
|---|---|
| anchor-v1 | 31 |
| anchor-v2 | 7 |
| native | 5 |

The Anchor v1 share is
72.1%
of all units, against the 60% the brief aims for. `anchor-v2` is the four `arena-franksol` DEV
units and three more arena units from the same tree; `native` is metaplex, keel and the two v1
native entries.

Backfill note: `framework_variant`, `canonical_repo`, `late_sealed`, `exposure` and
`reader_kappa_ref` were added to the v1/v2 rows in R3, derived as follows - `anchor-v2` only for
`arena-franksol` (R2-D7), `native` from `framework`, `late_sealed` from the cluster list in
`eval/late_sealed_declaration.md`, `exposure: none` everywhere (no unit repo is in `forced_dev`),
and `reader_kappa_ref: r3-d10` for the tier-A units the R2-D10 pass covers.

## Stratum by corpus

| corpus | units | primary | judged-unconfirmed |
|---|---|---|---|
| recall-sol-v1 | 15 | 11 | 4 |
| recall-sol-v2 | 26 | 26 | 0 |
| recall-sol-v3 | 2 | 2 | 0 |
