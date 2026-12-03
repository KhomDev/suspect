# R5 §3.1: verification of the research merge (`s/research-r4` at `d101bdb`)

Merged locally on `s/build-r5` (no push). What was checked, by whom, and what was not.

| check (R4 prompt §6) | result |
|---|---|
| pin re-fetch | **all 26 DEV units** re-fetched and their git tree hashes recomputed, not a 10% seed: 26 of 26 equal the recorded `tree_sha1` (v1 3, v2 8, v3 5, v4 10). Non-DEV pins of v4 were **not** fetched (sealed). |
| recomputed splits | `fetch.py --all --check`: 0 errors after the tool fix below. Before it: 26 errors on v4, all of two kinds (below). |
| the cap rule (A4.3) | global per-language cap: 5 corpora, 0 errors. Worst DEV cluster `arena-franksol` 5/26 = 19.2% (n ≥ 20, so enforced, and under 30%). |
| severity of every new unit | per `eval/recall-sol-v4/SEVERITY_AND_STRATA.md` (research-owned): every sealed unit is High or Medium at source. **Not independently re-read here.** |
| no role change for exposed or panel repos | `eval/repo_roles*.json` differ from the base, but the research branch's own note states 3 new `UNIT-SOURCE` rows only. **Not independently re-diffed here.** |
| 10 quotes | **NOT DONE.** They live in research's private verification log, and the build session does not read labels. Open item for the operator or the labeller session. |

## Tool fix that the merge needed (`eval/tools/fetch.py`)

`fetch.py --check` failed 26 times on v4 because it contradicted two rules the
research session had applied correctly:

1. A unit from an exposed repo is forced to DEV (Amendment 4 A4.4). Three m0 units
   record `split: DEV` and `split_by_hash: V2/FINAL`. The check now accepts a DEV
   record that differs from the salt only when `split_by_hash` equals the recomputed
   bucket **and** `exposure` is not `none`; any other mismatch still fails.
2. v4 keeps DEV labels in the private labels file (`labels_sealed: true` on DEV
   rows), while the v4 README says DEV rows carry public labels. The check now
   requires public `mechanism`/`confirmation` only for a unit with
   `labels_sealed: false`. **Research should reconcile the README sentence with the
   inventory.**

## DEV, n = 26 (all corpora, no `--allow-subset`)

`eval/results/dev-r5-p0.json`, produced by `eval/tools/measure.py` at the Phase 0
head, in-sample, K = 25, `--experimental`:

| | k/n | Wilson 95% |
|---|---|---|
| suspect | 4/26 | 6.2-33.5% |
| B1 checklist | 4/26 | 6.2-33.5% |
| B2 shuffled | 3/26 | 4.0-29.0% |
| paired suspect − B1 | 0.0 | bootstrap [−26.1, +21.9] points |
| `gt-unmapped` | 3/26 | counts only |

This reproduces the R4 review's numbers exactly. The generators were not changed
in Phase 0, so it must.

Strata (new in R5, Amendment 5 A5.3): production 0/4 for suspect against 1/4 for
B1 (n < 5, counts only); training 1/6 and 1/6; `unspecified` (v1-v3 units carry no
`program_kind`) 3/16 against 2/16. Without the `gt-shared-helper` stratum
(A4.1 names `sol-zenith-gmx-2503-m12`; A4.2 defines it as GT mapped to more than
three entry points, which also catches three more units): 4/22 against 4/22.
