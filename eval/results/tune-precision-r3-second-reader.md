# TUNE precision R3 — second reader

Sample `tune-precision-r3` (seed 20261203, operating point `r3-default`, 18 items drawn
once from a 6-per-generator panel). The packet stripped generator ids; the mapping was
not used until the labels were written. Same question as the gate: is the described
weakness **real by construction** — does the code at the pinned commit contain the shape
the hypothesis asserts? Labels are construction labels only; no gate decision is
recorded here.

## Second-reader result

| | n | real | rate | Wilson 95% interval |
|---|---|---|---|---|
| second reader (pass A) | 18 | 1 | 5.6% | 1.0% – 25.8% |
| second reader (pass B) | 18 | 1 | 5.6% | 1.0% – 25.8% |
| **adjudicated** | **18** | **1** | **5.6%** | **1.0% – 25.8%** |

- **Pass A vs pass B:** raw agreement 18/18 = 100%, Cohen's kappa = 1.000.
- **Second reader (pass A) vs first reader:** raw agreement 17/18 = 94.4%, Cohen's
  kappa = **0.000**.
- **Adjudicated:** 1 real of 18 (5.6%). One disagreement was adjudicated, on the code,
  and resolved in favour of the second reader's label.

## Why 94.4% agreement and kappa 0.000

The first reader recorded no `real` label at all: 11 items `false` and 7 `unverified`,
and the first reader's own rule counts every non-real label as not-real for precision.
Both marginal distributions are therefore near-degenerate (1 real for the second reader,
0 for the first). Observed agreement 94.4% is almost exactly what chance would produce
(0.944 expected), so kappa collapses to zero: `(0.944 − 0.944) / (1 − 0.944) = 0`.

The honest reading of that number: the two readers agree on 17 of 18 items, but that
agreement carries no information beyond the base rate, because both readers are strict
and the label distribution is almost entirely one class. Kappa is the correct statistic
here and it says the agreement is not distinguishable from chance. Reporting 94.4% alone
would overstate how much the second reader corroborates the first.

## Adjudication of the one disagreement

One item: the second reader labelled it `real`, the first reader `false`. Adjudicated
with the code as the evidence, and kept `real`, on this ground: the relation the
mechanism names is genuinely absent from the cited instruction — absent from the
account-validation declarations *and* absent from the handler's own checks — while the
closest sibling instruction that writes the same record does declare the binding. The
first reader's reason was that the omission is harmless because that particular action
is deliberately permissionless; that is a falsification question about impact, not a
construction question about whether the check is there. The label asked for is
construction, so the label stands.

The remaining 17 items are not-real in both passes.

## Blinding and its limits

**This is two AI passes by the same model, not two human readers.** Both passes read the
same trees with the same priors, and they agree perfectly on this packet — which is
equally the signature of a shared blind spot. Specific limits:

- A perfect A/B kappa is degenerate: with one real label in 18, chance agreement is
  ~0.90, so the statistic is near its ceiling for almost any two strict readers.
- The packet cites the thin dispatch wrapper for each item, so both passes had to walk
  into the handler and the account-validation layer to classify. Where a claimed check
  lives in the handler body or in a validation trait rather than in a declarative
  constraint, both passes treated the assumption as guarded. A reader that only sees
  declarative constraints would have labelled those items `real`, and the two labels
  would diverge in a systematic, not random, way.
- n = 18 is small. One label moves the rate by 5.6 points and the interval is wide
  enough (1.0% – 25.8%) to be consistent with a construction precision anywhere from
  negligible to a quarter.

## What the second reader found

The single systematic failure across almost every item is a rule that fires on the
*absence of a declarative constraint* rather than on the absence of a check. In
practice the check the hypothesis says is missing was present in one of three places the
declarative surface does not show: a handler-body authorisation call, a relation or
key-equality check performed inside a validation trait or `access_control` function, or
a load path that rejects an account whose owning program, length or discriminator is
wrong. In every such case the assumption *is* guarded, so the hypothesis is overstated
even where its syntactic trigger really is absent.

The one real item is the opposite case: the relation is absent from the declaration, is
not restored anywhere in the handler, and a sibling instruction that writes the same
record does bind it.

Private label files (not committed): `_orchestration/private/tune-precision-r3/labels/`
(`readerA.json`, `readerB.json`, `readerA.reasons.json`, `readerB.reasons.json`,
`adjudication.json`).
