# Changelog

All notable changes to `suspect`. The format follows Keep a Changelog; the
version is the crate version.

## [1.0.0] - unreleased

`suspect` is now two commands for Anchor programs: `map` and `diff`. How to move from 0.4.0 is in `docs/migration-1.0.md`.
What was measured, with sample sizes and failed rounds, is in the README and in `eval/v1/`.

### Added

- `suspect diff <old> <new>` and `suspect diff --git <old>..<new>`: which account checks a change removes, weakens or adds,
  per instruction. `--fail-on` sets the exit code and is an error when a changed file could not be read, `--sarif` feeds code
  scanning, and `docs/github-action/` has a workflow.
- Every check in the map says when it runs: always, only under a named condition, or unknown with the reason.
- An account without a tie says why: no check, only its type, only a check that names no identity, only a test that picks a
  branch, or undecided. Every absence lists the lines that were examined.
- `suspect map` prints a one-screen summary. `--full`, `--instruction <name>` and `--unresolved` print the rest.
- `suspect mcp` starts the MCP server. MCP clients start a cargo package by its crate name, which is the command-line tool.
- MCP tools `suspect_diff` and `suspect_coverage`; `SUSPECT_MCP_ROOT` limits the server to one directory, also for git data, and
  `SUSPECT_MCP_TIMEOUT_SECS` ends a long run. The server speaks MCP 2026-07-28 and the versions before it.

### Changed

- Output contract `suspect.map/v2`; the diff is `suspect.diff/v1`.
- Only Anchor is supported. Native Solana, Pinocchio, Solidity, Vyper, Move and CosmWasm are marked experimental in every
  format. `scan`, `explain`, `falsify`, `confirm`, `card` and `coverage` are frozen and hidden from `--help`.
- MCP: `suspect_scan` and `suspect_confirm` are gone. `format` is `summary`, `full` or `json`. The registry name is
  `io.github.KhomDev/suspect`.
- The round-by-round research reports moved to `docs/history/`.

### Fixed

- The map claimed things that were not so. The Anchor engine now follows each path through an instruction instead of
  collecting conditions. `tests/false_claims.rs`, `tests/round_one_claims.rs` and `tests/round_two_claims.rs` hold one test
  and one counter-test per kind: a check inside a branch or after an early return printed as if it always ran, a comparison
  that rejects nothing printed as a check, inverted conditions, checks in helpers, macros and constraints that were missed,
  a type that already fixes the owner called unchecked, a lookup by the caller printed as an equality, and a body called
  missing although it is in the files. Conditions of checks in loops, after `continue`, `break` or an early success, and next to
  a flag that a loop sets, were wrong or inverted; `tests/engine_cases.txt` holds a case for each.
- A check that an account is not in a list (`!list.contains(..)`, `any`, `find`, `position`) was left out of the map.
- The program that owns an account of `remaining_accounts` was printed like a field stored in it.
- An instruction whose accounts struct was not found, for example because its file could not be parsed, was printed with "no
  account is declared or checked as a signer".
- A module whose file is missing, and a macro that may declare instructions or accounts, are listed as not read.
- A `match`, `if let` or `let .. else` that refuses some states of an account is listed as a check. Before, such an account could be shown as "only its type is checked".
- A condition that ends the instruction inside a block with a name (`'a: { .. }`) was not carried to the checks after it.
- Solidity (experimental): a `try` that hands the caller to another contract, or whose blocks test the caller on every way
  out, no longer gives "no signer"; it is listed as not resolved.
- Solidity (experimental): in `try x.f{gas: 1}(..) { .. }` the options in braces were read as the block, so a check that runs
  only on success was printed as if it always ran.

## [0.4.0] - 2026-12-28

Multi-ecosystem precision fixes (R11), audit remediation (PR #39 & #40), honest
frontend `Unknown` reporting, and cross-frontend De Morgan guard polarity &
boolean combinator fixes (R12).

### Changed

- **Cross-frontend guard polarity & boolean combinators (R12):** Enforced De Morgan polarity (`!(A || B) = !A && !B`, `!(A && B)` enforces neither side alone), top-level `&&`/`||` (`and`/`or`) splitting, unary `!`/`not` negation, and direct sender-exclusion (`!=`) filtering across Foundry, Vyper (`if ...: raise` regression fixed), Move, and CosmWasm (`syn::Expr` AST traversal). Passes all 40 cases in the targeted guard-polarity panel R12 was built to fix (up from 22/40 on R11; this 40-case count is a targeted regression panel, not a real-world accuracy figure). See `docs/history/research-r12.md`.
- **Multi-ecosystem precision & audit remediation (R11, PR #38/#39/#40):** Removed fabricated Solidity `only*` checks, emitted honest `Unknown`s across all four non-Solana frontends, added matched replay auditing, and corrected R7–R10 reader provenance wording. See `docs/history/research-r11.md` and `docs/history/audit-remediation.md`.

- **`suspect map` states what holds once a check has passed.** `if a != b { return Err }` was printed as an inequality and
  `if a == b { return Err }` as an equality; an `if` that rejects nothing was printed as a check. Conditions with `||`
  and `!` no longer claim an equality.
- A silent early return (`return;`, `return false`, `return 0`) and a check in a helper whose error the caller drops
  (`let _ = check(..)`, `.ok()`) are no longer printed as enforced. What cannot be proven to reject is an `Unknown`.
- Docs: a printed check may still be skipped by some successful calls, and the map does not mark it (`limitations.md`).
- Native programs: a `match` arm with its code inline is an instruction with accounts, every label of an or-pattern is
  listed, and a helper that receives `account.key` counts as a check of that account.
- Native programs: `require!(a.is_signer || other_check(b))` no longer prints `a` as a required signer.
- Anchor programs: `mut @ Err`, `signer @ Err`, `zero`, the function form of `access_control` and a second call of one
  helper are read. Accounts and macros the frontend cannot read are `Unknown`s.
- `suspect confirm` refuses to run when `--emit` is inside `--program`, and escapes the binary path in the harness.
- A long chain of generics or fields no longer ends the process or hangs; the file is named as not read.

## [0.3.0] - 2026-12-26

The map is still the product, now across five ecosystems: Solana (Anchor, Native,
Pinocchio), Foundry (Solidity), Titanoboa/Moccasin (Vyper), Move (Sui and Aptos),
and CosmWasm. It still gives no severity and no verdict. No held-out test has been
run, so no recall number is claimed, and every generator stays off by default.
The rounds below are measured in `docs/history/research-r7.md` to `docs/history/research-r10.md`.

### Added

- **Foundry (Solidity) frontend** (`src/frontend/foundry.rs`) and **Titanoboa/Moccasin (Vyper) frontend**
  (`src/frontend/vyper.rs`), pure Rust, with `--framework foundry|solidity` and `--framework vyper|moccasin` (R9).
- **Move frontend** for Sui and Aptos (`src/frontend/move_lang.rs`) and **CosmWasm frontend**
  (`src/frontend/cosmwasm.rs`), with `--framework move|sui|aptos` and `--framework cosmwasm`. Auto-detection
  covers all five ecosystems (R10).
- **`suspect-mcp`**, an MCP server over stdio exposing `suspect_map`, `suspect_scan`, and `suspect_confirm`,
  and `server.json` for the MCP Registry (`io.github.khomdev/suspect`) (R9).
- **AI skill** `skills/suspect/SKILL.md`, covering the CLI, the MCP server, and how to read the output (R9).
- **`suspect map --sarif`**: SARIF 2.1.0 output in which every result is level `note` (R7), validated in tests (R8).
- Example vaults with fixed twins for Foundry, Vyper, Move on Sui, Move on Aptos, and CosmWasm
  (`examples/evm-foundry-vault`, `examples/evm-vyper-vault`, `examples/move-sui-vault`,
  `examples/move-aptos-vault`, `examples/cosmwasm-vault`), with golden `map` snapshots.
- Fuzz targets `foundry_parse`, `vyper_parse`, `move_parse`, and `cosmwasm_parse`, next to `anchor_parse`,
  `native_parse`, and `map_determinism`, run by `.github/workflows/fuzz.yml`.
- A `package` CI job that runs `cargo publish --dry-run --locked`.

### Changed

- The licence is now MITNC-1.1 (MIT + No Capture) instead of MITNC-1.0. The README still said MIT.
- Solana map accuracy, measured by AI readers on locked packets: R7 raised a 62-cell packet from 58.1% to 90.3%
  strict. R8 fixed native PDA helpers, stdlib receiver disambiguation, composite `validate`, and the `confirm`
  A10 polarity on Linux; across 162 disjoint Solana cells strict accuracy is 148/162 (91.36%).
- Locked adjudicated packets for the new frontends: Foundry 26/40 strict (65.00%), Vyper 32/40 strict (80.00%),
  Move 27/40 strict (67.50%), CosmWasm 8/13 strict (61.54%; the population is short because
  `#[cfg_attr(not(feature = "library"), entry_point)]` is not recognised). Adding the new frontends left the
  earlier packets unchanged: 162/162 Solana cells in R9, and 242/242 Solana, Foundry, and Vyper cells in R10.
- `suspect --help` lists all five ecosystems.

## [0.2.0] - 2026-12-22

The map is still the product. No held-out test has been run, so no recall
number is claimed, and every generator stays off by default. On GitHub only;
not published to crates.io.

- README rewritten around `suspect map`, with a generated example (`examples/two-withdraws`). The 0.1.0 summary tables
  moved unchanged to `docs/benchmark.md`, and the generator example to `docs/generators.md`.
- `suspect --help` and the crate description no longer name Solidity, which has no frontend.
- **`suspect map`** prints a `no signer:` line for an instruction that moves tokens or lamports while no account is
  declared or checked as a signer. JSON gets an optional `no_signer` object; the schema stays `suspect.map/v1`, so a
  consumer that rejects unknown keys needs the new schema file. `docs/map.md` lists what the check cannot see.
- **`suspect confirm`** (experimental, #20): runs the experiment an `initialisation` hypothesis names in LiteSVM. Every
  other mechanism returns `unconfirmed`. `docs/limitations.md` says what it was measured on.
- Docs: `limitations.md` and `confirm.md` said `confirm` did not exist, and that the parser is fuzzed weekly. The weekly
  job had never run an input.

## [0.1.0] - 2026-12-03

The first release. Its **account-constraint map** is the measured product; every
generator is off by default and labelled experimental, because none has passed
the 50% construction-precision gate. The recall verdict is **NOT YET**: no
V1/V2/FINAL round has run and no held-out number is claimed.

### R5 additions

- E2 callee contracts for CPI (`data/cpi_contracts.json`, `eval/tools/cpi_contracts_build.py`) and E3 field-binding
  provenance in the map ("declared on X", no self-binding); goldens and 63 public pins updated.
- Seven production planting operators, `plant_scale.py --jobs`, a production panel, and `peer_lattice.py` (a measurement
  prototype). T1 baseline 10/320 (3.1%); `docs/history/SUSPECT_CEILING_R5.md` records the stop rule.
- Mutation-kill tests for `anchor.rs`, `native.rs`, `relations.rs`, `map.rs`; `.cargo/mutants.toml` pins each equivalent
  mutant with its reason.
- DEV recall with the v5 production units (`eval/results/dev-r5-v5.json`), GATE-candidate emission counts, the labeller
  construction check, and the v4 additive-fields erratum (`docs/benchmark.md`).
- Fixed: clippy `chunks_exact_to_as_chunks` in `sha256.rs`.

### Added


- **`suspect map <target>`**: the account-constraint map. Per instruction: every
  account with its kind and writability; the constraints and guards bound to it
  with spans and where each was enforced (attribute / handler / helper); the
  accounts with no binding to anything; the cross-instruction disagreements
  ("your code disagrees with itself here"); and the coverage map. Text and JSON,
  deterministic, with `suspect.map/v1` (`schemas/suspect.map.v1.schema.json`).
- `docs/map.md`, and a README that leads with what is measured.
- Ranking features with variance: `guard_count` and `input_variance`
  (`rank::enrich`). The largest single-score share of the top 25 on the arena
  tree falls from 92% to 16%.
- `eval/tools/panel_counts.py`: per-generator panel emission and the tie share,
  from committed fixtures only.
- `eval/PREREGISTRATION_AMENDMENT_4.md`: `gt-unmapped` units are misses in the
  primary number; one global cluster cap on the primary unit set; an exposed
  repository's unit is DEV.
- `docs/history/d3-ci-design.md`: the public-repo-only D3 design (D3 itself is not run).
- `measure.py --allow-subset`: a run that measures fewer than every sealed corpus
  is an error unless the flag is given, and the flag is recorded in the output.

### Changed

- `measure.py` discovers `eval/recall-*/inventory.json` and refuses a partial
  DEV number (R3-D2). The committed DEV number is now n=16 across all four
  sealed corpora.
- `fetch.py` implements Amendment 4's cap rule: the cap that governs is global,
  per language, on the primary unit set; per-corpus shares are reported, not
  enforced; the DEV cap is enforced at n ≥ 20. `--all` and repeatable
  `--inventory` replace the single-inventory form.
- SX01 no longer treats a name coincidence (`owner.key() == amm_config.owner`)
  as a state relation every writer must re-check. A field relation is recorded
  only when the constraint reads that field of that account.
- `contamination_check.py` also fails a doc line that puts a count of suspect's
  own output next to a live program's name (the R3-D8 class).
- SX08 is documented as disabled in the enabled build path (`data/generator_gate.json`
  already gates it): on its own gate set it emitted 30 hypotheses of which 0 were
  real, and it took 44.7% of panel volume.

### Measured (in-sample DEV only; the full table with every round is `docs/benchmark.md` § Rounds)

| round | DEV units n | suspect | B1 checklist | B2 shuffled | file |
|---|---|---|---|---|---|
| R0 (M4) | 3 | 0/3 (0.0%) | 1/3 (33.3%) | 0/3 (0.0%) | `eval/results/dev-dry-run.json` |
| R3 (B4) | 11 | 2/11 (18.2%) | 2/11 (18.2%) | 1/11 (9.1%) | `eval/results/dev-dry-run-r3b4.json` |
| R3 (C) | 11 | 3/11 (27.3%) | 2/11 (18.2%) | 2/11 (18.2%) | `eval/results/dev-dry-run-r3c.json` |
| R4 | 16 | 3/16 (18.8%, Wilson 6.6–43.0%) | 2/16 (12.5%) | 2/16 (12.5%) | `eval/results/dev-dry-run-r4.json` |
| R5 (p0) | 26 | 4/26 (15.4%) | 4/26 (15.4%) | 3/26 (11.5%) | `eval/results/dev-r5-p0.json` |
| R5 (v5) | 39 | 5/39 (12.8%) | 6/39 (15.4%) | 3/39 (7.7%) | `eval/results/dev-r5-v5.json` |

R5 (v5) strata: production-code units suspect 0/17, B1 3/17; six pooled units
are `gt-unmapped` and count as misses. Ranking tie share at K=25 on the arena
tree: 92% → 16% (`eval/results/rank-tie-r4.json`). **No V1/V2/FINAL round has
run; no held-out number exists; the §11 FINAL minimum is not met.** Verdict:
NOT YET.

### Verification (this release)

| what | value |
|---|---|
| `cargo test --all-targets` | 505 tests, all passing |
| line coverage (`cargo llvm-cov --all-targets`) | 97.13% (was 96.87% before this release's tests) |
| region coverage | 96.77% (was 96.44%) |
| `cargo fmt --all --check` | clean |
| `cargo clippy --all-targets -- -D warnings` | clean |
| mutants (CI, 12 shards) | 0 missed, 2,051 mutants tested |

Three defects were found and fixed while adding this release's tests:
- `coverage --json` was parsed and then ignored; it printed the text view. It now
  emits a versioned `suspect.coverage/v1` document with a committed schema
  (`schemas/suspect.coverage.v1.schema.json`), the same envelope as `run` and
  `map`.
- `Prior.note` was skipped when empty but had no `#[serde(default)]`, so a run
  emitted by `scan --json` could not be read back by the tool's own `Run` type.
  Every emitted document now round-trips (`tests/output_contract.rs`).
- Scanning untrusted source could abort the process: `syn::parse_file` recurses
  on nesting, and ~250 nested parentheses overflowed the stack. The frontends
  now refuse a file nested past 256 levels as an `Unknown`, and parse on a large
  stack (`src/frontend/parse.rs`, `tests/adversarial.rs`).


### Not in this version

Solidity frontend and EVM generators; the MCP server; the kill ledger;
SX03/04/05/09/10/11/13/14/15/16/17/18/19/20; the fitted ranker; D3 at scale. All
generators remain below the 50% precision gate and are disabled by default.
