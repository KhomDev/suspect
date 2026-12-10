# recall-sol-v5

Sealed 2026-12-02 (commit 6b1eb09, salt committed before any unit was collected, zero units). R5 adds
28 production units. Split rule unchanged: `int(sha256(salt|unit_id)[:8],16) % 100`, 0-39 DEV, 40-59 V1, 60-74 V2, 75-99 FINAL.
Salt: `8aae3d73664a7b29ed5fc9ebce5a7065`. Units are pointers (repo, vuln commit, fix commit, tree hash); no source is redistributed.
Private labels (GT spans; mechanism and confirmation of every non-DEV unit) live outside the repo in `_orchestration/private/suspect-labels/recall-sol-v5.json`.

## What is in it

- 28 units, all `program_kind = production`, all `late_sealed`, tiers: {'A': 26, 'X': 2}.
- Clusters (11): jito-restaking (5), phoenix-v1 (2), wormhole-ntt (1), pyth-lazer (1), wormhole-core-2022 (1), cashio (1), chorusone-solido (3), mango-v3 (3), metadao-futarchy (2), inch-solana-crosschain (3), gamma-swap (6).
- Splits (after forced DEV): {'V2': 5, 'DEV': 13, 'FINAL': 6, 'V1': 4}. Six `gamma-swap` units are forced DEV by lineage (fork of a forced-DEV repo); `split_by_hash` records what the salt gave.
- Every unit carries R5's new fields: `runnable_tests` (yes/no/unknown, heuristic token grep, see BACKFILL_R5.md), `runnable_test_path`, `toolchain_hint`, `instruction_level` (recorded before any run), `program_kind`.
- Sources: OtterSec (Jito x3, NTT x1), Certora (Jito x2), MadShield (Phoenix x2), Zellic (Pyth Lazer x1), Neodyme (Solido x3, Mango v3 x3, MetaDAO x2), Offside Labs (1inch Solana cross-chain x3, GooseFX Gamma Swap x6), two incident post-mortems with a public fix commit (Wormhole 2022, Cashio 2022).
- No training (arena, CodeHawks, CTF) units: 0% of this round's additions (cap 20%).

Files: `inventory.json`, `SEARCH_LOG.md`, `VERIFICATION.md`, `KAPPA_R5.md`, `SEVERITY_AND_STRATA.md`, `BACKFILL_R5.md`, `RUNNABLE_BACKFILL.json`, `GATE_CANDIDATES.md`, `FIRMS.md`.

## Units
| unit | cluster | tier | split | program_kind | instruction_level | runnable_tests | severity at source |
|---|---|---|---|---|---|---|---|
| `sol-jito-burn-unauth` | jito-restaking | A | V2 | production | true | yes | CRITICAL (OS-JRS-ADV-00) |
| `sol-jito-ticket-desync-dos` | jito-restaking | A | V2 | production | true | yes | HIGH (OS-JRS-ADV-02) |
| `sol-jito-share-inflation` | jito-restaking | A | DEV | production | true | yes | HIGH (OS-JRS-ADV-04) |
| `sol-jito-certora-epochs` | jito-restaking | A | DEV | production | true | yes | High (Certora H-02) |
| `sol-jito-certora-overunstake` | jito-restaking | A | FINAL | production | true | yes | High (Certora v2 H-02) |
| `sol-phx-limit-crosses-book` | phoenix-v1 | A | V2 | production | false | yes | Medium (SHIELD_PHNX_001) |
| `sol-phx-seat-market-binding` | phoenix-v1 | A | DEV | production | false | yes | Medium (SHIELD_PHNX_002) |
| `sol-ntt-gov-replay` | wormhole-ntt | A | V2 | production | true | yes | HIGH (OS-WPH-ADV-00) |
| `sol-pyth-lazer-sig-bypass` | pyth-lazer | A | FINAL | production | true | yes | Critical (Zellic 3.1) |
| `sol-wormhole-verify-sigs-2022` | wormhole-core-2022 | X | V1 | production | true | yes | Critical (incident, 120k wETH minted) |
| `sol-cashio-print-cash-bank` | cashio | X | DEV | production | true | unknown | Critical (incident, ~$50M) |
| `sol-solido-deposit-reserve` | chorusone-solido | A | V2 | production | true | yes | Critical (Neodyme 2021-08, Lido on Solana) |
| `sol-anker-sellrewards-program` | chorusone-solido | A | V1 | production | true | yes | Critical (Neodyme 2022-04, Anker on Solana) |
| `sol-anker-sellrewards-sandwich` | chorusone-solido | A | FINAL | production | true | yes | High (Neodyme 2022-04, Anker on Solana) |
| `sol-mango3-orderbook-sides` | mango-v3 | A | DEV | production | false | yes | Critical (Neodyme Mango v3) |
| `sol-mango3-perp-overflow` | mango-v3 | A | FINAL | production | false | yes | High (Neodyme Mango v3) |
| `sol-mango3-bankruptcy-vault` | mango-v3 | A | DEV | production | true | no | Medium (Neodyme Mango v3) |
| `sol-metadao-metadata-manip` | metadao-futarchy | A | FINAL | production | true | unknown | Medium (Neodyme ND-MTD1-M1) |
| `sol-metadao-proposal-settle` | metadao-futarchy | A | DEV | production | true | unknown | Medium (Neodyme ND-MTD1-M2) |
| `sol-inch-escrow-amount` | inch-solana-crosschain | A | FINAL | production | true | yes | High (Offside Labs finding 01) |
| `sol-inch-mint-validation` | inch-solana-crosschain | A | V1 | production | true | yes | Medium (Offside Labs finding 03) |
| `sol-inch-dst-amount` | inch-solana-crosschain | A | V1 | production | true | yes | Medium (Offside Labs finding 04) |
| `sol-gamma-freq-swap-dos` | gamma-swap | A | DEV | production | false | yes | High (Offside Labs finding 01) |
| `sol-gamma-lp-lock` | gamma-swap | A | DEV | production | true | yes | Medium (Offside Labs finding 02) |
| `sol-gamma-open-time` | gamma-swap | A | DEV | production | true | yes | Medium (Offside Labs finding 03) |
| `sol-gamma-vol-index` | gamma-swap | A | DEV | production | false | yes | Medium (Offside Labs finding 04) |
| `sol-gamma-vol-bypass` | gamma-swap | A | DEV | production | false | yes | Medium (Offside Labs finding 05) |
| `sol-gamma-cum-price` | gamma-swap | A | DEV | production | true | yes | Medium (Offside Labs finding 06) |
