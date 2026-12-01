# Architecture

One published crate, two binaries (`suspect`, `suspect-mcp`), internal modules.
The unpublished helpers (fuzz, eval tooling) live in `[workspace]` members and
are never packaged. The realism-gate lesson is respected: a many-crate workspace
makes `cargo package` of the root fail until every crate is published in order.

## Data flow

```
target tree
  -> scan::load_program        (frontend: source -> ir::Program)
  -> facts::Facts::build       (value-sink reach cone, SX-A4)
  -> generators::run_all       (IR facts -> Vec<Hypothesis>)
  -> rank::apply + sort_ranked (SX-R)
  -> coverage::build           (SX-C)
  -> render::{text,json,sarif}
```

`suspect falsify <id>` recomputes the run and writes the SX-F artefacts.

## Modules

| Module | Item | Role |
|---|---|---|
| `src/span.rs` | — | repo-relative, line-based spans |
| `src/vocab.rs` | SX-V | closed mechanism vocabulary, enforced in code |
| `src/ir.rs` | SX-A0 | language-neutral IR; `Unknown(reason)` never a guess |
| `src/frontend/anchor.rs` | SX-A1 | Anchor: programs, Accounts structs, constraints, body facts |
| `src/facts.rs` | SX-A4 | value-sink reach cone, parking |
| `src/generators/sx01.rs` | SX01 | cross-instruction `has_one` consistency diff |
| `src/generators/sx02.rs` | SX02 | missing-constraint baseline |
| `src/generators/sx06.rs` | SX06 | deviant co-update mining |
| `src/hypothesis.rs` | §6.2 | hypothesis object, stable content id |
| `src/rank.rs` | SX-R | deterministic hand-weighted ranking |
| `src/coverage.rs` | SX-C | entry point x mechanism coverage map |
| `src/run.rs` | §6.2 | run object, input hashes, blind spots |
| `src/render/` | §7.2 | text, JSON, SARIF (note-level only) |
| `src/falsify.rs` | SX-F | FALSIFY.md, claims.yaml, skeleton, stub |
| `src/cli.rs` | §7.1 | command tree |

## Determinism and offline

- No network, no LLM, no wall-clock field in the default path.
- Every collection is a `Vec`/`BTreeMap` in a deterministic order; nothing
  iterates a `HashMap`.
- Identities are FNV-1a 64 of canonicalised evidence (a provenance id, not a
  security hash), so a hypothesis id survives reordering of the program.
- `candidate` test: `tests/generators.rs::json_is_byte_identical_across_two_runs`.

## What is not here yet

Native/Pinocchio and Solidity frontends (SX-A2, SX-A3), SX03-SX20, the MCP
server (SX-M), the kill ledger (SX-L), and dossier/upstream priors. The CLI
accepts `--dossier`, `--upstream`, `--ledger` and says they are not applied.
