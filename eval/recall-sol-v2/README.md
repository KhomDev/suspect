# recall-sol-v2 - sealed recall benchmark, Solana (Round R2)

A new corpus, sealed with a **new salt** before any unit was collected
(prompt §3.3). It does not modify `recall-sol-v1`, whose salt and units stay
sealed as committed.

The salt is fixed in `inventory.json` and this scaffold was the first commit of
the R2 collection round, before any generator code changed in R2.

## Why a second Solana corpus

`recall-sol-v1` holds 15 units from 5 clusters. Amendment 1 raised the Solana
target to ~200 non-S units, which needs a corpus that is sealed before the
second collection round. Units that no `suspect` session has read are sealed
here; the ones exposed to a prior session (Raydium cp-swap, OnRe, M extensions,
Orca whirlpools, Raydium CLMM) are **forced DEV** and are never V2/FINAL.

## Tiers and targets (prompt §3.2/§3.3)

| Tier | Meaning | Target |
|---|---|---|
| J | judged in a contest or bounty (H/M valid) | >= 40 |
| A | auditor finding, sponsor status fixed/resolved, fix commit found | >= 80 |
| ADV | public advisory with a patch commit (framework bugs kept as a separate stratum) | all in-domain |
| X | real incident with a public post-mortem and a locatable vulnerable commit | >= 15 |
| S | synthetic insecure/secure pairs | DEV only |
| N | negative controls | one per fix-bearing unit; >= 20 clean programs |

Solana total: >= 150 non-S units from >= 6 clusters, no cluster > 30%.

## Rules

Identical to `eval/recall-sol-v1/README.md`, plus:

- Every unit records `repo_roles`-compatible role checks: a repo in `TUNE`,
  `GATE` or `PLANT-TEST` may not become a unit of this corpus.
- Units from a repo the R1 review exposed (Raydium cp-swap, OnRe, M extensions,
  Orca whirlpools, Raydium CLMM) are forced `DEV`.
- Commit and push every 5 units; the last collection session lost work to a
  crash.
