# Audit Remediation & Unseen-Repo Evaluation

This report documents the remediation of the engineering, benchmark, and documentation defects identified in the post-0.3.0 audit on branch `s/audit-remediation`.

## 1. Engineering Remediation Summary

1. **Ported all 16 commits from `audit/suspect-fixes` onto `0.3.0` (`b5bbb1a`):**
   - Fixed inverted Anchor and Native Solana check polarity (`e9a7d82`): a check is only recorded as enforced when its failure rejects the instruction, and rejection conditions (`!=`, `!cond`) are inverted into enforced predicates (`==`, `cond`).
   - Pinned the 3-instruction Anchor reproducer (`checked` vs `only_logs` vs `bypass` with `|| total == 0`) in `tests/anchor_rejection_polarity.rs`.
   - Hardened `confirm` against binary-path code injection and out-of-tree target execution.
   - Fixed `scan` unread-input reporting, `relations` expression parsing, `parse` bracketless-run guard, and `map` unresolved-facts accounting.
2. **Removed fabricated Solidity `only*` modifier heuristic (`080b4d6`):**
   - Unresolved Solidity modifiers whose names start with `only` (including nonexistent modifiers and `onlyIfPoolManagerLocked` in Uniswap `v4-periphery`) now emit IR `Unknown` instead of fabricating `checks msg_sender` or masking `no_signer`.
3. **Surfaced honest `Unknown` facts across Foundry, Vyper, Move, and CosmWasm (`080b4d6`):**
   - All 15 previously zero-unknown non-Solana repos (including `permit2`, `openzeppelin-contracts`, `solady`, `v4-periphery`, `curve-dao-contracts`, `deepbookv3`, `aux-exchange`, and `cw-plus`) 
     and all 8 brand-new unseen repos now report non-zero IR `Unknown` counts in `blind_spots`, pinned by `tests/frontend_unknowns.rs`.
4. **Documentation & Zero-Regression Script Fixes (`080b4d6`):**
   - Corrected `README.md` (`cargo install` availability and map accuracy contradiction), `docs/history/research-r8.md` (commit hash and two packet SHA-256 checksums), and the zero-regression comparison script so `missing_both` cells fail rather than counting as matches.

## 2. Verification of Previously Inverted Native Solana Cells

Full before/after evidence is recorded in `eval/audit-remediation/native_inversion_check.json`.

- **Adjudicated R7/R8 native cells previously scored `correct` while printing rejection `!=`:** **12 / 12 fixed** (0 remaining `!=` claims; all 12 now emit enforced `==` checks).
- **Full R8 native population rows containing rejection `!=` (`token-vesting` + `light-protocol-v1`):** **21 / 21 fixed** (0 remaining `!=` claims).

## 3. Runtime, Peak RSS & Honest `Unknown` Coverage (30 Repos)

Full per-repo measurements (1 warmup + 5 sequential timed runs) are recorded in `eval/audit-remediation/runtime_quiet.json`.

> **Idle-Box Measurement:** The orphaned R11 `cargo-mutants` loop (PID 287112 and its verified child processes) was stopped, and the benchmark was re-run on the idle 8-core host (`box_idle: true`; 1-minute `load average` 0.79 before and 0.98 after; 0 concurrent `cargo`/`rustc` processes before and after). The 5- and 15-minute load averages (9.46/16.13 before, 8.81/15.74 after) still reflect the earlier mutants activity, but no competing build was running during timing. Wall-ms figures below are therefore quiet measurements, comparable to the quiet R9 baseline. Against quiet R9, the remediated binary is slower on the existing repos: Solana 665.61 vs 587.68 ms (+13.3%), Foundry 194.73 vs 169.74 ms (+14.7%), Vyper 89.33 vs 54.97 ms (+62.5%). No speedup is claimed.

### Ecosystem Summary

| Corpus | Ecosystem | Repos | Sum Median Wall (ms) | Min–Max Sum (ms) | Quiet R9 Baseline (ms) | Max Peak RSS (MB) | Instructions | Cells | IR Unknowns |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| existing_22 | solana | 7 | 665.61 | 638.96–717.96 | 587.68 | 46.36 | 187 | 1122 | 609 |
| existing_22 | foundry | 4 | 194.73 | 175.00–240.17 | 169.74 | 30.01 | 722 | 1453 | 582 |
| existing_22 | vyper | 3 | 89.33 | 62.96–98.92 | 54.97 | 27.86 | 693 | 2016 | 288 |
| existing_22 | move | 4 | 333.33 | 312.68–391.30 | — | 29.52 | 2432 | 3969 | 2099 |
| existing_22 | cosmwasm | 4 | 701.83 | 649.20–769.82 | — | 66.84 | 434 | 1184 | 592 |
| unseen_8 | solana | 2 | 2179.41 | 2108.18–2282.37 | — | 159.91 | 42 | 298 | 21 |
| unseen_8 | foundry | 2 | 26.75 | 24.42–32.79 | — | 29.52 | 69 | 184 | 53 |
| unseen_8 | vyper | 1 | 7.93 | 6.99–8.32 | — | 29.52 | 74 | 217 | 6 |
| unseen_8 | move | 1 | 35.18 | 29.04–40.68 | — | 29.52 | 357 | 666 | 121 |
| unseen_8 | cosmwasm | 2 | 157.09 | 150.18–165.87 | — | 29.52 | 103 | 249 | 80 |

### Per-Repo Honest `Unknown` Counts (All 30 Repos)

| Corpus | Ecosystem | Repo | Instructions | Cells | IR Unknowns | Median Wall (ms) | Peak RSS (MB) |
|---|---|---|---:|---:|---:|---:|---:|
| existing_22 | solana | `light-protocol-v1` | 2 | 18 | 0 | 342.41 | 46.36 |
| existing_22 | solana | `squads-mpl` | 33 | 154 | 31 | 24.23 | 14.02 |
| existing_22 | solana | `clockwork` | 49 | 244 | 133 | 93.33 | 18.34 |
| existing_22 | solana | `token-vesting` | 4 | 20 | 0 | 24.82 | 15.26 |
| existing_22 | solana | `perpetuals` | 34 | 253 | 302 | 125.76 | 18.17 |
| existing_22 | solana | `multisig` | 7 | 17 | 2 | 4.66 | 15.34 |
| existing_22 | solana | `quarry` | 58 | 416 | 141 | 50.40 | 16.38 |
| existing_22 | foundry | `solady` | 185 | 459 | 213 | 71.24 | 30.01 |
| existing_22 | foundry | `permit2` | 12 | 44 | 9 | 3.37 | 17.43 |
| existing_22 | foundry | `openzeppelin-contracts` | 475 | 824 | 232 | 96.84 | 23.32 |
| existing_22 | foundry | `v4-periphery` | 50 | 126 | 128 | 23.28 | 19.41 |
| existing_22 | vyper | `curve-dao-contracts` | 634 | 1850 | 231 | 79.12 | 27.86 |
| existing_22 | vyper | `vyper-agentic-payments` | 46 | 114 | 21 | 6.29 | 27.86 |
| existing_22 | vyper | `yearn-vesting-escrow` | 13 | 52 | 36 | 3.92 | 27.86 |
| existing_22 | move | `deepbookv3` | 1007 | 2235 | 355 | 129.45 | 29.52 |
| existing_22 | move | `contracts-sui` | 472 | 596 | 62 | 54.01 | 29.52 |
| existing_22 | move | `aptos-aave-v3` | 579 | 541 | 1305 | 68.80 | 29.52 |
| existing_22 | move | `aux-exchange` | 374 | 597 | 377 | 81.07 | 29.52 |
| existing_22 | cosmwasm | `cw-plus` | 63 | 156 | 37 | 141.50 | 32.74 |
| existing_22 | cosmwasm | `cw-nfts` | 20 | 8 | 4 | 91.36 | 29.52 |
| existing_22 | cosmwasm | `skip-go-cosmwasm-contracts` | 98 | 159 | 72 | 116.13 | 29.52 |
| existing_22 | cosmwasm | `launchpad` | 253 | 861 | 479 | 352.84 | 66.84 |
| unseen_8 | solana | `stake-pool` | 27 | 268 | 3 | 289.89 | 36.04 |
| unseen_8 | solana | `drift-protocol-v2` | 15 | 30 | 18 | 1889.52 | 159.91 |
| unseen_8 | foundry | `eas-contracts` | 30 | 52 | 15 | 12.16 | 29.52 |
| unseen_8 | foundry | `seaport` | 39 | 132 | 38 | 14.59 | 29.52 |
| unseen_8 | vyper | `curve-xdao` | 74 | 217 | 6 | 7.93 | 29.52 |
| unseen_8 | move | `suins-contracts` | 357 | 666 | 121 | 35.18 | 29.52 |
| unseen_8 | cosmwasm | `cw-tokens` | 42 | 145 | 50 | 72.75 | 29.52 |
| unseen_8 | cosmwasm | `nois-contracts` | 61 | 104 | 30 | 84.34 | 29.52 |

## 4. Brand-New Unseen-Repo Evaluation — Single Automated Source-Verified Pass (Human Adjudication Pending)

To eliminate repo reuse from R7–R11, we cloned **8 brand-new MIT/Apache-2.0 public GitHub repositories** with **0% overlap** against all 22 existing benchmark repos, `eval/panel/pins.json`, and `eval/recall-*/inventory.json` (pinned in `eval/audit-remediation/unseen_repos.json`):

| Ecosystem | Repo | Commit | License | Framework | Instructions | Cells | IR Unknowns |
|---|---|---|---|---|---:|---:|---:|
| solana | [stake-pool](https://github.com/solana-program/stake-pool) | `5492b68b37` | Apache-2.0 | native | 27 | 268 | 3 |
| solana | [drift-protocol-v2](https://github.com/drift-labs/protocol-v2) | `13e8e9b8d6` | Apache-2.0 | anchor | 15 | 30 | 18 |
| foundry | [eas-contracts](https://github.com/ethereum-attestation-service/eas-contracts) | `e6e970286f` | MIT | solidity | 30 | 52 | 15 |
| foundry | [seaport](https://github.com/ProjectOpenSea/seaport) | `cb29ff3fe4` | MIT | solidity | 39 | 132 | 38 |
| vyper | [curve-xdao](https://github.com/curvefi/curve-xdao) | `14a4d1ba8e` | MIT | vyper | 74 | 217 | 6 |
| move | [suins-contracts](https://github.com/MystenLabs/suins-contracts) | `8992da1ff2` | Apache-2.0 | move | 357 | 666 | 121 |
| cosmwasm | [cw-tokens](https://github.com/CosmWasm/cw-tokens) | `1db4b73879` | Apache-2.0 | cosmwasm | 42 | 145 | 50 |
| cosmwasm | [nois-contracts](https://github.com/noislabs/nois-contracts) | `86dba9a692` | Apache-2.0 | cosmwasm | 61 | 104 | 30 |

From the resulting **1,614 unseen population cells** (`eval/audit-remediation/unseen_population.jsonl`), we drew a deterministic 50-cell stratified packet (`eval/audit-remediation/unseen_packet.jsonl`, seed `2026122699`, 10 cells per ecosystem, SHA-256 locked in `eval/audit-remediation/unseen_packet.sha256`).

### Single Automated Source-Verified Pass (`auto_reader` — Human Adjudication Pending)

> **Methodology & Integrity Note:** This pass uses **one** clearly labeled automated source-verification reader (`auto_reader` in `eval/audit-remediation/unseen_labels_auto.jsonl`) that inspected the actual pinned source lines on disk for all 50 cells. It does **not** claim dual-reader independence or completed human review. A blind, ready-to-score human-review packet with `human_verdict: "PENDING_HUMAN_REVIEW"` is provided at `eval/audit-remediation/human_review_packet.md` and `eval/audit-remediation/human_review_packet.jsonl`.

| Ecosystem | Correct / Total | Strict Accuracy (Auto Pass) | Errors Found (Auto Pass) |
|---|---:|---:|---|
| Solana (`stake-pool`) | 10 / 10 | 100.0% | None (native `!=` rejection checks properly inverted to `==`) |
| Foundry (EAS, Seaport) | 6 / 10 | 60.0% | 4/4 errors: Solidity `if (cond) revert` guards still print raw rejection condition (`msg_sender != self._owner`, `self._signatures[...]`, `self.isPaused`) |
| Vyper (`curve-xdao`) | 9 / 10 | 90.0% | 1 error: compound `assert not self.is_killed or msg.sender == self.owner` misattributes `self.is_killed == msg_sender.key()` |
| Move (`suins-contracts`) | 10 / 10 | 100.0% | None |
| CosmWasm (cw-tokens, Nois) | 8 / 10 | 80.0% | 2 errors: missed cross-helper `config` guard in `get_randomness_after`; governance-only `sudo::withdraw` flagged as `no_signer` |
| **Overall** | **43 / 50** | **86.0%** | **7 real frontend errors surfaced on unseen repos (human review pending)** |

### Next Steps

1. Score `eval/audit-remediation/human_review_packet.md` / `human_review_packet.jsonl` with a human reviewer to replace `PENDING_HUMAN_REVIEW`.
2. Done: `eval/audit-remediation/runtime_quiet.json` was re-run on the idle box after stopping the orphaned R11 `cargo-mutants` loop (`box_idle: true`).
3. Fix the newly surfaced unseen-repo frontend bugs (especially Solidity `if (cond) revert` guard polarity and CosmWasm `sudo` `no_signer`) before any future release.
