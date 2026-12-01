# Limitations

Honest scope of this build (0.1.0, in development).

## What it examines

- Anchor programs only (SX-A1). Native/Pinocchio and Solidity are not
  implemented; a scan of such a tree reports the framework as unsupported and
  marks every cell "not examined".
- Constraints written as `#[account(...)]` attributes. A manual `require!` is
  captured as a guard but is not yet used to suppress SX01/SX02.
- Direct body facts: sinks, field read/write sets, division and `as` casts.
  Helper functions in other modules are not followed, so a write or sink behind
  a helper is missed. This under-counts, never over-counts, the hypotheses.

## What it cannot see

- Offline means blind to deployed state: admin-set config, live oracle accounts,
  upgrade authority and deployed program hashes are invisible.
- It is not a verdict. No severity, no "vulnerable", no exploitability score.
- Coverage "examined" means the generator traversed the entry point with a
  resolved IR, not that every code path was analysed.

## Benchmark

- No measured recall number is published in this build. The corpora are sealed
  scaffolds; collection and the V1/V2/FINAL rounds are not yet run. See
  `docs/benchmark.md`.

## Not implemented

SX03-SX20 (except 01, 02, 06), the MCP server, the kill ledger, dossier and
upstream priors, mutation mode, fuzz targets, the skeleton compile matrix and the
three-tool integration against pinned binaries.
