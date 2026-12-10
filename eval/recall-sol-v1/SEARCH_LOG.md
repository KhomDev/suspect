# SEARCH_LOG - recall-sol-v1

Every query, including dead ends. Verdict is `taken` or `rejected:<reason>`.
Licence is `copy` or `pointer-only`. All rows are 2026-12-01 (session date).

**Sealed-row policy.** VALIDATION and FINAL units are committed as ids, pins,
tree hashes, split and cluster only (prompt 3.4 step 6). Rows below therefore
record the query, the URL, the verdict and the licence, but withhold the
mechanism-level note for every unit whose slice is not DEV. The withheld notes
live in the private per-unit notes file, outside the repository, and are
published when that slice opens. DEV units are readable by rule (prompt 0.3).

Notes on method: the environment's WebSearch returned "could not run a live web
search" (training-data only) and Medium returns 403, so incident-report hunting
was bounded and largely unsuccessful. GitHub REST/GraphQL (`gh api`), `git
ls-remote`/clone, and direct WebFetch on project pages were the working channels.
All clones ran under `_orchestration/tools/serial.sh`.

| date | query | url | verdict | licence | note |
|---|---|---|---|---|---|
| 2026-12-01 | (scaffold) | - | - | - | corpus scaffold committed, salt fixed |
| 2026-12-01 | gh api repos/solana-foundation/anchor/security-advisories | https://github.com/solana-foundation/anchor/security/advisories | taken:2 rejected:1 | pointer-only | GHSA-c6rc-8jpp-2fgc and GHSA-429q-fhh4-r6hj taken; GHSA-6px8-6mw3-4hx4 rejected. One taken unit is DEV (readable); the other is sealed. |
| 2026-12-01 | gh api repos/solana-foundation/anchor/security-advisories/GHSA-6px8-6mw3-4hx4 | https://github.com/solana-foundation/anchor/security-advisories/GHSA-6px8-6mw3-4hx4 | rejected:no-patch-commit | pointer-only | Low severity, `patched_versions` empty, `references` null; no fix commit and not resolved. Not a unit. |
| 2026-12-01 | advisory text GHSA-c6rc-8jpp-2fgc | https://github.com/solana-foundation/anchor/security/advisories/GHSA-c6rc-8jpp-2fgc | taken | pointer-only | CVE-2026-45137; fix commit 3eb1fb0427d4fed0e944b627aef76db651a93aab resolved in repo; vuln = fix parent. Mechanism withheld (V1). |
| 2026-12-01 | advisory text GHSA-429q-fhh4-r6hj | https://github.com/solana-foundation/anchor/security/advisories/GHSA-429q-fhh4-r6hj | taken | pointer-only | RUSTSEC-2026-0146; fix 26ef36968a62e28a1f028e7adae4806af30c747d, vuln = fix parent. Mechanism withheld (FINAL). |
| 2026-12-01 | gh api repos/otter-sec/anchor/security-advisories | https://github.com/otter-sec/anchor/security-advisories | rejected:duplicate | pointer-only | mirrors the three solana-foundation advisories exactly (same GHSA ids) |
| 2026-12-01 | gh api repos/metaplex-foundation/metaplex-program-library/security-advisories | https://github.com/metaplex-foundation/metaplex-program-library/security/advisories | taken:3 rejected:1 | pointer-only | GHSA-5233-j5mj-qxww, GHSA-9v25-r5q2-2p6w, GHSA-8r76-fr72-j32w taken; GHSA-jv3q-5mhf-94xw rejected (summary "test"). One taken unit is DEV; two are sealed. |
| 2026-12-01 | fix commits for the three metaplex advisories | https://github.com/metaplex-foundation/metaplex-program-library | taken | pointer-only | GHSA-labelled squashed merges: 7f163a1777d2540af92d7cb5cf89ea0393094619, e6b3aff603ac06236bf77c2ec21ead93c6836dce, c18591a7ce9bb561940cb94df4b7c35ef9cc0f57; vuln = fix parent. Mechanisms withheld except the DEV unit. |
| 2026-12-01 | gh api repos/anza-xyz/agave/security-advisories | https://github.com/anza-xyz/agave | rejected:none | - | 0 advisories |
| 2026-12-01 | gh api repos/solana-labs/solana-program-library/security-advisories | https://github.com/solana-labs/solana-program-library | rejected:none | - | 0 advisories |
| 2026-12-01 | gh api repos/solana-program/token-2022/security-advisories | https://github.com/solana-program/token-2022 | rejected:none | - | 0 advisories |
| 2026-12-01 | gh api repos/project-serum/serum-dex/security-advisories | https://github.com/project-serum/serum-dex | rejected:none | - | 0 advisories |
| 2026-12-01 | gh api repos/Squads-Protocol/v4/security-advisories | https://github.com/Squads-Protocol/v4 | rejected:none | - | 0 advisories |
| 2026-12-01 | gh api repos/drift-labs/protocol-v2/security-advisories | https://github.com/drift-labs/protocol-v2 | rejected:none | - | 0 advisories |
| 2026-12-01 | gh api repos/raydium-io/raydium-amm/security-advisories | https://github.com/raydium-io/raydium-amm | rejected:none | - | 0 advisories |
| 2026-12-01 | gh api repos/igneous-labs/S/security-advisories | https://github.com/igneous-labs/S | rejected:none | - | 0 advisories |
| 2026-12-01 | gh api repos/jito-foundation/jito-solana/security-advisories | https://github.com/jito-foundation/jito-solana | rejected:none | - | 0 advisories |
| 2026-12-01 | gh api repos/wormhole-foundation/wormhole/security-advisories | https://github.com/wormhole-foundation/wormhole | rejected:none | - | 0 advisories |
| 2026-12-01 | gh api repos/Kamino-Finance/klend/security-advisories | https://github.com/Kamino-Finance/klend | rejected:none | - | 0 advisories |
| 2026-12-01 | gh api repos/marinade-finance/liquid-staking-program/security-advisories | https://github.com/marinade-finance/liquid-staking-program | rejected:none | - | 0 advisories |
| 2026-12-01 | gh api repos/pyth-network/pyth-crosschain/security-advisories | https://github.com/pyth-network/pyth-crosschain | rejected:none | - | 0 advisories |
| 2026-12-01 | gh api repos/tensor-foundation/marketplace/security-advisories | https://github.com/tensor-foundation/marketplace | rejected:none | - | 0 advisories |
| 2026-12-01 | gh api repos/streamflow-finance/streamflow-program/security-advisories | https://github.com/streamflow-finance/streamflow-program | rejected:none | - | 0 advisories |
| 2026-12-01 | gh api repos/metaplex-foundation/mpl-token-metadata/security-advisories | https://github.com/metaplex-foundation/mpl-token-metadata | rejected:none | - | 0 advisories (advisories live on the monorepo, already mined) |
| 2026-12-01 | Wormhole Feb-2022 exploit: clone + history search | https://github.com/wormhole-foundation/wormhole | rejected:no-verified-fix-and-no-primary-postmortem | pointer-only | Cloned blobless; no public security fix commit after the 2022-02-02 exploit; advisory list empty. Official incident report not locatable (wormhole.com 404, Medium 403, neodyme index has no Wormhole report). Not taken. |
| 2026-12-01 | WebSearch: wormhole exploit root cause | (WebSearch) | rejected:tool-unavailable | - | tool returned training-data-only answer, explicitly "could not run a live web search"; not usable as a source |
| 2026-12-01 | WebFetch duckduckgo html search | https://html.duckduckgo.com/html/?q=... | rejected:bot-challenge | - | no results, bot verification page |
| 2026-12-01 | WebFetch web.archive.org CDX API | https://web.archive.org/cdx/search/cdx?... | rejected:blocked | - | "Claude Code is unable to fetch from web.archive.org" |
| 2026-12-01 | WebFetch neodyme wormhole incident report | https://neodyme.io/blog/wormhole_incident_report/ | rejected:404 | - | page does not exist |
| 2026-12-01 | WebFetch Medium profiles (wormholecrypto, wormholefoundation) | https://wormholecrypto.medium.com/ | rejected:403 | - | Medium blocks the fetcher |
| 2026-12-01 | WebFetch neodyme public reports index | https://neodyme.io/en/reports/ | rejected:deferred | pointer-only | 35 public PDFs (target-01, Marinade, Squads v4, Drift, Streamflow, Sanctum, Metaplex, Jito, deBridge, ...); finding-to-commit mapping did not fit the remaining budget |
| 2026-12-01 | gh api repos/Zellic/publications/contents | https://github.com/Zellic/publications | rejected:deferred | pointer-only | reports are PDFs; same finding-to-commit mapping cost as Neodyme; deferred |
| 2026-12-01 | gh api search/repositories q=org:code-423n4+solana | https://github.com/code-423n4/2025-08-solana-foundation | rejected:no-published-findings | - | contest repo exists but the judged findings repo is 404; the only report present is automated, not judged |
| 2026-12-01 | gh api search/repositories q=org:cantinaxyz+solana | - | rejected:not-found | - | HTTP 422; no such org/repos reachable |
| 2026-12-01 | gh api search/repositories q=org:sherlock-audit+solana | https://github.com/sherlock-audit | taken:2 contests | pointer-only | found 2024-08-woofi-solana-deployment and 2024-09-orderly-network-solana-contract plus their -judging repos |
| 2026-12-01 | Sherlock 2024-08 WOOFi: contest + judging clone | https://github.com/sherlock-audit/2024-08-woofi-solana-deployment | taken:4 | pointer-only | contest snapshot commit 1c4c9c622e8c44ae2f8cd4219c7c2a0181f25ca0; judging issues 025, 066, 073, 084 taken. All four units are sealed (V1/V2/FINAL); mechanisms withheld. |
| 2026-12-01 | WOOFi finding 011 (Pyth ownership) | https://github.com/sherlock-audit/2024-08-woofi-solana-deployment-judging/blob/main/011.md | rejected:false-positive | pointer-only | rejected after reading the source; reason withheld (sealed-unit adjacent) |
| 2026-12-01 | WOOFi findings 010 / 022 / 089 | woofi-judging/010.md,022.md,089.md | rejected:unverified-severity | pointer-only | rejected as not reachable with real token bounds; details withheld (sealed-unit adjacent) |
| 2026-12-01 | WOOFi findings 062 / 075 | woofi-judging/062.md,075.md | rejected:admin-gated | pointer-only | real code but the attacker is the trusted admin; details withheld (sealed-unit adjacent) |
| 2026-12-01 | Sherlock 2024-09 Orderly: contest + judging clone | https://github.com/sherlock-audit/2024-09-orderly-network-solana-contract | taken:4 | pointer-only | contest snapshot commit a40ed80ce4a196bc81bfa6dfb749c19b92c623b0; judging issues 018, 099, 166 and 002/004 taken. Two are DEV (readable in the inventory); two are sealed. |
| 2026-12-01 | Orderly findings 006 / 031 / 082 | orderly-judging/006.md,031.md,082.md | rejected:wrong-language | pointer-only | root causes are in Solidity contracts, not the Solana program; out of scope for recall-sol-v1 |
| 2026-12-01 | Orderly finding 113 (oappConfig re-init) | https://github.com/sherlock-audit/2024-09-orderly-network-solana-contract-judging/blob/main/113.md | rejected:false-positive | pointer-only | rejected after reading the source; reason withheld (sealed-unit adjacent) |
| 2026-12-01 | Orderly finding 142 (lz_receive access control) | https://github.com/sherlock-audit/2024-09-orderly-network-solana-contract-judging/blob/main/142.md | rejected:unverified-exploitability | pointer-only | concrete destination-binding bug was not verified from the source; details withheld |
| 2026-12-01 | Orderly findings 024 / 045 / 128 / 011 | orderly-judging/*.md | rejected:unverified | pointer-only | rejected after reading the source; reasons withheld (sealed-unit adjacent) |
| 2026-12-01 | Sec3 report list | https://github.com/sec3-service/reports | taken:2 rejected:2 | pointer-only | uxd_3.0.1 and uxd_3.1.0 taken (both sealed); sec3_kamino_lend and sec3_hyperlane-sealevel rejected:no-HM |
| 2026-12-01 | Sec3 UXD v3.0.1 report + repo | https://github.com/sec3-service/reports/blob/master/reports/sec3_uxd_3.0.1.pdf | taken | pointer-only | audit commit 958d36a20a77c0ae1945375ebda7a8a660999f46, post-audit tag v3.0.2 / commit e95bd2192b23926e1f35e8e784d5ca62e6168294; both resolve. Mechanism withheld (V2). |
| 2026-12-01 | Sec3 UXD v3.1.0 report + repo | https://github.com/sec3-service/reports/blob/master/reports/sec3_uxd_3.1.0.pdf | taken | pointer-only | audit commit 6b11a457b46b7cce81270e19ee50cd07cfe9286d, post-audit tag v3.1.0 / commit df527fe9a8e2627ba977c5ee7a5d7b1d717317f2; both resolve. Mechanism withheld (V2). |
| 2026-12-01 | Sec3 other 2024-2026 Solana reports (carrot, defituna, lavarage, keel, monaco, magpie, huma, p-token, metaplex) | https://github.com/sec3-service/reports | rejected:deferred | pointer-only | several list Medium/High findings, but client repos were not confirmed public within budget; deferred to the next pass |
| 2026-12-01 | OtterSec public reports | https://otter-sec.com/audits | rejected:deferred | pointer-only | PDF-only portal; finding-to-commit mapping not attempted this pass |
| 2026-12-01 | Code4rena / Sherlock / Cantina Tier J sweep | - | partial | pointer-only | only the two Sherlock Solana contests above are reachable with published judging; Cantina has no GitHub findings org; C4 Rust/Solana findings not yet published |
