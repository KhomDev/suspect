# Real-code panel - baseline at `c60114f` (before round R1)

Recorded 2026-12-01 with the session's own binary on the same pinned panel. This
is the reproduction of review defect D1/D2: the frontend read the `#[program]`
body only, so real handlers were never entered.

DEV only; no ground truth; never a benchmark unit. See `pins.json`.

| program | LOC | entry pts | body-resolved | silently empty | writes | sinks | Other accts | hypotheses | parked | not examined |
|---|---|---|---|---|---|---|---|---|---|---|
| orca-whirlpools | 52757 | 65 | 0 (0.0%) | 65 | 0 | 0 | 136/494 (27.5%) | 120 | 120 | 0/195 (0.0%) |
| raydium-clmm | 27681 | 37 | 2 (5.4%) | 35 | 0 | 0 | 112/315 (35.6%) | 90 | 90 | 0/111 (0.0%) |
| marginfi-v2 | 47444 | 124 | 0 (0.0%) | 124 | 0 | 0 | 82/893 (9.2%) | 1048 | 1048 | 0/372 (0.0%) |
| squads-v4 | 5792 | 36 | 0 (0.0%) | 36 | 0 | 0 | 6/149 (4.0%) | 63 | 63 | 3/108 (2.8%) |
| marinade-liquid-staking | 7977 | 29 | 0 (0.0%) | 29 | 0 | 0 | 44/215 (20.5%) | 102 | 102 | 0/87 (0.0%) |
| kamino-klend | 29830 | 67 | 0 (0.0%) | 67 | 0 | 0 | 123/446 (27.6%) | 115 | 115 | 6/201 (3.0%) |
| tensor-marketplace | 9805 | 36 | 0 (0.0%) | 36 | 0 | 0 | 115/561 (20.5%) | 230 | 230 | 0/108 (0.0%) |
| meteora-damm-v2 | 12917 | 40 | 0 (0.0%) | 40 | 0 | 0 | 85/262 (32.4%) | 104 | 104 | 9/120 (7.5%) |

Pooled (Anchor):

- entry points 434; body-resolved 2 (0.5%); silently empty 432
- account-kind `Other`: 703/3335 (21.1%)
- hypotheses: 1872 over 194,203 LOC (9.6 per kLOC)
- not examined: 18/1302 (1.4%) - the honesty defect: everything "examined" while
  no write or sink was seen
- per-generator: SX01=1079, SX02=793, SX06=0
- writes: 0; sinks: 0 on every program

The post-R1 panel is in `PANEL.md`.
