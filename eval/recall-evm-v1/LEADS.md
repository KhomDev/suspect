# recall-evm-v1 - LEADS (pointers only)

Solidity collection is **on hold** this round: there is no Solidity frontend yet (brief §2, last
paragraph). This file is a pointer list, capped at "no more than 10% of the session's time", and it
contains **no units**. Nothing here has been verified beyond "the source exists and publishes
findings"; each line is a lead, not a unit.

| # | lead | pointer | why it matters | status |
|---|---|---|---|---|
| 1 | Code4rena findings repos, Rust/Solana wave already mined; the **Solidity** wave is the largest judged pool | `https://github.com/code-423n4` (881 repos) | tier J at scale, with line permalinks into a pinned sponsor repo; the 2024-2026 contests are the bulk | open |
| 2 | `solidity-poc-v1` (realism-gate), 586 Code4rena-judged PoC units with `codebase_id` pins | `C:\Users\Yura\Desktop\realism-gate\eval\solidity-poc-v1` (read-only) | already-pinned codebases; needs a GT span located per unit | open |
| 3 | `solidity-poc-v3` (realism-gate), 44 incident units | `C:\Users\Yura\Desktop\realism-gate\eval\solidity-poc-v3` | tier X candidates; the incident commit must be locatable | open |
| 4 | DeFiHackLabs PoCs (891 files) | `C:\Users\Yura\Desktop\hustle\BOUNTY\audit\DeFiHackLabs` (read-only) | incident leads only; the vulnerable code is usually on-chain, so most are not units | open, low yield |
| 5 | EVMbench (OpenAI + Paradigm) | `https://github.com/evmbench` / the published benchmark | public by rule, so DEV-only, and the best-known external yardstick | open, DEV only |
| 6 | Web3Bugs (ICSE 2023) | search the canonical repo, not the forks that surface first | 516 bugs / 167 contracts, mostly Code4rena | open, provenance needs care |
| 7 | DAppSCAN | `https://github.com/InPlusLab/DAppSCAN` | SWC-labelled; weak for business-logic bugs | open |
| 8 | ScaBench | `https://github.com/scabench-org/scabench` | Code4rena/Cantina/Sherlock with a Nethermind scorer | open, official page unconfirmed |
| 9 | Inconsistent-state-update paper dataset | `arXiv:2508.06192` | closest prior art for SX06; a source of accounting-desync units | open |
| 10 | Solodit (Cyfrin) for discovery | `https://solodit.cyfrin.io` | **needs an API key**; discovery only, pointer-only text, never copied | blocked: ask the operator |
| 11 | Sherlock + Cantina Solidity contests after the newest contest in any public benchmark | `https://github.com/sherlock-audit`, `https://cantina.xyz` | where uncontaminated FINAL Solidity units come from | open |
| 12 | DeFiHackLabs incident → vulnerable repo commit; Immunefi bugfix reviews (`immunefi-team` repos) | `https://github.com/immunefi-team` | tier X with a public commit | open |

## What was NOT done, plainly

- No Solidity unit was collected, pinned, split or sealed this round. `recall-evm-v1` still has no
  `inventory.json`.
- None of the 12 leads above was verified in R3; items 2, 3 and 4 were only listed as directories.
- The pre-existing `eval/recall-evm-v1/` directory was empty before this file. Its corpus scaffold
  (salt + split rule) still has to be committed **before** the first Solidity unit, per the house
  rules.
