# Architecture

One published crate with two programs, `suspect` and `suspect-mcp`. The `fuzz` crate and everything under `eval/` stay out of
the package.

## Data flow

```text
source files
  -> scan::load_program     one frontend turns the files into ir::Program
       Anchor: frontend/anchor walks every path of every instruction -> checks::CheckReport per instruction
       others: a simpler engine fills constraints and guards, without paths
  -> map::build             accounts, checks, absences, disagreements   -> summary, text, JSON, SARIF
  -> diff::compare          two maps                                    -> text, JSON, SARIF
```

`suspect-mcp` starts `suspect` as a child process for every call, so that a crash or a timeout does not end the server.

## Modules

| Module | Role |
|---|---|
| `src/frontend/anchor.rs` | finds programs, accounts structs, functions, imports and macros |
| `src/frontend/anchor/checks.rs`, `checks/calls.rs` | follow one instruction: statements, branches, loops, calls |
| `src/frontend/anchor/value.rs` | facts, the conditions under which they hold, and how two paths are joined |
| `src/checks.rs` | what an instruction checks, on which paths, and what was not followed |
| `src/map.rs`, `src/map/anchor.rs` | the map and the disagreements |
| `src/map/legacy.rs`, `src/relations.rs` | the same for the experimental frontends |
| `src/diff.rs`, `src/diff/` | matching two versions, comparing them, reading git revisions |
| `src/cpi_contracts.rs`, `data/cpi_contracts.json` | what known called programs check |
| `src/frontend/{native,foundry,vyper,move_lang,cosmwasm}.rs` | experimental frontends |
| `src/generators/`, `src/hypothesis.rs`, `src/rank.rs`, `src/coverage.rs`, `src/run.rs`, `src/falsify.rs`, `src/confirm.rs`, `src/gate.rs` | the frozen generators |
| `src/bin/suspect-mcp.rs` | the MCP server |

## Rules the code follows

- A fact that is not proved on a path is not printed for that path. If the engine stops following something, it records
  where and which accounts it may concern, and those accounts are `unknown`, not unchecked.
- An absence names the lines that were examined.
- No network, no model, no clock. Collections are ordered, so two runs give the same bytes.
- The output holds no severity and no verdict.
