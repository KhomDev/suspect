# Gate R3 — construction labels (blind, two passes)

Gate set `gate-sol-r3`, seed 20261204, operating point `default`. Drawn packets only;
nothing was re-emitted. Labels answer one question per item: **does the code at the
pinned commit actually contain the shape the hypothesis asserts** (`real`), or is the
assertion false, overstated or unreachable on that code (`not-real`)? Labels are
construction labels only. **No gate decision is recorded here**; the build applies the
50% Wilson-lower-bound rule to the counts below.

Labelling was done by two independent passes over the same packets by the same model.
Pass A started from each item's cited evidence and verified it line by line; pass B
ignored pass A and re-located the code from the mechanism and entry point, then
classified it. Both passes read the file and the function, and both followed the cited
wrapper into the handler and the account-validation layer behind it.

## Per generator

| generator | n | real | rate | Wilson 95% interval | A vs B raw agreement | A vs B Cohen's kappa | adjudicated real |
|---|---|---|---|---|---|---|---|
| SX01 | 0 | 0 | — | — (nothing drawn) | — | — | 0 |
| SX02 | 2 | 0 | 0.0% | 0.0% – 65.8% | 2/2 = 100% | undefined (no label variation) | 0 |
| SX06 | 1 | 0 | 0.0% | 0.0% – 79.3% | 1/1 = 100% | undefined (no label variation) | 0 |
| SX08 | 30 | 0 | 0.0% | 0.0% – 11.4% | 30/30 = 100% | undefined (no label variation) | 0 |
| SX21 | 2 | 0 | 0.0% | 0.0% – 65.8% | 2/2 = 100% | undefined (no label variation) | 0 |
| **all** | **35** | **0** | **0.0%** | **0.0% – 9.9%** | **35/35 = 100%** | undefined (no label variation) | **0** |

Cells with n < 5 are **counts only** and must not be read as rates: SX01 (n=0), SX02
(n=2), SX06 (n=1) and SX21 (n=2) are all in that class. Only SX08 (n=30) carries an
interval narrow enough to constrain anything, and its whole interval lies below 50%.

## What the two passes agreed on, and why kappa is undefined

The passes did not disagree on a single item, so raw A-vs-B agreement is 100% in every
cell. Cohen's kappa is nevertheless **undefined for every generator**, because both
passes placed every item in the same class: with no `real` label anywhere, chance
agreement is 1.0 and kappa is 0/0. A 100% agreement figure between two passes that were
both uniform is not evidence of reliability — it is a degenerate table. It should be
read as "the second pass did not overturn anything", not as "the labels are twice
confirmed".

The same caveat applies to the adjudication step: there was nothing to adjudicate in
the gate set.

## Reading the result

Every gate item failed the "real by construction" test, and they failed for a small
number of repeated reasons rather than for thirty independent ones:

- Four of the thirty SX08 items cite the **same** function and span, so the SX08 sample
  has fewer distinct sites than its n suggests.
- The dominant SX08 failure is a rule that fires on the *presence of a creation call*
  rather than on an unguarded one-time assumption. The cited sites carry the
  framework's one-shot creation guard; the body around them only assigns fields. None of
  the four shapes the mechanism names (a re-enterable creation guard, a creation path
  that accepts a pre-funded account, a close-then-create pair that can meet at the same
  address, or a growing reallocation that leaves bytes unset) is present at the cited
  sites. The re-enterable creation guard does occur in the pinned trees, but on none of
  the sampled instructions; the one close/create pair that does exist cannot meet at the
  same address because the create path's address counter only increases.
- The SX02 failures are citations that **are not instructions at all** (two arms of a
  dispatch `match` in a native processor), so the claimed missing owner check has no
  subject; there is no account bound or trusted on those lines.
- The SX06 failure is a co-update claim on a function that does co-update the pair.
- The SX21 failures are signer claims on instructions whose authority is bound to a
  signer by a relation constraint or an explicit key-equality constraint, including the
  two replacement authorities, both of which are typed as signers.

## Method limits

- One model, two passes. This is not two human readers; both passes share the same
  priors and the same blind spots, and the two passes agree perfectly, which is exactly
  what a shared blind spot would also look like.
- One generator's produced population is much larger than the others, so the pooled
  0/35 is dominated by that generator's sample.
- "Real" was read strictly: a rule that fires on the wrong account, a shape the code
  does not have, or an assertion that restates the code without the claimed defect was
  labelled `not-real`. A cited site where the claimed check is present but *elsewhere*
  (in the handler body rather than in a declarative constraint) was also labelled
  `not-real`, because the assumption is guarded even though the rule's syntactic
  trigger is absent.

Private label files (not committed): `_orchestration/private/gate-r3/labels/readerA/`
and `_orchestration/private/gate-r3/labels/readerB/`.
