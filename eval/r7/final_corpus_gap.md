# FINAL corpus gap inventory (R7, metadata only)

No sealed label was opened. Counts come from the split, cluster, repo and framework fields of eval/recall-sol-v1..v5/inventory.json. Label-bearing fields (mechanism, gt_spans, notes, confirmation) were not read.

## Counts

| Corpus | Units | DEV | V1 | V2 | FINAL |
|---|---|---|---|---|---|
| recall-sol-v1 | 15 | 3 | 3 | 6 | 3 |
| recall-sol-v2 | 26 | 8 | 6 | 1 | 11 |
| recall-sol-v3 | 16 | 5 | 2 | 3 | 6 |
| recall-sol-v4 | 18 | 10 | 4 | 1 | 3 |
| recall-sol-v5 | 28 | 13 | 4 | 5 | 6 |
| Total | 103 | 39 | 19 | 16 | 29 |

DEV is 39 units. V1 19, V2 16 and FINAL 29 are sealed.

## Gap to the preregistered minimum

eval/PREREGISTRATION.md: Solana FINAL minimum is >= 50 units from >= 4 clusters, no cluster > 30%.

| Requirement | Current FINAL | Status |
|---|---|---|
| >= 50 units | 29 | short by 21 |
| >= 4 clusters | 18 | met |
| no cluster > 30% | largest is gmx-zenith, 5/29 = 17.2% | met |

FINAL frameworks: 24 Anchor, 5 native. FINAL repos: 17.

Cluster sizes in FINAL: gmx-zenith 5, arena-franksol 4, sec3-helium 3, sherlock-2024-08-woofi 2, pashov-pumpscience 2, and 13 clusters with 1 each.

Adding 21 units keeps the 30% cap only if no cluster ends above 15 units (30% of 50). The current largest cluster has 5, so new units should come from new clusters or small ones. If new units land in FINAL by the salted hash rule, only about 25% of newly added units are expected to fall in FINAL (hash range 75-99), so reaching 50 FINAL units by the hash rule alone would need on the order of 84 new units unless units are assigned to FINAL explicitly. That assignment rule is a preregistration decision, not made here [Guessing on the yield; the 25% share follows from the split rule in the inventory metadata].

R5 recorded FINAL 28, short by 22 (eval/recall-sol-v5/SEVERITY_AND_STRATA.md). The inventory metadata now counts 29 FINAL units, short by 21. The difference of one unit was not investigated.

## Candidate public sources named as open leads in R5

From eval/recall-sol-v5/SEARCH_LOG.md and FIRMS.md, not re-verified in R7:

- Neon EVM 2021/2023/2024 (Neodyme Critical/High, also Ackee): neonlabsorg/neon-evm, EVM-interpreter logic inside a Solana program. Named lead, not mined.
- Audius Solana programs (Kudelski, 4 High + 1 Medium, remediated, fix PR #2444 in AudiusProject/audius-protocol). Named lead, monorepo, not mined.
- OtterSec archive for other Solana clients: not enumerated beyond Jito, Wormhole NTT, Squads v3 and Phoenix.
- OffsideLabs reports: searched for Solana but not enumerated.
- Accretion reports not read: MetaDAO, Hylo, Realms.
- MadShield reports other than Phoenix: not enumerated.
- Certora Solana reports other than Jito Vault: not enumerated.
- Solodit API: needs an operator-supplied key; not used.

Sources R5 rejected and why, so they are not retried blindly: private or closed repos (Sanctum, deBridge, Pye, Zeta), panel or TUNE exposure (Marinade, Drift, Meteora, marginfi, Squads v4, SPL family), fixes absent from public history (Reserve DTFs, Privacy Cash, Metaplex Token Metadata 2025), and findings below Medium.

## Not done

No new unit was collected, and no sealed split was opened.
