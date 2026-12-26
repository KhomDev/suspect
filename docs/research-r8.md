# R8 Research Report: Unseen MAP-PUBLIC Audit, Native PDA & Stdlib Hardening, Live Linux A10 Polarity Fix, and R9 Release-Readiness Plan

- **Baseline commit (R7 post-fix):** `55c4695d259bbe31f9695b6396b9a6a4377aad34` (`/workspace/suspect-r8/baseline-r7-suspect`)
- **R8 merged commit:** `3556fc13245050b33e7951110b4c14563d86b25b` (`/workspace/suspect-r8/r8-suspect`)
- **Track commits:** Engineering `93ae2fd`, Research Pass 1 `dd713b8`, Testing/CI `1f40430`
- **Date:** 2026-12-26
- **Sealed splits opened:** None (DEV, V1, V2, and FINAL labels remained untouched)

---

## 1. Executive Summary

R8 executed four targeted engineering fixes from the R7 error taxonomy and A10 diagnosis, deduplicated CI while adding SARIF 2.1.0 and fuzz hardening, built a strictly disjoint 60-cell unseen MAP-PUBLIC audit packet alongside a 25-cell blind human-auditor calibration packet and a FINAL corpus expansion staging plan, and re-measured accuracy and runtime across all 7 pinned MAP-PUBLIC repositories (65,735 Rust LOC) and all 162 sampled cells (60 unseen + 40 R7 fresh + 62 R7 original).

### Headline Before (`55c4695`) vs. After (`3556fc1`) Metrics

| Metric | R7 Baseline (`55c4695`) | R8 Post-Fix (`3556fc1`) | Delta |
|---|---:|---:|---:|
| **Unseen 60-cell strict accuracy** (AI, seed `2026122608`) | 51/60 (**85.00%**, Wilson 95% [73.89%, 91.90%]) | 52/60 (**86.67%**, Wilson 95% [75.83%, 93.09%]) | **+1.67 pp** (1/6 incorrect fixed) |
| **Unseen 60-cell lenient accuracy** (`correct + ambiguous`) | 54/60 (**90.00%**, [79.85%, 95.34%]) | 55/60 (**91.67%**, [81.93%, 96.39%]) | **+1.67 pp** (passes lenient gate) |
| **Unseen 60-cell Native strict accuracy** | 4/8 (**50.00%**, [21.52%, 78.48%]) | 5/8 (**62.50%**, [30.57%, 86.32%]) | **+12.50 pp** |
| **Unseen 60-cell Anchor strict accuracy** | 47/52 (**90.38%**, [79.39%, 95.82%]) | 47/52 (**90.38%**, [79.39%, 95.82%]) | 0.00 pp (96.15% lenient) |
| **R7 Fresh 40-cell strict accuracy** (seed `20261226`) | 34/40 (**85.00%**, [70.93%, 92.94%]) | 38/40 (**95.00%**, [83.50%, 98.62%]) | **+10.00 pp** (4/4 incorrect fixed; 0 incorrect) |
| **R7 Original 62-cell strict accuracy** (seed `20261225`) | 56/62 (**90.32%**, [80.45%, 95.49%]) | 58/62 (**93.55%**, [84.55%, 97.46%]) | **+3.23 pp** (2/2 incorrect fixed; 0 incorrect) |
| **Combined 162 disjoint cells strict accuracy** | 141/162 (**87.04%**, [81.00%, 91.36%]) | 148/162 (**91.36%**, [86.02%, 94.78%]) | **+4.32 pp** (incorrect 12 -> 5, **-58.3%**) |
| **Combined 162 `unbound` claim accuracy** | 36/39 (**92.31%**) | 39/39 (**100.00%**, [91.03%, 100.00%]) | **+7.69 pp** (0 false unbounds) |
| **`confirm` A10 Linux polarity** (`cargo-build-sbf` + `litesvm`) | FAIL (`polarity_holds: false`) | **PASS (`polarity_holds: true`, `D_fix: 2/2`)** | **Resolved live on Linux** |
| **7-repo total median wall time** (65,735 LOC, 3 runs) | 586.21 ms (**8.92 ms/kLOC**) | 593.25 ms (**9.02 ms/kLOC**) | +7.04 ms (+1.20%) |
| **7-repo max peak RSS** (`light-protocol-v1`) | 40.52 MB | 40.54 MB | +0.02 MB (+0.05%) |
| **Local diff mutation testing** (`cargo mutants --in-diff`) | — | **183 mutants, 0 MISSED, 0 TIMEOUT** | 100% diff kill rate |
| **CI mutant shards / SARIF / Fuzz** | 24 shards / no SARIF test | **12 shards / 12-example SARIF 2.1.0 / 7,939 fuzz runs (0 crashes)** | Deduplicated & hardened |

**Key takeaway:** R8 eliminated **100% (6/6)** of the remaining `incorrect` cells on both R7 packets (pushing the 40-cell packet to **95.00%** and the 62-cell packet to **93.55%**, both passing the Amendment 11 strict gate) and achieved **91.36%** strict accuracy (Wilson lower **86.02%**) across all 162 disjoint cells. On the strictly unseen 60-cell R8 packet, strict accuracy rose from **85.00% to 86.67%** (lenient **91.67%**), honestly falling short of the Amendment 11 strict gate (`>= 90%`, Wilson lower `>= 80%`) because the fresh unseen sample surfaced three distinct error families not present in R7 (native state-field cross-account bindings + `borrow_mut()` mutability, Anchor nested-field constraint bindings, and external-crate non-stdlib receivers such as `AHasher::write`). Those exact gaps feed directly into R9 alongside initial public release readiness.

---

## 2. Methodology & Preregistration Discipline

- **Unseen 60-cell packet (`eval/r8/map_packet_unseen.jsonl`):** Sampled with `eval/tools/r8_map_packet.py` using seed `2026122608` from the R7 baseline population (`1,526` cells across the 7 pinned MAP-PUBLIC repos), strictly excluding every structural key present in `eval/r7/map_packet.jsonl` (62 cells) and `eval/r7/map_packet_fresh.jsonl` (40 cells).
- **Packet SHA-256 (verified unchanged between Pass 1 and Pass 2):** `fa0202bcc98302966d64089d7c21d9e82254ddf92ef4d5e16c3a66c7223d3829`.
- **Post-fix re-audit protocol:** Extracted the full R8 population (`eval/r8/map_population_r8.jsonl`, `1,576` cells) using the identical `extract_cells` routine on `/workspace/suspect-r8/r8-suspect`, diffed every cell in all three packets (60 unseen + 40 fresh + 62 original), verified identical cells retained their adjudicated verdicts, and re-adjudicated every changed or removed cell directly against the pinned Rust source files in `/workspace/suspect-r7/corpora/`.
- **Reader disclosure:** All automated packet verdicts are AI-adjudicated (`reader_kind: "ai"`). Independent human-auditor calibration is staged in `eval/r8/human_calibration_packet.md` (25 blinded cells, seed `2026122625`).

---

## 3. Engineering Changes Implemented (Track 1 `93ae2fd`) & Live Linux A10 Verification

Track 1 (`93ae2fd`) landed four scoped engineering changes, verified with **183/183 local diff mutants killed (0 MISSED, 0 TIMEOUT)**:

1. **Native PDA helper call-site argument binding & derivation tracking:** Resolves native helper calls (such as `create_and_check_pda` and `check_and_insert_nullifier`) by binding call-site account arguments to callee parameters and recording `Pubkey::find_program_address` / `Pubkey::create_program_address` derivations and key checks on the caller's accounts. Eliminated all false `unbound` claims on the Light v1 native program (`nullifier1_pda`, `two_leaves_pda`, `account_main`) and attached canonical PDA seeds on `token-vesting` (`vesting_account`) and Light v1 (`authority`).
2. **Stdlib/trait receiver disambiguation (`RecvInfo::Stdlib`):** Recognizes standard library receivers (`Iterator`, `Option`, `Result`, primitive/slice methods, etc.) so calls like `Iterator::position`, `Option::ok`, and `u64::max` no longer collide with same-named crate methods (`Pool::position`, `MsTransaction::ok`).
3. **Per-crate composite Anchor `Accounts` `self.<sub.acct>.validate()` propagation & disagreement `assert_keys_neq!` retention:** Scopes Anchor `Validate` impl lookup per crate (fixing cross-crate collisions between `quarry-mine` and `quarry-merge-mine`), propagates nested sub-struct `self.stake.validate()` / `self.claim.validate()` guards and bindings, and preserves `assert_keys_neq!` inequality constraints during disagreement synthesis (eliminating the false `quarry` `Miner` `rescue_tokens` disagreement).
4. **`confirm` A10 Linux polarity fix:** Resolved the R7 Linux A10 polarity failure and verified live end-to-end on Linux with `cargo-build-sbf` + `litesvm` + `realism-gate 1.6.0`, achieving **`polarity_holds: true`** and **`D_fix: "2/2"`**.

---

## 4. Post-Fix Re-measurement Results

### 4.1 Unseen 60-Cell MAP-PUBLIC Re-Audit (`eval/r8/map_accuracy_r8_unseen.json`)

- **Packet:** `eval/r8/map_packet_unseen.jsonl` (SHA-256 `fa0202bcc98302966d64089d7c21d9e82254ddf92ef4d5e16c3a66c7223d3829`, seed `2026122608`)
- **Dispositions (60 cells):** 45 `unchanged-correct`, 6 `refined-correct`, 1 `fixed`, 3 `unchanged-ambiguous`, 3 `still-incorrect`, 2 `unchanged-incorrect`.
- **Amendment 11 Gate (`>= 90%` & Wilson 95% lower `>= 80%`):**
  - **Strict:** **FAIL** — 52/60 = **86.67%**, Wilson 95% **[75.83%, 93.09%]**
  - **Lenient:** **PASS** — 55/60 = **91.67%**, Wilson 95% **[81.93%, 96.39%]**

| Stratum | R7 Baseline (`55c4695`) | R8 Post-Fix (`3556fc1`) | Wilson 95% CI (R8 Strict) | R8 Lenient | Counts (R8) |
|---|---:|---:|---:|---:|---|
| **Overall** | 51/60 (85.00%) | **52/60 (86.67%)** | [75.83%, 93.09%] | **91.67%** | 52 correct, 3 ambiguous, 5 incorrect |
| `framework:anchor` | 47/52 (90.38%) | **47/52 (90.38%)** | [79.39%, 95.82%] | **96.15%** | 47 correct, 3 ambiguous, 2 incorrect |
| `framework:native` | 4/8 (50.00%) | **5/8 (62.50%)** | [30.57%, 86.32%] | **62.50%** | 5 correct, 3 incorrect |
| `claim_type:binding` | 11/15 (73.33%) | **11/15 (73.33%)** | [48.05%, 89.10%] | 73.33% | 11 correct, 4 incorrect |
| `claim_type:unbound` | 14/15 (93.33%) | **15/15 (100.00%)** | [79.61%, 100.00%] | **100.00%** | 15 correct |
| `claim_type:disagreement` | 12/15 (80.00%) | **12/15 (80.00%)** | [54.81%, 92.95%] | **100.00%** | 12 correct, 3 ambiguous |
| `claim_type:no_signer` | 0/0 (—) | **0/0 (—)** | — | — | (all 6 eligible `no_signer` cells were already sampled in R7) |
| `claim_type:unknown` | 14/15 (93.33%) | **14/15 (93.33%)** | [70.18%, 98.81%] | 93.33% | 14 correct, 1 incorrect |

#### Exact List of All 5 Remaining `incorrect` Cells (Unseen 60-Cell Packet)

1. **`#5` — `perpetuals` (Anchor, `binding`, `get_pnl/custody_oracle_account`, `programs/perpetuals/src/instructions/get_pnl.rs:47`):**
   `#[account(constraint = custody_oracle_account.key() == custody.oracle.oracle_account)]` binds `custody_oracle_account` to `custody` through a nested struct field (`custody.oracle.oracle_account`), yet the map reports `bound to: nothing`. **Root cause:** Anchor constraint binder only extracts single-hop `acct.field` key equalities, not multi-hop `acct.sub.field`.
2. **`#11` — `light-protocol-v1` (Native, `binding`, `Ok/tmp_storage_pda`, `program/src/processor.rs:33,226`):**
   `processor.rs:226` compares unpacked state field `tmp_storage_pda_data.signing_address != *signer_account.key` (a cross-account binding to `signer_account`), but the map emits it as a fixed `address =` constraint with `bound to: nothing` and adds a synthetic `:0` line-span guard `tmp_storage_pda.writable [program/src/instructions.rs:0] at handler`. **Root cause:** Native state-unpack alias tracking + synthetic `:0` span on helper-propagated writable guards.
3. **`#12` — `token-vesting` (Native, `binding`, `ChangeDestination/vesting_account`, `program/src/processor.rs:277,295,321`):**
   R8 now attaches `seeds = [& seeds]` from `create_program_address`, but still reports `read-only` despite `vesting_account.data.borrow_mut()` at line 321 and `bound to: nothing` despite `state.destination_address != *destination_token_account.key` at line 295. **Root cause:** Native `data.borrow_mut()` mutability detection + unpacked-state cross-account binding.
4. **`#13` — `token-vesting` (Native, `binding`, `Unlock/vesting_account`, `program/src/processor.rs:194,213`):**
   R8 now attaches `seeds = [& seeds]`, but still emits synthetic `:0` span for `vesting_account.writable` and `bound to: nothing` despite `header_state.destination_address != *destination_token_account.key` at line 213. **Root cause:** Native unpacked-state cross-account binding + synthetic `:0` span.
5. **`#52` — `perpetuals` (Anchor, `unknown`, `add_custody`, `programs/perpetuals/src/state/multisig.rs:54`):**
   `hasher.write(account.key.as_ref())` calls `std::hash::Hasher::write` on `ahash::AHasher`, but the IR unknown still misattributes it to the crate's `io::Write::write` impl in `upgrade_custody.rs:34`. **Root cause:** `AHasher` is an external-crate type (`ahash`) not matched by `RecvInfo::Stdlib`.

#### Remaining 3 `ambiguous` Cells (Unseen 60-Cell Packet)

- **`#33` (`clockwork`, `disagreement`):** `delete_snapshot/process_entry.rs:32-38` uses `snapshot_entry.snapshot_frame.as_ref()` in PDA seeds plus `has_one = snapshot_frame`, semantically equivalent to `snapshot_frame.key()`.
- **`#34` (`perpetuals`, `disagreement`):** `open_position.rs:138-146` enforces `custody.key() != collateral_custody.key()` on the `use_collateral_custody` branch and equality on the `else` branch.
- **`#44` (`quarry`, `disagreement`):** `delegate_*` instructions sign with PDA seeds containing `operator.base` rather than an explicit `base.key()` account seed constraint.

---

### 4.2 Longitudinal Check on R7 Packets & Combined 162 Disjoint Cells (`eval/r8/map_accuracy_r8_r7packets.json`)

| Packet | SHA-256 (prefix) | R7 (`55c4695`) Strict | R8 (`3556fc1`) Strict | R8 Wilson 95% CI | R8 Lenient | R8 Incorrect | Amendment 11 Strict Gate |
|---|---|---:|---:|---:|---:|---:|---|
| **R7 Original 62-cell** (`eval/r7/map_packet.jsonl`) | `21e0425f...` | 56/62 (90.32%) | **58/62 (93.55%)** | [84.55%, 97.46%] | **100.00%** | **0** (down from 2) | **PASS** |
| **R7 Fresh 40-cell** (`eval/r7/map_packet_fresh.jsonl`) | `99c28104...` | 34/40 (85.00%) | **38/40 (95.00%)** | [83.50%, 98.62%] | **100.00%** | **0** (down from 4) | **PASS** |
| **R8 Unseen 60-cell** (`eval/r8/map_packet_unseen.jsonl`) | `fa0202bc...` | 51/60 (85.00%) | **52/60 (86.67%)** | [75.83%, 93.09%] | **91.67%** | **5** (down from 6) | FAIL (passes lenient) |
| **Combined 162 disjoint cells** | 3 disjoint packets | 141/162 (87.04%) | **148/162 (91.36%)** | **[86.02%, 94.78%]** | **96.91%** | **5** (down from 12) | **PASS** |

**All 6 R7-packet `incorrect` cells fixed in R8:**
- **40-cell fresh:** `#16` (Light v1 `Ok/two_leaves_pda` unbound -> PDA binding), `#35` (`perpetuals` `add_liquidity` `Iterator::position`), `#37` (`quarry` `claim_rewards` `self.stake.validate()`), `#38` (`squads-mpl` `approve_transaction` `Option::ok`).
- **62-cell original:** `#24` (Light v1 `Err/account_main` unbound -> PDA binding), `#38` (`quarry` `Miner` `rescue_tokens` false disagreement).
- **Minor R9 cleanup noted on longitudinal cells:** `light-protocol-v1` `Ok/merkle_tree_pda_token` (fresh `#8`) and `Ok/signer_account` (orig `#25`) are now accurately marked `writable` (`instructions.rs:242`), but also emit a synthetic `:0` line span on `guard: <acct>.writable [program/src/instructions.rs:0] at handler` (same span-formatting issue as unseen `#11`/`#13`).

---

### 4.3 7-Repo Runtime & Peak RSS Benchmark (`eval/r8/runtime_r8.json`)

Measured via `eval/tools/r7_bench_runtime.py` (1 warmup + 3 timed runs per repo, fresh Python child `ru_maxrss` on Linux 6.12.115+ x86_64):

| Program | Framework | Rust LOC | R7 Median (ms) | R8 Median (ms) | R7 ms/kLOC | R8 ms/kLOC | R7 Peak RSS (MB) | R8 Peak RSS (MB) |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| `light-protocol-v1` | native | 25,675 | 302.77 | 312.42 | 11.79 | 12.17 | 40.52 | 40.54 |
| `squads-mpl` | anchor | 3,165 | 22.62 | 21.48 | 7.15 | 6.79 | 11.02 | 11.06 |
| `clockwork` | anchor | 14,420 | 79.96 | 80.41 | 5.54 | 5.58 | 17.12 | 17.05 |
| `token-vesting` | native | 2,477 | 22.05 | 21.49 | 8.90 | 8.68 | 11.06 | 11.18 |
| `perpetuals` | anchor | 13,370 | 108.04 | 109.76 | 8.08 | 8.21 | 16.94 | 16.63 |
| `multisig` | anchor | 337 | 5.59 | 4.29 | 16.58 | 12.72 | 11.09 | 11.18 |
| `quarry` | anchor | 6,291 | 45.18 | 43.40 | 7.18 | 6.90 | 11.07 | 11.09 |
| **Total / Max** | 5 Anchor, 2 Native | **65,735** | **586.21** | **593.25** | **8.92** | **9.02** | **40.52** | **40.54** |

Runtime overhead of all R8 analyses is **+7.04 ms (+1.20%)** across 65.7 kLOC (**+0.10 ms/kLOC**) and **+0.02 MB (+0.05%)** peak RSS — staying well below 10 ms/kLOC and 41 MB RSS.

---

## 5. Testing, Fuzzing, SARIF Validation, and CI Hardening (Track 3 `1f40430`)

- **CI deduplication (`.github/workflows/ci.yml`):** Restricted `push` trigger to `[main]`, added PR `concurrency` with `cancel-in-progress: true`, and halved mutation-testing shards from **24 -> 12** to cut redundant runner minutes without losing coverage.
- **SARIF 2.1.0 validation (`tests/sarif.rs`):** Automated schema and semantic validation of `suspect map --sarif` output across all **12 example programs**.
- **Fuzzing & hardening (`tests/r8_hardening.rs`, `fuzz/corpus/`):** Added **6 new adversarial fuzz corpus seeds** targeting native PDA helpers, nested Anchor validate calls, and malformed receiver chains; **7,939 libFuzzer executions with 0 crashes**.
- **Local diff mutation testing:** **183 mutants** across Track 1's diff with **0 MISSED / 0 TIMEOUT**.

---

## 6. Human-Auditor Calibration Packet & FINAL Corpus Expansion Plan

- **Blind human calibration (`eval/r8/human_calibration_packet.md`, `eval/r8/human_calibration_sheet.jsonl`):** 25 stratified cells (seed `2026122625`) across Anchor and Native and all 5 claim types, presenting only emitted map claims and pinned Rust source excerpts with zero AI verdicts or root-cause hints. Ready for independent human scoring to compute human-vs-AI Cohen's kappa under Amendment 11 section 3.
- **FINAL corpus expansion staging (`eval/r8/final_corpus_plan.md`, `eval/r8/final_corpus_staging.json`):** Metadata-only plan for closing the **+21 FINAL unit gap (29 -> 50)** without violating `eval/PREREGISTRATION.md` or `eval/tools/fetch.py --all --check`. Under the existing 25% salted-hash FINAL yield, reaching 50 FINAL units requires ~84 newly curated non-overlapping real-world Solana vulnerability units (or a signed preregistration amendment) while keeping max cluster share `<= 15%`.

---

## 7. R9 Release-Readiness & Engineering Plan

R9 is the **initial public release round** — closing the 5 remaining unseen-audit errors and preparing `suspect` for simultaneous launch across **(1) `crates.io`**, **(2) the MCP Registry**, and **(3) a companion AI Skill**.

### 7.1 Targeted Accuracy Fixes (Closing the 5 Unseen-Audit `incorrect` Cells + `:0` Span Cleanup)

1. **Native unpacked-state cross-account binding + `data.borrow_mut()` mutability** (fixes unseen `#11`, `#12`, `#13` — lifting unseen Native accuracy from **62.50% -> 100.00%** and unseen overall strict accuracy to **91.67%**!):
   - Track `let state = T::unpack(&acct.data.borrow())` aliases so comparisons like `state.destination_address != *destination_token_account.key` and `tmp_storage_pda_data.signing_address != *signer_account.key` emit cross-account `bound_to` edges instead of fixed `address =` constraints.
   - Mark accounts `writable` when `acct.data.borrow_mut()` or `acct.lamports.borrow_mut()` is invoked directly in a native handler (`token-vesting` `ChangeDestination`).
   - Replace synthetic `:0` line numbers on helper-propagated `.writable` guards with the actual mutation call-site span (cleans up unseen `#11`/`#13`, fresh `#8`, orig `#25`).
2. **Anchor multi-hop field constraint binding** (fixes unseen `#5`):
   - Extend Anchor `#[account(constraint = ...)]` key-equality extraction from `acct.field` to nested paths `acct.sub.field` (e.g. `custody.oracle.oracle_account`).
3. **External-crate / trait-impl receiver disambiguation** (fixes unseen `#52`):
   - Exclude calls whose receiver is a known external-crate type (e.g. `ahash::AHasher` implementing `std::hash::Hasher`) from matching unrelated crate-local `io::Write::write` impls.
4. **R9 unseen verification:** Draw a fresh disjoint 40-cell R9 packet (seed `2026122709`) to confirm **`>= 90%` strict** and **Wilson lower `>= 80%`** on truly unseen cells before tagging the public release.

### 7.2 Initial Public Release on `crates.io`

Current `Cargo.toml` is already well-structured (`name = "suspect"`, `version = "0.2.0"`, `exclude = ["eval/", "worktrees/", "mutants.out/", ...]`, two binaries: `suspect` and `suspect-mcp`). R9 release checklist:

1. **Metadata & license polish:** Add standard SPDX `license = "MIT"` (or dual-license matching `LICENSE`) alongside `license-file`, verify `rust-version = "1.95"` (or lower MSRV if edition 2024 allows a wider stable window), and audit `README.md` for crates.io rendering (absolute links, quickstart with `cargo install suspect`, CLI + SARIF + MCP examples).
2. **Package hygiene verification:** Run `cargo package --list` and `cargo publish --dry-run` in CI to confirm zero `eval/`, fuzz corpora, or scratch files leak into the tarball and that the packaged crate builds and passes all unit/integration tests standalone.
3. **Release automation:** Add a tag-triggered GitHub Release workflow (`v0.2.0` / `v0.3.0`) producing prebuilt tarballs (Linux x86_64, macOS arm64/x86_64, Windows x86_64) with SHA-256 checksums, plus `CHANGELOG.md` and `cargo publish` (with crates.io token / trusted publishing).

### 7.3 Initial Public Release on the MCP Registry

`suspect` already ships `src/bin/suspect-mcp.rs` (`[[bin]] name = "suspect-mcp"`). R9 MCP Registry checklist:

1. **Protocol & tool contract audit:** Verify `suspect-mcp` stdio JSON-RPC lifecycle (`initialize`, `tools/list`, `tools/call`), deterministic offline behavior (zero network calls, bounded runtime/memory), explicit JSON schemas for every tool input/output, and clear non-verdict descriptions ("account-constraint map & instruction disagreements, never a vulnerability verdict").
2. **Registry manifest (`server.json`):** Author and validate the official MCP Registry `server.json` pointing to the `crates.io` package (`cargo install suspect` / `suspect-mcp`) and/or GitHub Release binaries with SHA-256 digests, icon/homepage (`https://khomdev.org/tools`), and repository (`https://github.com/KhomDev/suspect`).
3. **Smoke-test matrix & submission:** Run an automated MCP client integration test spawning `suspect-mcp` over stdio against the example programs, verify error handling on invalid paths, and publish to the official MCP Registry (`registry.modelcontextprotocol.io`) immediately after the `crates.io` tag goes live.

### 7.4 Companion AI Skill (`suspect` Solana Security Audit Skill)

Package a portable, agent-agnostic **AI Skill** (`skills/suspect-solana-audit/SKILL.md`, compatible with Cursor, Claude Code, Codex, and Grok Bot) so AI security auditors use `suspect` accurately out of the box:

1. **Core workflow encoded in `SKILL.md`:**
   - Step 1: Run `suspect map --json <repo>` (or call `suspect-mcp`) before reading individual Rust files to get the full instruction/account/constraint/disagreement/blind-spot inventory in <10 ms/kLOC.
   - Step 2: Inspect `unbound_accounts`, `no_signer` instructions, and `disagreements` as **triage leads**, never as automatic vulnerability verdicts; always verify each lead against the cited `file:line` span.
   - Step 3: Check `coverage` and `IR Unknown` blind spots explicitly so the agent knows which external/dynamic calls `suspect` did *not* examine and must be audited manually.
   - Step 4: Export `suspect map --sarif` for CI / GitHub Code Scanning integration.
2. **Distribution & verification:** Ship the skill in-repo under `skills/suspect-solana-audit/SKILL.md` with one-command install instructions in `README.md`, and verify it on a fresh Solana repo with an end-to-end agent walkthrough before public release.

---

## 8. Reproducible Commands & Artifacts

```bash
# 1. Runtime & peak RSS benchmark (7 MAP-PUBLIC repos, 65,735 LOC)
python3 eval/tools/r7_bench_runtime.py \
  --corpora /workspace/suspect-r7/corpora \
  --binary /workspace/suspect-r8/r8-suspect \
  --runs 3 --out eval/r8/runtime_r8.json

# 2. Score unseen 60-cell packet, R7 40-cell & 62-cell longitudinal packets, and eval/results/r8-final.json
python3 eval/tools/r8_score_pass2.py

# 3. Offline eval CI & contamination checks
python3 eval/tools/fetch.py --all --check
python3 eval/tools/split.py --self-test
python3 eval/tools/gt_from_fix.py --self-test
python3 eval/tools/measure.py --planted-check
python3 eval/tools/measure.py --scale-check
python3 eval/tools/test_measure.py
python3 eval/tools/clone_local.py --self-test
python3 eval/tools/plant.py --self-test
python3 eval/tools/contamination_check.py --root .
python3 eval/tools/measure.py --check
```

### Key R8 Artifacts

- `eval/r8/runtime_baseline.json` & `eval/r8/runtime_r8.json` — 7-repo runtime & peak RSS benchmarks
- `eval/r8/map_packet_unseen.jsonl` (SHA-256 `fa0202bcc98302966d64089d7c21d9e82254ddf92ef4d5e16c3a66c7223d3829`) — 60-cell unseen packet
- `eval/r8/map_population_r8.jsonl` — full 1,576-cell R8 MAP-PUBLIC population
- `eval/r8/map_accuracy_baseline_unseen.json` & `eval/r8/map_accuracy_r8_unseen.json` — R7 vs R8 unseen 60-cell accuracy
- `eval/r8/map_accuracy_r8_r7packets.json` — R7 40-cell, R7 62-cell, and combined 162-cell longitudinal results
- `eval/r8/human_calibration_packet.md` & `eval/r8/human_calibration_sheet.jsonl` — 25-cell blind human calibration packet
- `eval/r8/final_corpus_plan.md` & `eval/r8/final_corpus_staging.json` — +21 FINAL corpus expansion staging plan
- `eval/results/r8-final.json` — consolidated machine-readable R8 summary
- `eval/tools/r8_score_pass2.py` — reproducible Pass 2 scoring script
