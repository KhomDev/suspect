# recall-sol-v3 (R3 seal)

Sealed **before collection**, 2026-12-02, by the R3 research session. The salt in `inventory.json`
was generated for this corpus and is committed in this same commit, with no units in it. The split
rule is copied exactly from v1/v2 and from the build prompt §0.3:

    int(sha256(salt + '|' + unit_id)[:8], 16) % 100: 0-39 DEV, 40-59 V1, 60-74 V2, 75-99 FINAL

## What is new in v3

Same schema as `recall-sol-v2` plus the fields R3 requires (`README` §4 of the research brief):
`severity_at_source` (verbatim), `framework_variant`, `canonical_repo`, `late_sealed`,
`gt_source`, `reader_kappa_ref`, `exposure`.

Mechanism labels come from the **current** vocabulary (`vocab/mechanisms.yaml` as of `cc7b391`),
because v3 is sealed after that commit. That is why v3 needs no relabel packet; the packet in
`relabel-packet/` covers the v1/v2 V/FINAL units only.

## Sealed-row policy

`inventory.json` holds ids, pins, tree hashes, split, cluster, tier and the new public fields.
Mechanism, gt spans and the confirmation quote for a non-DEV unit are **not** here: they are in
`_orchestration/private/suspect-labels/recall-sol-v3.json`, written before any run. DEV rows may
carry their labels in the public inventory (prompt §0.3).

## Late-sealed status

`late_sealed: true` means the source is one that no `suspect` artefact had read before R3 (the
local `UNIT-SOURCE` checkouts and their audit reports, and the Sec3 report archive beyond Helium
and UXD). The `_orchestration/late_sealed_declaration.md` grep evidence covers those sources; R3's
own evidence is in `SEARCH_LOG.md` row `late-sealed grep`.

## Files

| file | content |
|---|---|
| `inventory.json` | the sealed record: ids, pins, tree hashes, split, cluster, tier, public fields |
| `SEARCH_LOG.md` | every query, taken or rejected, with the reason and licence |
| `relabel-packet/` | the R2-D1 packet for v1/v2 V+FINAL units whose label is not in the `b6a1cf9` vocabulary |
| `KAPPA_R3.md` | both kappa reports (R2-D1 relabel; R2-D10 finding-to-commit), labels private |
| `SEVERITY_AND_STRATA.md` | cluster shares, framework variants, stratum and split counts |
| `roles_check.py` | offline canonical-name check for `eval/repo_roles.json` (see KAPPA_R3.md note on placement) |
