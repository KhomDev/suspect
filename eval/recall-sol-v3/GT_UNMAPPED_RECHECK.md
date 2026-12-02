# `gt-unmapped` re-check (R4, §1.2 of the research prompt; review R3-D5)

Three units were `gt-unmapped` in the R3 DEV run: `sol-arena-franksol-150`,
`sol-zenith-gmx-2503-m12`, `sol-zenith-gmx-2503-m19`. Each span was re-read at its unit's
`vuln_commit` in the public repository, and against the fix commit. **No span is wrong; no erratum
is required.** What follows is the evidence, then the mapping defect and what the build session
should do about it.

`gt_instructions()` (`eval/tools/measure.py:174`) maps a GT span to an entry point only when the
span overlaps the entry point's own span, a handler span, or an accounts span, or when the span's
`function` names the handler (generic names must also match the file). A GT that lives in a
**library helper** therefore cannot map, in any unit, ever. That is the whole cause of two of the
three rows.

## `sol-arena-franksol-150` — span correct; the cause was the Anchor-v2 frontend gap

Spans, at `81eaf902d971cc0a87c8107b23bf12c1d30525e0`:

| file | function | lines |
|---|---|---|
| `FrankSol/programs/yield_generator/src/instructions/initialize.rs` | `handler` | 26-52 |
| `FrankSol/programs/stake_v2/src/instructions/initialize.rs` | `handler` | 51-89 |

Both files exist at the pin and both spans are the `initialize` instruction handler of a different
program in the same multi-program tree (checked: `initialize.rs` is 1711 bytes at the pin,
`yield_generator` and `stake_v2` are separate workspace members). R2-D5 recorded the cause as the
Anchor-v2 frontend gap (R2-D7), which R3 B1 closed. The unit is Anchor v2, so the expectation is
`ok` on the next run; that is a prediction, not a measurement, and nothing in this note should be
read as a hit.

## `sol-zenith-gmx-2503-m12` — span correct; GT is a shared library helper

Span at `7a36b45b11518637b6c25e6eb084b35e945599e3`: `crates/gmsol-model/src/action/update_funding_state.rs`
lines 164-293 = `fn next_funding_factor_per_second`. The fix `f6c5cfb8` ("model: throw error on
empty oi when calculating next funding factor") touches only that file and `crates/gmsol-model/src/error.rs`
— a 2-file, 6-insertion change inside a library crate. It is not an instruction handler.

Call path at the vuln commit (2 call sites, one of them shared):

    crates/gmsol-model/src/market/perp.rs:381  fn update_funding() -> UpdateFundingState
      <- programs/gmsol-store/src/ops/market.rs:262   (shared market-update op)
      <- programs/gmsol-store/src/ops/order.rs:902    (execute_order)

`ops/market.rs:262` is reached from most trading instructions, so a call-graph mapping would map
this GT to a broad set of entry points and a hit would carry little information. **Research
recommendation: give the unit the stratum `gt-shared-helper` and keep it out of the primary DEV n.**
The span stays as it is; the row is not deleted.

## `sol-zenith-gmx-2503-m19` — span correct; one-hop call graph resolves it

Span at `ce04e7863e76b1dd18ef10d060488b8da6c4c22f`: `programs/gmsol-store/src/ops/glv.rs`
lines 1250-1405 = `fn perform_glv_shift`. The fix `63449932` ("glv: use maximized values to
validate shift price impact") is a one-line change in that function plus a CHANGELOG line.

Call path: `glv.rs:1170` in `ExecuteGlvShiftOperation::unchecked_execute` is the **only** caller, and
its instruction handler is `execute_glv_shift` (`programs/gmsol-store/src/lib.rs`, documented at
`lib.rs:185`). A one-hop call-graph mapping maps this unit to exactly one entry point.

## What the build session should change

1. `gt_instructions()`: after the span/name tests fail, resolve the GT's `file`/`function` to its
   callers within the same program and map the entry point(s) whose handler transitively reaches it,
   recording the mapped set size on the row (`mapped_entry_points`).
2. Report a unit whose mapped set exceeds a documented threshold (proposal: 8 entry points) as
   `gt-shared-helper`, counted as a miss, listed separately — the same treatment `gt-unmapped` gets.
3. Nothing in the three label rows changes, except the stratum for `m12`.
