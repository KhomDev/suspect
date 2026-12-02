# recall-sol-v4 (R4 seal)

Sealed **before collection**, 2026-12-02, by the R4 research session. The salt published in
`inventory.json` was generated for this corpus and is committed in this same commit, with zero
units in it. The split rule is copied exactly from v1/v2/v3:

    int(sha256(salt + '|' + unit_id)[:8], 16) % 100: 0-39 DEV, 40-59 V1, 60-74 V2, 75-99 FINAL

## What is new in v4

- `program_kind` per unit: `production`, `training` or `ctf`. The R3 review found every genuine hit
  in training code, so the build session reports recall per `program_kind`.
- the `gt-shared-helper` stratum (see `../recall-sol-v3/GT_UNMAPPED_RECHECK.md`), empty unless the
  build session adopts it in Amendment 4.
- everything else is the v3 schema: `severity_at_source` (verbatim), `framework_variant`,
  `canonical_repo`, `late_sealed`, `gt_source`, `reader_kappa_ref`, `exposure`.

Mechanism labels come from the current vocabulary (`vocab/mechanisms.yaml` at the R4 base commit),
so v4 needs no relabel packet.

## Sealed-row policy

`inventory.json` holds ids, pins, tree hashes, split, cluster, tier and the public fields.
Mechanism, gt spans and the confirmation quote for a non-DEV unit are **not** here: they are in
`_orchestration/private/suspect-labels/recall-sol-v4.json`, written before any run. DEV rows carry
their labels in the public inventory, by rule.

## Files

| file | content |
|---|---|
| `inventory.json` | the sealed record |
| `SEARCH_LOG.md` | every source opened, taken or rejected, with the reason, and the per-finding dedupe table (§E) |
| `VERIFICATION.md` | per-unit confirmation-quote check (URL, date, ✓/✗, no quote text), the severity check, and the pin re-fetch |
| `KAPPA_R4.md` | two-reader finding-to-commit agreement on the four tier-A units; kappa undefined on degenerate marginals, reported rather than invented |
| `SEVERITY_AND_STRATA.md` | counts per cluster, split, tier, stratum, framework and `program_kind`, with shares and cap arithmetic |

## Collection record

**18 units, 5 clusters, 4 of them production code:**

- `codehawks-2025-03-rustfund` 4 — tier J, training, Anchor 0.30.1, pin `13a54b4`
- `codehawks-2025-05-ssswap` 5 — tier J, training, Anchor 0.31.1, pin `27a2ef8`
- `m0-m-extensions` 3 — tier A, production, Anchor 0.31.1; fixes PR#20 `5119c10`, PR#21 `74a06ab`,
  `81b61ad`
- `m0-solana-m-portal` 1 — tier A, production, Anchor 0.31.1; fix PR#161 `ceda3ad`
- `arena-franksol` 5 — tier J, training, Anchor v2, pin `81eaf902`; the R3 backlog rows the cap had
  held

13 further judged High/Medium findings were deliberately **not** sealed: they map to a span an
existing unit already owns, or their GT is a non-instruction helper that would be `gt-unmapped`.
They are listed with the reason in `SEARCH_LOG.md` §E. That table is the evidence that the count is
not padded.

Nothing in this corpus came from a `gmx-zenith` source: the cluster is at 14/71 = 19.7 % of the
pooled primary set and R4 does not grow it (`_orchestration/SUSPECT_R4_REQUESTS.md` R4-R1).

`late_sealed: true` for the two CodeHawks clusters only — no suspect artefact, doc, vocabulary file
or prior corpus had ever named a CodeHawks contest before this round. The m0 audit reports are
`late_sealed: false`: that `UNIT-SOURCE` checkout's `audits/` folder had already been read in R3.
