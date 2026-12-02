# ERRATA - recall-sol-v1

R3, 2026-12-02. Defect R2-D4 of `SUSPECT_REVIEW_R2_2026-12-02.md`: every unit was
re-checked against its **original** source. Nothing here changes a pin, a tree hash, a split or
a cluster; the sealed record stands and these corrections sit beside it.

## 1. The rule applied

A unit counts in the primary set only if the original source rates it **Critical, High or
Medium** (or the source's equivalent). Two further conditions were applied because the recheck
found them violated:

- For a judged contest, the severity and the existence of the finding come from the **platform's
  final report**, never from the submitter's own severity line in a submission file (Sherlock
  submission files open with an anonymised name and the submitter's chosen severity).
- A finding that the platform's final report does not list has **no published judged outcome**.
  It is not a tier-J unit. It moves to the `judged-unconfirmed` stratum and leaves the primary
  set. It is not deleted: the row, pin and hash stay, so a later round can restore it if the
  platform publishes a per-submission verdict.

## 2. Result

- **No unit is below threshold.** The one unit the R2 review called Low,
  `sol-sec3-helium-m61`, is **Medium** at source (see `recall-sol-v2/ERRATA.md`); its "Low" was a
  transcription error in the R2 private record. The `below-threshold` stratum is therefore empty.
- **4 of 15 units in this corpus carry no judged outcome** and move to `judged-unconfirmed`.
- **2 units had the submitter's severity instead of the judge's** and are corrected.
- 9 units verified exactly as recorded.

Primary set after this erratum: **11 of 15** (was 15).

## 3. Per-unit recheck

| unit | recorded | verified at source | evidence | verdict |
|---|---|---|---|---|
| sol-ghsa-anchor-1 | high | high | GHSA-c6rc-8jpp-2fgc, API `severity: high` | ok |
| sol-ghsa-anchor-2 | critical | critical | GHSA-429q-fhh4-r6hj, API `severity: critical` | ok |
| sol-ghsa-metaplex-1 | high | high | GHSA-5233-j5mj-qxww, API `severity: high` | ok |
| sol-ghsa-metaplex-2 | medium | medium | GHSA-9v25-r5q2-2p6w, API `severity: medium` | ok |
| sol-ghsa-metaplex-3 | high | high | GHSA-8r76-fr72-j32w, API `severity: high` | ok |
| sol-sec3-uxd-1 | critical | critical | `sec3_uxd_3.0.1.pdf`, issue `[C-1]` | ok |
| sol-sec3-uxd-2 | medium | medium | `sec3_uxd_3.1.0.pdf`, `[M-1] Fee rounding issues` | ok |
| sol-sherlock-orderly-1 | high | high | final report `Issue H-1` = issue 40; submission 166 is a duplicate of it | ok |
| sol-sherlock-orderly-2 | high | high | final report `Issue H-2` = issue 99 | ok |
| sol-sherlock-orderly-3 | medium | none published | final report lists H-1, H-2, M-1 only; 002/004 absent | **judged-unconfirmed** |
| sol-sherlock-orderly-4 | medium | none published | 018.md absent from the final report | **judged-unconfirmed** |
| sol-sherlock-woofi-1 | high | none published | final report lists H-1, H-2, M-1..M-3; 066.md absent, issue 66 sponsor-disputed | **judged-unconfirmed** |
| sol-sherlock-woofi-2 | high | **medium** | final report `Issue M-3` = issue 73 | **corrected** |
| sol-sherlock-woofi-3 | high | none published | 084.md absent from the final report; issue 84 sponsor-disputed | **judged-unconfirmed** |
| sol-sherlock-woofi-4 | high | **medium** | issue 25 is a duplicate of the accepted `Issue M-2` (issue 54) | **corrected** |

Sources read: `gh api repos/solana-foundation/anchor/security-advisories`,
`gh api repos/metaplex-foundation/metaplex-program-library/security-advisories`,
`sec3_uxd_3.0.1.pdf` and `sec3_uxd_3.1.0.pdf` (text layer, `pymupdf`; `pdftotext` is not
installed on this host), `sherlock-audit/2024-08-woofi-solana-deployment-judging/README.md`,
`sherlock-audit/2024-09-orderly-network-solana-contract-judging/README.md`, and the
`gh api .../issues` label lists of both judging repos.

## 4. What this means for the round

V1 in this corpus is unchanged by the erratum: `sol-ghsa-anchor-1` (High, anchor-advisories) and
`sol-sherlock-orderly-3` was one of three V1 units - it is the one that moved. V1 therefore holds
**2** supported units in v1 after this erratum (anchor-1, woofi-2), not 3. This is reported to
the build session in `SUSPECT_R3_REQUESTS.md` and counted in
`_orchestration/research/SUSPECT_R3_RESEARCH_REPORT.md`.
