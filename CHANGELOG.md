# Changelog

All notable changes to `suspect`. The format follows Keep a Changelog; the
version is the crate version. Nothing here is released: 0.1.0 is a release
candidate.

## [0.1.0] - 2026-12-02 (release candidate; unreleased)

The first version whose **account-constraint map** is measured. Every generator
is off by default and labelled experimental.

### R5 additions

- E2 callee contracts for CPI (`data/cpi_contracts.json`, `eval/tools/cpi_contracts_build.py`) and E3 field-binding
  provenance in the map ("declared on X", no self-binding); goldens and 63 public pins updated.
- Seven production planting operators, `plant_scale.py --jobs`, a production panel, and `peer_lattice.py` (a measurement
  prototype). T1 baseline 10/320 (3.1%); `SUSPECT_CEILING_R5.md` records the stop rule.
- Mutation-kill tests for `anchor.rs`, `native.rs`, `relations.rs`, `map.rs`; `.cargo/mutants.toml` pins each equivalent
  mutant with its reason.
- DEV recall with the v5 production units (`eval/results/dev-r5-v5.json`), GATE-candidate emission counts, the labeller
  construction check, and the v4 additive-fields erratum (`docs/benchmark.md`).
- Fixed: clippy `chunks_exact_to_as_chunks` in `sha256.rs`.

### Added


- **`suspect map <target>`**: the account-constraint map. Per instruction: every
  account with its kind and writability; the constraints and guards bound to it
  with spans and where each was enforced (attribute / handler / helper); the
  accounts with no binding to anything; the cross-instruction disagreements
  ("your code disagrees with itself here"); and the coverage map. Text and JSON,
  deterministic, with `suspect.map/v1` (`schemas/suspect.map.v1.schema.json`).
- `docs/map.md`, and a README that leads with what is measured.
- Ranking features with variance: `guard_count` and `input_variance`
  (`rank::enrich`). The largest single-score share of the top 25 on the arena
  tree falls from 92% to 16%.
- `eval/tools/panel_counts.py`: per-generator panel emission and the tie share,
  from committed fixtures only.
- `eval/PREREGISTRATION_AMENDMENT_4.md`: `gt-unmapped` units are misses in the
  primary number; one global cluster cap on the primary unit set; an exposed
  repository's unit is DEV.
- `docs/d3-ci-design.md`: the public-repo-only D3 design (D3 itself is not run).
- `measure.py --allow-subset`: a run that measures fewer than every sealed corpus
  is an error unless the flag is given, and the flag is recorded in the output.

### Changed

- `measure.py` discovers `eval/recall-*/inventory.json` and refuses a partial
  DEV number (R3-D2). The committed DEV number is now n=16 across all four
  sealed corpora.
- `fetch.py` implements Amendment 4's cap rule: the cap that governs is global,
  per language, on the primary unit set; per-corpus shares are reported, not
  enforced; the DEV cap is enforced at n ≥ 20. `--all` and repeatable
  `--inventory` replace the single-inventory form.
- SX01 no longer treats a name coincidence (`owner.key() == amm_config.owner`)
  as a state relation every writer must re-check. A field relation is recorded
  only when the constraint reads that field of that account.
- `contamination_check.py` also fails a doc line that puts a count of suspect's
  own output next to a live program's name (the R3-D8 class).
- SX08 is documented as disabled in the enabled build path (`data/generator_gate.json`
  already gates it): on its own gate set it emitted 30 hypotheses of which 0 were
  real, and it took 44.7% of panel volume.

### Measured (in-sample; see `docs/benchmark.md` and `eval/results/`)

| what | value | file |
|---|---|---|
| DEV mechanism recall@25, n=16, all corpora | 3/16 (18.8%, Wilson 6.6-43.0%) | `eval/results/dev-dry-run-r4.json` |
| B1 checklist / B2 shuffled | 2/16 / 2/16; paired suspect−B1 [−0.30, +0.37] | same |
| tie share at K=25, arena tree | 92% → 16% | `eval/results/rank-tie-r4.json` |

### Not in this version

Solidity frontend and EVM generators; the MCP server; the kill ledger;
SX03/04/05/09/10/11/13/14/15/16/17/18/19/20; the fitted ranker; D3 at scale. All
generators remain below the 50% precision gate and are disabled by default.
