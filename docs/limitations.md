# Limitations

Honest scope of this build (0.4.0).

## What it examines

- `suspect map` examines Solana (Anchor, native `src/frontend/native.rs`, and
  Pinocchio on fixtures only — no real Pinocchio program with an entry point was
  available to test it), Foundry (Solidity), Vyper (Moccasin/Titanoboa), Move
  (Sui and Aptos), and CosmWasm.
- `suspect scan` (hypothesis generators SX01–SX22) is Solana-only (Anchor and
  native Solana). Solidity, Vyper, Move, and CosmWasm are not implemented for
  `suspect scan`; running `suspect scan` on such a tree reports the framework as
  unsupported and marks every cell "not examined".
- The intra-crate call graph: free handlers (`instructions::deposit::handler`),
  associated functions on an `Accounts` struct (`ProgramConfigInit::init`) and
  `impl` methods on `Accounts` structs and `#[account]` state types, including
  local aliases (`let v = &mut ctx.accounts.vault`). Depth is capped at 8 and a
  cycle is reported as `Unknown`.
- Account types through `Option`, `Box`, `Option<Box<..>>`, composite
  `Accounts` fields (flattened with a path prefix), and `anchor_spl` token
  kinds. A scan reports the share of accounts it could not classify.
- Constraints as a normalised relation lattice: `has_one` (with `@ Error`
  stripped), `constraint = a.x == b.key()` and conjunctions, direction-dependent
  `if/else` constraints (every branch is read, so an account bound in every
  branch counts as bound), `address`, `owner`, seeds that include a key,
  `token::*`/`associated_token::*`/`mint::*`, and body guards
  (`require_keys_eq!`, `require!(..)`, `if` on a key, a rejecting
  `if self.field != signer { Err }` in an `impl` method).
- Sinks: token and system transfers, `CpiContext::new*`, `invoke*`, lamport
  methods and `try_borrow_mut_lamports`, and `close` (attribute or constraint).
- Direct body facts: field read/write sets, division and `as` casts.

## How a check is read

- An `if` is a check only when a branch rejects. The map prints what holds after
  a call reaches the check and passes it: `if a != b { return Err(..) }` is
  `a == b`, and `if a == b { return Err(..) }` is `a != b`.
- **A printed check may not run on every successful call.** The map does not say
  when a call can skip a check. These three shapes print the same binding as an
  unconditional check, and the instruction counts as enforcing it in the
  disagreement section:
  - a helper that can return `Ok(())` before its check:
    `if v.total == 0 { return Ok(()); } if v.authority != s.key() { return Err(..) }`;
  - a handler that can return `Ok(())` before its check:
    `if vault.total == 0 { return Ok(()); } require_keys_eq!(..);`;
  - a check inside an outer `if`, a `match` arm or a `#[cfg]`:
    `if vault.total == 0 { require_keys_eq!(..); }`.
- A branch rejects when it returns an error or panics. `return;`, `return Ok(())`
  and a returned value that cannot be classified are not rejections. The last
  gives an `Unknown` when its condition compares or checks an account.
- A check inside a helper counts only when the caller passes the failure on: `?`,
  a returned or tail call, `unwrap`, `expect`, or an `if`, `match` or `let else`
  that rejects on the error. A dropped `Result` gives an `Unknown`, except for a
  panic. A `bool` helper counts only when the caller rejects its answer in an
  `if`. A bool helper called inside `require!` is not opened; the `require!` is
  printed as it is written.
- Checks and calls inside a closure count only when they panic; the rest are
  `Unknown`s. So are other ways of passing an error on, such as `ok_or(..)?` on
  a helper that returns `Option`.
- A condition with `||` that does not force a comparison is printed whole and
  binds nothing as an equality.
- In native programs, accounts read from `accounts.iter()` by a helper, a struct
  literal or a call without a name are counted as `Unknown`, not listed.
  Comparison functions such as `pubkey_eq` are not read as checks, and the
  disagreement section stays empty: native accounts have no state type.
- Two accounts of one state type in one instruction are not told apart in the
  disagreement section: if one is checked, the instruction counts as enforcing.

## Resolution gaps (reported, never guessed)

- A call this build cannot resolve becomes an `Unknown` with a reason. An
  entry point whose handler cannot be resolved is marked `body_resolved=false`
  and every cell is "not examined".
- A method on a receiver whose type is not known is classified as external
  unless a crate method of that name exists. That is a heuristic, not a proof.
- `pub use module::*;` and `pub use module::name as alias;` re-exports are
  followed (R7): a call `module::name(..)` whose qualifier names a module that
  imports `name` through a glob or a rename resolves to the imported function,
  and a bare `name(..)` resolves through the caller module's own imports when
  the earlier rules leave several candidates. When the re-exports bring in two
  different functions of that name, the call stays `Unknown("ambiguous crate
  call")`. Two definitions in one module, such as a `#[cfg]` pair, also stay
  ambiguous.
- A `constraint = { ... target.key() ... }` block that authorises through a
  helper (`is_signer_authorized(&a, .., authority.key())`) is treated as a
  binding to `target`. This suppresses hypotheses conservatively (it cannot
  invent one), but it does not know which state field the helper checked.
- Trait methods, generic dispatch, macros that generate instructions, and code
  in external crates are not followed; each produces an `Unknown` where it can
  hide an effect. Concretely: when an admin check is delegated to `require_*`
  methods defined in another crate, SX01 still reports those items as false by
  construction (R2 E4 panel). This is a class-level remark: no program or
  instruction is named.
- An `impl` method whose `self.*` writes run on a local of a known state type
  are attributed to the one account of that type in the instruction; with zero
  or several candidates the write stays `<self>` and SX06 ignores it.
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

- The recall corpora are pins and hashes only (`recall-sol-v1` 15 units,
  `recall-sol-v2` 26 units). No recall number is claimed: the V1/V2/FINAL
  rounds are not run, and the FINAL minimums are not met. See
  `docs/benchmark.md`.
- The real-code panel (`eval/panel/PANEL.md`) measures whether the frontend
  reads real programs. It carries no ground truth and is never a recall number.
  A panel repo can never be a benchmark unit, and the reverse.

## Not implemented

SX03/04/05/09/10/11/13/14/15/16/17/18/19/20, the Solidity frontend, the
MCP server, the kill ledger, dossier and upstream priors, mutation mode, the
skeleton compile matrix and the three-tool integration against pinned binaries. Three fuzz
targets exist: the Anchor parser, the native parser and map determinism. The weekly CI job that should run it failed before
executing an input on all three scheduled runs (2026-12-07 to 2026-12-21); `.github/workflows/fuzz.yml` was
repaired on 2026-12-22. It is not run on Windows.

## What `suspect confirm` does today

`suspect confirm <hypothesis-id> --program <dir> --emit <dir> --location <local|public-ci>` exists since R6 (#20). It is
experimental and narrow:

- It runs one mechanism, `initialisation`, for an account with one byte-string seed. Every other mechanism returns
  `unconfirmed`.
- It needs a built program (`.so`), a Rust toolchain for the LiteSVM harness, and `realism-gate` on `PATH`. Without
  `realism-gate` it never reports `confirmed`.
- It has never confirmed a real bug. On its own two fixtures it settled 1 of 2: the insecure one was refuted and the
  secure one stopped at the control step (`eval/results/confirm-a10-fixtures-r6.json`). No DEV unit was run.
- Missing: the repo-test route (Route R), arithmetic confirmation, a time limit on the harness, and the allow-list for
  `--location public-ci`. That flag is recorded in the result but refuses nothing.

## Not implemented in this build

- Evidence-complete emission (E4 value typing, E5 causal co-update, E6 emission policy), fork-divergence, risky-history and
  untested-guard priors (P1 to P3), and the fitted ranker (P4) are not implemented.
- The peer-consistency lattice is a measurement prototype (`eval/tools/peer_lattice.py`), not a generator.
- The measured ceiling of the corroboration-based design on production code is in `SUSPECT_CEILING_R5.md`.

## R7 changes to the map

- The `no signer` line counts an `is_signer` read only when the read gates a
  rejection: `if !a.is_signer { return Err(..) }`, the `else` branch of
  `if a.is_signer`, `require!(a.is_signer, ..)` and `assert!(a.is_signer)`.
  A bare read (`let s = a.is_signer;`), or an `if` on `is_signer` whose branch
  does not reject, is no longer counted as a signer check. In native programs
  such a read used to mark the account as a signer.
- Lamport moves written `**a.lamports.borrow_mut() -= x` or
  `**a.to_account_info().lamports.borrow_mut() += x` are recorded as lamport
  mutations in Anchor programs, and `**a.lamports.borrow_mut()` is recorded in
  native programs, so the `no signer` line can see them.
- An account typed through a type alias (`type PoolLoader<'info> =
  AccountLoader<'info, Pool>;`) is classified by the aliased type instead of
  `Other<..>`.
- `suspect map --sarif` prints the same facts as SARIF 2.1.0, `note` level only.

## Known 0.4.0 map limitations tracked for 0.4.1+

- **Cross-contract resolution (Bug 1, PR #41):** In multi-contract workspaces,
  0.4.0 can resolve helper functions or imports from the wrong contract or fall
  back to local contracts when an external import is missing.
- **Guard polarity and conditional checks (Bug 3, PR #43):** 0.4.0 still uses
  per-frontend ad-hoc guard parsers rather than a single shared boolean
  evaluator and can print checks enforced only on one branch or inside a
  conditional block.
- **Check enforcement state (`always` / `sometimes` / `Unknown`):** Printing
  an explicit enforcement state for every check changes the output format and is
  not yet implemented pending owner design approval.
