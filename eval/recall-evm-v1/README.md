# recall-evm-v1 - sealed recall benchmark, Solidity

One unit is one real, confirmed vulnerability in one codebase (prompt §3.1).
The salt in `inventory.json` was committed before collection ended.

## Targets (prompt §3.2)

| Tier | Target (Solidity) |
|---|---|
| J | >= 150 |
| A | >= 100 |
| ADV | >= 20 |
| X | >= 50 |
| S | DEV only |
| N | one per fix-bearing unit; >= 20 clean programs |

Solidity total: >= 300 non-S units from >= 8 clusters, no cluster > 25%.

Public EVM benchmarks (EVMbench, Web3Bugs, DAppSCAN, ScaBench, SC-Bench) are
**DEV by rule** unless sealed by hash before any generator code existed and
nobody on the session had read them. Fresh FINAL units come from contests and
incidents newer than any public benchmark.

Rules are identical to `recall-sol-v1/README.md`.
