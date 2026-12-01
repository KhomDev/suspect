# SEARCH_LOG - recall-sol-v2

Every query, including dead ends. Verdict is `taken` or `rejected:<reason>`.
Licence is `copy` or `pointer-only`. Session date 2026-12-01 (R2).

**Sealed-row policy.** VALIDATION and FINAL units are committed as ids, pins,
tree hashes, split and cluster only (prompt 3.4 step 6). Mechanism-level notes
for every unit whose slice is not DEV are withheld here and live in the private
per-unit notes file outside the repository.

| date | query | url | verdict | licence | note |
|---|---|---|---|---|---|
| 2026-12-01 | (scaffold) | - | - | - | corpus scaffold committed with a new salt, before collection |
| 2026-12-01 | Sec3 public report index | https://github.com/sec3-service/reports | taken:6 rejected:deferred | pointer-only | The Helium program library report has High/Medium/Low findings marked Resolved; six units taken. The other Solana reports were not mapped this session. |
| 2026-12-01 | sec3_helium_program_library_report.pdf | https://github.com/sec3-service/reports/blob/master/reports/sec3_helium_program_library_report.pdf | taken:6 | pointer-only | Read with pdftotext. Initial audit commit ed3f1e71..., post-audit review 5a15673.... Each taken finding was mapped to the commit that changed its cited code, confirmed by the diff matching the report. Some commits fix more than one finding; gt spans are filtered to the finding's named file(s). Sealed units' mechanisms withheld here. |
| 2026-12-01 | Pashov audit PDF, pump-science | https://github.com/code-423n4/2025-01-pump-science/blob/main/audits/PumpScience%20-%20Pashov%20audit.pdf | taken:4 rejected:2 | pointer-only | Review commit 54daf1b..., fixes-review commit e730b6b...; the taken findings each have a labelled, isolated fix commit. M-02 rejected because its fix is an accounts-struct attribute with no function span; H-02 rejected because it shares H-01's fix commit and function. |
| 2026-12-01 | Code4rena 2025-01 pump-science report | https://code4rena.com/reports/2025-01-pump-science | taken:4 rejected:1 | pointer-only | The report pins 768ef58 and gives line links for all five H/M findings. H-01, H-02, M-01 and M-03 taken; M-02 rejected because its function is already the span of a Pashov unit. |
| 2026-12-01 | Solana Audit Arena valid H/M issue sweep | https://github.com/Frankcastleauditor/Solana-Audit-Arena/issues | taken:7 rejected:4 | pointer-only | FrankSol issues 140, 141, 142, 144, 149, 150 and 162 have maintainer labels Valid + High/Medium and code present at the arena pin. Permit2 issues 233, 235, 236 and 243 rejected: the shared symbol finder cannot parse functions whose signatures contain `[u8; N]`, so no mechanical writeup span exists. |
| 2026-12-01 | Code4rena 2026-02 Jupiter Lend report | https://code4rena.com/reports/2026-02-jupiter-lend | taken:3 | pointer-only | M-01, M-02 and M-03 link into the public Instadapp/fluid-solana-programs repo at commit 626b177; cited line ranges were read at that commit and mapped to enclosing functions. |
| 2026-12-01 | Sherlock 2024-08 WOOFi final report | https://github.com/sherlock-audit/2024-08-woofi-solana-deployment-judging/blob/main/README.md | taken:2 rejected:2 | pointer-only | H-2 and M-1 taken at the contest snapshot 1c4c9c6; both are distinct from the four v1 WOOFi issues. H-1 rejected because the symbol finder cannot parse `fn seeds() -> [&[u8]; N]`. M-2 rejected as the same root cause as v1 submission 025. |
| 2026-12-01 | gh api security-advisories sweep (helium, mango-v4, switchboard solana-sdk, igneous S, zeta protocol, others) | https://github.com | rejected:none | - | No published GitHub security advisories in these repos. |
| 2026-12-01 | gh api search org:code-423n4 solana / rust | https://github.com/code-423n4 | rejected:no-findings-repo | - | 2025-08-solana-foundation has only an automated report and no findings repo; 2026-02-jupiter-lend has no public findings repo but points at a public sponsor repo, which was used. |
| 2026-12-01 | gh api search org:sherlock-audit solana | https://github.com/sherlock-audit | rejected:already-used | pointer-only | Only the WOOFi and Orderly Solana contests exist. Orderly H-1 duplicates v1 submission 166 and Orderly M-1 is Solidity-only, so no Orderly units were taken. |
| 2026-12-01 | CodeHawks RustFund results page | https://web.archive.org/web/20260128075213id_/https://codehawks.cyfrin.io/c/2025-03-rustfund/results | rejected:results-page-unavailable | - | The Wayback fetch is blocked in this environment and the contest repo publishes no findings, so the judged submissions cannot be confirmed. |
