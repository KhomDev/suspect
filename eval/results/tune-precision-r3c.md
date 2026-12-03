# Panel construction precision - SX07 and SX22 (R3 B3 items 3-4)

Seed `20261203` (the same seed as `tune-precision-r3.md`), drawn by
`eval/tools/precision_sample.py --per-generator 10` from the eight-program
Anchor panel. n = 11: SX07 10 sampled (9 distinct sites; two sampled items cite
the same site), SX22 2 (all it emitted).

**One reader only.** No second independent reader was available, so Cohen's
kappa is NOT MEASURED and these numbers are weaker than the two-reader number
the gate rule requires. A generator with a PASS here would not thereby be
gate-eligible; both are gated off with `decision: none`.

A hypothesis is `real` only when the cited code is wrong or unchecked in the way
the mechanism claims. The reader saw the arithmetic site, the entry point and the
surrounding source, not the generator id. Program names are withheld at class
level (R2-D8): the panel programs are live bounty programs.

| generator | n | real | rate | Wilson 95% | gate (lower >= 50%) |
|---|---|---|---|---|---|
| SX07 | 9 | 0 | 0.0% | [0.0%, 37.1%] | FAIL |
| SX22 | 2 | 0 | 0.0% | [0.0%, 65.8%] | FAIL |
| pooled | 11 | 0 | 0.0% | [0.0%, 31.7%] | FAIL |

## What the zero is made of

Four distinct false classes, each named from the cited code without naming the
program. The first three are defects in the rules, not design choices, and were
fixed in the same commit as this file:

| class | items | shape of the cited site | why it is not the shape | action |
|---|---|---|---|---|
| division inside an added term | 4 | `price * (ONE + bps / 10_000)`, a circuit-breaker price window | the multiplication scales a *sum*; the quotient is not a factor, so nothing is scaled after truncation | fixed: the frontend records `DivMul` only when the quotient is a factor (`frontend::syntax::is_quotient`) |
| cast of a boolean in a round-up helper | 1 | `x / y + U256::from((x % y > 0) as u8)`, a `div_rounding_up` helper | the cast is of a comparison result; the function rounds **up**, the opposite claim | fixed: the cast rule re-parses its source operand and requires a quotient (`sx07::source_is_quotient`) |
| `zero`-constrained account written through | 2 | `#[account(zero)]` on a zero-copy loader the same instruction created | `zero` marks an account the *same instruction* created, so it is writable in the transaction; "the transaction grants it read-only" is false | fixed: SX22 rule 1 skips a `zero` account (`sx22::is_zero_constraint`) |
| rounding a tick index to a multiple of the spacing | 4 | `MIN_TICK_INDEX / tick_spacing * tick_spacing` and `((tick - start) / spacing) as usize` | deliberate alignment to a granularity of an *index*, not a value; no payable amount loses a unit | **not fixed**: documented as the known false class in `docs/generators.md`. Suppressing `(x / s) * s` would also suppress the dust-truncation shape on a real amount, and the IR carries no index-versus-amount provenance |

## The post-fix sample (the current setting)

The three fixes above were applied, then the sample was drawn again with the same
seed and size on the fixed binary. Panel emission for SX07 fell from 38 to 17
items and SX22 from 2 to 0 (see `eval/panel/PANEL_r3c.md`).

| generator | n | real | rate | Wilson 95% | note |
|---|---|---|---|---|---|
| SX07 | 10 | 0 | 0.0% | [0.0%, 27.8%] | six items on two tick-alignment lines, four on one index cast |
| SX22 | 0 | - | - | - | **NOT MEASURED**: it emits nothing on the panel after the `zero` fix, so there is no item to label |

The post-fix zero is the fourth class only: a tick index rounded down to a
multiple of the spacing, and an array offset cast from a tick quotient. Both are
deliberate and neither loses a payable amount. What the rules lack is a way to
tell an *index* from an *amount*: the IR carries no value provenance, only the
arithmetic site and the sink reach of the entry point. That is the honest state
of SX07's precision: **0/10, all one class, and the class needs data the IR does
not have.**

Nothing here is a gate decision. Both generators stay `decision: none`.
