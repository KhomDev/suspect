# R8 FINAL Corpus Expansion Plan (+21 Units: 29 -> 50)

Metadata-only plan prepared without opening any sealed split labels (V1, V2, or FINAL).

## 1. Current State & Preregistered Constraints

- Current Solana corpus (`eval/recall-sol-v1..v5`): **103 units** total (**39 DEV**, **19 V1**, **16 V2**, **29 FINAL**).
- Preregistered Solana FINAL minimum (`eval/PREREGISTRATION.md`): **>= 50 units** from **>= 4 clusters**, no cluster > 30% (R8 target: keep max cluster share **<= 15%**).
- Current gap: **short by 21 FINAL units** (18 clusters currently in FINAL; largest FINAL cluster is `gmx-zenith` at 5/29 = 17.2%; largest global cluster is `gmx-zenith` at 14/103 = 13.6%).

## 2. Why `eval/recall-sol-v*` Was Not Mutated Without Sign-Off

- `eval/PREREGISTRATION.md` (§3.4 / Amendment 4) and `eval/tools/fetch.py --all --check` enforce the deterministic salted-hash split rule (`int(sha256((salt + '|' + unit_id).encode()).hexdigest()[:8], 16) % 100`: 0–39 DEV, 40–59 V1, 60–74 V2, 75–99 FINAL).
- Directly assigning +21 units to `FINAL` without a preregistration amendment violates `fetch.py --all --check` and breaks CI.
- Under the existing 25% FINAL hash yield (buckets 75–99), reaching +21 FINAL units strictly by salted hash requires **~84 newly curated real-world Solana vulnerability units**, each with a cloned `vuln_commit` + `fix_commit`, sealed `tree_sha1`, private `labels_sealed` file, and verified non-overlap with the 185 repos in `eval/repo_roles.json`.

## 3. Live-Verified Non-Overlapping Candidate Sources (2026-12-26)

Every candidate below was checked live via GitHub API and verified `FREE` (zero overlap with `eval/repo_roles.json` across `UNIT-SOURCE`, `TUNE`, `GATE`, `MAP-PUBLIC`, and `PLANT-TEST`):

| Candidate Cluster | Repo | License | Verified Anchor / PR / Commit | Est. Units | Overlap Check |
|---|---|---|---|---:|---|
| `kudelski-audius` | `github.com/AudiusProject/apps` (formerly `audius-protocol`) | Apache-2.0 | PR #2444 (`[AUD-1444] Update instruction loaders`): base `38cc6961daa42b696796634283cfa1a22c63ce0a`, merge `2a37bcff1bb1a82efdf187d1723b3457dc0dcb9b` | 4–5 (4H, 1M) | `FREE` |
| `neodyme-neon-evm` | `github.com/neonlabsorg/neon-evm` | Public (`NOASSERTION`, verify file) | Neodyme & Ackee Solana EVM-interpreter audits (public repo, `develop` default branch) | 4–6 | `FREE` |
| `accretion-realms-gpl` | `github.com/solana-labs/governance-program-library` | Public (`NOASSERTION`, verify file) | Realms governance add-ins (separate from SPL panel repos) | 3–5 | `FREE` |
| `c4-2025-08-solana-foundation` | `github.com/code-423n4/2025-08-solana-foundation` | Verify contest repo licence | Code4rena August 2025 Solana Foundation contest | 4–6 | `FREE` |
| `ackee-public-solana` | `github.com/Ackee-Blockchain/public-audit-reports` | Public audit archive | Enumerate Solana reports in `2024/`–`2026/` excluding `TUNE`/panel repos | 4–6 | Archive verified |

**Explicitly verified exclusions (do NOT mine):**
- `github.com/Kamino-Finance/klend`: verified `TUNE` in `eval/repo_roles.json` (excluded).
- Marinade, Drift, Meteora, marginfi, Squads v4, SPL family: previously excluded for panel/TUNE exposure.
- Private/closed repos (Sanctum, deBridge, Pye, Zeta) and fixes absent from public git history.

## 4. Cluster-Cap Budget (<= 15% Target)

- Adding 21 FINAL units brings FINAL to 50 units: existing largest cluster `gmx-zenith` drops from 5/29 (17.2%) to **5/50 (10.0%)**.
- Capping each new cluster at **<= 5 units in FINAL** keeps every FINAL cluster **<= 10.0%** (well below both the 15% R8 target and the 30% preregistered cap).

## 5. Execution Options Requiring Owner Sign-Off

- **Option A (No preregistration amendment):** Run a full `eval/recall-sol-v6` collection wave of ~84 verified units across >= 12 new clusters using the existing salted-hash rule (~21 expected in FINAL).
- **Option B (Amendment 12 — FINAL-only wave):** Owner approves a preregistration amendment authorizing a `FINAL`-only `eval/recall-sol-v6` wave of 21–25 units across >= 6 new clusters (<= 4 units/cluster), with `fetch.py --all --check` updated to validate the amended wave.
