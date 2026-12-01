# Limitations

Honest scope of this build (0.1.0, in development).

## What it examines

- Anchor programs only (SX-A1). Native/Pinocchio and Solidity are not
  implemented; a scan of such a tree reports the framework as unsupported and
  marks every cell "not examined".
- The intra-crate call graph: free handlers (`instructions::deposit::handler`),
  associated functions on an `Accounts` struct (`ProgramConfigInit::init`) and
  `impl` methods on `Accounts` structs and `#[account]` state types, including
  local aliases (`let v = &mut ctx.accounts.vault`). Depth is capped at 8 and a
  cycle is reported as `Unknown`.
- Account types through `Option`, `Box`, `Option<Box<..>>`, composite
  `Accounts` fields (flattened with a path prefix), and `anchor_spl` token
  kinds. A scan reports the share of accounts it could not classify.
- Constraints as a normalised relation lattice: `has_one` (with `@ Error`
  stripped), `constraint = a.x == b.key()` and conjunctions, `address`,
  `owner`, seeds that include a key, `token::*`/`associated_token::*`/`mint::*`,
  and body guards (`require_keys_eq!`, `require!(..)`, `if` on a key).
- Sinks: token and system transfers, `CpiContext::new*`, `invoke*`, lamport
  methods and `try_borrow_mut_lamports`, and `close` (attribute or constraint).
- Direct body facts: field read/write sets, division and `as` casts.

## Resolution gaps (reported, never guessed)

- A call this build cannot resolve becomes an `Unknown` with a reason. An
  entry point whose handler cannot be resolved is marked `body_resolved=false`
  and every cell is "not examined".
- A method on a receiver whose type is not known is classified as external
  unless a crate method of that name exists. That is a heuristic, not a proof.
- `pub use module::*;` re-exports are not modelled. A call is resolved through
  a glob only when exactly one free function in the crate has that name; two
  same-named functions stay ambiguous and become `Unknown`.
- A `constraint = { ... target.key() ... }` block that authorises through a
  helper (`is_signer_authorized(&a, .., authority.key())`) is treated as a
  binding to `target`. This suppresses hypotheses conservatively (it cannot
  invent one), but it does not know which state field the helper checked.
- Trait methods, generic dispatch, macros that generate instructions, and code
  in external crates are not followed; each produces an `Unknown` where it can
  hide an effect.
- `init` establishes relations and is not treated as a write that must re-check
  them.

## What it cannot see

- Offline means blind to deployed state: admin-set config, live oracle accounts,
  upgrade authority and deployed program hashes are invisible.
- It is not a verdict. No severity, no "vulnerable", no exploitability score.
- Coverage "examined" means the handler body was located and walked. An
  `Unknown` in that body is listed in the blind-spot footer and in the IR; a
  miss behind it is still a miss in the coverage-honesty metric.

## Benchmark

- The 15 sealed leads are pins and hashes only. No recall number is claimed:
  the V1/V2/FINAL rounds are not run, and the FINAL minimums are not met. See
  `docs/benchmark.md`.
- The real-code panel (`eval/panel/PANEL.md`) measures whether the frontend
  reads real programs. It carries no ground truth and is never a recall number.
  A panel repo can never be a benchmark unit, and the reverse.

## Not implemented

SX03-SX20 (except 01, 02, 06), the MCP server, the kill ledger, dossier and
upstream priors, mutation mode, the skeleton compile matrix and the three-tool
integration against pinned binaries. Fuzz targets exist for the Anchor parser
and run weekly in CI; they are not run on this Windows host.
