# Architecture

One published crate, two binaries (`suspect`, `suspect-mcp`), internal modules.
The unpublished helpers (fuzz, eval tooling) live outside the published crate;
the `fuzz` crate is a separate, excluded package. The realism-gate lesson is
respected: a many-crate workspace makes `cargo package` of the root fail until
every crate is published in order.

## Data flow

```
target tree
  -> scan::load_program        (frontend: source -> ir::Program, intra-crate call graph)
  -> facts::Facts::build       (value-sink reach cone at (type, field) granularity)
  -> relations::build          (normalised relation lattice per instruction/account)
  -> generators::run_all       (IR facts -> Vec<Hypothesis>)
  -> rank::apply + rank_reached (SX-R; per-generator and per-entry-point caps)
  -> coverage::build           (SX-C; "examined" only if the handler body resolved)
  -> render::{text,json,sarif}
```

`suspect falsify <id>` recomputes the run and writes the SX-F artefacts.

## Modules

| Module | Item | Role |
|---|---|---|
| `src/span.rs` | — | repo-relative, line-based spans |
| `src/vocab.rs` | SX-V | closed mechanism vocabulary, enforced in code |
| `src/ir.rs` | SX-A0 | language-neutral IR; `Unknown(reason)` never a guess |
| `src/frontend/anchor.rs` | SX-A1 | Anchor: programs, Accounts structs, constraints, call graph, body facts |
| `src/frontend/native.rs` | SX-A2 | native Solana (and Pinocchio on fixtures): entry points, account lists, signer/owner checks, lamport and CPI sinks |
| `src/map.rs` | R4 | `suspect map`: per-instruction accounts, constraints, guards, unbound accounts, the `no signer` line, cross-instruction disagreements; text and JSON (`suspect.map/v1`), SARIF via `src/render/sarif.rs` |
| `src/confirm.rs` | R6 | `suspect confirm`: experimental Route L harness for the `initialisation` mechanism; never a verdict |
| `src/relations.rs` | R1-3 | normalised relation lattice shared by SX01/SX02 |
| `src/facts.rs` | SX-A4 | (type, field) value-sink reach cone, parking |
| `src/generators/sx01.rs` | SX01 | cross-instruction relation consistency diff, role-grouped |
| `src/generators/sx02.rs` | SX02 | missing-constraint baseline |
| `src/generators/sx06.rs` | SX06 | deviant co-update mining |
| `src/hypothesis.rs` | §6.2 | hypothesis object, stable content id |
| `src/rank.rs` | SX-R | deterministic hand-weighted ranking and caps |
| `src/coverage.rs` | SX-C | entry point x mechanism coverage map |
| `src/run.rs` | §6.2 | run object, SHA-256 input hashes, parked list, blind spots |
| `src/sha256.rs` | R1-10 | in-tree SHA-256 for run-input provenance |
| `src/render/` | §7.2 | text, JSON, SARIF (note-level only); `sarif.rs` renders `suspect map --sarif` |
| `src/falsify.rs` | SX-F | FALSIFY.md, claims.yaml, skeleton, stub |
| `src/cli.rs` | §7.1 | command tree |

## Determinism and offline

- No network, no LLM, no wall-clock field in the default path.
- Every collection is a `Vec`/`BTreeMap` in a deterministic order; nothing
  iterates a `HashMap`.
- Run-input provenance uses SHA-256 (FIPS 180-4, implemented in-tree and tested
  against the NIST vectors). Hypothesis ids keep FNV-1a 64 of canonicalised
  evidence: a content id, not a provenance or security hash, so an id survives
  reordering of the program.
- `candidate` test: `tests/generators.rs::json_is_byte_identical_across_two_runs`.

## Output contract

`suspect.run/v1` carries reached hypotheses (ranked, with `rank_position` and
`within_budget`) and a separate `parked` list, plus `loc`,
`hypotheses_total`, `hypotheses_beyond_budget` and `hypotheses_per_kloc`.
Hypotheses beyond K stay in the output, marked; nothing is silently dropped.

## What is not here yet

The Solidity frontend (SX-A3), SX03/04/05/09/10/11/13/14/15/16/17/18/19/20, the
MCP server (SX-M, `suspect-mcp` is an empty scaffold), the kill ledger (SX-L),
and dossier/upstream priors. The native frontend (SX-A2) exists in
`src/frontend/native.rs`; Pinocchio is resolved on fixtures only. The CLI
accepts `--dossier`, `--upstream`, `--ledger` and says they are not applied.

## `suspect map`

`suspect map <target> [--text|--json|--sarif]` builds the map from the same IR
(`map::build`) and prints structural facts only. `--sarif` emits SARIF 2.1.0
with `level: "note"` on every result: unbound accounts, `no signer`
instructions, cross-instruction disagreements, unresolved bodies and the
blind-spot footer. The three formats are mutually exclusive.
