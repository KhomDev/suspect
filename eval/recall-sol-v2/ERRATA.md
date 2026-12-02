# ERRATA - recall-sol-v2

R3, 2026-12-02. Defect R2-D4 of `SUSPECT_REVIEW_R2_2026-12-02.md`: all 26 units were re-checked
against their **original** source. No pin, tree hash, split or cluster changes.

## 1. Headline (the uncomfortable part first)

**The review's premise is wrong in both directions.** It called `sol-sec3-helium-m61` a "Low"
unit that must leave the primary set. The report says **Medium** (`[M-6-1] ... Medium`,
`Resolved`). The "Low" came from the R2 private record, not from the source. Separately, the same
transcription error runs the other way on its sibling: `sol-sec3-helium-c61` is **Critical**
(`[C-6-1] Unchecked reward receiver in distribute_compression_rewards_v0`, `Critical`,
`Resolved`) and was recorded as Medium.

So the correct D4 outcome is **not** "move m61 down". It is:

- `below-threshold` stratum: **empty**. No unit in this corpus is below Medium at source.
- Two severities **corrected** (one up to Critical, one up to Medium). Both stay in the primary
  set, now correctly stratified.
- 24 units verified exactly as recorded.

## 2. Per-unit recheck

Severity column = `severity_at_source` in the private record. "Source" is the report page or PDF
the confirmation URL points at, read this round.

| unit | recorded | verified at source | evidence | verdict |
|---|---|---|---|---|
| sol-sec3-helium-h51 | high | high | helium report, `[H-5-1] High Resolved` | ok |
| sol-sec3-helium-h53 | high | high | `[H-5-3] High Resolved` | ok |
| sol-sec3-helium-m71 | medium | medium | `[M-7-1] Medium Resolved` | ok |
| sol-sec3-helium-c61 | medium | **critical** | `[C-6-1] Critical Resolved` | **corrected** |
| sol-sec3-helium-m51 | medium | medium | `[M-5-1] Medium Resolved` | ok |
| sol-sec3-helium-m61 | low | **medium** | `[M-6-1] ... Medium / Resolved` | **corrected** |
| sol-pashov-pumpscience-c01 | critical | critical | Pashov PDF, `[C-01] Critical Resolved` | ok |
| sol-pashov-pumpscience-h01 | high | high | `[H-01] High Resolved` | ok |
| sol-pashov-pumpscience-h03 | high | high | `[H-03] High Resolved` | ok |
| sol-pashov-pumpscience-m01 | medium | medium | `[M-01] Medium Resolved` | ok |
| sol-c4-pumpscience-h01 | high | high | C4 2025-01 report, `High Risk Findings (2)` `[H-01]` | ok |
| sol-c4-pumpscience-h02 | high | high | `[H-02]` | ok |
| sol-c4-pumpscience-m01 | medium | medium | `Medium Risk Findings (3)` `[M-01]` | ok |
| sol-c4-pumpscience-m03 | medium | medium | `[M-03]` | ok |
| sol-c4-jupiterlend-m01 | medium | medium | C4 2026-02 report: 3 Medium, 0 High; `[M-01]` | ok |
| sol-c4-jupiterlend-m02 | medium | medium | `[M-02]` | ok |
| sol-c4-jupiterlend-m03 | medium | medium | `[M-03]` | ok |
| sol-sherlock-woofi-h2 | high | high | WOOFi final report `Issue H-2` (issue 64) | ok |
| sol-sherlock-woofi-m1 | medium | medium | WOOFi final report `Issue M-1` (issue 13) | ok |
| sol-arena-franksol-140 | medium | medium | issue labels `Valid,Medium` | ok |
| sol-arena-franksol-141 | medium | medium | `Valid,Medium` | ok |
| sol-arena-franksol-142 | medium | medium | `Valid,Medium` | ok |
| sol-arena-franksol-144 | high | high | `Valid,High` (the issue title's `[Critical]` is the submitter's tag) | ok |
| sol-arena-franksol-149 | medium | medium | `Valid,Medium` | ok |
| sol-arena-franksol-150 | medium | medium | `Valid,Medium` | ok |
| sol-arena-franksol-162 | medium | medium | `Valid,Medium` | ok |

Sources read: `sec3_helium_program_library_report.pdf` (text layer via `pymupdf`; `pdftotext` is
not installed), `PumpScience - Pashov audit.pdf`, `code4rena.com/reports/2025-01-pump-science`,
`code4rena.com/reports/2026-02-jupiter-lend`,
`sherlock-audit/2024-08-woofi-solana-deployment-judging/README.md`, and
`gh api repos/Frankcastleauditor/Solana-Audit-Arena/issues` labels.

## 3. A second defect this recheck found, in how severity was read

For the two Sherlock corpora, severity had been read from the **submission file** (which opens
with an anonymised codename and the submitter's own severity) rather than from the platform's
final report. That is fixed for v2 - both WOOFi units here agree with the final report - and it
is the cause of the four `judged-unconfirmed` rows in `recall-sol-v1/ERRATA.md`.

## 4. What this means for the round

No v2 unit leaves the primary set. The two corrected severities change **stratification only**:
`c61` (V1) is now the corpus's second Critical, `m61` (DEV) is Medium. The `below-threshold`
stratum exists in the schema (`strata.below-threshold`) and is empty, with this table as the
evidence that it was checked rather than assumed.
