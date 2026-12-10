# FIRMS: per-firm status (R5, 2026-12-02)

"Attempted" = the firm's public archive or the audits of its Solana clients were read and every Solana report with a Medium-or-higher finding was triaged. "Exhausted" = nothing usable is left in what was reachable. No firm is "not attempted".

| firm | status | units taken | what was done and why the rest was rejected |
|---|---|---|---|
| Zellic | attempted, exhausted | 1 (`pyth-lazer`) | `Zellic/publications` cloned; 416 PDFs, about 40 Solana hits triaged. Private or 404 repos: Bulk Trade, Multiliquid SVM, Pye, Ondo gm-solana, yoSOL, N1 Nord, Falcon, Silo, Chainflip, Solera, LayerZero monorepo. Panel/TUNE or fork of panel code: SPL Token, Pinocchio, p-token, Single Pool, Anza stake, Token-2022 family, Anza token-wrap (rejected after being drafted). Low/Informational only: Program Metadata, BPF stake, LayerZero examples. Pyth2Wormhole: the Critical's fixes change Terra/Ethereum/SDK, not the Solana program. |
| Halborn | attempted, exhausted | 0 | `HalbornSecurity/PublicReports` Solana reports: Clone (Low/Info only), Bonfida (Medium sits in a non-public `name-offers` program), target-05-org (swap repo lacks the audited commit; the target-05 report is Offside's), deBridge and Party Parrot (private repos), Cropper and Phantasia (repos private or not located). |
| Neodyme | attempted, **not exhausted** | 8 (`chorusone-solido` 3, `mango-v3` 3, `metadao-futarchy` 2) | Index taken from a third-party mirror (`DicksonWu654/web3-audit-findings`, used for discovery only); every unit was confirmed in the original `neodyme.io/reports` or in-repo PDF. Rejected: Marinade, Squads v4, Drift, Streamflow, target-01 (panel/TUNE); SPL stake pool, Token-2022, p-token, Fogo stake pool (panel family; Fogo fix `d147e71` rejected as exposed fork); Sendit (repo private); Sanctum Infinity (closed source); Metaplex Token Metadata 2025 (audited fork private, fix `4284d5d` not in the public repo); deBridge and Pye (private); Jito MEV relayer (not an on-chain program); Firedancer (C). **Open lead:** Neon EVM 2021/2023/2024 reports (Critical/High with fix references, `neonlabsorg/neon-evm`, EVM-interpreter logic in a Solana program) were not mined for lack of time. |
| OtterSec | attempted | 4 (`jito-restaking` 3, `wormhole-ntt` 1) | Jito Restaking (OS-JRS: 3 sealed; ADV-03 same function as ADV-02, ADV-01 GT does not match the fix); Wormhole NTT (OS-WPH-ADV-00; other NTT reports Sui or suggestions only); Squads v3 (Low only); Phoenix OS-EPS (acknowledged only, or in `sokoban`/SDK/seat-manager with no fix). The general OtterSec archive for other Solana clients was not enumerated beyond the clients above. |
| Ackee | attempted, exhausted | 0 | `Ackee-Blockchain/public-audit-reports` (2021-2026): Solana-related reports are Marinade (TUNE), target-02 Lend fuzz tests (panel), Neon SPL governance (spl-governance family, panel), Neon EVM (lead shared with Neodyme), Printr (Solidity). Trail of Bits and Ackee text extracts for Zetachain/Reserve/Telcoin are under Trail of Bits. |
| OffsideLabs | attempted, **not exhausted** | 9 (`target-04` 3, `target-05` 6) | target-04 (High + 2 Medium fixed, public fix commits); target-05-org target-05 (1 High + 5 Medium fixed, public fix commits, forced DEV by lineage); Solv BTC vault (repo not public); Stakenet Medium (fix commit not in public history). The rest of `OffsideLabs/reports` was searched for Solana but not enumerated. |
| Accretion | attempted, **not exhausted** | 0 | `accretion-xyz/audit-reports` index read; Privacy Cash read in full (2 Critical, 2 Medium, all fixed) but the fix commits live in a deleted dev fork and the public repo's history starts after them, so no `vuln_commit` can be pinned. Light Protocol is an existing GATE repo (gate-r3). MetaDAO, marginfi (panel), Sanctum (closed), Hylo, Realms reports not read. |
| MadShield | attempted | 2 (`phoenix-v1`) | Phoenix audit (SHIELD_PHNX_001, 002 sealed; the Low/Info rest ignored). Other MadShield reports not enumerated. |
| Kudelski | attempted, **not exhausted** | 0 | Solana archive via the Solana Foundation `security-audits` repo: SPL stake pool and token-swap shared-mem (panel family). Audius Solana programs (4 High + 1 Medium, remediated, fix PR #2444 in `AudiusProject/audius-protocol`) is an **open lead**: a monorepo, not mined. Zeta Markets audits repo holds a Kudelski 2022 report but the program is private. |
| Trail of Bits | attempted, exhausted | 0 | `trailofbits/publications` Solana reports: Reserve DTFs (public history squashed after the fix; audited commit absent), ZetaChain Solana gateway (High is "Undetermined" in PR #67, not fixed), Telcoin solana-psv (private, Informational), Squads v4 (panel). |
| Certora (Solana) | attempted | 2 (`jito-restaking`) | Jito Vault v1 and v2 reports: H-02 of each sealed; H-01, H-03, H-04 are in helper libraries or SlotToggle (shared helpers, not sealed). Other Certora Solana reports were not enumerated. |
| Sec3 | exhausted (R4) | - | Sec3 archive exhausted in R4. |

## Protocols' own `audits/` folders

| protocol | status | note |
|---|---|---|
| Jito | taken | restaking (5 units); stakenet and jito-programs kept as GATE candidates |
| Phoenix | taken | 2 units |
| Pyth | taken | Lazer Solana (Zellic) |
| Wormhole | taken | NTT (OtterSec), 2022 incident (post-mortem) |
| Jupiter | attempted | `jup-ag` org listed: `jupiter-lend` (a docs/IDL repo; its code is the C4 cluster already in v2), `jupusd-program` and `dynamic-bonding-curve` have no `audits/` folder; `target-05` (a target-05-org fork) has `.audit/` (taken via Offside) |
| Drift | TUNE | not a unit source |
| Meteora | TUNE | not a unit source |
| Marinade | panel/TUNE | not a unit source |
| Marginfi, target-02 | panel | not a unit source |
| Squads | panel (v4); v3 Low only | |
| Solend / target-06 | attempted | repository 404 |
| Sanctum | attempted | programs closed source (Neodyme states it) |
| Mango v4 | contaminated | v3 taken (3 units, Neodyme) |
| Zeta | attempted | `zetamarkets/audits` holds PDFs (Kudelski 2022, OtterSec 2024) but the program repo is private; `zeta-chain` gateway is a different company and kept as a GATE candidate |
| Parcl | attempted | `ParclFinance` org: only IDL, SDK and keepers are public, programs private |
| Solayer | attempted | `solayer-labs` org: no program repo public |
| Port Finance, Nirvana, Crema, Jet | attempted | repo native/not examined (Port), no public repo (Nirvana, Crema), 404 (Jet) |

## Solodit findings API

Needs an API key. **The operator must supply one**; this session did not create an account or key and did not use Solodit. Discovery here used firm archives and a third-party GitHub mirror of Neodyme reports instead.
