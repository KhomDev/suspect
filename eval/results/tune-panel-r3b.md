# Real-code panel - r3b local SX08+SX21

DEV only. No ground truth, no recall number, never a benchmark unit (prompt §4.0). Programs are pinned by repo and commit in `pins.json` and cloned into the gitignored `.corpus/panel/`.

Body resolution: an entry point counts when it has body facts (writes, sinks, arithmetic or guards) or an `Unknown` with a reason. A silently empty entry point counts against the rate; that is the defect R1-1 fixes.

## Anchor programs

| program | commit | tree | LOC | entry pts | resolved | silent | writes | sinks | Other accts | hyps | parked | not examined |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| orca-whirlpools | cc683ec92acb | 42035180e94b | 52757 | 65 | 65 (100.0%) | 0 | 50 | 30 | 0/494 (0.0%) | 58 (1.1/kLOC) | 7 | 50/325 (15.4%) |
| raydium-clmm | 6d7a0f82d2f2 | 8403f1e2dac0 | 27681 | 37 | 37 (100.0%) | 0 | 32 | 26 | 0/315 (0.0%) | 38 (1.4/kLOC) | 3 | 5/185 (2.7%) |
| marginfi-v2 | 8665b8d1afc4 | 6a51fb6f91a5 | 47444 | 124 | 124 (100.0%) | 0 | 81 | 41 | 0/893 (0.0%) | 113 (2.4/kLOC) | 24 | 80/620 (12.9%) |
| squads-v4 | 3a39735d0c56 | 6e8e46d29870 | 5792 | 36 | 36 (100.0%) | 0 | 32 | 13 | 0/156 (0.0%) | 22 (3.8/kLOC) | 1 | 5/180 (2.8%) |
| marinade-liquid-staking | 6909edc329db | d95ba9fadd32 | 7977 | 29 | 29 (100.0%) | 0 | 22 | 16 | 0/241 (0.0%) | 13 (1.6/kLOC) | 2 | 0/145 (0.0%) |
| kamino-klend | 686913ee421e | 357050267d69 | 29830 | 67 | 67 (100.0%) | 0 | 52 | 38 | 0/657 (0.0%) | 40 (1.3/kLOC) | 3 | 25/335 (7.5%) |
| tensor-marketplace | 8be7f2c3d60c | 8d8134297282 | 9805 | 36 | 36 (100.0%) | 0 | 7 | 35 | 0/563 (0.0%) | 168 (17.1/kLOC) | 0 | 5/180 (2.8%) |
| meteora-damm-v2 | ca5cc75a6915 | 221761792885 | 12917 | 40 | 40 (100.0%) | 0 | 24 | 18 | 0/289 (0.0%) | 33 (2.6/kLOC) | 1 | 25/200 (12.5%) |

## Native / Pinocchio programs (frontend not implemented yet)

| program | framework | commit | tree | status |
|---|---|---|---|---|
| spl-token-lending | solana-native | 264ca72de06b | d07c2912866b | fetched (frontend not implemented) |
| spl-token-swap | solana-native | 264ca72de06b | d07c2912866b | fetched (frontend not implemented) |
| pinocchio-token | solana-pinocchio | b45dd2a98e34 | 08433530de75 | fetched (frontend not implemented) |

## Pooled (Anchor)

- entry points: 434; body-resolved 434 (100.0%); silently empty 0
- account-kind `Other`: 0/3608 (0.0%)
- hypotheses: 485 over 194203 LOC (2.5 per kLOC)
- not examined: 195/2170 (9.0%)

Per-generator: SX01=6, SX02=234, SX06=14, SX08=217, SX21=14

## Reserved candidates (not examined)

- `https://github.com/raydium-io/raydium-cp-swap` at `3d69122790e97cd6aff24e8ba95940793773f58c`: reserved benchmark-unit candidate; not a panel program and not examined in this session. It had a critical Immunefi finding in March 2025. Pinning it as a panel program would permanently forbid using it as a benchmark unit (prompt 4.0). The panel does not need it: eight other Anchor programs cover the same constructs. Decision recorded before anyone looks at the fix.

