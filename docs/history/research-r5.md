# suspect: measuring what a static analyzer for Solana programs can and cannot say

**Research report for the v0.1.0 release (2026-12-03). Author: KhomDev, an independent researcher, with AI assistance.**

> **Note added 2026-12-22.** This report describes R5 and is left as written. Where it says `suspect confirm` is not
> implemented, that was true then. A narrow version was added in R6 (#20); see `docs/limitations.md`.

Repository: `KhomDev/suspect` (Rust, MIT). Numbers are copied from committed result files named next to each; where a
number is in-sample the text says so. Labellers are referred to by slot id only.

## Abstract

`suspect` is a Rust static analyzer for Solana (Anchor and native) programs. It emits *hypotheses*, never findings and never
severities. Over five rounds (R1 to R5) I built it against a pre-registered evaluation: sealed corpora of real audited
vulnerabilities (DEV, V1, V2, FINAL), planted-mutant benchmarks on production programs, two-reader precision samples and
two baselines (a plain checklist, B1, and a shuffled copy of suspect's own output, B2).

The result is mixed, and I report it that way. **The generators that guess where a bug is did not work**: 5 of 39 pooled DEV
units are hit at K=25 (12.8%, Wilson 5.6 to 26.7%) against 6 of 39 for the checklist; on the 17 production-code DEV units
suspect hits 0 and the checklist 3. Planted-mutant detection on production code is 10 of 320 (3.1%). Every generator
therefore stays disabled by default. **The part that works is the account-constraint map** (`suspect map`): for every
instruction, each account, every constraint and guard bound to it, where it is enforced, which accounts have no binding,
and where the program disagrees with itself. It is deterministic, never produces a verdict word, is pinned by hash on 63
public programs, and examines 83.6% to 100% of the cells on a 8-program production panel with the unexamined cells listed.

The contribution of R5 is mainly negative and methodological: a measured ceiling for the corroboration-based design on
production code (`docs/history/SUSPECT_CEILING_R5.md`), a benchmark that cannot be gamed by a tool that has seen it, and a tool whose
default output makes no claim it cannot support.

## 1. Problem and non-goals

Auditors of Solana programs repeatedly find the same classes of bug: a missing signer or owner check, an account that is
not bound to the one it should be bound to, a PDA seed that omits a key, an arithmetic order of operations error, a CPI to
an unchecked program. Most are visible in the account-constraint structure of a handler. The question is whether a tool can
(a) show that structure faithfully and (b) rank the places where it looks wrong, honestly enough that a researcher saves
time.

Non-goals, enforced in the code and tests: no severity, no "vulnerability" or "safe" verdict (a substring test over every
fixture output), no network access, no claim without a falsifier. A hypothesis carries an assumption, an inversion, a
location and a falsifier; it is a question for a human, and the tool says which part it could not examine.

## 2. The tool

`suspect map <target> [--json]`: the account-constraint map (schema `suspect.map/v1`). `suspect scan --experimental`: ranked
hypotheses from seven experimental generators (SX01, SX02, SX06, SX07, SX08, SX21, SX22), each gated off in
`data/generator_gate.json` until a two-reader Wilson lower bound of 50% is shown. `coverage`, `explain`, `falsify --emit`
(falsifier, claims stub and test skeleton for the downstream realism-gate and priorart tools).

Frontend: Anchor (`#[derive(Accounts)]`, `#[account(...)]`, handlers, helpers up to depth 8, aliases) and a native/SPL
frontend (46 of 46 entry points body-resolved on nine SPL/Streamflow programs). The tool reports what it did not
read: "N of M cells read; H of M hypothesised over".

R5 evidence work on the map:

- **E2, CPI callee contracts** (`data/cpi_contracts.json`, 20 contracts, every line citation machine-checked by
  `eval/tools/cpi_contracts_build.py --check`): a `spl_token::transfer` binds its authority to the source account's owner,
  so the map shows `bound to: ... (cpi-callee spl_token::transfer)`.
- **E3, field-binding provenance**: a relation declared on one account binds both; `address = config.field` binds the holder;
  no self-binding appears; the inverse reads "declared on X". 7 tests in `tests/e3_bindings.rs`.
- Public pins: `data/public_map_pins.json` records the map hash of 63 public programs; `tests/map_public.rs` fails the build
  on drift and, in CI, on a skipped corpus (`SUSPECT_REQUIRE_PUBLIC=1`). E2/E3 re-pinned two program hashes, as expected.

## 3. Method

**Corpora.** `recall-sol-v1` to `v5`: 103 units (99 primary after exclusions), each a pointer to a public repository at the
vulnerable commit, the fix commit and a tree hash. Splits are by `sha256(salt | unit_id)`: 0 to 39 DEV, 40 to 59 V1, 60 to 74
V2, 75 to 99 FINAL; the salt is committed before any unit is collected. A unit from an exposed repository is forced to DEV
(Amendment 4). R5 added 28 production units from 11 clusters (on branch `s/research-r5`, not in the v0.1.0 tree: Jito restaking, Solido/Anker, Mango v3, Wormhole core and NTT,
Phoenix, MetaDAO, Cashio, target-04, Pyth Lazer, target-05) from audits by OtterSec, Certora, Neodyme, Zellic,
Offside Labs and MadShield and two incident post-mortems. All 28 are production code; none is a training tree (arena,
CodeHawks, CTF). Search log: `eval/recall-sol-v5/SEARCH_LOG.md`. Shortfalls against the pre-registered size are
documented there (99 primary against 110; FINAL 28 against 50).

**Metrics.** Mechanism recall@25 (a hit needs a hypothesis in the top 25 whose location overlaps the ground-truth span and
whose mechanism matches the unit's). Wilson intervals for rates; paired bootstrap for differences. Strata:
`program_kind` (production or training), `gt-shared-helper` (excluded from the primary n in one variant), `gt-unmapped`
(ground truth maps to no resolved instruction; counted as a miss).

**Baselines.** B1: a fixed checklist of the same mechanisms with no program analysis. B2: suspect's output shuffled. A tool
that does not beat B1 on production code has not shown it uses the code.

**Planted mutants (PLANT-TUNE).** `eval/tools/plant.py` removes or weakens one protection in a production program (18
operators: drop `signer`, `has_one`, `seeds`, `address`, `close`, token authority and mint constraints, `require_keys_eq!`
and `require!` comparisons, turn a typed account into an unchecked one, swap a CPI authority, reverse a multiply and
divide...). A mutant is *detected* only if a new hypothesis of the operator's class overlaps the edit. Seeded, stratified by
operator and repository, size fixed in advance. This measures detection of deliberately removed protections; it is never a
recall number.

**Precision.** Seeded samples of at most 30 hypotheses per generator, blind packets (hypothesis, code slice, no generator id),
two independent readers, kappa, 50% Wilson lower-bound gate.

**Mutation testing of the tool.** CI runs `cargo-mutants` on every changed source file in 12 shards, split by mutant. A surviving mutant
fails the build unless `.cargo/mutants.toml` pins it with a written reason. R5 added kill tests for the handler
selection, qualified-call resolution, `div_mul` forms and de-duplication; each equivalent mutant is argued in the file.

**Contamination control.** `contamination_check.py` fails the build if an artifact names a sealed or GATE repository. No
tuning on V1, V2, FINAL, GATE or PLANT-TEST data, ever. Gates are committed before the data they judge.

## 4. Results

### 4.1 Recall on real audited vulnerabilities (in-sample, DEV, `eval/results/dev-r5-v5.json`)

| | suspect | B1 checklist | B2 shuffled |
|---|---|---|---|
| pooled DEV, n=39 | 5 (12.8%, Wilson 5.6 to 26.7%) | 6 (15.4%) | 3 (7.7%) |
| production stratum, n=17 | **0** | 3 (17.6%) | 0 |
| paired suspect minus B1, pooled | -2.6 points, bootstrap [-25, +18] | | |

Six of the 39 units are `gt-unmapped`. The 13 v5 DEV units share three source trees (six are target-05), so they are not
13 independent trials. Targets T3 (production recall at least 15 points over B1 with a positive paired-bootstrap lower bound,
overall DEV at least 35%) are **missed**. History: R4 measured 3/16 against B1 2/16, two of three hits from one deliberately
vulnerable training tree.

### 4.2 Planted mutants on production code (T1; `eval/results/plant-tune-r5-baseline-e2.json`)

320 mutants, 8 production programs (target-02, marginfi, Marinade, Meteora DAMM v2, target-01, target-07, Squads
v4, Tensor marketplace; 416 kLOC), 18 operators, K=25: **10 detected (3.1%)** against a 60% target. Misses: 171 the rule
class exists but nothing new is reported, 101 something new appears elsewhere in the file, 38 no generator for the class. At
least 53% of mutants produce nothing the tool reports (target: at most 25%). All 10 detections come from two operators: `drop_account_mut` 5/23 (21.7%) and `init_to_init_if_needed` 5/22 (22.7%); the other 16 operators detect 0. A peer-consistency lattice prototype (compare an
instruction with every instruction that touches the same account type; not shipped) reaches **28/320 (8.8%)**, still short
by an order of magnitude. R5 §7's stop rule (T1 under 30%) triggered; `docs/history/SUSPECT_CEILING_R5.md` follows.

The frontend is not the bottleneck: the frontend examined 83.6% to 100% of map cells per program. The failing conjunct is
corroboration: a lone weakened check on a production instruction has no peer to deviate from.

### 4.3 Precision and the generators

R3/R4 samples (in-sample, one or two AI readers, labels are AI): construction precision about 0 (0/18 on a seeded TUNE
sample; SX08 0/30 on its own gate set; SX07 0/10). Every generator is below the 50% gate and is disabled by default.
On ten fresh production programs (97 kLOC, aggregate counts only, no hypothesis text read,
`eval/results/gate-candidates-emission-r5.json`): default emission 0; `--experimental` 182 hypotheses (1.88 per kLOC): SX08
102, SX02 59, SX07 8, SX22 4, SX21 4, SX01 3, SX06 2. Only SX08 and SX02 can fill a 30-item gate sample, so **T2 (three generators
clearing the gate) is structurally unreachable on this set**. The production TUNE panel emits 474 hypotheses over 416 kLOC
(1.14 per kLOC) with `--experimental`, above the T5 level of 1.0 that is meant to hold with T1 satisfied; T1 does not hold.

### 4.4 Labeller check of the ground-truth packets (slot `labeller-R5`; `eval/results/packet-construction-r5.md`)

24 blind packets from 12 units: one cut from the vulnerable commit, one from the fix, same assumption. Read as `real-shape`:
vuln side **10/12**; fix side **0/12** (all 12 read as `false-by-construction`). Agreement with construction 22/24 (91.7%). The two
vuln-side misses are `sol-metadao-proposal-settle` and `sol-mango3-orderbook-sides`, both strata where the ground-truth span
is a shared helper or maps to no instruction. One reader, so no kappa, and no gate decision rests on it. Earlier rounds'
inter-reader kappa: 0.802 (panel, two blinded readers) and degenerate (all items in one class) on the R3 GATE sample.

### 4.5 The map: what is measured and what can be relied on

| property | evidence |
|---|---|
| body resolution, 8-program Anchor panel (194,203 LOC) | 100% of entry points (`eval/panel/PANEL.md`) |
| unknown account kinds | 0% on the panel |
| coverage honesty | 195 of 2,170 cells not examined (9.0%), each with a reason |
| determinism | byte-identical text and JSON across two runs on every fixture (`tests/map.rs`) |
| no verdict vocabulary | substring test over every fixture output |
| public programs pinned | 63, hash per program, drift fails CI (`tests/map_public.rs`) |
| native frontend | 46/46 entry points body-resolved on nine SPL/Streamflow programs |
| callee contracts | 20, each citation machine-verified |
| tool's own tests | 505 tests at v0.1.0, 97.13% line coverage, mutation-tested on changed files in CI (0 missed across 12 shards) |

What the map does not do: it does not tell you whether a missing binding is a bug. It tells you the binding is missing, where
the program binds the same account elsewhere, and what it did not read.

### 4.6 Confirmation feasibility (C0 census; nothing executed)

17 of 39 pooled DEV units have a test that could plausibly run (heuristic grep: 44%), 9 do not, 13 unknown. Pinned toolchains
run from Solana 1.7.8 to 1.18. `suspect confirm` is specified and **not implemented**; no unit was executed end to end on
the box. The 70% infeasibility stop rule is not triggered (at most 56% infeasible by the census).

## 5. Why the generators fail (analysis)

1. *Peer scarcity.* Corroboration-based rules need a sibling to deviate from. Production programs are often the only holder of
   their check.
2. *Rule coverage.* 171 of 310 misses are classes with a rule that stays silent on a one-token mutant; 38 have no rule.
3. *Ranking cannot repair emission.* If the right hypothesis is not emitted, rank is irrelevant; E2 and E3 changed the map and
   the panel emission by zero (498 before and after).
4. *Local cues are weak.* The peer lattice, the strongest idea tried, caught 8.8%.

This is a model limit of the design, not a frontend gap. It bounds the corroboration-based design, not static analysis in
general; a mechanism-specific semantic model might detect more, at a precision cost my gates have so far refused to pay.

## 6. Threats to validity

- Everything in 4.1 to 4.3 is DEV or TUNE data used while building: in-sample. No held-out V1, V2, FINAL, GATE or PLANT-TEST
  number is claimed or exists.
- Planted mutants measure sensitivity to removed protections in programs that were not audited for that edit. They are not
  real bugs, and I chose the operators.
- DEV production units cluster (target-05 six, Jito five); the effective n is smaller than 17.
- AI readers, not human experts, produced the precision labels in R3 and R4 and the construction labels in R5. Two readers
  from the same model family are not independent.
- The runnable-test census is a text search.
- Ground-truth spans are drawn from public audit text; a different reading of a finding could move a hit.
- The DEV corpus has `gt-unmapped` units counted as misses by pre-registration, which lowers recall.

## 7. Reproducibility

`cargo fmt --check`, `cargo clippy --all-targets -D warnings` (pinned Rust 1.95.0 in CI), `cargo test --all-targets`,
`python eval/tools/fetch.py --all --check`, `python eval/tools/repo_roles.py --check eval/repo_roles.json`,
`python eval/tools/contamination_check.py --root .`, `python eval/tools/plant.py --self-test`, `measure.py --check`.
Every result file in `eval/results/` names its seed, split, corpus ids and binary. Private labels live outside the
repository and are published only when a slice opens.

## 8. What the tool is today

A map that researchers can read and trust to say what it examined; a set of experimental generators that are off by default
and labelled so; falsifier stubs that feed a realism check and a prior-art check; a benchmark and a mutation-tested
codebase that make any future claim checkable. It is not a bug finder and the README says so first.

## 9. Missing, and what would change the answer

Not built in R5: E4 value typing, E5 causal co-update, E6 evidence-complete emission, `suspect confirm` (C0 to C3), priors P1
to P4. Open decisions: whether to fund `confirm` (the only route the ceiling analysis leaves open) and with which
execution environment; whether to open V1 (not allowed until T3 holds, so no); more production units for a DEV production n of
at least 15 independent clusters.

## Appendix A: R1 to R5 headline numbers

| round | DEV recall (suspect vs B1) | planted detection | generator precision |
|---|---|---|---|
| R3 to R4 | 3/16 vs 2/16 | 0/10, 0/12, 0/7 | about 0 (0/18; SX08 0/30; SX07 0/10) |
| R5 | 5/39 vs 6/39 (production 0/17 vs 3/17) | 10/320 (3.1%) | no generator reaches the gate; none enabled |

## Appendix B: R5 target scorecard

| target | goal | measured | status |
|---|---|---|---|
| T1 | planted detection at least 60% and no-new at most 25% (production PLANT-TUNE, n at least 300) | 3.1%; no-new at least 53% | missed |
| T2 | three generators clear the gate on a fresh production GATE set, kappa at least 0.6 | emission supports two generators at most; no two-reader gate run | missed |
| T3 | production DEV n at least 15, +15 points over B1, paired lower bound above 0; overall at least 35% | 0/17 vs 3/17; overall 12.8% | missed |
| T4 | confirmed-hypothesis precision at least 80%, confirmation rate at least 30% | `confirm` not implemented | not measurable |
| T5 | default volume at most 1.0 per kLOC with T1 held | default 0 (vacuous); `--experimental` 1.14 | vacuous |

A missed target reported with numbers is a complete result.
