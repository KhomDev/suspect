# suspect

**Which assumption can an attacker break?**

`suspect` reads a Solana program (Anchor first, then native and Pinocchio) and
prints two things:

1. **an account-constraint map** — per instruction, every account, the
   constraints and guards bound to it (with spans and where each was enforced),
   the accounts with nothing bound to them, and the places where the program's
   instructions disagree about the same state;
2. **ranked, falsifiable hypotheses** — each naming the assumption it inverts,
   the deterministic evidence that produced it, the value-moving sink it can
   reach, and the experiment that would kill it.

The map is what this version is measured on. The generators are **off by
default and experimental**: their construction precision has not passed the 50%
gate (`data/generator_gate.json`). `suspect scan --experimental` shows them with
their numbers.

The pipeline it completes:

```
suspect (generate) -> PoC (falsify) -> realism-gate check -> priorart check
```

## What is measured

Every number below is in-sample (DEV/TUNE) and reproducible from the committed
file named with it. In-sample means "this is the data the work was tuned on"; no
held-out number is claimed. The table below is the current round; the complete
round-by-round progression (R0 through R5, with the unit count and every
baseline at each step) is in `docs/benchmark.md` § Rounds.

| what | value | file |
|---|---|---|
| IR body resolution, 8-program Anchor panel (194,203 LOC) | **100%** of entry points body-resolved | `eval/panel/PANEL.md` |
| unknown account kinds on the panel | **0%** (`Other`) | `eval/panel/PANEL.md` |
| accounts with no binding, panel | reported per instruction, never omitted | `suspect map` on the panel |
| coverage honesty, panel | **195 of 2,170** cells not examined (9.0%), each with a reason | `eval/results/tune-panel-r3b.md` |
| map determinism | byte-identical JSON and text on two runs, all fixtures | `tests/map.rs` |
| map verdict tokens | none (substring test over every fixture) | `tests/map.rs` |
| native frontend | 46/46 entry points body-resolved across 9 SPL/Streamflow programs | build status record |
| DEV mechanism recall@25, n=39 (all corpora incl. 13 v5 DEV units, 17 production), `--experimental` | **5/39** (12.8%, Wilson 5.6-26.7%) | `eval/results/dev-r5-v5.json` |
| B1 checklist at K=25, same units | **6/39** (15.4%); suspect minus B1 = -2.6 points, paired bootstrap [-0.25, +0.18] | `eval/results/dev-r5-v5.json` |
| B2 shuffled suspect, same units | **3/39** (7.7%) | `eval/results/dev-r5-v5.json` |
| production stratum only, n=17 | suspect **0/17**, B1 3/17 (17.6%), B2 0/17 | `eval/results/dev-r5-v5.json` |
| planted mutants on production code (320 mutants, 8 programs, 18 operators, K=25) | **10/320 = 3.1%** detected; a peer-lattice prototype (not shipped) reaches 8.8% | `eval/results/plant-tune-r5-baseline-e2.json`, `SUSPECT_CEILING_R5.md` |
| mutation testing of the source | CI runs `cargo-mutants` on every changed file; a surviving mutant fails the build unless pinned as equivalent with a written reason | `.cargo/mutants.toml`, `docs/mutants.md` |

## What is not measured, or is failing

- **Generator recall does not beat the plain checklist.** 5/39 against B1 6/39
  (R5, pooled DEV). On the 17 production-code DEV units suspect hits 0 and B1
  hits 3. T3 of the R5 plan (beat B1 by 15 points on production code) is
  missed; the stop rule and its reasons are in `SUSPECT_CEILING_R5.md`.
- **Generator construction precision is about zero.** 0/18 on a seeded TUNE
  sample (one reader; a second pass found 1/18), SX08 0/30 on its own gate set,
  SX07 0/10 after its own fixes. Every generator stays below the 50% Wilson
  lower-bound gate, so every generator is disabled by default and labelled
  `experimental` in the output.
- **Planted-bug detection is 10/320 (3.1%)** on production code (R5), against a
  60% target; earlier slices were 0/10, 0/12 and 0/7. That is detection of
  deliberately removed protections, never a recall number.
- **The ranking carries little information.** It is now a learned score over
  features with variance, but the fit is small-n (16 DEV units plus planted
  mutants) and reported in-sample only; see `docs/ranking.md`.
- **Six pooled DEV units are `gt-unmapped`** (three before R5, three more among the R5 additions; their ground truth maps to no resolved
  instruction). Amendment 4 keeps them as misses in the primary number.
- **Not implemented:** the Solidity frontend (the EVM corpus is empty), the MCP
  server, the kill ledger, and SX03/04/05/09/10/11/13/14/15/16/17/18/19/20.
- **The map is silent on trees the frontend does not model** (zero-copy
  `AccountLoader`-only programs with no `#[account(...)]` clause). The coverage
  line says how much was not examined; a short map on such a tree is silence,
  not a clean result.

## Example

A synthetic first-party fixture (`examples/vault-anchor/`) with one deviant
co-update and one write that skips a `has_one` its siblings enforce. This is a
**demo, not a measurement**; no recall number is claimed here. The block is
generated by scanning the committed fixture with `--experimental` and is pinned
by `tests/docs.rs`.

<!-- BEGIN GENERATED EXAMPLE -->
```text
suspect 0.1.0 - hypotheses, not findings

RANKED HYPOTHESES (2) budget K=25
 1. SX06-cc4e1b1461707f18 [accounting-desync] [experimental: gate gate-sol-r3 insufficient] score=3.025
    where: programs/vault/src/lib.rs:46-50
    assumption: `total_assets` and `total_shares` on `Vault` are expected to move together: 3 of 4 writers update both.
    inversion: `skim` writes `total_assets` without `total_shares`, leaving the two accounting quantities inconsistent for a caller who takes this path.
    sink: deposit (token-transfer -> token-program)
    falsifier: Drive `total_assets` via `skim`, then check the invariant tying `total_assets` to `total_shares`. If the invariant holds for every input, the hypothesis is dead.
    evidence:
      - in 3 of 4 entry points that write `total_assets` on `Vault`, `total_shares` is also written (confidence 0.75) (programs/vault/src/lib.rs:46-50)
      - `initialize` writes both `total_assets` and `total_shares` (programs/vault/src/lib.rs:16-22)
      - `deposit` writes both `total_assets` and `total_shares` (programs/vault/src/lib.rs:24-30)
      - `withdraw` writes both `total_assets` and `total_shares` (programs/vault/src/lib.rs:32-38)
 2. SX06-6fc48d1f4fc6ef8e [accounting-desync] [experimental: gate gate-sol-r3 insufficient] score=2.775
    where: programs/vault/src/lib.rs:40-44
    assumption: `total_shares` and `total_assets` on `Vault` are expected to move together: 3 of 4 writers update both.
    inversion: `claim` writes `total_shares` without `total_assets`, leaving the two accounting quantities inconsistent for a caller who takes this path.
    sink: deposit (token-transfer -> token-program)
    falsifier: Drive `total_shares` via `claim`, then check the invariant tying `total_shares` to `total_assets`. If the invariant holds for every input, the hypothesis is dead.
    evidence:
      - in 3 of 4 entry points that write `total_shares` on `Vault`, `total_assets` is also written (confidence 0.75) (programs/vault/src/lib.rs:40-44)
      - `initialize` writes both `total_shares` and `total_assets` (programs/vault/src/lib.rs:16-22)
      - `deposit` writes both `total_shares` and `total_assets` (programs/vault/src/lib.rs:24-30)
      - `withdraw` writes both `total_shares` and `total_assets` (programs/vault/src/lib.rs:32-38)

PARKED (1)
  - SX01-c0f3f9f259d10f84 [account-relation-unchecked] [experimental: gate gate-sol-r3 insufficient]

BUDGET: 2 reached hypothesis(es), 24.691 per kLOC over 81 LOC; 0 beyond K

COVERAGE
  35 of 35 cells read; 35 of 35 hypothesised over
  initialize               examined
  deposit                  examined
  withdraw                 examined
  claim                    examined
  skim                     examined

BLIND SPOTS
  - hypotheses, not findings: no severity, no exploitability verdict, no score beyond the rank
  - offline: deployed state (admin-set config, live oracle accounts, upgrade authority, deployed program hashes) is invisible
  - deterministic and offline: no network, no LLM, no wall-clock field
  - experimental: SX01, SX02, SX06, SX07, SX08, SX21, SX22 generator(s) are gated off by default; their hypotheses carry `experimental: true` and their construction-precision numbers (--experimental)
```
<!-- END GENERATED EXAMPLE -->

Its map is the other view of the same fixture:

```
$ suspect map examples/vault-anchor
```

See `docs/map.md` for the output contract and `schemas/suspect.map.v1.schema.json`
for the machine form.

## Commands

| command | what it does |
|---|---|
| `suspect map <target> [--json]` | the account-constraint map (the measured product) |
| `suspect scan <target>` | ranked hypotheses; a default scan emits nothing because every generator is gated off |
| `suspect scan <target> --experimental` | every implemented generator, each hypothesis carrying its gate numbers |
| `suspect coverage <target>` | the coverage matrix only |
| `suspect explain <SXnn>` | why a generator exists and how it can be wrong |
| `suspect falsify <id> --emit <dir>` | the falsifier, the claims stub, the test skeleton, the finding stub |

## The three-tool pipeline, unchanged

`suspect` reads nothing from the other two tools at runtime except their
published schemas (`schemas/third_party/`). `falsify` writes
`realism-gate.claims/v1` and a `priorart`-readable finding stub. The pipeline is
documented end to end in `docs/pipeline.md`.

## Status

**0.1.0.** The measured part is the account-constraint map; the generators are
experimental and disabled by default. The recall verdict is **NOT YET**: no
held-out round has run, so this release claims no recall number. `CHANGELOG.md`
records what changed.

## Licence

MIT. See [LICENSE](LICENSE).
