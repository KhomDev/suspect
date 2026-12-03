# R2-D1 relabel packet

For the build session's Amendment 3 (scoring with the vocabulary as of `b6a1cf9`). Produced by the
R3 research session on 2026-12-02.

## What it covers

Every **V1, V2 or FINAL** unit in `recall-sol-v1` and `recall-sol-v2` whose sealed mechanism label
is **not an id** in `vocab/mechanisms.yaml` as of `b6a1cf9` - the commit before the late-sealed
collection ended and before `cc7b391` added `account-mutability` and `stale-state`.

- `recall-sol-v1`: 0 units. All of its sealed labels are vocabulary ids.
- `recall-sol-v2`: 12 of its 18 V/FINAL units. Three labels were not merely outside the vocabulary
  but *reversals* of a vocabulary id (`missing-signer` for `signer-missing`), which is the same
  defect wearing a different hat.

`packet.json` lists the 12 unit ids with their split, the choice list, and the **sha256 of each
confirmation text**. It contains no sealed label, no span, no repo, no commit, no confirmation text
and no finding URL: those stay in `_orchestration/private/suspect-labels/relabel-r3.json`, and the
per-unit hash lets a reviewer check that private record against this public commitment without the
record itself being published.

## Method

1. **Choice list = the `b6a1cf9` vocabulary, verbatim.** The 20 priorart ids have ids only (the
   file carries no definitions for them, which itself limits what a reader can do);
   the 14 Solana extensions carry their definitions.
2. **Two readers, one two-sentence input each.** Reader A asks *what root cause does the fix
   remove?* Reader B asks *what harm does the reporter describe?* Both see the confirmation text
   and the choice list and nothing else: no span, no repo, no sealed label, and not each other's
   answer.
3. **Adjudication.** The four disagreements were settled to reader A's label, with a one-line
   reason per unit, because the fix diff is stronger evidence of root cause than the reporter's
   wording. No unit was left unresolved.
4. **Result stays private**: `_orchestration/private/suspect-labels/relabel-r3.json`. What is
   public here is `result-hashes.json` - one sha256 per unit over
   `reader_a|reader_b|adjudicated` - plus the kappa in `../KAPPA_R3.md`.

## Numbers (no labels)

| quantity | value |
|---|---|
| units | 12 |
| raw agreement | 8 / 12 = 66.7% |
| expected agreement | 0.201 |
| Cohen's kappa | 0.583 |
| adjudicated | 4 |
| unresolved | 0 |

## For the build session

Amendment 3 does not need to read the labels to use this packet. Two options, both honest:

- **Use the relabelled values** (private file, hash-committed here) as the `b6a1cf9`-vocabulary
  label for these 12 units when scoring a run against the old vocabulary.
- **Or exclude the 12 units** from a `b6a1cf9`-vocabulary scoring pass and report the primary
  number on the other units, with n. This is the conservative option and needs no private data.

Either is defensible; what is **not** defensible is scoring these 12 against their *original*
labels, because those ids do not exist in the vocabulary Amendment 3 freezes.
