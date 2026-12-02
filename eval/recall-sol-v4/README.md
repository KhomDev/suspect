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
| `SEARCH_LOG.md` | every source opened, taken or rejected, with the reason |
| `VERIFICATION.md` | per-unit confirmation-quote check (URL, date, ✓/✗, no quote text) and the pin re-fetch |
| `SEVERITY_AND_STRATA.md` | counts per cluster, split, tier, stratum, framework, program_kind, with shares |

## Collection record

See `SEARCH_LOG.md` and `SEVERITY_AND_STRATA.md`. Nothing in this corpus was added from a
`gmx-zenith` source (the cluster is over the proposed global cap at 14/53 primary; see
`_orchestration/SUSPECT_R4_REQUESTS.md` R4-R1), and `arena-franksol` units are held while the
cluster is inside whatever cap Amendment 4 sets.

`late_sealed: false` for every v4 unit whose source was already read by a suspect artefact before
this round; `late_sealed: true` only where the source archive itself had never been read (checked by
grep over `eval/recall-sol-*/` and `docs/`, recorded in `SEARCH_LOG.md`).
