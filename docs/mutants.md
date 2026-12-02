# Mutant survivors (B6)

`cargo-mutants` runs in CI over the files changed since `origin/main`, split into
four shards (`i % 4` over the sorted changed-file list). A red shard means at
least one surviving mutant (`MISSED`). This file records what is known about the
survivors, what was added to kill them, and which ones are judged equivalent.

Nothing here is a projection. Each claim is either a measured CI result with the
run id, or is marked **NOT MEASURED**.

## Status at the time of writing (2026-12-02, R3 build continuation)

| run | commit | shard 0 | shard 1 | shard 2 | shard 3 |
|---|---|---|---|---|---|
| `46788091818` (R2 E2) | `aeaf0f2` | cancelled | **232 missed** / 537 | 4 missed / 149 | 12 missed / 223 |
| `46870014856` (R3 B3) | `8ef2d8c` | **failure** (list not retrieved) | in progress | in progress | in progress |
| `46871808707` (merge) | `124254d` | in progress | in progress | in progress | in progress |

The ordinary jobs at `8ef2d8c` are green: tests on ubuntu/macos/windows, MSRV,
coverage (`--fail-under-lines 85`), real-code panel, planted smoke. The eval job
is red on a **research-owned** file (see "Not the build's to fix" below).

### What the R2 shard-1 survivor list shows

232 of 537 mutants in `src/frontend/anchor.rs` + `src/ir.rs` survived at
`aeaf0f2`, almost all with a 0 s test run: the frontend has wide branches the
suite never exercised (the `Expander` method resolution, the alias walker, the
helper string extractors, `method_is_safe`'s 84-entry allow-list). The R3 B1
rewrite of `anchor.rs` changed those line numbers, so the list is not
reproducible against today's tree; the shape of the gap is what matters.

## Tests added in R3 to kill survivors

All of these run on every CI `cargo test --all-targets`, so a mutant they exercise
is killed whether or not it is on the R2 list:

| area | test | mutants it is aimed at |
|---|---|---|
| `generators/sx21.rs` | `a_privileged_field_is_an_authority_named_key`, `an_unbound_authority_write_fires_and_a_has_one_binds_it`, `an_init_account_is_left_to_sx08`, `the_mint_rule_needs_a_revoking_sibling`, `a_revoke_is_a_set_authority_call_with_none`, `established_authority_reads_the_mint_constraints` | every comparison, guard deletion and match arm in the new module |
| `generators/sx08.rs` | `init_if_needed_fires_and_init_does_not`, `a_prefundable_pda_init_fires_unless_lamports_are_checked`, `a_close_only_fires_when_the_same_type_can_be_reinitialised`, `realloc_fires_only_without_a_write`, `the_lamport_guard_reader_looks_at_constraints_and_other` | the four rule toggles, `lamports_constrained`, `writes_account` |
| `tests/generators.rs` | `sx21_must_fire_*`, `sx21_must_not_fire_on_the_fixed_twin`, `sx08_must_fire_on_all_four_lifecycle_shapes`, `sx08_must_not_fire_on_the_fixed_twin`, `sx21_and_sx08_are_gated_off_but_emitted_under_experimental` | scan-level wiring, gate wiring, `spans_with` |
| `generators/mod.rs` | `implemented_ids` is asserted by `gate::tests::every_implemented_generator_has_an_entry` | the id list |

The SX01/SX02/SX06 survivors from the R2 list (30 mutants across
`src/generators/sx0{1,2,6}.rs`) are **not** individually covered: the R3 sweep
showed their parameters are inert on the data (0/10 planted detection at every
setting), so writing per-branch tests for filters that never change output would
be tests of dead code paths. They are recorded here as **surviving, not
equivalent**: each is a real branch that the shipped parameters cannot reach, and
the honest fix is either a parameter that is exercised or the removal of the
branch.

## Survivors judged equivalent

| mutant | why equivalent | status |
|---|---|---|
| `src/frontend/anchor.rs:2006` `line -> 0` / `line -> 1` (R2 list) | `line()` is used only for span construction; the suite never asserts a line number of a span built from a *macro* span (proc-macro2 gives line 0 for some macro-expanded tokens). Every committed fixture is a real file, so the mutant is behaviourally identical on all inputs the tool is given | NOT MEASURED on today's tree; the reasoning holds for the fixture set |

> **There is no honest blanket "equivalent" claim for the remaining ~230
> frontend survivors.** They are uncovered branches, not equivalent mutants.
> Closing them is a fixture-writing job (one rich fixture per branch family:
> alias resolution, method resolution on `Self`, the CPI constructor forms, the
> 84-entry `method_is_safe` list), not a claim that can be made from the
> surviving list alone.

## Not the build's to fix

`eval/tools/contamination_check.py` is red on `eval/recall-sol-v3/SEARCH_LOG.md`
(lines 77, 79, 80 as of merge `124254d`): it names `Cargo.toml` / `Cargo.lock`
next to three `GATE` repos (`openbook-v2`, `stable-swap`, `light-protocol`).
That file is research-owned; the build session must not edit it. A request is
appended to `_orchestration/SUSPECT_R3_REQUESTS.md` (R-B8). The earlier failure
on the same check (local absolute paths in `SEARCH_LOG.md:47` and
`eval/recall-evm-v1/LEADS.md:11-13`) was fixed by the research session in
`da792b3`.
