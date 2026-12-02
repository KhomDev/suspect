# SEARCH_LOG, recall-sol-v5 (2026-12-02)

Format as v4: date, query or source, URL, verdict, licence, note. Verdicts: `taken:N`, `rejected:<reason>`, `lead`.

## A. Taken (28 units)

| source | repo | units | note |
|---|---|---|---|
| OtterSec Jito Restaking (`security_audits/ottersec_jito_restaking_audit.pdf`) | jito-foundation/restaking | taken:3 | ADV-00 (handler deleted by the fix, GT hand-defined), ADV-02, ADV-04 |
| Certora Jito Vault v1, v2 | jito-foundation/restaking | taken:2 | H-02 of each |
| MadShield Phoenix | Ellipsis-Labs/phoenix-v1 | taken:2 | SHIELD_PHNX_001, 002 (instruction_level false) |
| OtterSec NTT 2024-03 | wormhole-foundation/native-token-transfers | taken:1 | OS-WPH-ADV-00 |
| Zellic Pyth Lazer Solana | pyth-network/pyth-crosschain | taken:1 | 3.1 Critical, fix PR#2250 squash |
| Wormhole incident report 2022-02-02 | wormhole-foundation/wormhole | taken:1 | Tier X; the public fix is the 2022-01-13 toolchain-upgrade commit the report names. R2 rejected this as "no verified fix and no primary post-mortem"; the Medium post-mortem was reachable this round |
| Sec3 and BlockSec posts on Cashio | cashioapp/cashio | taken:1 | Tier X |
| Neodyme Lido on Solana 2021-08 (in-repo PDF) | ChorusOne/solido | taken:1 | Critical, PR#383 |
| Neodyme Anker 2022-04 (in-repo PDF) | ChorusOne/solido | taken:2 | Critical PR#512, High PR#511 |
| Neodyme Mango v3 | blockworks-foundation/mango-v3 | taken:3 | Critical, High, Medium; public fix commits |
| Neodyme MetaDAO AMM peer review | metaDAOproject/programs | taken:2 | M1, M2 |
| Offside Labs 1inch Solana cross-chain | 1inch/solana-crosschain-protocol | taken:3 | High + 2 Medium |
| Offside Labs GooseFX Gamma Swap | GooseFX1/gamma-swap | taken:6 | High + 5 Medium; forced DEV by lineage (fork of raydium-cp-swap, in the forced_dev ledger) |

Artefact check before taking (rg over `_orchestration/`, `eval/`, suspect docs): `jito-foundation/restaking` appeared only as a rejected GATE screening candidate in R3 logs (never scanned); Wormhole and Pyth appeared only in the v1 log as rejected leads; Phoenix, Cashio, NTT, Solido, MetaDAO programs, 1inch, GooseFX gamma-swap appeared nowhere; `mango-v3` appears only as a URL inside UXD commit JSON (incidental).

## B. Rejected or open (reasons)

| source | verdict | reason |
|---|---|---|
| Anza token-wrap (Zellic Medium) | rejected:panel-exposure | `.corpus/panel/spl/token-wrap/program` exists |
| Fogo stake pool (Neodyme Medium) | rejected:panel-exposure | fork of SPL stake-pool (panel) |
| Reserve DTFs (ToB High) | rejected:no-fix | public history squashed after the fix |
| ZetaChain gateway (ToB High) | rejected:not-fixed | "Undetermined" in PR #67 |
| Telcoin psv, Squads v4, Sendit, Sanctum Infinity, deBridge, Pye, Bulk, yoSOL, Ondo, N1, Falcon, Silo, Chainflip, Solera | rejected:private/closed/panel | see FIRMS.md |
| Privacy Cash (Accretion) | rejected:no-vuln-commit | fix commits in a deleted dev fork; public history starts after them |
| Metaplex Token Metadata 2025 (Neodyme High) | rejected:fix-not-public | audited fork private; fix `4284d5d` absent |
| Jito OS-JRS-ADV-03 | rejected:duplicate-span | same function as ADV-02 |
| Jito OS-JRS-ADV-01 | rejected:gt-mismatch | finding in `calculate_vrt_mint_amount`, fix removes Slash |
| Jito Certora H-01, H-03, H-04 | rejected:shared-helper | helper libraries / SlotToggle |
| Jito Offside Medium, Stakenet ADV-00 | rejected:no-fix-in-history | fix commit absent or older than the audited one |
| Phoenix OS-EPS-ADV-00..03 | rejected | sokoban library, SDK, seat-manager (PR#1 is not the fix), acknowledged-only |
| NTT 2025-04 (Sui), 2025-05 (suggestions), Neodyme NTT (Info) | rejected:below-threshold | |
| Squads v3 (OtterSec Low, Neodyme social-engineering) | rejected | below threshold / not code |
| Lido v2 Medium (Neodyme, account-type tag order) | rejected:gt-unmappable | the fix reorders a struct field; no handler to point at |
| Solido Neodyme Low/Info, Bramah 2021 (no severities) | rejected:below-threshold | |
| Port Finance, Nirvana, Crema, Jet | rejected | see FIRMS.md |
| Neon EVM 2021/2023/2024 (Neodyme Crit/High) | **lead** | not mined (EVM-interpreter logic); recommended for R6 |
| Audius Solana programs (Kudelski 4 High + 1 Medium) | **lead** | monorepo, not mined |
| Solodit API | not used | needs an operator-supplied key |

## C. Verdict

Production units are the only kind added. The prompt's targets for primary (110) and FINAL (50) were not reached: the public Solana archives with a locatable fix commit are thinner than the ones R4 mined. Search stopped with named leads (Neon EVM, Audius) rather than padded units.
