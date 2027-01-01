# R7 research inputs (Subagent 1, baseline 3a81a32)

All accuracy labels are from AI readers, not human. Both readers are AI passes by the same research agent, with different evidence scopes: reader A used the source lines at the reported span, reader B used the full instruction, helper and Accounts-struct context. They are not independent human auditors.

## Corpus

All 7 MAP-PUBLIC repos were fetched at their pinned commits into /workspace/suspect-r7/corpora (outside git). See eval/r7/corpus_fetch_log.json. No fallback was needed. Frameworks: native = light-protocol-v1, token-vesting; Anchor = squads-mpl, clockwork, perpetuals, multisig, quarry.

## Packet

- Script: python3 eval/tools/r7_map_packet.py
- Packet: eval/r7/map_packet.jsonl, SHA-256 in eval/r7/map_packet.sha256
- Seed 20261225, n = 62
- Population: 1,539 cells

| Claim type | Population | Native in population | Sampled | Native sampled |
|---|---|---|---|---|
| binding | 782 | 6 | 14 | 4 |
| unbound | 166 | 30 | 14 | 4 |
| disagreement | 47 | 0 | 14 | 0 |
| no_signer | 6 | 4 | 6 (census) | 4 |
| unknown | 538 | 1 | 14 | 1 |

Cell definitions are in eval/r7/map_packet_manifest.json. Unknown cells are the IR Unknowns counted in the map footer ("N IR Unknown(s)"). map --json prints only that count, so the individual unknowns were read from suspect scan --dump-ir. The footer count equals the extracted count for every program. Native programs have no disagreements, and only one native IR Unknown, so the native share of those strata is limited by the population.

Binding cells are (instruction, account) entries that are not unbound and list at least one constraint, guard or bound_to. Accounts with no listed constraint that are implicitly bound by their kind were not sampled.

## Accuracy (adjudicated)

Strict accuracy = correct / n. Wilson 95% intervals.

| Stratum | Correct / n | Rate | Wilson 95% |
|---|---|---|---|
| overall | 36 / 62 | 58.1% | 45.7% - 69.5% |
| binding | 7 / 14 | 50.0% | 26.8% - 73.2% |
| unbound | 11 / 14 | 78.6% | 52.4% - 92.4% |
| disagreement | 7 / 14 | 50.0% | 26.8% - 73.2% |
| no_signer | 3 / 6 | 50.0% | 18.8% - 81.2% |
| unknown | 8 / 14 | 57.1% | 32.6% - 78.6% |
| anchor | 33 / 49 | 67.3% | 53.4% - 78.8% |
| native | 3 / 13 | 23.1% | 8.2% - 50.3% |

Adjudicated counts: 36 correct, 21 incorrect, 5 ambiguous. Lenient accuracy (ambiguous counted as correct) is 41/62 = 66.1%, Wilson 53.7% - 76.8%.

Cohen's kappa between reader A and reader B, computed before adjudication: 0.601 (observed agreement 49/62, 13 disagreements).

Amendment 11 gate (overall >= 90% and Wilson lower bound >= 80%): not met.

Full numbers: eval/r7/map_accuracy_baseline.json. Errors: eval/r7/error_taxonomy.md.

## Runtime and memory

eval/r7/runtime_baseline.json. Median of 3 timed runs after 1 warmup, baseline release binary, map --json.

| Program | Framework | Rust LOC | Median ms | Peak RSS MB | ms/kLOC | MB/kLOC |
|---|---|---|---|---|---|---|
| light-protocol-v1 | native | 25,675 | 314.30 | 40.30 | 12.24 | 1.57 |
| squads-mpl | anchor | 3,165 | 19.56 | 11.01 | 6.18 | 3.48 |
| clockwork | anchor | 14,420 | 79.63 | 16.54 | 5.52 | 1.15 |
| token-vesting | native | 2,477 | 23.40 | 10.97 | 9.45 | 4.43 |
| perpetuals | anchor | 13,370 | 87.52 | 16.06 | 6.55 | 1.20 |
| multisig | anchor | 337 | 4.65 | 11.01 | 13.81 | 32.66 |
| quarry | anchor | 6,291 | 35.69 | 10.96 | 5.67 | 1.74 |

Across all 7: 65,735 LOC, sum of medians 564.75 ms, 8.59 ms/kLOC. Peak RSS is about 11 MB for small programs and 40.3 MB for light-protocol-v1.

## confirm A10

eval/r7/confirm_a10_diagnosis.md. Polarity failure reproduced on Linux. Insecure attack=ok is classified refuted although the pre-funded init succeeded. Secure control and attack both fail with ConstraintRaw 2003 because the lamports == 0 constraint is checked after init funds the account.

## FINAL gap

eval/r7/final_corpus_gap.md. FINAL has 29 units in 18 clusters; short by 21 units of 50. Cluster count and the 30% cap are already met.
