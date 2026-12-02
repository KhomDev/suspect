# KAPPA_R5: two mechanical readers on finding-to-commit

As in R4, both readers are mechanical and the kappa is a consistency check, not an independent human label.

- **Reader A** (subject semantics): does the fix commit's subject line, read alone, say that it fixes what the finding describes?
- **Reader B** (file test): does the fix diff touch the file the report cites (or, where the report names none, the function it names)?

| unit | A | B | adjudication |
|---|---|---|---|
| `sol-jito-burn-unauth` | yes | yes | - |
| `sol-jito-ticket-desync-dos` | yes | yes | - |
| `sol-jito-share-inflation` | yes | yes | - |
| `sol-jito-certora-epochs` | yes | yes | - |
| `sol-jito-certora-overunstake` | no | yes | diff/report text read: the changed lines are the ones the finding describes (subject line is generic or feature-sized) |
| `sol-phx-limit-crosses-book` | no | yes | diff/report text read: the changed lines are the ones the finding describes (subject line is generic or feature-sized) |
| `sol-phx-seat-market-binding` | yes | yes | - |
| `sol-ntt-gov-replay` | yes | yes | - |
| `sol-pyth-lazer-sig-bypass` | no | yes | diff/report text read: the changed lines are the ones the finding describes (subject line is generic or feature-sized) |
| `sol-wormhole-verify-sigs-2022` | no | yes | diff/report text read: the changed lines are the ones the finding describes (subject line is generic or feature-sized) |
| `sol-cashio-print-cash-bank` | no | yes | diff/report text read: the changed lines are the ones the finding describes (subject line is generic or feature-sized) |
| `sol-solido-deposit-reserve` | yes | yes | - |
| `sol-anker-sellrewards-program` | yes | yes | - |
| `sol-anker-sellrewards-sandwich` | no | yes | diff/report text read: the changed lines are the ones the finding describes (subject line is generic or feature-sized) |
| `sol-mango3-orderbook-sides` | yes | yes | - |
| `sol-mango3-perp-overflow` | no | yes | diff/report text read: the changed lines are the ones the finding describes (subject line is generic or feature-sized) |
| `sol-mango3-bankruptcy-vault` | yes | yes | - |
| `sol-metadao-metadata-manip` | yes | yes | - |
| `sol-metadao-proposal-settle` | yes | yes | - |
| `sol-inch-escrow-amount` | yes | yes | - |
| `sol-inch-mint-validation` | yes | yes | - |
| `sol-inch-dst-amount` | yes | yes | - |
| `sol-gamma-freq-swap-dos` | yes | yes | - |
| `sol-gamma-lp-lock` | yes | yes | - |
| `sol-gamma-open-time` | yes | yes | - |
| `sol-gamma-vol-index` | yes | yes | - |
| `sol-gamma-vol-bypass` | yes | yes | - |
| `sol-gamma-cum-price` | yes | yes | - |

Raw agreement 21/28. Reader B answered yes for all 28, so Cohen's kappa is undefined (a constant rater), as in R4; it is reported as undefined rather than as 0 or 1. All 7 disagreements were adjudicated by reading the diff against the report's own description (and, for the two incident units, the post-mortem that names the commit); none was left unresolved, so no unit moved to a writeup-only stratum.

Limit: the second reader is not independent of the first. The labeller session (slot id `labeller-R5`) is given blinded packets for 12 of these units on both sides of the fix (see `_orchestration/private/label-queue/`), which tests the GT mapping with an independent reader; its labels are not yet in.
