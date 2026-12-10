# PREREGISTRATION AMENDMENT 6, ADDENDUM A1: live exclusion for the execution census

Committed 2026-12-10 on `s/r6-a1-exec`, **before the A1 CI job exists and before any A1
unit is built or run**. It refines A6.1 and A6.3 of `eval/PREREGISTRATION_AMENDMENT_6.md`
(on `s/r6-amendment-6`); nothing else in Amendment 6 or earlier amendments changes.

## A1.L1 Rule (decided before any run)

- A DEV unit is **live** when its `repo` or `canonical_repo` matches any entry of the
  operator's private live-target list (kept outside this repository), including the
  two named in the R6 operator decisions. Matching: a target name (normalised to
  lower-case alphanumerics, length >= 4) contained in a repository path segment, or a
  repository path segment (length >= 6) contained in a target name. A unit whose
  status is unclear is treated as live (A6.1).
- Every other DEV unit is **public-benchmark**.
- Live units are **not built or run on public CI** (A6.1). They stay in the A6.3
  denominator (n = 39) with status `deferred-live`, counted as `builds = false` and
  `tests_run = false`. This is conservative: it can only lower E.
- The mapping from unit to target is kept outside the repository. This file and
  `eval/a1_live_exclusion.json` carry unit ids and counts only.

## A1.L2 Classification

| class | count |
|---|---|
| public-benchmark | 29 |
| deferred-live | 10 |
| total DEV | 39 |

| unit_id | corpus | class |
|---|---|---|
| `sol-ghsa-metaplex-3` | recall-sol-v1 | public-benchmark |
| `sol-sherlock-orderly-1` | recall-sol-v1 | public-benchmark |
| `sol-sherlock-orderly-4` | recall-sol-v1 | public-benchmark |
| `sol-arena-franksol-140` | recall-sol-v2 | public-benchmark |
| `sol-pashov-pumpscience-h03` | recall-sol-v2 | public-benchmark |
| `sol-arena-franksol-141` | recall-sol-v2 | public-benchmark |
| `sol-c4-pumpscience-m03` | recall-sol-v2 | public-benchmark |
| `sol-sec3-helium-m51` | recall-sol-v2 | public-benchmark |
| `sol-sec3-helium-m61` | recall-sol-v2 | public-benchmark |
| `sol-arena-franksol-150` | recall-sol-v2 | public-benchmark |
| `sol-arena-franksol-162` | recall-sol-v2 | public-benchmark |
| `sol-zenith-gmx-2506-m2` | recall-sol-v3 | public-benchmark |
| `sol-zenith-gmx-2503-h5` | recall-sol-v3 | public-benchmark |
| `sol-zenith-gmx-2503-m12` | recall-sol-v3 | public-benchmark |
| `sol-zenith-gmx-2503-m15` | recall-sol-v3 | public-benchmark |
| `sol-zenith-gmx-2503-m19` | recall-sol-v3 | public-benchmark |
| `sol-ch36-withdraw` | recall-sol-v4 | public-benchmark |
| `sol-ch36-contribute` | recall-sol-v4 | public-benchmark |
| `sol-ch41-provide-liquidity` | recall-sol-v4 | public-benchmark |
| `sol-ch41-initialize-accounts` | recall-sol-v4 | public-benchmark |
| `sol-ch41-remove-liquidity` | recall-sol-v4 | public-benchmark |
| `sol-m0ext-adv00` | recall-sol-v4 | live |
| `sol-m0ext-adv01` | recall-sol-v4 | live |
| `sol-m0ext-setfee` | recall-sol-v4 | live |
| `sol-m0portal-redeem-ratelimit` | recall-sol-v4 | live |
| `sol-arena-165` | recall-sol-v4 | public-benchmark |
| `sol-jito-share-inflation` | recall-sol-v5 | public-benchmark |
| `sol-jito-certora-epochs` | recall-sol-v5 | public-benchmark |
| `sol-phx-seat-market-binding` | recall-sol-v5 | public-benchmark |
| `sol-cashio-print-cash-bank` | recall-sol-v5 | public-benchmark |
| `sol-mango3-orderbook-sides` | recall-sol-v5 | public-benchmark |
| `sol-mango3-bankruptcy-vault` | recall-sol-v5 | public-benchmark |
| `sol-metadao-proposal-settle` | recall-sol-v5 | public-benchmark |
| `sol-gamma-freq-swap-dos` | recall-sol-v5 | live |
| `sol-gamma-lp-lock` | recall-sol-v5 | live |
| `sol-gamma-open-time` | recall-sol-v5 | live |
| `sol-gamma-vol-index` | recall-sol-v5 | live |
| `sol-gamma-vol-bypass` | recall-sol-v5 | live |
| `sol-gamma-cum-price` | recall-sol-v5 | live |

## A1.L3 Metric (unchanged from A6.3, made explicit)

- Primary: E = (units where at least one test ran end to end) / 39, Wilson 95%.
  `deferred-live` units count as not executed. The A6.3 decision rule (E < 30% ->
  Phase B targets LiteSVM/Mollusk harnesses) is applied to this E, unchanged.
- Secondary, reported beside it and never used by the decision rule:
  E_public = (same numerator) / 29, Wilson 95%.
- "Ran end to end": a test command finished within its timeout and its output reports
  at least one executed test (passed or failed). `tests_pass` additionally needs a
  zero exit code and zero failed tests.
- Per unit recorded: `builds`, `tests_run`, `tests_pass`, wall time, toolchain
  (Rust, Solana, Anchor versions as detected), failure reason. A unit that cannot be
  fetched or built is `builds = false` with its reason; no unit is dropped.
- The prediction of A6.3 is unchanged (E between 20% and 45%).
