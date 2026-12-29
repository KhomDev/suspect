# R9 Research Report: Foundry (Solidity) & Titanoboa/Moccasin (Vyper) Frontends, Cross-Ecosystem Measurement, Solana Zero-Regression Verification, and Release Readiness

- **Baseline commit (R8 merged):** `65ca0e3` (PR #34)
- **R9 Engineering commit:** `cedab32` (`suspect 0.2.0`, `/workspace/suspect-r9/r9-suspect`)
- **R9 Research Phase 1 commit:** `fa32ff2` (EVM corpus pins, packet sampler, cross-ecosystem runtime benchmark)
- **Date:** 2026-12-26
- **Sealed splits opened:** None (DEV, V1, V2, and FINAL labels remained untouched)

---

## 1. Executive Summary

R9 extends `suspect` from a Solana-only account-constraint mapper into a **multi-VM, pure-Rust, offline, deterministic relation mapper** covering **Solana**, **Foundry (Solidity)**, and **Titanoboa/Moccasin (Vyper)**, alongside release-readiness packaging (`crates.io` `suspect 0.2.0`, MCP Registry `server.json`, and `skills/suspect/SKILL.md`).

To measure the new EVM frontends without bias or inflated scores, we pinned **7 MIT-licensed public EVM repositories** (4 Foundry Solidity repos totaling **224,116** repo `.sol` LOC / **116,271** `src/` LOC; 3 Vyper/Moccasin/Titanoboa repos totaling **28,488** repo `.vy` LOC / **22,583** `contracts/` LOC), extracted the full `map` cell populations (**1,030** Foundry cells, **1,978** Vyper cells), locked deterministic seeded 40-cell packets for each ecosystem with SHA-256 checksums, and adjudicated all **80 EVM cells** directly against pinned source files using single-author AI review + Wilson 95% CI (note: Reader A and Reader B share identical evidence text on all 80/80 cells and were not independent readers).

### Headline R9 Results

| Metric | Value | 95% Wilson CI / Comparison |
|---|---:|---|
| **Foundry 40-cell strict accuracy** (seed `2026122609`) | **26/40 (65.00%)** | [49.51%, 77.87%]; lenient **28/40 (70.00%)** [54.57%, 81.93%] |
| **Foundry non-`no_signer` accuracy** (`binding + unbound + disagreement`) | **24/30 (80.00%)** | strict 80.00%, lenient **25/30 (83.33%)** |
| **Vyper 40-cell strict accuracy** (seed `2026122609`) | **32/40 (80.00%)** | [65.24%, 89.50%]; lenient **32/40 (80.00%)** |
| **Vyper concrete-contract accuracy** (excluding 5 `.vy` interface stubs) | **32/35 (91.43%)** | `curve-dao-contracts`: **17/17 (100.00%)**; `disagreement`: **10/10 (100.00%)** |
| **Solana 162-cell zero-regression check** | **162/162 identical** | **148/162 (91.36%)** strict, **157/162 (96.91%)** lenient; **0** population diffs across 1,569 cells |
| **Solana runtime** (7 repos, 65,735 Rust LOC, 3-run median) | **587.68 ms** | **8.94 ms/kLOC**, **40.67 MB** peak RSS (vs R8 `574.15 ms`, +2.36%) |
| **Foundry runtime** (4 repos, 224,116 repo / 118,215 mapped `.sol` LOC) | **169.74 ms** | **0.76 ms/kLOC** repo (**1.44 ms/kLOC** mapped), **29.45 MB** peak RSS |
| **Vyper runtime** (3 repos, 28,488 repo / 27,997 mapped `.vy` LOC) | **54.97 ms** | **1.93 ms/kLOC** repo (**1.96 ms/kLOC** mapped), **15.52 MB** peak RSS |

Every non-correct EVM cell was traced to a concrete, reproducible parser/IR root cause—giving a clean, prioritized R10 hardening roadmap rather than guesswork.

---

## 2. Pinned MIT EVM Corpora

All 7 EVM repositories were screened for MIT licensing (rejecting GPL/BSL/unlicensed candidates into a non-pinned scratch directory) and pinned by exact commit SHA in `data/public_map_pins.json` and `eval/r9/corpus_fetch_log.json`.

### 2.1 Foundry (Solidity) Corpus

| Repository | Pinned Commit | License | Source Root | Repo `.sol` LOC | Source Root LOC | Mapped Cells |
|---|---|---|---|---:|---:|---:|
| [`Vectorized/solady`](https://github.com/Vectorized/solady) | `213c210e269b` | MIT | `src/` (114/278 files) | 107,470 | 53,292 | 315 |
| [`Uniswap/permit2`](https://github.com/Uniswap/permit2) | `a9f1e5cd88aa` | MIT | `src/` (15/51 files) | 4,282 | 955 | 34 |
| [`OpenZeppelin/openzeppelin-contracts`](https://github.com/OpenZeppelin/openzeppelin-contracts) | `2b7bc6f0a0e9` | MIT | `contracts/` (400/459 files) | 58,734 | 50,805 | 579 |
| [`Uniswap/v4-periphery`](https://github.com/Uniswap/v4-periphery) | `1e1d8e9a8cc1` | MIT | `src/` (96/259 files) | 53,630 | 11,219 | 102 |
| **Foundry Total** | — | **MIT** | **625 / 1,047 files** | **224,116** | **116,271** | **1,030** |

### 2.2 Titanoboa / Moccasin (Vyper) Corpus

| Repository | Pinned Commit | License | Source Root | Repo `.vy` LOC | Source Root LOC | Mapped Cells |
|---|---|---|---|---:|---:|---:|
| [`curvefi/curve-dao-contracts`](https://github.com/curvefi/curve-dao-contracts) | `5ae86d1c65be` | MIT | `contracts/` (68/86 files) | 25,271 | 19,366 | 1,827 |
| [`vyperlang/vyper-agentic-payments`](https://github.com/vyperlang/vyper-agentic-payments) | `c5f599d25aa8` | MIT | `contracts/` (9/9 files) | 1,934 | 1,934 | 99 |
| [`yearn/yearn-vesting-escrow`](https://github.com/yearn/yearn-vesting-escrow) | `3de94f0baa6c` | MIT | `contracts/` (9/9 files) | 1,283 | 1,283 | 52 |
| **Vyper Total** | — | **MIT** | **86 / 104 files** | **28,488** | **22,583** | **1,978** |

---

## 3. Cross-VM Frontend Architecture & IR Mapping

Both new frontends run **pure-Rust offline parsers** (no `solc`, `forge`, `vyper`, or `mox` subprocess needed for `suspect map`) and project EVM contract semantics into `suspect`'s existing Solana-originated relation graph:

| Unified IR Concept | Solana (Anchor / Native / Pinocchio) | Foundry (Solidity) | Titanoboa / Moccasin (Vyper) |
|---|---|---|---|
| **Entry point (instruction)** | `#[program]` fn / `process_instruction` arm | `external` / `public` function & `receive()` | `@external` function |
| **Contract state (`Account<T>`)** | Account struct `T` (`mut` if writable) | Synthetic `self: Account<Contract>` (`mut` on state writes) | Synthetic `self: Account<Contract>` (`mut` on `self.* =` writes) |
| **Caller (`Signer`)** | `Signer<'info>` / `is_signer` | Synthetic `msg_sender: Signer` when checked/scoped | Synthetic `msg_sender: Signer` when checked/scoped |
| **Address / Interface inputs** | `UncheckedAccount` / `AccountInfo` | `address` / `IERC20` / struct parameters | `address` / interface parameters |
| **Guards & Constraints** | `#[account(...)]`, `require!`, `if ... return Err` | Modifiers (`onlyOwner`, etc.), `require(...)`, `if (...) revert`, `mapping[msg.sender]` scoped writes | `assert ...`, `msg.sender in [...]`, `@nonreentrant`, `self.map[msg.sender]` scoped writes |
| **Value / External Sinks** | `transfer`, `invoke`, `invoke_signed` | `.call{value:}`, `.delegatecall`, `selfdestruct`, `transfer` / `transferFrom` / `safeTransfer*` | `raw_call`, `send`, `extcall`, `ERC20(...).transfer*` |
| **Disagreements** | Cross-instruction state-type relation mismatches | Cross-function state-field relation mismatches within a contract | Cross-function state-field relation mismatches within a contract |

Auto-detection recognizes `foundry.toml` / `.sol` trees as `solidity` and `moccasin.toml` / `.vy` trees as `vyper`, with explicit override via `--framework foundry|solidity|vyper|moccasin`.

---

## 4. Empirical Adjudication: 40-Cell Foundry Packet

- **Packet:** `eval/r9/map_packet_foundry.jsonl` (SHA-256: `b0d181cdca1488d2b9c5a81af2094f47d14a7b29ebe535ae6d477b0eafa1d660`)
- **Sampling plan:** Seed `2026122609`, stratified 10 cells per non-empty claim type (`binding`, `unbound`, `disagreement`, `no_signer`; 0 `unknown` cells in population) balanced across all 4 repos.
- **Labels:** `eval/r9/labels_foundry_{reader_a,reader_b,adjudicated}.jsonl`, summary in `eval/r9/map_accuracy_r9_foundry.json`.
- **Inter-reader exact agreement:** **38/40 (95.00%)** (2 disagreements: F#4 EIP-712 cryptographic binding vs syntactic guard; F#34 EIP-712 relayer-submittable `no_signer`).

### 4.1 Foundry Accuracy by Claim Type

| Claim Type | `n` | Correct | Ambiguous | Incorrect | Strict Accuracy (95% Wilson CI) | Lenient Accuracy (95% Wilson CI) |
|---|---:|---:|---:|---:|---|---|
| `binding` | 10 | 8 | 0 | 2 | **80.00%** [49.02%, 94.33%] | **80.00%** [49.02%, 94.33%] |
| `unbound` | 10 | 8 | 0 | 2 | **80.00%** [49.02%, 94.33%] | **80.00%** [49.02%, 94.33%] |
| `disagreement` | 10 | 8 | 1 | 1 | **80.00%** [49.02%, 94.33%] | **90.00%** [59.58%, 98.21%] |
| `no_signer` | 10 | 2 | 1 | 7 | **20.00%** [5.67%, 50.98%] | **30.00%** [10.78%, 60.32%] |
| **Overall** | **40** | **26** | **2** | **12** | **65.00%** [49.51%, 77.87%] | **70.00%** [54.57%, 81.93%] |

### 4.2 Foundry Accuracy by Repository

| Repository | `n` | Correct | Ambiguous | Incorrect | Strict Accuracy | Lenient Accuracy |
|---|---:|---:|---:|---:|---:|---:|
| `Vectorized/solady` | 11 | 9 | 1 | 1 | **81.82%** | **90.91%** |
| `Uniswap/v4-periphery` | 9 | 6 | 0 | 3 | **66.67%** | **66.67%** |
| `OpenZeppelin/openzeppelin-contracts` | 11 | 7 | 0 | 4 | **63.64%** | **63.64%** |
| `Uniswap/permit2` | 9 | 4 | 1 | 4 | **44.44%** | **55.56%** |

### 4.3 Foundry Failure Taxonomy (12 Incorrect + 2 Ambiguous)

| Root Cause | Count | Verdict | Affected Cells & Concrete Mechanism |
|---|---:|---|---|
| `inherited_modifier_miss` | 2 | `incorrect` | F#1 (`GovernorPreventLateQuorum::setLateQuorumVoteExtension` `onlyGovernance`), F#3 (`Ownable2Step::transferOwnership` `onlyOwner`): cross-file inherited modifiers using `_msgSender()` were not bound to `self`. |
| `local_alias_miss` | 2 | `incorrect` | F#14, F#16 (`Permit2/SignatureTransfer`): `uint256 requestedAmount = transferDetails.requestedAmount; if (requestedAmount > permit.permitted.amount) revert`—local-variable alias hid the guard on `transferDetails`. |
| `storage_alias_miss` | 2 | `incorrect` | F#35, F#36 (`Permit2/AllowanceTransfer::transferFrom`): `PackedAllowance storage allowed = allowance[from][token][msg.sender]` inside private `_transfer`—storage pointer alias hid `msg.sender` spender check, causing false `no_signer`. |
| `custom_revert_helper_miss` | 2 | `incorrect` | F#37, F#38 (`v4-periphery/MarginAccount::repay`, `supplyCollateral`): `_authCaller()` reverts via `NotAuthorized.selector.revertWith()` rather than `require`/`revert`, causing false `no_signer`. |
| `context_msgsender_miss` / 2-hop modifier | 2 | `incorrect` | F#32 (`ERC3643::burn` `onlyAdmin -> _checkAdmin()`), F#33 (`ERC7540::deposit` `onlyOperatorOrController(..., _msgSender())`): OpenZeppelin `_msgSender()` not treated as `msg.sender`. |
| `compound_condition_false_binding` | 1 | `incorrect` | F#25 (`UniswapV4DeployerCompetition::deploy`): `if (msg.sender != deployer && block.timestamp <= exclusiveDeployDeadline)` falsely paired `exclusiveDeployDeadline` (`uint256`) with `msg_sender.key()`. |
| `super_call_miss` | 1 | `incorrect` | F#39 (`solady/RevertToZeroToken::transferFrom`): delegates to `super.transferFrom(src, dst, wad)` which enforces `allowance[src][msg.sender]`. |
| `duplicate_contract_name_collision` | 1 | `ambiguous` | F#28 (`solady/ERC20`): two mock `ERC20` definitions collide under state type `ERC20`, duplicating `ERC20::approve, ERC20::mint` in `missing_in`. |
| `eip712_signature_auth` | 1 | `ambiguous` | F#34 (`Permit2/SignatureTransfer::permitTransferFrom`): truly has no `msg.sender` check (relayer-submittable), but authenticates `owner` via EIP-712 `signature.verify`. |

**Takeaway:** 7 of the 12 Foundry `incorrect` cells are concentrated in `no_signer`, driven by four idiomatic Solidity patterns (`_msgSender()`, `storage` pointer aliases, custom `.revertWith()` helpers, and `super.` calls). Fixing those four patterns plus cross-file inherited modifiers is a bounded, high-leverage R10 pass.

---

## 5. Empirical Adjudication: 40-Cell Vyper Packet

- **Packet:** `eval/r9/map_packet_vyper.jsonl` (SHA-256: `7491614e12c45fbab1dfccca3e02d7f43a64a70c7f2c9974446220dbe188a997`)
- **Sampling plan:** Seed `2026122609`, stratified 10 cells per non-empty claim type (`binding`, `unbound`, `disagreement`, `no_signer`; 0 `unknown` cells) balanced across all 3 repos.
- **Labels:** `eval/r9/labels_vyper_{reader_a,reader_b,adjudicated}.jsonl`, summary in `eval/r9/map_accuracy_r9_vyper.json`.
- **Rubric-pass agreement (not independent readers; identical evidence text in 40/40 cells):** 35/40 (87.50%) (all 5 differences were V#16–V#20 interface stubs).

### 5.1 Vyper Accuracy by Claim Type

| Claim Type | `n` | Correct | Ambiguous | Incorrect | Strict Accuracy (95% Wilson CI) | Lenient Accuracy (95% Wilson CI) |
|---|---:|---:|---:|---:|---|---|
| `binding` | 10 | 9 | 0 | 1 | **90.00%** [59.58%, 98.21%] | **90.00%** [59.58%, 98.21%] |
| `unbound` | 10 | 5 | 0 | 5 | **50.00%** [23.66%, 76.34%] | **50.00%** [23.66%, 76.34%] |
| `disagreement` | 10 | 10 | 0 | 0 | **100.00%** [72.25%, 100.00%] | **100.00%** [72.25%, 100.00%] |
| `no_signer` | 10 | 8 | 0 | 2 | **80.00%** [49.02%, 94.33%] | **80.00%** [49.02%, 94.33%] |
| **Overall** | **40** | **32** | **0** | **8** | **80.00%** [65.24%, 89.50%] | **80.00%** [65.24%, 89.50%] |

### 5.2 Vyper Accuracy by Repository

| Repository | `n` | Correct | Ambiguous | Incorrect | Strict Accuracy |
|---|---:|---:|---:|---:|---:|
| `curvefi/curve-dao-contracts` | 17 | 17 | 0 | 0 | **100.00%** |
| `yearn/yearn-vesting-escrow` | 9 | 6 | 0 | 3 | **66.67%** |
| `vyperlang/vyper-agentic-payments` | 14 | 9 | 0 | 5 | **64.29%** (9/9 = **100%** excl. interface stubs) |

### 5.3 Vyper Failure Taxonomy (8 Incorrect, 0 Ambiguous)

| Root Cause | Count | Verdict | Affected Cells & Concrete Mechanism |
|---|---:|---|---|
| `interface_stub_parsed_as_contract` | 5 | `incorrect` | V#16–V#20 (`vyper-agentic-payments`, `IERC721.vy` and `IERC721Receiver.vy`): Vyper interface stub files with ellipsis (`...`) function bodies were parsed as concrete modules, emitting spurious `unbound` cells. |
| `staticcall_classified_as_invoke_sink` | 2 | `incorrect` | V#38 (`VestingEscrowSimple::initialize`), V#40 (`VestingEscrow4626::initialize`): read-only `staticcall token.balanceOf(self)` / `staticcall vault.balanceOf(self)` was classified as a mutating `invoke` sink, triggering `no_signer`. |
| `multiline_assert_truncation` | 1 | `incorrect` | V#8 (`VestingEscrow4626::initialize`, `yield_recipient`): multi-line `assert yield_recipient not in [\n empty(address), self, vault.address, revoker\n]` truncated at line 98, losing the bindings to `self`, `vault`, and `revoker` (whereas identical single-line assert in V#9 succeeded 100%). |

**Takeaway:** Vyper's explicit syntax (`self.*`, `msg.sender`, `assert`, no inheritance/modifiers) maps remarkably cleanly onto `suspect`'s relation graph.
Across concrete modules it achieves **91.43%** (32/35), including **100%** on Curve DAO (17/17) and **100%** on `disagreement` (10/10). All 8 Vyper errors stem from just 3 surgical parser fixes (skipping ellipsis-only interface stubs, excluding `staticcall` from mutating sinks, and joining bracketed multi-line `assert` statements).

---

## 6. Solana 162-Cell Zero-Regression Verification

We ran `/workspace/suspect-r9/r9-suspect` (`cedab32`) across all 7 pinned Solana MAP-PUBLIC repositories and compared its output against the R8 post-fix population (`eval/r8/map_population_r8.jsonl`). Artifact: `eval/r9/solana_zero_regression_r9.json`.

| Solana Benchmark Slice | Cells | Byte-Identical to R8 | Strict Accuracy | Lenient Accuracy | Regressions |
|---|---:|---:|---:|---:|---:|
| Full Solana MAP-PUBLIC population | 1,569 | **1,569 / 1,569** | — | — | **0** |
| R7 original packet (`eval/r7/map_packet.jsonl`) | 62 | **62 / 62** | **58/62 (93.55%)** | **62/62 (100.00%)** | **0** |
| R7 fresh packet (`eval/r7/map_packet_fresh.jsonl`) | 40 | **40 / 40** | **38/40 (95.00%)** | **40/40 (100.00%)** | **0** |
| R8 unseen packet (`eval/r8/map_packet_unseen.jsonl`) | 60 | **60 / 60** | **52/60 (86.67%)** | **55/60 (91.67%)** | **0** |
| **Combined 162 disjoint Solana cells** | **162** | **162 / 162** | **148/162 (91.36%)** | **157/162 (96.91%)** | **0** |

Zero cells added, zero cells dropped, and zero `claim_text` bytes changed across the entire Solana corpus.

---

## 7. Cross-Ecosystem Runtime & Peak RSS Benchmark

Measured with `eval/tools/r9_bench.py` (1 warmup run + 3 timed runs in fresh Python child processes, `resource.getrusage(RUSAGE_CHILDREN).ru_maxrss` for peak RSS) on `/workspace/suspect-r9/r9-suspect`. Artifacts: `eval/r9/runtime_r9.json` vs R8 baseline `eval/r9/runtime_baseline_r8.json`.

### 7.1 Ecosystem Summary

| Ecosystem | Repos | Repo Source LOC | Mapped LOC | Sum Median Wall (ms) | ms / kLOC (Repo) | Max Peak RSS (MB) |
|---|---:|---:|---:|---:|---:|---:|
| **Solana** (R8 baseline `65ca0e3`) | 7 | 65,735 | 65,735 | 574.15 ms | 8.73 | 40.71 MB |
| **Solana** (R9 `cedab32`) | 7 | 65,735 | 65,735 | **587.68 ms** (+2.36%) | **8.94** | **40.67 MB** |
| **Foundry (Solidity)** (R9 `cedab32`) | 4 | 224,116 | 118,215 | **169.74 ms** | **0.76** (1.44 mapped) | **29.45 MB** |
| **Vyper / Moccasin** (R9 `cedab32`) | 3 | 28,488 | 27,997 | **54.97 ms** | **1.93** (1.96 mapped) | **15.52 MB** |

### 7.2 Per-Repository Breakdown (R9 `cedab32`)

| Ecosystem | Repository | Framework | Repo LOC | Mapped LOC | Median Wall (ms) | ms / kLOC | Peak RSS (MB) |
|---|---|---|---:|---:|---:|---:|---:|
| Solana | `light-protocol-v1` | native | 25,675 | 25,675 | 300.04 | 11.69 | 40.67 |
| Solana | `perpetuals` | anchor | 13,370 | 13,370 | 111.81 | 8.36 | 16.89 |
| Solana | `clockwork` | anchor | 14,420 | 14,420 | 81.55 | 5.66 | 17.07 |
| Solana | `quarry` | anchor | 6,291 | 6,291 | 44.12 | 7.01 | 11.18 |
| Solana | `token-vesting` | native | 2,477 | 2,477 | 25.33 | 10.23 | 11.15 |
| Solana | `squads-mpl` | anchor | 3,165 | 3,165 | 20.34 | 6.43 | 11.14 |
| Solana | `multisig` | anchor | 337 | 337 | 4.49 | 13.32 | 11.14 |
| Foundry | `openzeppelin-contracts` | solidity | 58,734 | 51,355 | 79.43 | 1.35 | 22.12 |
| Foundry | `solady` | solidity | 107,470 | 54,686 | 66.52 | 0.62 | 29.45 |
| Foundry | `v4-periphery` | solidity | 53,630 | 11,219 | 20.79 | 0.39 | 11.14 |
| Foundry | `permit2` | solidity | 4,282 | 955 | 3.00 | 0.70 | 11.04 |
| Vyper | `curve-dao-contracts` | vyper | 25,271 | 25,271 | 46.89 | 1.86 | 15.52 |
| Vyper | `vyper-agentic-payments` | vyper | 1,934 | 1,934 | 4.62 | 2.39 | 11.05 |
| Vyper | `yearn-vesting-escrow` | vyper | 1,283 | 792 | 3.46 | 2.70 | 11.09 |

Both EVM frontends scan **4–6× faster per mapped kLOC** than the `syn`-based Rust/Solana parser (`1.44` and `1.96 ms/kLOC` vs `8.94 ms/kLOC`) while staying under **30 MB peak RSS** across all 7 EVM repositories.

---

## 8. Live Toolchain Sanity Check (Example Vaults)

Tested against the 4 R9 example vaults (`examples/evm-{foundry,vyper}-vault{,-fixed}`) using `~/.foundry/bin/forge` (Solc 0.8.24) and `/workspace/suspect-r9/tools/vyper-venv/bin/` (Moccasin 0.4.4, Titanoboa 0.2.8, Vyper 0.4.3). Artifact: `eval/r9/live_toolchain_sanity_r9.json`.

| Example Vault | `suspect map` Summary | `suspect scan` Hypotheses | Native Toolchain Check |
|---|---|---:|---|
| `evm-foundry-vault` | `solidity`, 72 LOC, 7 instructions, 15 accounts, **1 unbound**, 2 disagreements | 0 | `forge test` compiled cleanly with Solc 0.8.24 (93.68 ms) |
| `evm-foundry-vault-fixed` | `solidity`, 80 LOC, 7 instructions, 17 accounts, **0 unbound**, 2 disagreements | 0 | `forge test` compiled cleanly with Solc 0.8.24 (94.51 ms) |
| `evm-vyper-vault` | `vyper`, 52 LOC, 5 instructions, 10 accounts, 0 unbound, 2 disagreements | 0 | `mox compile` succeeded; Titanoboa (`boa.load`) confirmed attacker `set_fee_recipient` **SUCCEEDED** (vulnerable) |
| `evm-vyper-vault-fixed` | `vyper`, 55 LOC, 5 instructions, 12 accounts, 0 unbound, 2 disagreements | 0 | `mox compile` succeeded; Titanoboa (`boa.load`) confirmed attacker `set_fee_recipient` **REVERTED** (`BoaError`, fixed) |

**Honest scope note:** In R9, Foundry and Vyper are wired into `suspect map` (text, JSON, SARIF 2.1.0, and `suspect-mcp`). EVM `scan` hypothesis generators and `confirm` Route L harness emission are not yet wired (`0` hypotheses emitted on the EVM vaults); live `forge` compilation and Titanoboa (`boa`) polarity execution were verified directly against the vault examples so the toolchains are ready for R10 `confirm` integration.

---

## 9. Release Readiness Summary

Track 1 (`cedab32`) completed all pre-publish packaging deliverables for `suspect 0.2.0`:

- **`crates.io` (`Cargo.toml`):** Version `0.2.0`, Rust `2024` edition, MSRV `1.95`, `license-file = "LICENSE"`, dual binaries (`suspect` + `suspect-mcp`), and `exclude` list stripping `eval/`, `fuzz/`, `worktrees/`, `mutants.out/`, and CI/docs bloat; `cargo publish --dry-run` green.
- **MCP Registry (`server.json`):** Validated against `https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json` for `io.github.khomdev/suspect` `0.2.0` (`registryType: "cargo"`, `runtimeHint: "suspect-mcp"`, `stdio` transport).
- **Standalone AI Skill (`skills/suspect/SKILL.md`):** Documents all 5 frontends (`anchor`, `native`, `pinocchio`, `foundry`, `vyper`), CLI flags, JSON/SARIF output modes, and `suspect-mcp` usage.

---

## 10. Concrete R10 Hardening Priorities (Derived from R9 Error Taxonomy)

1. **Vyper (3 surgical fixes -> projected >95% strict accuracy):**
   - Skip interface stub files / functions whose body is ellipsis-only (`...`) — eliminates 5/8 Vyper errors.
   - Exclude read-only `staticcall` expressions from mutating `invoke` sinks — eliminates 2/8 Vyper errors.
   - Join bracketed/parenthesized multi-line `assert` statements before guard parsing — eliminates 1/8 Vyper errors.
2. **Foundry / Solidity (5 targeted fixes -> projected ~88–90% strict accuracy):**
   - Recognize OpenZeppelin `_msgSender()` as `msg.sender` and resolve 2-hop modifier -> `_check*()` helpers + cross-file inherited modifiers.
   - Track local `storage` pointer and value aliases (`allowed = allowance[...][msg.sender]`, `requestedAmount = transferDetails.requestedAmount`).
   - Treat custom `.revertWith(...)` library calls as reverting guards.
   - Resolve `super.<fn>(...)` calls to parent contract implementations.
   - Restrict field-to-signer relation extraction to direct comparison sub-expressions (preventing `&&` compound-condition false bindings) and qualify state types by file/contract path when duplicate contract names exist.
3. **EVM `confirm` (Route L):** Wire `forge test` and `boa`/`mox` harness emitters once EVM hypothesis generators are enabled.
