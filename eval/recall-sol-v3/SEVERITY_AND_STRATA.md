# v3 strata, counts and shares

Computed from the three inventories at the R3 head (v1 15 + v2 26 + v3 16 = 57 units).
`primary` excludes the `judged-unconfirmed` stratum (see `../recall-sol-v1/ERRATA.md`).

## Totals

| quantity | value |
|---|---|
| units in v1+v2+v3 | 57 |
| primary (non-S, non-below-threshold) | 53 |
| target for R3 | 120 (**shortfall 67**) |
| `below-threshold` | 0 |
| `judged-unconfirmed` | 4 |
| S-tier units | 0 |
| distinct clusters | 12 |

## By split (all units)

| split | n |
|---|---|
| FINAL | 20 |
| DEV | 16 |
| V1 | 11 |
| V2 | 10 |

## By split (primary only)

| split | n |
|---|---|
| FINAL | 19 |
| DEV | 15 |
| V1 | 10 |
| V2 | 9 |

## By tier

| tier | n |
|---|---|
| A | 28 |
| J | 24 |
| ADV | 5 |

The 14 new `gmx-zenith` units are all tier A (sponsor status "Resolved" plus a located fix
commit).

## By cluster and share

| cluster | n | share of all |
|---|---|---|
| gmx-zenith | 14 | 24.6% |
| arena-franksol | 7 | 12.3% |
| sherlock-2024-08-woofi | 6 | 10.5% |
| sec3-helium | 6 | 10.5% |
| sherlock-2024-09-orderly | 4 | 7.0% |
| pashov-pumpscience | 4 | 7.0% |
| c4-2025-01-pump-science | 4 | 7.0% |
| metaplex-advisories | 3 | 5.3% |
| c4-2026-02-jupiter-lend | 3 | 5.3% |
| anchor-advisories | 2 | 3.5% |
| sec3-uxd | 2 | 3.5% |
| sec3-keel-psm | 2 | 3.5% |

Caps: no cluster above 25% of all Solana units; `arena-franksol` at most 15%.

- **`arena-franksol` is now 12.3% and back under its 15% cap.** It was 16.3% of 43 at `7a10d49`;
  the 14 new units dilute it. That also un-blocks the 10 mapped arena issues held back at R-R3,
  from the point where the corpus reaches 67 units (10 arena units at 15% need a total of 67).
- `gmx-zenith` at 24.6% is under the 25% general cap but has little headroom: one more GMX unit
  would put it at 25.9% of 58. Ten further Resolved C/H/M GMX findings are mapped and held (see
  `SEARCH_LOG.md`, row "gmx held units").
- `c4-2025-01-pump-science` and `pashov-pumpscience` are two clusters on the **same repository**;
  pooled they are 14.0% of the corpus and should be read as one source family in a bootstrap.

### The per-corpus 30% check in `fetch.py --check`

`fetch.py --check` enforces a 30% cap **per corpus**, which is stricter than the 25% corpus-wide
rule above. v3 holds 16 units and `gmx-zenith` is 14 of them = 87.5%, so that check reports one
error on v3. The arithmetic that clears it, with `g` GMX units and `o` other v3 units:

    g / (2 + g + o) <= 0.30   =>   g <= 0.43 * (2 + o)

so the 14 GMX units need v3 at >= 47 units (33 non-GMX), and the 2 existing `sec3-keel-psm` units
alone need v3 at >= 7. No combination of the sources reachable in this session supplies 33 more
units: the remaining Sec3 reports are EVM (cornerMarket, tearex, poly-notes) or name a private
repository (monaco, invariant, hedge, carrot, defenders, huma, defituna, lavarage, magpie, lfj),
and two public ones (xorca, invariant) have whole-program remediation fixes whose mechanical
spans are unusable. Holding 11 verified GMX units back does not turn the check green either, so
all 14 are sealed. This is recorded as an open defect with its arithmetic, not as exhaustion.

## By framework and framework variant

| framework | n |
|---|---|
| solana-anchor | 52 |
| solana-native | 5 |

| framework_variant | n |
|---|---|
| anchor-v1 | 45 (78.9%) |
| anchor-v2 | 7 |
| native | 5 |

`anchor-v1` is a **released `anchor-lang` crate** (0.24-0.31, crates.io); `anchor-v2` is the
`anchor-next` pre-release that ships as `anchor-lang-v2` (the `arena-franksol` tree). The 14 GMX
units are `anchor-lang` 0.30.1 at the 2025-03/06 pins and 0.31.1 at the 2025-07 pins, so they are
`anchor-v1` under that rule.

DEV, by variant: 11 `anchor-v1`, 4 `anchor-v2`, 1 `native`. (The R3 shortfall table said "9
anchor-v1, 1 anchor-v2" for DEV at 43 units; the actual pre-collection figure was 6, 4 and 1. That
is a reporting error in that table, corrected here.)

## Stratum by corpus

| corpus | units | primary | judged-unconfirmed |
|---|---|---|---|
| recall-sol-v1 | 15 | 11 | 4 |
| recall-sol-v2 | 26 | 26 | 0 |
| recall-sol-v3 | 16 | 16 | 0 |

## Definitions used by the v3 rows

- `loc` = lines of Rust in the files the fix commit touches, counted at `vuln_commit` from git
  blobs (`git show <vuln>:<path> | wc -l`, summed). The v1/v2 rows do not state their definition;
  pooled hypotheses-per-kLOC across corpora should be read with that caveat.
- `tree_sha1` = `git rev-parse <vuln_commit>^{tree}` in a `--no-checkout --local` clone.
- `severity_at_source` = the report's own `SEVERITY:` line, verbatim.
