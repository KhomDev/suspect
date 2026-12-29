# R7 Research Report: Map-Cell Accuracy, Frontend Hardening, SARIF Output, and Benchmarking

![R7 Research Cover](assets/research-r7-cover.jpg)

**Repository:** `suspect` (`v0.2.0`)
**Baseline commit:** `3a81a32` (`origin/main`)
**Integrated R7 branch:** `s/r7-integration`
**Preregistration:** `eval/PREREGISTRATION_AMENDMENT_11_MAP_ACCURACY.md` (committed on `a2f5f2a` prior to any labelling or engineering edits)
**Toolchain:** `rustc 1.101.0 (4fe83d837 2026-12-22)`, `cargo 1.101.0`, `Python 3.13.5` (Linux x86_64)

---

## 1. Executive Summary

Prior rounds established that `suspect map` resolves 100% of entry-point bodies on its 8-program Anchor panel and 46/46 entry points across 9 native programs while all 7 vulnerability generators remain disabled (`enabled: false`). However, **map-cell correctness against ground-truth Rust source code had never been measured**, leaving an unquantified trust gap in `suspect`'s primary shipped surface.

In R7, we executed a preregistered, three-track Orchestrator session (Research & Benchmarking, Engineering in two passes, Testing/Fuzzing/CI) on 7 pinned `MAP-PUBLIC` Solana repositories (65,735 Rust LOC; 5 Anchor, 2 native) without opening any sealed evaluation split (`V1`, `V2`, `FINAL`).

### Headline Before vs. After Metrics

| Metric | Baseline (`3a81a32`) | R7 Integrated (`b2627de`) | Delta |
|---|---|---|---|
| **Map-cell accuracy (62-cell packet, seed `20261225`, AI readers)** | 36/62 = **58.1%** (95% CI 45.7%–69.5%) | 56/62 = **90.3%** (95% CI 80.5%–95.5%) | **+32.3 pp** (0 regressions) |
| — Anchor (n = 49) | 33/49 = 67.3% (53.4%–78.8%) | 45/49 = **91.8%** (80.8%–96.8%) | +24.5 pp |
| — Native (n = 13) | 3/13 = 23.1% (8.2%–50.3%) | 11/13 = **84.6%** (57.8%–95.7%) | **+61.5 pp** |
| **Fresh disjoint verification sample (40 cells, seed `20261226`, AI readers)** | — | 34/40 = **85.0%** (95% CI 70.9%–92.9%) | — (Anchor 84.4%, Native 87.5%) |
| **Runtime (7 MAP-PUBLIC repos, 65,735 LOC, sum of 3-run medians)** | 564.75 ms (**8.59 ms/kLOC**) | 647.55 ms (**9.85 ms/kLOC**) | +82.80 ms (+1.26 ms/kLOC) |
| **Max peak RSS across 7 repos** | 40.30 MB | 40.61 MB | +0.31 MB |
| **Automated test suite (`cargo test --all-targets`)** | 547 passed, 0 failed | **575 passed**, 0 failed, 0 ignored | +28 tests (adversarial + 256-case proptest + CI) |
| **Clippy (`--all-targets -- -D warnings`)** | 1 manifest warning (unused `toml`) | **0 warnings** | Clean |
| **libFuzzer targets** | 1 (`anchor_parse`) | **3** (`anchor_parse`, `native_parse`, `map_determinism`) | +2 targets (14,444 smoke inputs, 0 crashes) |
| **CI triggers (`.github/workflows/ci.yml`)** | `s/**` + manual only | `pull_request`, `main`, `s/**`, `workflow_dispatch` | PR & `main` protected |
| **Machine-readable map output** | Text + JSON (`suspect.map/v1`) | Text + JSON + **SARIF 2.1.0 (`--sarif`, `note`-only)** | Additive |
| **Sealed-split contamination (`contamination_check.py`)** | 0 errors | **0 errors** | Clean |

> **Honesty disclosure on reader kind:** Both blind readers (`reader-a` and `reader-b`) in the baseline and fresh verification audits were independent AI passes (`reader_kind: "ai"`), **not external human auditors**. Every metric JSON and table labels them explicitly as AI readers.

---

## 2. Methodology & Preregistration Discipline

1. **Preregistration before measurement:** `eval/PREREGISTRATION_AMENDMENT_11_MAP_ACCURACY.md` and `docs/history/r7/contracts.md` were committed on `a2f5f2a` before any external repo was fetched or any cell was labelled.
2. **Corpus (`MAP-PUBLIC` only, outside git):** All 7 `MAP-PUBLIC` repositories listed in `eval/repo_roles.json` were checked out at their exact pinned commits into `/workspace/suspect-r7/corpora/` (logged in `eval/r7/corpus_fetch_log.json`):
   - **Native (2):** `light-protocol-v1` (`9230a389`, 25,675 LOC), `token-vesting` (`6234f982`, 2,477 LOC).
   - **Anchor (5):** `clockwork` (`84f200aa`, 14,420 LOC), `perpetuals` (`ebfb4972`, 13,370 LOC), `quarry` (`df6a75aa`, 6,291 LOC), `squads-mpl` (`3440b743`, 3,165 LOC), `multisig` (`435d6eb1`, 337 LOC).
3. **Stratified sampling:** `eval/tools/r7_map_packet.py` ran the baseline release binary (`3a81a32`) across all 7 repos, producing a population of 1,539 cells, and drew a deterministic stratified sample of **62 cells** (seed `20261225`, SHA-256 `92729fd9f2d9c6c6efe514539132e076c4f0a50cebc95247d54be254d13cec95`) across all 5 claim types (`binding`, `unbound`, `disagreement`, `no_signer`, `unknown`) and both frameworks.
4. **Blind dual-reader audit:** Reader A verified strictly against the source span reported by `suspect map`; Reader B independently audited full instruction, helper, and `Accounts`-struct context. Raw Cohen's kappa was computed before adjudication (`kappa = 0.601`, 13 disagreements on the 62-cell baseline; `kappa = 0.401`, 5 disagreements on the 40-cell fresh sample).
5. **Contamination & code-style gates:** Sealed splits (`V1`, `V2`, `FINAL`) were never opened (`eval/tools/contamination_check.py`: 0 errors). All new/edited Rust and Python code obeys `AGENTS.md` (zero docstrings or doc comments).

---

## 3. Baseline Audit Findings & Root-Cause Error Taxonomy (`3a81a32`)

The baseline audit revealed that while `suspect map` resolved entry-point bodies reliably, **41.9% of sampled map claims were either incorrect (21/62) or ambiguous (5/62)** — with native Solana programs at only **23.1% (3/13)**.

Classifying all 26 non-correct baseline cells (`eval/r7/error_taxonomy.md`, `eval/r7/error_taxonomy.json`) isolated four concrete root-cause buckets:

1. **`frontend_gap` (10 cells):**
   - Native entrypoint pre-dispatch signer checks (in the native verifier entrypoint, `lib.rs:54`) were not propagated into dispatched handlers, causing false `unbound` and false `no_signer` claims (cells 25, 44, 45).
   - Rejecting `Err(_) => Err(...)` dispatch match arms were emitted as a fake instruction named `Err` (cell 61).
   - Native `!=` comparisons with dereferenced pubkeys (`expected_authority_pubkey != *authority.key`) were missed (cell 26).
   - Anchor `#[access_control(ctx.accounts.validate())]` and Vipers `assert_keys_eq!`/`assert_keys_neq!`/`invariant!` guards were missed (`quarry` `claim_rewards`, cell 8), as were same-module `self.stake.validate()` on composite `Accounts` fields (cell 57), `redeem_all_tokens` -> `redeem_tokens` instruction-callee delegation (cell 7), and `||` authority checks in thread-deletion handlers (cell 30; see `eval/r7/error_taxonomy.md`).
   - Native PDA checks inside a shared PDA verification helper (`instructions.rs:283`) were not attached (cell 24).
2. **`rendering` (6 cells):**
   - Native checks (`token-vesting`) were rendered with the `next_account_info` span and `at attribute` instead of the actual check line and `at helper`/`handler` (cells 11, 12, 13).
   - Standard Rust primitive conversions (`usize::from`, `u64::from`) were emitted as unresolved crate calls (cells 59, 60).
   - Integer field method chains were misattributed to the enclosing account struct (`SnapshotFrame::eq`, cell 51).
3. **`relation_norm` (5 cells):**
   - `require_keys_neq!` and `assert_keys_neq!` lost inequality polarity and were printed as `==` (cells 33, 38).
   - Over-broad cross-account `FieldEq` broadcasting copied `lp_token_account.mint == lp_token_mint.key()` onto `custody` (cell 2) and `rewards_receiving_account.owner == signer.key()` onto `position` (cell 36).
   - `pool.aum_usd = pool.get_assets_under_management_usd(...)` collapsed its RHS to `pool.key()` (cell 3).
4. **`source_ambiguous` (5 cells):** cells 32, 35, 40, 47, 48.

---

## 4. Engineering Changes Implemented (Pass 1 + Pass 2)

All changes preserved `suspect`'s core invariants: additive-only `suspect.map/v1` schema, explicit `Unknown(reason)` for genuinely unresolved constructs, byte-identical deterministic output across repeated runs, and zero verdict vocabulary.

### Pass 1 (`c7ed97d`): Security Surface, SARIF, and Docs
- **Strict `no_signer` gating (`src/frontend/anchor.rs`, `src/frontend/native.rs`, `src/frontend/syntax.rs`):** `is_signer` counts as a signer check only when it gates a rejection (`if !a.is_signer { return Err(...) }`, rejecting `else`, `require!`, `assert!`). Bare reads or non-rejecting `if` branches no longer suppress `no signer:`.
- **Lamport mutation tracking:** Both Anchor and native frontends now record `**a.lamports.borrow_mut()` and `borrow_mut_lamports` as lamport writes and `lamport-mutation` sinks (closing the Sealevel `9-closing-accounts` `no signer:` blind spot).
- **Glob & alias re-exports (`pub use m::*;`, `pub use m::f as g;`):** Followed cleanly during intra-crate resolution while preserving `Unknown("ambiguous crate call")` whenever multiple definitions remain visible.
- **`AccountLoader` type aliases:** Type aliases to `AccountLoader<'info, T>` now classify as `AccountLoader<T>` instead of `Other<Alias>`. Declared `writable` stays faithful to `#[account(mut)]` so `sx22`'s `body_write_without_mut` invariant is preserved.
- **`suspect map --sarif` (`src/render/sarif.rs`, `src/cli.rs`):** Emits deterministic SARIF 2.1.0 with `level: "note"` on every result, covering unbound accounts, `no signer:` instructions, cross-instruction disagreements, unresolved bodies, and blind spots, with zero verdict vocabulary.
- **Manifest & doc reconciliation:** Removed unused `toml` dependency (eliminating the only `cargo clippy` warning) and reconciled `ARCHITECTURE.md`, `docs/ranking.md`, `docs/benchmark.md`, and `docs/limitations.md`.

### Pass 2 (`b2e606f`): Taxonomy-Driven Accuracy Fixes
- **Inequality polarity (`src/ir.rs`, `src/relations.rs`, `src/map.rs`, `src/generators/sx01.rs`, `src/generators/sx02.rs`):** Added `GuardKind::KeyNeq`, `Relation::FieldNeq`, and `Relation::KeyNeq`; preserved `!=` / `key inequality` polarity and excluded inequality checks from authority-binding satisfaction.
- **Exact field-owner attachment & `.eq()`/`.ne()` across `&&`/`||` (`src/relations.rs`):** Removed cross-account `FieldEq` broadcasting and generalized comparison splitting across boolean combinators and `if`/`else`.
- **Anchor precision (`src/frontend/anchor.rs`):** Restricted `key_expr_account` fallback to `Expr::Path`; added unique `is_instruction` callee fallback in `resolve_free`; added Vipers macros (`assert_keys_eq!`, `assert_keys_neq!`, `invariant!`) and crate-prefix disambiguation for `#[access_control(...)]` in multi-program workspaces; fixed `receiver_info` to require `fields.is_empty()`; added `composite_field_type` resolution; added Rust primitive types to `is_external_path`.
- **Native precision (`src/frontend/native.rs`, `src/map.rs`):** Skipped rejecting `Err`/`None` dispatch arms; added `strip_refs` for dereferenced pubkey comparisons; propagated entrypoint `pre_dispatch_guards` through `follow_wrappers`; added `native_constraint_site` so native checks report their real guard line and `at helper`/`handler`.

---

## 5. Post-Fix Re-measurement Results

### 5.1 Same 62 Baseline Cells (Seed `20261225`, AI Readers)

| Stratum | Baseline (`3a81a32`) | R7 (`b2627de`) | Delta |
|---|---|---|---|
| **Overall** | 36/62 = 58.1% (45.7%–69.5%) | **56/62 = 90.3% (80.5%–95.5%)** | **+32.3 pp** |
| `binding` | 7/14 = 50.0% | **14/14 = 100.0%** | +50.0 pp |
| `unbound` | 11/14 = 78.6% | **13/14 = 92.9%** | +14.3 pp |
| `disagreement` | 7/14 = 50.0% | **11/14 = 78.6%** | +28.6 pp |
| `no_signer` | 3/6 = 50.0% | **5/6 = 83.3%** | +33.3 pp |
| `unknown` | 8/14 = 57.1% | **13/14 = 92.9%** | +35.7 pp |
| **Anchor** | 33/49 = 67.3% (53.4%–78.8%) | **45/49 = 91.8% (80.8%–96.8%)** | +24.5 pp |
| **Native** | 3/13 = 23.1% (8.2%–50.3%) | **11/13 = 84.6% (57.8%–95.7%)** | **+61.5 pp** |

- **Dispositions:** 36 unchanged-correct, **20 fixed** (19 baseline-incorrect + 1 baseline-ambiguous cell 35), 2 still-incorrect (cell 24: native PDA helper check; cell 38: `quarry` `rescue_tokens` `Miner` disagreement dropping `assert_keys_neq!`), 4 still-ambiguous, **0 regressions**.
- **Amendment 11 gate (>= 90% overall, Wilson 95% lower >= 80%):** **MET on the 62-cell recheck** (90.3%, lower bound 80.5%).

### 5.2 Fresh Disjoint Verification Sample (40 Cells, Seed `20261226`, AI Readers)

To test generalization without overfitting to the baseline packet, we drew 40 strictly disjoint cells from the post-fix population (1,526 cells; SHA-256 `51a2e06876204ef5b7484fc0e20b3fcb1bfe57b90e2126b3f7447ca4215c4da4`):

- **Overall:** **34/40 = 85.0%** (Wilson 95% CI **70.9%–92.9%**); lenient (counting 2 ambiguous as correct) = 36/40 = 90.0% (lower bound 76.9%). Raw Cohen's kappa = 0.401 (5 disagreements before adjudication).
- **By claim type:** `binding` **10/10 (100%)**, `unbound` **9/10 (90%)**, `disagreement` **8/10 (80%)**, `unknown` **7/10 (70%)** (0 fresh `no_signer` cells existed because all 4 remaining `no_signer` cells in the population were already in the baseline census).
- **By framework:** Anchor **27/32 (84.4%)**, Native **7/8 (87.5%)** — confirming the native accuracy jump generalized to unseen cells.
- **Amendment 11 gate:** **Not met** on the fresh sample (85.0% point estimate, 70.9% Wilson lower bound). The 4 remaining fresh errors are concrete and small in scope:
  1. Native Merkle-tree PDA account (fresh cell 16): shared PDA helper check not attached, same root cause as baseline cell 24.
  2. `perpetuals` `add_liquidity` (`Iterator::position` mislabelled as `Pool::position`).
  3. `squads-mpl` `approve_transaction` (`Option::ok` mislabelled as `MsTransaction::ok`).
  4. `quarry` `claim_rewards` (`self.stake.validate()` unresolved in that specific validator path).

### 5.3 Runtime & Peak RSS Benchmark (Before vs. After)

Measured as median of 3 timed runs after 1 warmup on the release binary (`target/release/suspect map --json`):

| Program | Rust LOC | Before ms | After ms | Before RSS MB | After RSS MB | Before ms/kLOC | After ms/kLOC |
|---|---:|---:|---:|---:|---:|---:|---:|
| `light-protocol-v1` | 25,675 | 314.30 | 335.48 | 40.30 | 40.61 | 12.24 | 13.07 |
| `clockwork` | 14,420 | 79.63 | 89.86 | 16.54 | 17.09 | 5.52 | 6.23 |
| `perpetuals` | 13,370 | 87.52 | 118.62 | 16.06 | 16.61 | 6.55 | 8.87 |
| `quarry` | 6,291 | 35.69 | 45.17 | 10.96 | 11.08 | 5.67 | 7.18 |
| `squads-mpl` | 3,165 | 19.56 | 27.42 | 11.01 | 11.08 | 6.18 | 8.66 |
| `token-vesting` | 2,477 | 23.40 | 25.31 | 10.97 | 10.97 | 9.45 | 10.22 |
| `multisig` | 337 | 4.65 | 5.69 | 11.01 | 11.07 | 13.81 | 16.89 |
| **Total / Aggregate** | **65,735** | **564.75** | **647.55** | **40.30 max** | **40.61 max** | **8.59** | **9.85** |

Deeper helper/access-control/wrapper resolution added 82.8 ms (+14.7%, +1.26 ms/kLOC) across 65.7 kLOC with essentially flat memory (+0.31 MB max RSS), keeping `suspect map` under 10 ms/kLOC.

---

## 6. Testing, Fuzzing, and CI Hardening

- **CI workflow (`.github/workflows/ci.yml`, `tests/workflows.rs`):** Expanded triggers from `s/**` + manual to `pull_request`, pushes to `main` and `s/**`, and `workflow_dispatch`, pinned by 2 new workflow tests asserting trigger coverage and required checks (`fmt`, `clippy -D warnings`, `test --all-targets`, `contamination_check.py`).
- **Adversarial & regression twin suite (`tests/map_adversarial.rs`):** Added 24 tests covering `AccountLoader` (including type aliases), glob re-exports, duplicate qualified/unqualified handlers, `remaining_accounts`, `init_if_needed`, direction-dependent `if/else`, native numeric dispatch + rejecting `Err(_)` arms + pre-dispatch `is_signer`, `require_keys_neq!` polarity, `usize::from`, deep nesting (257 / 300 / 20,000 depth without stack overflow), `--sarif` determinism/`note`-only, and byte-identical determinism + zero verdict vocabulary. The baseline-failing regression twins were verified to fail on `3a81a32` and pass on `b2627de`.
- **Differential property testing (`tests/map_proptest.rs`):** Added 256-case Anchor `#[derive(Accounts)]` generator verifying every declared `Signer`, `mut`, `has_one`, `constraint`, and `seeds` attribute survives into `map --json` with zero dropped accounts, deterministic output, and zero verdict vocabulary.
- **libFuzzer targets (`fuzz/`, `.github/workflows/fuzz.yml`):** Added `native_parse` and `map_determinism` alongside `anchor_parse` in a CI matrix; built with `cargo +nightly fuzz build` and smoke-tested for 20s each (4,549 inputs on `native_parse`, 9,895 inputs on `map_determinism`, 0 crashes).

---

## 7. `confirm` A10 Polarity Diagnosis & FINAL Corpus Gap

### 7.1 `confirm` A10 Polarity Failure (Reproduced on Linux)
Re-running `eval/tools/route_l_fixture_build.sh` and `eval/tools/a10_route_l_fixtures.py` on Linux reproduced `eval/results/confirm-a10-fixtures-r6.json` (`polarity_holds: false`, `D_fix: 1/2`; full details in `eval/r7/confirm_a10_diagnosis.md`):
- **Insecure twin (falsely refuted):** Both control and attack succeed; the pre-funded PDA (890,880 lamports, 0 bytes, System-owned) is initialized to 40 bytes owned by the program. That *is* the vulnerable outcome, yet `interpret_initialisation` scores `attack=ok` as `refuted`.
- **Secure twin (control-failed):** Both control and attack fail with `Custom(2003)` (`ConstraintRaw`) because `pool.lamports() == 0` runs *after* Anchor's `init` has already funded the account, rejecting the legitimate control init as well.
- **Recommendation for R8:** Fix the secure fixture to observe pre-init account state before `init` funds the PDA (or use a custom init guard), and invert `interpret_initialisation`'s polarity handling so a successful pre-funded init on the attack path is scored as `confirmed`, not `refuted`.

### 7.2 FINAL Corpus Gap (`eval/r7/final_corpus_gap.md`)
Using inventory metadata only (zero sealed labels opened): `recall-sol-v1..v5` holds 103 total units (`DEV` 39, `V1` 19, `V2` 16, `FINAL` 29 across 18 clusters, max cluster `gmx-zenith` at 5/29 = 17.2%). Cluster diversity (>= 4) and the 30% single-cluster cap are already met; `FINAL` needs **+21 units** to reach the preregistered 50-unit minimum before any one-shot sealed FINAL evaluation.

---

## 8. Remaining Limitations & Recommended R8 Roadmap

1. **Close the fresh-sample gap (85.0% -> >= 90% with Wilson lower >= 80%):**
   - Attach native PDA helper checks (`create_and_check_pda` pattern, fixing baseline cell 24 and fresh cell 16).
   - Prevent stdlib method calls (`Iterator::position`, `Option::ok`) on chained expressions from being attributed to the enclosing account struct (fixing fresh cells 35 and 38).
   - Propagate `composite_field_type` resolution into `#[access_control]` validator paths (`claim_rewards` `self.stake.validate()`, fresh cell 37) and preserve inequality polarity in cross-instruction disagreement summaries (baseline cell 38).
2. **Human auditor validation:** Have an external human Solana auditor label a 30–50 cell packet so `reader_kind: "human"` replaces the AI-reader caveat.
3. **Public pin update:** Re-pin the 5 expected `data/public_map_pins.json` entries whose output legitimately improved (4 Sealevel `9-closing-accounts` programs gaining `no signer:`, 1 `external-delegate-token-master` helper resolution).
4. **Fix `confirm` A10 polarity + harness timeout** and **grow FINAL by +21 units** from open public post-mortem archives before unsealing `V1`/`V2`/`FINAL`.

---

## 9. Reproducible Commands & Artifacts

```bash
# Build & verify all code, test, clippy, fmt, and contamination gates
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
python3 eval/tools/contamination_check.py

# Baseline & post-fix map-cell accuracy and runtime benchmarks
python3 eval/tools/r7_map_packet.py
python3 eval/tools/r7_map_stats.py
python3 eval/tools/r7_recheck.py
python3 eval/tools/r7_score_pass2.py
python3 eval/tools/r7_bench_runtime.py --corpora /workspace/suspect-r7/corpora --binary /workspace/suspect-r7/r7-suspect --runs 3

# Confirm A10 Linux reproduction
eval/tools/route_l_fixture_build.sh /workspace/suspect-r7/corpora/a10/fxbuild
python3 eval/tools/a10_route_l_fixtures.py --build /workspace/suspect-r7/corpora/a10/fxbuild --suspect /workspace/suspect-r7/baseline-suspect --out /workspace/suspect-r7/corpora/a10/confirm-a10-rerun.json
```

All raw artifacts are committed under `eval/r7/` and `eval/tools/r7_*.py` on branch `s/r7-integration`.
