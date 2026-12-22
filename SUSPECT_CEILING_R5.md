# suspect: ceiling report (R5)

> **Note added 2026-12-22.** This report describes R5 and is left as written. Its statement that `suspect confirm` is not
> implemented was true then. A narrow version was added in R6 (#20); see `docs/limitations.md`.

Written under the R5 stop rule: *T1 (planted-mutant detection on production code) is under 30 % after Phase 1.*
All numbers below were measured on the committed binary of `s/build-r5` and are reproducible with the tools named.
They are in-sample TUNE/DEV numbers. Nothing here is real-bug recall.

## What was measured

| quantity | value | source |
|---|---|---|
| T1 planted detection, production PLANT-TUNE (n = 320 mutants, 8 programs, 18 operators, K = 25) | **10 / 320 = 3.1 %** (target ≥ 60 %) | `eval/results/plant-tune-r5-baseline-e2.json` |
| no-new-hypothesis rate (mutants for which the tool reports nothing new in the program; target ≤ 25 %) | at least 171 / 320 = 53 % (`rule-too-strict`); the 38 `no-generator` mutants are not split by this count | same |
| peer-consistency lattice prototype (not shipped in the binary) | **28 / 320 = 8.8 %** (116 mutants produced any new deviation in the same file, 118 anywhere) | `eval/tools/peer_lattice.py`, `eval/results/peer-lattice-r5.txt` |
| frontend reach: share of map cells the frontend examined | 83.6 % to 100 % per program | `coverage` block of the baseline file |
| DEV recall@25, pooled (n = 39) | suspect 5 / 39 = 12.8 %, B1 6 / 39 = 15.4 %, B2 3 / 39 = 7.7 % (target ≥ 35 %) | `eval/results/dev-r5-v5.json` |
| DEV recall@25, production stratum (n = 17) | suspect **0 / 17**, B1 3 / 17 = 17.6 %, B2 0 / 17 (target: +15 points over B1, paired-bootstrap lower bound > 0) | same |
| default-emission volume | 0 hypotheses (every generator is gated off in `data/generator_gate.json`) | `data/generator_gate.json` |
| `--experimental` volume on the production TUNE panel | 474 hypotheses over 416 kLOC = 1.14 per kLOC (target ≤ 1.0 at the default with T1 held) | same baseline file |

## Which conjunct fails most

A planted mutant is *detected* only when a hypothesis of the operator's class overlaps the edit. Of the 310 misses:

- 171 `rule-too-strict`: the class has a rule, the mutant produced no new hypothesis at all.
- 101 `rank`: a new hypothesis appeared in the file, but not of the right class at the edit.
- 38 `no-generator`: the mechanism class has no implemented rule.

The frontend is not the limiting part: 83.6 % to 100 % of the map cells were examined, and the E2 (CPI callee contracts) and
E3 (field-binding provenance) work made the *map* more accurate (63 pinned programs re-pinned, unbound counts fell) while
changing the panel emission by exactly zero (498 hypotheses before and after).

The failing conjunct is **corroboration**. Every implemented generator fires only when an access-control or arithmetic
pattern deviates from sibling instructions or an in-file peer. A single weakened constraint on a production instruction has
no peer to deviate from in most programs (a lone `signer` check, a lone `seeds` constraint). The peer-consistency lattice
raises detection from 3.1 % to 8.8 % by comparing an instruction with every other instruction that touches the same
account type, and still misses 91 %.

## Frontend limit or model limit

**Model limit.** The frontend parses and resolves the cells it needs (≥ 83.6 %); adding frontend reach does not move
T1. The design (rank a deviation from a local peer) cannot reach 60 % on mutants of production code, because most mutants are
not deviations from anything in the program. This is an upper bound on the *static, corroboration-based* design as
implemented. It is not a bound on static analysis in general (a rule per mechanism with a precise semantic model would
detect more, at a precision cost that R3/R4 gates already showed we cannot yet pay).

## Where effort moves

Per the stop rule, effort moves to Phase 2 (confirmation, which only needs the static stage to over-generate within a
budget).

C0 census over the 39 pooled DEV units (`runnable_tests`, a heuristic test-file grep recorded before any run): 17 yes
(44 %), 9 no (23 %), 13 unknown (33 %). At most 56 % of DEV units are infeasible for confirmation by this census, under the
70 % level that would stop Phase 2. The census is a grep, not an execution: the runnable units pin toolchains from
Solana 1.7.8 (Anker) to 1.18 (Jito), and no unit was run end to end on the box. The Phase 2 target (confirmation of ≥ 30 %
of DEV units with a runnable test, two-reader precision ≥ 80 %) was **not reached and not measured** in R5; `suspect confirm`
is not implemented in this build.

## What this does not say

- It does not say production bugs are undetectable; recall on real bugs is measured separately (DEV table above) and is
  also below target.
- It does not say the map is not useful. `suspect map` is the product with measured accuracy (E2/E3, pinned goldens on 63
  public programs); the generators remain experimental and gated off.
- It is in-sample: the TUNE panel and DEV units were used while building. No V1/V2/FINAL/GATE/PLANT-TEST data was used.
