# Real-code panel - r3c-fixed

DEV only. No ground truth, no recall number, never a benchmark unit (prompt §4.0). Programs are pinned by repo and commit in `pins.json` and cloned into the gitignored `.corpus/panel/`.

Body resolution: an entry point counts when it has body facts (writes, sinks, arithmetic or guards) or an `Unknown` with a reason. A silently empty entry point counts against the rate; that is the defect R1-1 fixes.

Anchor programs

| program | commit | tree | LOC | entry pts | resolved | silent | writes | sinks | Other accts | hyps | parked | not examined |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| orca-whirlpools | cc683ec92acb | 42035180e94b | 52757 | 65 | 65 (100.0%) | 0 | 50 | 30 | 0/494 (0.0%) | 68 (1.3/kLOC) | 7 | 70/455 (15.4%) |
| raydium-clmm | 6d7a0f82d2f2 | 8403f1e2dac0 | 27681 | 37 | 37 (100.0%) | 0 | 32 | 26 | 0/315 (0.0%) | 45 (1.6/kLOC) | 3 | 7/259 (2.7%) |
| marginfi-v2 | 8665b8d1afc4 | 6a51fb6f91a5 | 47444 | 124 | 124 (100.0%) | 0 | 81 | 41 | 0/893 (0.0%) | 113 (2.4/kLOC) | 24 | 112/868 (12.9%) |
| squads-v4 | 3a39735d0c56 | 6e8e46d29870 | 5792 | 36 | 36 (100.0%) | 0 | 32 | 13 | 0/156 (0.0%) | 22 (3.8/kLOC) | 1 | 7/252 (2.8%) |
| marinade-liquid-staking | 6909edc329db | d95ba9fadd32 | 7977 | 29 | 29 (100.0%) | 0 | 22 | 16 | 0/241 (0.0%) | 13 (1.6/kLOC) | 2 | 0/203 (0.0%) |
| kamino-klend | 686913ee421e | 357050267d69 | 29830 | 67 | 67 (100.0%) | 0 | 52 | 38 | 0/657 (0.0%) | 40 (1.3/kLOC) | 3 | 35/469 (7.5%) |
| tensor-marketplace | 8be7f2c3d60c | 8d8134297282 | 9805 | 36 | 36 (100.0%) | 0 | 7 | 35 | 0/563 (0.0%) | 168 (17.1/kLOC) | 0 | 7/252 (2.8%) |
| meteora-damm-v2 | ca5cc75a6915 | 221761792885 | 12917 | 40 | 40 (100.0%) | 0 | 24 | 18 | 0/289 (0.0%) | 33 (2.6/kLOC) | 1 | 35/280 (12.5%) |

## Native / Pinocchio programs

The native/Pinocchio frontend (R3 B4) resolves `entrypoint!`/
`program_entrypoint!`, the dispatch `match`, `next_account_info` /
`split_first` account order, `invoke`/`invoke_signed` and lamport
moves. A crate with no entry point (an instruction/state library) is
reported with zero entry points and the reason, never guessed.

| program | framework | entry pts | resolved | silent | accounts | writes | sinks | hyps | not examined | status |
|---|---|---|---|---|---|---|---|---|---|---|
| spl-token-lending | solana-native | 16 | 16 (100.0%) | 0 | 120 | 15 | 10 | 1 | 0/112 | ok |
| spl-token-swap | solana-native | 6 | 6 (100.0%) | 0 | 80 | 1 | 6 | 2 | 0/42 | ok |
| pinocchio-token | solana-pinocchio | 0 | 0 (-) | 0 | 0 | 0 | 0 | 0 | 0/0 | ok |

## Pooled (Anchor)

- entry points: 434; body-resolved 434 (100.0%); silently empty 0
- account-kind `Other`: 0/3608 (0.0%)
- hypotheses: 502 over 194203 LOC (2.6 per kLOC)
- not examined: 273/3038 (9.0%)

Per-generator: SX01=6, SX02=234, SX06=14, SX07=17, SX08=217, SX21=14

## Pooled (native + Pinocchio)

- entry points: 22; body-resolved 22 (100.0%); silently empty 0
- hypotheses: 3 over 32003 LOC (0.1 per kLOC)

Per-generator: SX02=3

## Reserved candidates (not examined)

- `https://github.com/raydium-io/raydium-cp-swap` at `3d69122790e97cd6aff24e8ba95940793773f58c`: reserved benchmark-unit candidate; not a panel program and not examined in this session. It had a critical Immunefi finding in March 2025. Pinning it as a panel program would permanently forbid using it as a benchmark unit (prompt 4.0). The panel does not need it: eight other Anchor programs cover the same constructs. Decision recorded before anyone looks at the fix.

