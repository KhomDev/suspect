# recall-sol-v1 - sealed recall benchmark, Solana

One unit is one real, confirmed vulnerability in one codebase (prompt §3.1).
The salt in `inventory.json` was committed before collection ended. The split is
salted-hash, deterministic and re-computable by `eval/tools/split.py`.

## Tiers and targets (prompt §3.2)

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

- Hash over git blob / raw upstream bytes, never a Windows working-tree file.
- Third-party code is pinned by repo+commit and cloned at run time into the
  gitignored `.corpus/`; it is never vendored here.
- Third-party text is pointer + sha256 only unless its licence allows copying.
- Every candidate gets a row in `SEARCH_LOG.md`, including dead ends.
- Ground-truth spans come from the fix diff via `eval/tools/gt_from_fix.py`.
- Nobody runs `suspect` or reads tool output on V/FINAL units before their round.
