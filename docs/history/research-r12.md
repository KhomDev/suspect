# R12 Research Report: Cross-Frontend Guard Polarity, Boolean Combinators, and Idle-Box Benchmarking

![Suspect R12: Cross-Frontend Guard Polarity and Idle-Box Benchmarks](assets/research-r12-cover.png)

**Date:** 2026-12-28 (UTC+1)  
**Repository:** `KhomDev/suspect` (`https://github.com/KhomDev/suspect`)  
**Local Checkout:** clean desktop working tree on `audit/suspect-fixes` (`228d977`, already merged into `origin/main` `6690365` via PR #40)  
**Status (updated post-0.4.0):** Merged to `main` and shipped in `0.4.0` (`a9fe4b3`). Subsequent independent review identified additional false-check bugs in `0.4.0` that are addressed in the `0.4.1` PRs.
**Engineering Branch (historical):** `s/r12-guard-polarity` branched off `origin/s/r11-integration` (`7585875`, PR #38)  
**Toolchain:** `rustc 1.101.0 (4fe83d837 2026-12-22)`, `cargo 1.101.0`, `clippy 0.1.101` on Linux x86_64

---

## 1. Repository & Architecture Review

`suspect` (v0.3.0, 39,738 lines of Rust across 42 source files on `s/r11-integration`) is an offline, deterministic static-analysis tool that produces account- and access-control constraint maps (`suspect map`), Solana hypothesis scans (`suspect scan`), SARIF 2.1.0 output, and an MCP stdio server (`suspect-mcp`).

- **Frontends (5 ecosystems, 6 parsers):** Solana Anchor (`anchor.rs`, 7,001 LOC), Solana native (`native.rs`, 4,388 LOC), Foundry/Solidity (`foundry.rs`, 3,373 LOC), Move Sui & Aptos (`move_lang.rs`, 3,348 LOC), CosmWasm (`cosmwasm.rs`, 2,548 LOC), and Vyper/Moccasin (`vyper.rs`, 1,886 LOC).
- **Shared Core:** Normalized IR (`ir.rs`), relation lattice (`relations.rs`), rejection-path analysis (`rejection.rs`), map & cross-instruction disagreement builder (`map.rs`), 7 Solana hypothesis generators (`sx01`–`sx22`), and JSON/text/SARIF renderers.
- **GitHub vs. Local State:**
  - The local desktop checkout had a clean working tree on `audit/suspect-fixes` (`228d977`), with `main` 27 commits behind `origin/main` (`6690365`). No uncommitted local work was lost.
  - On GitHub, `origin/main` is at `6690365` (v0.3.0 + PR #40), while open PR #38 (`s/r11-integration`, `7585875`) integrates PR #39 (`s/audit-remediation`) and R11 precision fixes with green CI.

---

## 2. Key Engineering Findings in `s/r11-integration`

Reviewing guard extraction across all four non-Solana frontends revealed that while PR #39 and R11 added De Morgan polarity and `||`/`&&` handling to **Foundry** (`record_negated_guard_expr` / `record_guard_expr`), the same soundness bugs remained across **Vyper**, **Move**, and **CosmWasm**—and R11 introduced a **regression in Vyper**:

1. **Vyper (`src/frontend/vyper.rs`) — Inverted `if ...: raise` polarity & R11 regression:**
   - `analyze_vy_body` routed `if cond: raise` into `record_vy_guard(cond)` (the positive `assert` path) instead of a negated De Morgan handler.
   - Because R11 tightened `vy_direct_sender_field` to require `==`, `if msg.sender != self.owner: raise` **stopped binding `self.owner`** (a regression from `main` 5/10 down to 3/10 on our soundness matrix) and printed the un-inverted `msg_sender != self.owner`.
   - `if msg.sender == self.owner: raise` falsely authorized the caller and bound `self.owner`.
   - `if msg.sender != self.owner and not self.is_open: raise` falsely split `and` and authorized the caller despite the `is_open` bypass.
   - `if msg.sender != self.owner or self.paused: raise` dropped both clauses instead of applying De Morgan (`!(A or B) == !A and !B`).
   - Unary `not` (`if not (msg.sender == self.owner): raise`, `assert not (msg.sender != self.owner)`) was unhandled.
2. **Move (`src/frontend/move_lang.rs`) — Missing `&&`/`||` splitting, De Morgan polarity, and unary `!`:**
   - `record_guard` ran `cond.split_once("==")` / `split_once("!=")` directly on the full expression.
   - `assert!(ctx.sender() == vault.owner || vault.is_open, 1)` and `if (ctx.sender() != vault.owner && !vault.is_open) abort 1;` falsely set `sender_authorized = true` and bound `vault.owner`.
   - `assert!(ctx.sender() == vault.owner || ctx.sender() == vault.admin, 1)` falsely bound `vault.owner` alone.
   - `if (!(ctx.sender() == vault.owner)) abort 1;` failed to recognize unary `!` negation.
3. **CosmWasm (`src/frontend/cosmwasm.rs`) — String-splitting `ensure!` / `if ... Err` instead of AST traversal:**
   - Both `handle_macro` (`ensure!`/`assert!`) and `visit_expr_if` called `.split_once("==")` / `.split_once("!=")` on stringified tokens, even though `syn::Expr` AST is already available.
   - `ensure!(info.sender == cfg.owner && to != "bad", Err)` corrupted the RHS (`cfg.owner && to != "bad"`), failing to bind `config.owner` and `to`.
   - `ensure!(info.sender == cfg.owner || cfg.is_open, Err)` and `if info.sender != cfg.owner && !cfg.is_open { return Err(...); }` falsely authorized the caller.
   - `if info.sender != cfg.owner || cfg.paused { return Err(...); }` and `if !(info.sender == cfg.owner) { return Err(...); }` failed to bind `config.owner`.
4. **Foundry (`src/frontend/foundry.rs`) — Direct sender exclusion (`!=`) misclassified as authorization:**
   - `require(msg.sender != owner)` and `if (msg.sender == owner) revert()` (after inversion to `msg.sender != owner`) still set `caller_authorized = true` because `has_msg_sender_or_alias` did not distinguish direct `msg.sender != x` exclusions from mapping lookups like `roles[msg.sender] != 0`.
5. **Documentation note:** `docs/limitations.md` still opens with "Solidity is not implemented" (accurate for Solana-only `suspect scan`, but potentially misleading alongside `suspect map`'s 5-ecosystem support).

---

## 3. Engineering Changes Implemented (`s/r12-guard-polarity`)

Historical summary of the R12 changes (originally developed on `s/r12-guard-polarity` from `s/r11-integration` `7585875`, since merged to `main` and shipped in `0.4.0`):

- **`src/frontend/foundry.rs` (+36 / -10):** Added `is_direct_sender_neq` and `is_exact_sender_expr` so direct sender exclusions (`msg.sender != owner`, `if (msg.sender == owner) revert()`) do not set `caller_authorized`, while mapping checks (`roles[msg.sender] != 0`) continue to authorize and bind. Also removed a duplicate `if caller_enforced` block.
- **`src/frontend/vyper.rs` (+134 / -4):** Added `record_vy_negated_guard`, `strip_vy_not_prefix`, `find_vy_top_level_cmp`, `invert_vy_top_level_cmp`, and `is_vy_direct_sender_neq`. Routed `if cond: raise` to `record_vy_negated_guard`, added full De Morgan splitting (`or`/`and`), unary `not` negation, all-sender `or`/`and` authorization, and direct `!=` exclusion filtering.
- **`src/frontend/move_lang.rs` (+177 / -3):** Added `strip_move_outer_parens`, `split_move_top_level_op`, `has_move_top_level_cmp`, and `move_clause_has_sender`. Upgraded `record_guard` with full De Morgan conjunction/disjunction splitting, unary `!` negation, all-sender disjunction authorization, and polarity-accurate guard rendering.
- **`src/frontend/cosmwasm.rs` (+160 / -22):** Replaced raw string `.split_once` in `handle_macro` (`ensure!`/`assert!`) and `visit_expr_if` with recursive `syn::Expr` AST analysis (`record_expr_guard`, `collect_binop_leaves`, `expr_mentions_sender`) handling `Expr::Paren`, `Expr::Group`, `UnOp::Not`, `BinOp::And`, `BinOp::Or`, `BinOp::Eq`, and `BinOp::Ne`.
- **`tests/guard_polarity_matrix.rs` (new, 4 integration test functions, 40+ assertions):** Covers all canonical guard shapes, double negation, mapping-indexed `!=`, all-sender disjunctions, parameter binding inside conjunctions, and rendered guard polarity across Foundry, Vyper, Move, and CosmWasm.

---

## 4. Verification & Measurements

### 4.1 Build, Test, Format, and Clippy Results

| Check | `main` (`6690365`) | `s/r11-integration` (`7585875`) | `s/r12-guard-polarity` (ours) |
|---|---:|---:|---:|
| `cargo test` | **855 passed**, 0 failed (39 suites) | **926 passed**, 0 failed (44 suites, 20.49 s) | **930 passed**, 0 failed (45 suites, 13.18 s) |
| `cargo clippy --all-targets -- -D warnings` | Pass, 0 warnings (5.20 s) | Pass, 0 warnings (3.53 s) | Pass, 0 warnings (1.78 s) |
| `cargo fmt --check` | — | — | Pass (exit 0) |
| `cargo build --release` | Pass, 5.0 MB (57.72 s) | Pass, 5.1 MB (54.66 s) | Pass, 5.1 MB (56.17 s) |

### 4.2 Guard Polarity & Boolean Combinator Soundness Matrix (40 Canonical Cases)

10 canonical guard shapes (`pos_eq`, `pos_neq_excl`, `pos_and`, `pos_or_bypass`, `pos_or_all_sender`, `neg_neq`, `neg_eq_excl`, `neg_and_bypass`, `neg_or_demorgan`, `neg_not_eq`) evaluated via `suspect map --json` against mathematical De Morgan ground truth for both `no_signer` and `owner` field binding. **Note:** These 40 cases are the specific shapes R12 was built to fix, so 40/40 is a targeted regression-panel count, not a real-world accuracy figure.

| Frontend | `main` (`6690365`) | `s/r11-integration` (`7585875`) | `s/r12-guard-polarity` (ours) | Delta vs. R11 |
|---|---:|---:|---:|---:|
| Foundry (Solidity) | 5 / 10 | 8 / 10 | **10 / 10** | +2 |
| Vyper (Moccasin) | 5 / 10 | 3 / 10 *(R11 regression)* | **10 / 10** | +7 |
| Move (Sui/Aptos) | 6 / 10 | 6 / 10 | **10 / 10** | +4 |
| CosmWasm | 5 / 10 | 5 / 10 | **10 / 10** | +5 |
| **Total** | **21 / 40 (52.5%)** | **22 / 40 (55.0%)** | **40 / 40 (100.0%)** | **+18 (+45.0 pp)** |

### 4.3 Clean Back-to-Back Idle-Box Runtime Benchmark (15 Rotated Trials, All 22 `examples/`)

Resolves the open idle-box timing item in `docs/history/research-r11.md` (§3) by running all three release binaries back-to-back in rotated order (`main`, `r11`, `r12`) with warmup on an idle box:

| Ecosystem | Examples | `main` median (ms) | `s/r11-integration` median (ms) | `s/r12-guard-polarity` median (ms) | R12 vs. `main` | R12 vs. R11 |
|---|---:|---:|---:|---:|---:|---:|
| Solana (Anchor/Native) | 12 | 27.99 | 27.45 | 27.93 | -0.24% | +1.73% |
| Foundry (Solidity) | 2 | 2.85 | 2.89 | 2.85 | -0.19% | -1.56% |
| Vyper (Moccasin) | 2 | 2.61 | 2.68 | 2.62 | +0.70% | -2.12% |
| Move (Sui/Aptos) | 4 | 5.90 | 6.53 | 6.03 | +2.05% | -7.73% |
| CosmWasm | 2 | 6.80 | 7.27 | 7.07 | +3.87% | -2.74% |
| **All 22 examples** | **22** | **46.65** | **46.85** | **45.68** | **-2.07%** | **-2.50%** |

**Scope note:** These timings cover only the 22 small `examples/` fixtures (~1,984 lines of code in total). Large-corpus runtime on the 22 pinned repositories (~787,000 lines of code) was not measured here, so no general zero-regression runtime claim is made.

---

## 5. Recommended Next Steps

1. **Completed in `0.4.0`:** R12 and PR #38 were merged to `main` and released in `0.4.0`. Follow-up false-check fixes (cross-contract resolution, shared guard evaluator, conditional checks, and `s/next-round` port) are tracked in the `0.4.1` PRs.
2. **Run `cargo mutants`** on the newly added helper functions in `foundry.rs`, `vyper.rs`, `move_lang.rs`, and `cosmwasm.rs` (matching the repo's R10/R11 mutation-testing bar) and pin any equivalent mutants in `.cargo/mutants.toml`.
3. **Apply `src/frontend/rejection.rs` to CosmWasm `visit_expr_if`:** Replace `then_str.contains("Err(")` with structural rejection analysis so nested non-returning `Err(...)` expressions inside an `if` branch cannot trigger false guards.
4. **Update `docs/limitations.md`** to clearly distinguish `suspect map` (all 5 ecosystems) from `suspect scan` (Solana-only), removing the stale "Solidity is not implemented" sentence.
5. **Superseded (`eval/r11/` out of date):** Do not label the `eval/r11/` packets (31 of the 156 cells are no longer printed and the committed files do not match the merged R11 build). A fresh unseen-repo sample (R14) follows the `0.4.1` fixes.
