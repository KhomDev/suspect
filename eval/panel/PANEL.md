# Real-code panel - after R1-1..R1-7 (review round R1)

DEV only. No ground truth, no recall number, never a benchmark unit (prompt §4.0). Programs are pinned by repo and commit in `pins.json` and cloned into the gitignored `.corpus/panel/`.

Body resolution: an entry point counts when it has body facts (writes, sinks, arithmetic or guards) or an `Unknown` with a reason. A silently empty entry point counts against the rate; that is the defect R1-1 fixes.

## Anchor programs

| program | commit | LOC | entry pts | resolved | silent | writes | sinks | Other accts | hyps | parked | not examined |
|---|---|---|---|---|---|---|---|---|---|---|---|
| orca-whirlpools | 42035180e94b | 52757 | 65 | 65 (100.0%) | 0 | 46 | 30 | 0/494 (0.0%) | 0 (0.0/kLOC) | 0 | 30/195 (15.4%) |
| raydium-clmm | 8403f1e2dac0 | 27681 | 37 | 37 (100.0%) | 0 | 20 | 26 | 0/315 (0.0%) | 12 (0.4/kLOC) | 1 | 3/111 (2.7%) |
| marginfi-v2 | 6a51fb6f91a5 | 47444 | 124 | 124 (100.0%) | 0 | 72 | 41 | 0/893 (0.0%) | 13 (0.3/kLOC) | 6 | 54/372 (14.5%) |
| squads-v4 | 6e8e46d29870 | 5792 | 36 | 36 (100.0%) | 0 | 29 | 13 | 0/155 (0.0%) | 3 (0.5/kLOC) | 3 | 3/108 (2.8%) |
| marinade-liquid-staking | d95ba9fadd32 | 7977 | 29 | 29 (100.0%) | 0 | 22 | 16 | 0/241 (0.0%) | 1 (0.1/kLOC) | 0 | 0/87 (0.0%) |
| kamino-klend | 357050267d69 | 29830 | 67 | 67 (100.0%) | 0 | 16 | 21 | 0/652 (0.0%) | 2 (0.1/kLOC) | 2 | 75/201 (37.3%) |
| tensor-marketplace | 8d8134297282 | 9805 | 36 | 36 (100.0%) | 0 | 7 | 35 | 0/563 (0.0%) | 1 (0.1/kLOC) | 0 | 3/108 (2.8%) |
| meteora-damm-v2 | 221761792885 | 12917 | 40 | 40 (100.0%) | 0 | 24 | 18 | 0/262 (0.0%) | 0 (0.0/kLOC) | 0 | 15/120 (12.5%) |

## Native / Pinocchio programs (frontend not implemented yet)

| program | framework | commit | status |
|---|---|---|---|
| spl-token-lending | solana-native | d07c2912866b | ok |
| spl-token-swap | solana-native | d07c2912866b | ok |
| pinocchio-token | solana-pinocchio | 08433530de75 | ok |

## Pooled (Anchor)

- entry points: 434; body-resolved 434 (100.0%); silently empty 0
- account-kind `Other`: 0/3575 (0.0%)
- hypotheses: 32 over 194203 LOC (0.2 per kLOC)
- not examined: 183/1302 (14.1%)

Per-generator: SX01=19, SX02=7, SX06=6

## Reserved candidates (not examined)

- `https://github.com/raydium-io/raydium-cp-swap` at `3d69122790e97cd6aff24e8ba95940793773f58c`: reserved benchmark-unit candidate; not a panel program and not examined in this session. It had a critical Immunefi finding in March 2025. Pinning it as a panel program would permanently forbid using it as a benchmark unit (prompt 4.0). The panel does not need it: eight other Anchor programs cover the same constructs. Decision recorded before anyone looks at the fix.

