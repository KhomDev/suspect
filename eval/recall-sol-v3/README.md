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

## Collection record (R3 continuation session)

16 units: 2 `sec3-keel-psm` (native, from the first R3 session) and 14 `gmx-zenith` (Anchor; the
2025-03-07, 2025-06-19 and 2025-07-28 Zenith engagements on `gmsol-labs/gmx-solana`, all read from
the `gmsol-labs/gmx-solana-audits` archive pinned at `89d79a13`).

### Two-reader check on the 14 `gmx-zenith` matches

Each unit is a finding whose report block cites exactly one fixing commit. Two mechanical readers
were run over the same 14 matches:

- **Reader A** — does the fixing commit's own subject line share a content token with the finding
  title, or describe the same change?
- **Reader B** — does the fixing commit's diff touch a file named in the report's `Target` list?

Raw agreement 11/14 = 78.6%, p_e 0.704, **kappa 0.276**. The three disagreements were adjudicated
from the diff and all three were accepted with a written reason recorded in the private labels
file: `sol-zenith-gmx-2503-h3` (commit subject says "timelock", finding title says "Time-locked
instructions"; diff touches the reported `instruction_buffer.rs`), `sol-zenith-gmx-2503-m15`
(report targets `lib.rs#L46`, the diff lands in the executor `Accounts` struct and instruction, so
reader B's file test misses it), and `sol-zenith-gmx-2507-m2` (the missing `ref_count` decrement
is added in `Market::leave`, not in the counter implementation the report names). 0 unresolved.
Kappa is low because both readers are crude keyword/file tests, not semantic ones; the adjudication
is the operative step and it is recorded per unit.

### What is deliberately not here

- Ten further Resolved C/H/M findings in the same archive are mapped and held because
  `gmx-zenith` is at 24.6% of the corpus, just under the 25% round cap. They are listed in
  `SEARCH_LOG.md`.
- Ten Mar-2025 findings cite one unrelated commit and are rejected rather than guessed.
- `fetch.py --check` reports one error on this corpus: the 30% **per-corpus** cluster cap. See
  `SEVERITY_AND_STRATA.md` for the arithmetic that clears it.

### `loc` definition for these rows

`loc` is the number of Rust lines, at `vuln_commit`, in the files the fix commit touches
(`git show <vuln>:<path>` line count, summed). It is not the program's total size; the v1/v2 rows
do not state their definition, so hypotheses-per-kLOC pooled across corpora should be read with
that caveat.

