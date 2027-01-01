# R11 Map Populations and Packets — OUT OF DATE (DO NOT LABEL)

The population files (`map_population_*_r11.jsonl`) and 40-cell review packets
(`map_packet_*.jsonl`) in this directory are **out of date** and must **not** be
labeled.

## Why they are out of date

1. Population counts in `docs/history/research-r11.md` do not all match the committed
   files here, and neither matches the merged R11 build:

   | Ecosystem | `docs/history/research-r11.md` | Committed file | Merged R11 build |
   |---|---:|---:|---:|
   | Foundry | 1,355 | 1,242 | 2,074 |
   | Vyper | 1,932 | 1,962 | 2,206 |
   | Move | 1,867 | 1,846 | 4,069 |
   | CosmWasm | 1,064 | 1,064 | 1,530 |

2. 31 of the 156 cells waiting for labels are no longer printed.
3. Subsequent `0.4.1` false-check fixes change map output across all ecosystems.

These files are retained for historical auditability only (with their original
`.jsonl` contents and `.sha256` digests unmodified). A fresh evaluation sample
on unseen repositories (R14) will be generated after the `0.4.1` fixes land.
