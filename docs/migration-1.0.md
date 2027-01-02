# From 0.4.0 to 1.0.0

## Command line

| 0.4.0 | 1.0.0 |
|---|---|
| `suspect map` printed every account | prints a one-screen summary; `--full` prints every account |
| | `suspect map --instruction <name>` and `suspect map --unresolved` are new |
| | `suspect diff` is new |
| `scan`, `explain`, `falsify`, `confirm`, `card`, `coverage` | moved behind `--features experimental` (off by default; frozen and hidden from `--help` when enabled) |

Frontends other than Anchor are behind `--features experimental` (off by default). A default build errors with a message naming `--features experimental` on non-Anchor programs, and warns without going silent if an Anchor crate also contains a native `entrypoint!`. With `--features experimental`, non-Anchor frontends print `experimental` in text, JSON (`"support": "experimental"`) and SARIF.

## `suspect.map/v1` to `suspect.map/v2`

| v1 | v2 |
|---|---|
| a check was listed or not | each constraint, guard and binding has `enforcement`: `always`, `sometimes` with a `condition`, or `unknown` with a `reason`. 1.0 prints only the first two: what it cannot decide is in `unresolved[]`, not on a check |
| `bound_to[]`: `account`, `via` | also `span`, `enforcement` and `also_at` (other places that make the same check) |
| `unbound`: true or false | kept, and `status`: `bound`, `checked`, `sometimes`, `type-only`, `unknown` or `unbound` |
| | `compared`: tests that only pick a branch; `examined`: the lines behind "no check was found"; `passed_to`: calls that receive the account |
| `disagreements[].missing_in` | only instructions that never enforce the relation; the others are in `sometimes_in` and `unknown_in` |
| | `minority_relations`: relations that fewer than half of the comparable instructions enforce |
| `coverage`, `summary.coverage` | removed. Use `summary.bodies_read`, `summary.unresolved`, `instructions[].unresolved` and `not_read` |
| | `signers` and `called_by_chain` per instruction, `support` per map |

An account that v1 called unbound may now be `type-only`, `sometimes` or `unknown`. If you count only `unbound`, you miss
those.

## MCP server

| 0.4.0 | 1.0.0 |
|---|---|
| tools `suspect_map`, `suspect_scan`, `suspect_confirm` | tools `suspect_map`, `suspect_diff`, `suspect_coverage` |
| `format`: `text`, `json` or `sarif` | `format`: `summary`, `full` or `json`; `instruction` returns one instruction |
| registry name `io.github.khomdev/suspect` | `io.github.KhomDev/suspect` |

New environment variables: `SUSPECT_MCP_ROOT`, `SUSPECT_MCP_TIMEOUT_SECS` and `SUSPECT_BIN`.
