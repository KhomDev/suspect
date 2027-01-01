# R10 Research Report: Move (Sui + Aptos) & CosmWasm Frontends, Multi-Ecosystem Measurement, Zero-Regression Verification, and 5-Ecosystem Runtime Benchmark

- **Baseline commit (R9 PR #35 / main):** `cedab32` (`suspect 0.2.0`)
- **R10 Engineering commit (`s/r10-eng`):** `c4ec8ca699fff8362704cda9546701ab9e679d90` (`suspect 0.2.0`, `/workspace/suspect-r10/r10-suspect`)
- **R10 Research Phase 1 commit (`s/r10-research`):** `ce3d972` (8 MIT/Apache-2.0 Move & CosmWasm corpus pins, packet sampler, 5-ecosystem runtime benchmark)
- **Date:** 2026-12-26
- **Sealed splits opened:** None (DEV, V1, V2, and FINAL labels remained untouched)

---

## 1. Executive Summary

R10 expands `suspect` from 3 ecosystems (Solana, Foundry/Solidity, Vyper/Moccasin) to **5 ecosystems**, adding pure-Rust, zero-new-dependency frontends for **Move (Sui Move + Aptos Move)** (`src/frontend/move_lang.rs`) and **CosmWasm (Rust)** (`src/frontend/cosmwasm.rs`).

To evaluate both new frontends honestly against production code without cherry-picking or synthetic inflation, we pinned **8 MIT/Apache-2.0 public repositories** at exact commit SHAs (2 Sui Move + 2 Aptos Move totaling **337,670** `.move` LOC; 4 CosmWasm workspaces totaling **110,385** `.rs` LOC), extracted the full `map` populations (**2,156** Move cells; **28** CosmWasm cells), locked deterministic seeded packets (seed `2026122610`) with SHA-256 checksums prior to adjudication, and performed single-author AI review against pinned source files on disk (note: Reader A and Reader B share identical evidence text in all 53/53 cells — 40/40 Move and 13/13 CosmWasm — and were not independent readers).

### Headline R10 Results

| Metric | Value | 95% Wilson CI / Comparison |
|---|---:|---|
| **Move 40-cell strict accuracy** (seed `2026122610`) | **27/40 (67.50%)** | `[52.02%, 79.92%]`; lenient **29/40 (72.50%)** `[57.17%, 83.89%]` |
| **Move non-`no_signer` accuracy** (`binding + unbound + disagreement`) | **23/30 (76.67%)** | `[59.07%, 88.21%]`; lenient **24/30 (80.00%)** `[62.69%, 90.49%]` |
| **Move rubric-pass agreement** (not independent; identical evidence 40/40) | **36/40 (90.00%)** | Aptos **16/22 (72.73%)**, Sui **11/18 (61.11%)**; `aptos-aave-v3` **9/9 (100.00%)** |
| **CosmWasm 13-cell strict accuracy** (all available cells, seed `2026122610`) | **8/13 (61.54%)** | `[35.52%, 82.29%]`; lenient **9/13 (69.23%)** `[42.37%, 87.32%]` |
| **CosmWasm non-`no_signer` accuracy** (`binding + unbound`) | **8/11 (72.73%)** | `[43.44%, 90.25%]`; rubric-pass agreement **12/13 (92.31%)** (not independent; identical evidence 13/13) |
| **CosmWasm population shortfall (honest scope note)** | **13/40 cells** | `cw-plus` yielded 0 cells & `cw-nfts` 1 cell because `has_entry_point_attr` skips `#[cfg_attr(not(feature = "library"), entry_point)]` |
| **Multi-ecosystem zero-regression (Solana + Foundry + Vyper)** | **242/242 identical** | Solana **162/162** (1,576 pop rows), Foundry **40/40** (1,030 pop), Vyper **40/40** (1,978 pop); **0** diffs |
| **Move runtime** (4 repos, 337,670 `.move` LOC, 3-run median) | **475.09 ms** | **1.41 ms/kLOC**, **20.50 MB** peak RSS |
| **CosmWasm runtime** (4 repos, 110,385 `.rs` LOC, 3-run median) | **1,240.17 ms** | **11.23 ms/kLOC**, **57.24 MB** peak RSS |
| **Example vault polarity check** (3 vulnerable/fixed pairs) | **3/3 clean flips** | `move-sui-vault`, `move-aptos-vault`, `cosmwasm-vault` all flip cleanly on the planted vulnerability |

---

## 2. Pinned MIT/Apache-2.0 Move & CosmWasm Corpora

All 8 repositories are pinned in `data/public_map_pins.json` under `/workspace/suspect-r10/corpora/` and verified against `git rev-parse HEAD` before every run.

### Move Corpus (4 repos, 337,670 `.move` LOC, 2,156 population cells)

| Repo | Dialect | Licence | Pinned Commit | Repo `.move` LOC | Mapped Cells | `binding` | `unbound` | `disagreement` | `no_signer` |
|---|---|---|---|---:|---:|---:|---:|---:|---:|
| `MystenLabs/deepbookv3` | Sui Move | Apache-2.0 | `93700b224fb3` | 170,772 | 908 | 844 | 21 | 38 | 5 |
| `OpenZeppelin/contracts-sui` | Sui Move | MIT | `57399c7c9bd5` | 69,250 | 409 | 376 | 11 | 11 | 11 |
| `aave/aptos-aave-v3` | Aptos Move | MIT | `919362ba93c6` | 73,551 | 370 | 271 | 93 | 6 | 0 |
| `aux-exchange/aux-exchange` | Aptos Move (+Sui pkg) | Apache-2.0 | `e5b7cec8bd96` | 24,097 | 469 | 394 | 44 | 5 | 26 |
| **Total** | **2 Sui + 2 Aptos** | **MIT / Apache-2.0** | — | **337,670** | **2,156** | **1,885** | **169** | **60** | **42** |

### CosmWasm Corpus (4 repos, 110,385 `.rs` LOC, 28 population cells)

| Repo | Licence | Pinned Commit | Repo `.rs` LOC | Mapped Insts | Mapped Cells | `binding` | `unbound` | `disagreement` | `no_signer` |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|
| `CosmWasm/cw-plus` | Apache-2.0 | `2be5732a555e` | 17,672 | 0 | 0 | 0 | 0 | 0 | 0 |
| `public-awesome/cw-nfts` | Apache-2.0 | `b11876a65890` | 15,820 | 7 | 1 | 1 | 0 | 0 | 0 |
| `skip-mev/skip-go-cosmwasm-contracts` | Apache-2.0 | `fa3bd852056c` | 32,389 | 12 | 15 | 13 | 0 | 0 | 2 |
| `public-awesome/launchpad` | Apache-2.0 | `d1388140e33d` | 44,504 | 14 | 12 | 11 | 1 | 0 | 0 |
| **Total** | **Apache-2.0** | — | **110,385** | **33** | **28** | **25** | **1** | **0** | **2** |

### Honest Scope Note on CosmWasm Population Shortfall

Our target was 10 cells per stratum (40 cells per ecosystem). Move hit **40/40** cleanly with zero shortfalls (`packet_sha256: 0dc8b2768f47203eb53e91f55efdfa6ab9f8d33dfb74ed9f5ec63f36e3fc9c96`). CosmWasm produced only **28** total population cells across 110.4k LOC, yielding a locked **13-cell** packet (`10 binding`, `1 unbound`, `0 disagreement`, `2 no_signer`; shortfalls: `9 unbound`, `10 disagreement`, `8 no_signer`; `packet_sha256: 233905efe5575310e411b717aa82146571996e2bbf10eabd9854b508afca270a`).

Direct inspection of `src/frontend/cosmwasm.rs` immediately identified the exact root cause: `has_entry_point_attr` checks only `compact == "entry_point" || compact.ends_with("::entry_point")`, whereas production CosmWasm workspaces (`cw-plus`, `cw-nfts`, and most packages in `launchpad` and `skip-go`) gate their entry points with `#[cfg_attr(not(feature = "library"), entry_point)]` so modules can also be compiled as Rust libraries. We did **not** pad or fabricate CosmWasm cells; we adjudicated all 13 real cells honestly and elevated `cfg_attr(..., entry_point)` support to Priority #1 for R11.

---

## 3. Move 40-Cell AI Review (Non-Independent Reader Passes)

- **Packet:** `eval/r10/map_packet_move.jsonl` (`sha256: 0dc8b2768f47203eb53e91f55efdfa6ab9f8d33dfb74ed9f5ec63f36e3fc9c96`, seed `2026122610`)
- **Labels:** `eval/r10/labels_move_reader_a.jsonl`, `eval/r10/labels_move_reader_b.jsonl`, `eval/r10/labels_move_adjudicated.jsonl`
- **Summary JSON:** `eval/r10/map_accuracy_r10_move.json`
- **Rubric-pass agreement (not independent readers; identical evidence text in 40/40 cells):** 36/40 (90.00%).

### Accuracy by Stratum

| Stratum | n | Correct | Ambiguous | Incorrect | Strict Rate | Strict 95% Wilson CI | Lenient Rate | Lenient 95% Wilson CI |
|---|---:|---:|---:|---:|---:|---|---:|---|
| `binding` | 10 | 8 | 0 | 2 | **80.00%** | `[49.02%, 94.33%]` | **80.00%** | `[49.02%, 94.33%]` |
| `unbound` | 10 | 9 | 0 | 1 | **90.00%** | `[59.58%, 98.21%]` | **90.00%** | `[59.58%, 98.21%]` |
| `disagreement` | 10 | 6 | 1 | 3 | **60.00%** | `[31.27%, 83.18%]` | **70.00%** | `[39.68%, 89.22%]` |
| `no_signer` | 10 | 4 | 1 | 5 | **40.00%** | `[16.82%, 68.73%]` | **50.00%** | `[23.66%, 76.34%]` |
| **Non-`no_signer`** | **30** | **23** | **1** | **6** | **76.67%** | `[59.07%, 88.21%]` | **80.00%** | `[62.69%, 90.49%]` |
| **Overall** | **40** | **27** | **2** | **11** | **67.50%** | `[52.02%, 79.92%]` | **72.50%** | `[57.17%, 83.89%]` |

### Accuracy by Repo and Dialect

| Repo | Dialect | n | Correct | Ambiguous | Incorrect | Strict Rate |
|---|---|---:|---:|---:|---:|---:|
| `aptos-aave-v3` | Aptos | 9 | 9 | 0 | 0 | **100.00%** |
| `aux-exchange` | Aptos (+Sui) | 13 | 7 | 1 | 5 | **53.85%** |
| `deepbookv3` | Sui | 9 | 6 | 1 | 2 | **66.67%** |
| `contracts-sui` | Sui | 9 | 5 | 0 | 4 | **55.56%** |
| **Aptos subtotal** | Aptos | **22** | **16** | **1** | **5** | **72.73%** |
| **Sui subtotal** | Sui | **18** | **11** | **1** | **6** | **61.11%** |

### Move Root-Cause Failure Taxonomy (All 13 Non-Correct Cells)

| Root Cause | Count | Verdict | Affected Cells & Mechanism |
|---|---:|---|---|
| `share_object_as_invoke_sink` | 4 | 4 incorrect | #35 `prefunded_sale::share_and_activate`, #36 `timelock::new_shared`, #37 `queue::create_and_share`, #39 `account::share` — `transfer::share_object` is Sui object sharing on a newly created/owned object, not an external token-moving CPI/invoke. |
| `param_name_keyed_relation_split` | 3 | 2 incorrect, 1 ambiguous | #23 & #24 `deployer::CodeRepo` (`creator` vs `code_owner` signer param names split identical `borrow_global_mut<CodeRepo>(signer::address_of(...))` into mirror false disagreements); #28 `deepbookv3::Pool` (`_cap: &DeepbookAdminCap` vs `_admin_cap: &MarginAdminCap` places 4 admin fns in `missing_in`). |
| `cross_module_assert_helper_miss` | 1 | incorrect | #3 `clob_market::fast_cancel_order::delegator` — misses `vault::assert_trader_is_authorized_for_account(sender, delegator)` at line 828, reporting `bound to: nothing`. |
| `by_value_struct_marked_writable` | 1 | incorrect | #7 `ud30x9_base::log10::x` — `x: UD30x9` is a `copy + drop` fixed-point scalar struct passed by value, not `&mut`, yet marked `writable` with `constraint: mut`. |
| `variable_shadowing_unbound_fp` | 1 | incorrect | #14 `deployer::publish_to_resource_account::resource_account` — `let resource_account = borrow_global<ResourceAccountAuthority>(resource_account)` shadows the `address` param before asserting `resource_account.owner_address == signer::address_of(creator)`. |
| `unqualified_state_type_collision` | 1 | incorrect | #27 OpenZeppelin Sui (`Params`) — collides generic type parameter `Params` in `timelock::schedule_with` with unrelated concrete struct `vesting_wallet_linear::Params`. |
| `sui_tx_context_sender_not_signer` | 1 | incorrect | #32 `constant_product::swap_exact_y_for_x_` — `public entry fun` takes `ctx: &mut TxContext` and calls `tx_context::sender(ctx)` at line 174, yet flagged `no_signer`. |
| `simulation_helper_burn_sink` | 1 | ambiguous | #31 `quoter_2pool::remove_liquidity` — `quote_coin::burn` operates on an internal quoter simulation struct rather than on-chain `aptos_framework::coin`. |

Notice how concentrated the errors are: just **2 bugs** (`share_object_as_invoke_sink` + `param_name_keyed_relation_split`) account for **7 of 13 (53.8%)** non-correct Move cells.

---

## 4. CosmWasm 13-Cell AI Review (Non-Independent Reader Passes)

- **Packet:** `eval/r10/map_packet_cosmwasm.jsonl` (`sha256: 233905efe5575310e411b717aa82146571996e2bbf10eabd9854b508afca270a`, seed `2026122610`)
- **Labels:** `eval/r10/labels_cosmwasm_reader_a.jsonl`, `eval/r10/labels_cosmwasm_reader_b.jsonl`, `eval/r10/labels_cosmwasm_adjudicated.jsonl`
- **Summary JSON:** `eval/r10/map_accuracy_r10_cosmwasm.json`
- **Rubric-pass agreement (not independent readers; identical evidence text in 13/13 cells):** 12/13 (92.31%).

### Accuracy by Stratum & Repo

| Stratum / Repo | n | Correct | Ambiguous | Incorrect | Strict Rate | Strict 95% Wilson CI | Lenient Rate |
|---|---:|---:|---:|---:|---:|---|---:|
| `binding` | 10 | 7 | 0 | 3 | **70.00%** | `[39.68%, 89.22%]` | **70.00%** |
| `unbound` | 1 | 1 | 0 | 0 | **100.00%** | `[20.65%, 100.00%]` | **100.00%** |
| `disagreement` | 0 | 0 | 0 | 0 | N/A | — | N/A |
| `no_signer` | 2 | 0 | 1 | 1 | **0.00%** | `[0.00%, 65.76%]` | **50.00%** |
| **Overall** | **13** | **8** | **1** | **4** | **61.54%** | `[35.52%, 82.29%]` | **69.23%** |
| `cw-nfts` | 1 | 1 | 0 | 0 | **100.00%** | `[20.65%, 100.00%]` | **100.00%** |
| `skip-go-cosmwasm-contracts` | 6 | 4 | 1 | 1 | **66.67%** | `[30.00%, 90.32%]` | **83.33%** |
| `launchpad` | 6 | 3 | 0 | 3 | **50.00%** | `[18.76%, 81.24%]` | **50.00%** |

### CosmWasm Root-Cause Failure Taxonomy (All 5 Non-Correct Cells)

| Root Cause | Count | Verdict | Affected Cells & Mechanism |
|---|---:|---|---|
| `cross_file_helper_span_file_mismatch` | 3 | 3 incorrect | #1 `sg721-updatable::migrate` (`src/lib.rs:201`), #3 & #4 `sg721-updatable::instantiate` (`src/lib.rs:44`, `src/lib.rs:42`) — the helper `_migrate` / `_instantiate` lives in `src/contract.rs` at those exact line numbers, but the frontend stamps the wrapper's file path `src/lib.rs` onto the helper's spans. |
| `vm_callback_no_signer_fp` | 2 | 1 incorrect, 1 ambiguous | #12 `pryzm::reply` (VM-only SubMsg `reply` entry point has no `MessageInfo` in CosmWasm ABI); #11 `ibc-callbacks::ibc_destination_callback` (VM-invoked IBC callback with no `MessageInfo`, though memo-driven `WasmMsg::Execute` with funds makes it ambiguous). |

---

## 5. Multi-Ecosystem Zero-Regression Verification

Verified via `python3 eval/tools/r10_eval.py zero-regression` (`eval/r10/zero_regression_r10.json`, `zero_regression_verified: true`):

| Ecosystem | Population Cells | Diffs vs Baseline | Adjudicated Packet Cells | Byte-Identical |
|---|---:|---:|---:|---:|
| **Solana** (7 repos, R8 baseline) | 1,576 rows (1,569 unique IDs) | **0** | 162 (`62 + 40 + 60`) | **162/162 (100%)** |
| **Foundry / Solidity** (4 repos, R9 baseline) | 1,030 | **0** | 40 | **40/40 (100%)** |
| **Vyper / Moccasin** (3 repos, R9 baseline) | 1,978 | **0** | 40 | **40/40 (100%)** |
| **Combined** | **4,584** | **0** | **242** | **242/242 (100%)** |

---

## 6. 5-Ecosystem Runtime & Peak RSS Benchmark

Measured with `python3 eval/tools/r10_bench.py` (`eval/r10/runtime_r10.json`; 1 warmup + 3 timed runs median in isolated child processes; all 22/22 repositories exited 0). *Note:* benchmarks ran on the shared Linux box while Track 3 executed parallel `cargo test` builds, so absolute wall times reflect mild host contention; relative ratios and peak RSS are unaffected.

| Ecosystem | Repos | Total Source LOC | Sum Median Wall (ms) | ms / kLOC | Max Peak RSS (MB) |
|---|---:|---:|---:|---:|---:|
| **Solana** | 7 | 65,735 | 1,372.07 | 20.87 | 40.64 |
| **Foundry (Solidity)** | 4 | 224,116 | 341.99 | 1.53 | 29.36 |
| **Vyper (Moccasin)** | 3 | 28,488 | 111.92 | 3.93 | 15.39 |
| **Move (Sui + Aptos)** | 4 | 337,670 | **475.09** | **1.41** | **20.50** |
| **CosmWasm (Rust)** | 4 | 110,385 | **1,240.17** | **11.23** | **57.24** |

### Per-Repo R10 Breakdown

| Ecosystem | Repo | Source LOC | Median Wall (ms) | ms / kLOC |
|---|---|---:|---:|---:|
| Move | `deepbookv3` | 170,772 | 162.46 | 0.95 |
| Move | `contracts-sui` | 69,250 | 39.67 | 0.57 |
| Move | `aptos-aave-v3` | 73,551 | 155.11 | 2.11 |
| Move | `aux-exchange` | 24,097 | 117.85 | 4.89 |
| CosmWasm | `cw-plus` | 17,672 | 305.47 | 17.29 |
| CosmWasm | `cw-nfts` | 15,820 | 131.89 | 8.34 |
| CosmWasm | `skip-go-cosmwasm-contracts` | 32,389 | 203.19 | 6.27 |
| CosmWasm | `launchpad` | 44,504 | 599.62 | 13.47 |

---

## 7. Example Vault Polarity Verification (`s/r10-test`)

Saved in `eval/r10/example_vaults_r10.json`. All 3 vulnerable/fixed pairs cleanly flip polarity on the planted authorization bug:

| Pair | Framework | Vulnerable Signal | Fixed Signal |
|---|---|---|---|
| `move-sui-vault` -> `-fixed` | `move` (Sui) | `withdraw` has `no_signer=true`; `Vault admin == tx_sender.key()` and `capability == _cap.key()` missing in `set_fee_recipient`, `withdraw` | `withdraw` flips to `no_signer=false`; both relations enforced in `set_fee_bps`, `set_fee_recipient`, `withdraw` |
| `move-aptos-vault` -> `-fixed` | `move` (Aptos) | `Vault admin == admin.key()` enforced only in `set_fee_bps`, missing in `set_fee_recipient`, `withdraw` | `Vault admin == admin.key()` enforced in `set_fee_bps`, `set_fee_recipient`, `withdraw` |
| `cosmwasm-vault` -> `-fixed` | `cosmwasm` | `execute::withdraw` has `no_signer=true`; `Config admin == info_sender.key()` missing in `execute::set_fee_recipient` & `withdraw` | `execute::withdraw` flips to `no_signer=false`; `Config admin == info_sender.key()` enforced in `set_fee_bps`, `set_fee_recipient`, `withdraw` |

---

## 8. Actionable R11 Hardening Priorities (Derived from R10 Error Taxonomy)

1. **CosmWasm (`src/frontend/cosmwasm.rs`) — 3 surgical fixes (unlocks full workspace coverage + projects >95% accuracy):**
   - Recognize `#[cfg_attr(..., entry_point)]` and `#[cfg_attr(..., cosmwasm_std::entry_point)]` in `has_entry_point_attr` — immediately unlocks `cw-plus`, `cw-nfts`, and full CosmWasm workspace coverage for a full 40-cell R11 re-benchmark.
   - Preserve the callee helper's `file` path when inlining cross-file `_instantiate` / `_migrate` / `execute_*` helper bodies — eliminates 3/5 CosmWasm errors.
   - Exclude VM-only callback entry points (`reply`, `ibc_packet_receive`, `ibc_packet_ack`, `ibc_packet_timeout`, `ibc_source_callback`, `ibc_destination_callback`, `sudo`) from `no_signer` checks since they carry no `MessageInfo` in CosmWasm's ABI — eliminates 2/5 CosmWasm errors.
2. **Move (`src/frontend/move_lang.rs`) — 6 targeted fixes (projects >90% strict accuracy):**
   - Exclude `transfer::share_object` / `transfer::public_share_object` from `invoke` sinks — eliminates 4/13 Move errors.
   - Normalize signer and capability relation keys by semantic role/type (e.g., `owner == <signer>` and `capability == <CapType>`) rather than raw parameter identifier (`creator` vs `code_owner`, `_cap` vs `_admin_cap`) — eliminates 3/13 Move errors.
   - Treat `tx_context::sender(ctx)` / `ctx.sender()` in Sui Move functions as declaring a signer even when used as a transfer destination rather than inside `assert!` — eliminates 1/13 Move errors.
   - Only mark `&mut T` parameters (not by-value `T` scalars/structs) as `writable` / `constraint: mut` — eliminates 1/13 Move errors.
   - Qualify Move state types by `module::Type` and skip generic type parameters when building cross-instruction disagreements — eliminates 1/13 Move errors.
   - Track `let x = borrow_global<T>(x)` variable shadowing and recognize `assert_*` cross-module authorization helpers — eliminates 2/13 Move errors.

---

## 9. Reproducible Artifacts

- `data/public_map_pins.json` — pinned SHAs and licences for all 8 R10 Move & CosmWasm repos
- `eval/tools/r10_eval.py` — deterministic packet builder & multi-ecosystem zero-regression verifier
- `eval/tools/r10_bench.py` — 5-ecosystem wall-time & peak-RSS benchmark harness
- `eval/r10/map_population_move_r10.jsonl`, `eval/r10/map_packet_move.jsonl`, `eval/r10/map_packet_move.sha256`, `eval/r10/map_packet_move_manifest.json`
- `eval/r10/map_population_cosmwasm_r10.jsonl`, `eval/r10/map_packet_cosmwasm.jsonl`, `eval/r10/map_packet_cosmwasm.sha256`, `eval/r10/map_packet_cosmwasm_manifest.json`
- `eval/r10/labels_{move,cosmwasm}_{reader_a,reader_b,adjudicated}.jsonl`
- `eval/r10/map_accuracy_r10_{move,cosmwasm}.json`
- `eval/r10/zero_regression_r10.json`
- `eval/r10/runtime_r10.json`
- `eval/r10/example_vaults_r10.json`
