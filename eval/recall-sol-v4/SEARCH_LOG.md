# SEARCH_LOG — recall-sol-v4

Every source opened in R4, taken or rejected, with the reason. Verdict is `taken:<n>` or
`rejected:<reason>`. Licence is `pointer-only` throughout (no third-party text beyond ≤ 15-word
quotes; no local paths committed). Session date 2026-12-02.

**Read record (required disclosure).** This session read, outside the repository:
`_orchestration/private/suspect-labels/recall-sol-v3.json` and `recall-sol-v2.json` rows for the
three `gt-unmapped` re-checks (`arena-150`, `zenith-gmx-2503-m12`, `zenith-gmx-2503-m19`) and to
dedupe candidate arena issues against existing units; `_orchestration/private/repo_paths.json` for
the local-checkout path map; the audit PDFs inside the read-only local checkouts. Nothing was written
in those trees. No `suspect` run was made anywhere, and no build-session result was read.

**Sealed-row policy.** The inventory carries ids, pins, tree hashes, split, cluster, tier and the
public fields. Mechanism, GT spans and confirmation quotes for non-DEV units are in
`_orchestration/private/suspect-labels/recall-sol-v4.json`. Rows below therefore name sources and
verdicts, not mechanisms.

## A. The Sec3 archive (`sec3-service/reports`) — 23 Solana reports re-read

All 23 report PDFs that the R3 session had left unmapped were downloaded and their severity tables
extracted this round. Verdict per report, with what the text names:

| report | H/M findings in the text | repository named in the report | verdict |
|---|---|---|---|
| `lulo_final_report.pdf` | 2 Medium | none | rejected:no-public-repo |
| `sec3_carrot_final.pdf` | 3 Medium | none | rejected:no-public-repo |
| `sec3_caviar_orderbook_20231025.pdf` | 0 (Informational only) | none | rejected:below-threshold |
| `sec3_defenders_report_final.pdf` | 2 Critical + 4 Medium | none | rejected:no-public-repo |
| `sec3_hedge_report.pdf` | 3 Medium | none | rejected:no-public-repo |
| `sec3_huma_vault.pdf` | 1 Critical + 1 Medium | none | rejected:no-public-repo |
| `sec3_huma_permissionless_incremental_20260512.pdf` | 3 Medium + 3 Low mixed | none | rejected:no-public-repo |
| `sec3_huma_*` (the five incremental/updated PDFs) | 0 | none | rejected:no-H/M |
| `sec3_invariant_report.pdf` | 1 Critical + 2 Medium | none in the text (R3 checked `invariant-labs/protocol`: the fix is PR#189 "audit diff", 190 files) | rejected:unusable-gt + private-artifact |
| `sec3_kamino_report.pdf` | 5 | `Kamino-Finance/*` | rejected:exposed-panel-cluster — Kamino is a panel program (`.corpus/panel/kamino-klend`), so any unit from it is TUNE |
| `sec3_kamino_limo.pdf` | 1 High + 1 Medium | `Kamino-Finance` | rejected:exposed-panel-cluster |
| `sec3_kamino_scope.pdf` | 1 | `Kamino-Finance/scope` | rejected:exposed-panel-cluster |
| `sec3_kamino_lend.pdf`, `sec3_kamino_vault.pdf` | 0 | — | rejected:below-threshold |
| `sec3_monaco_0.5.0/0.6.0/0.9.0.pdf` | 5 / 1 / 1 | `MonacoProtocol/protocol` | rejected:private-repo — the repo URL is 404 and the audited commits are unreachable (re-verified this round) |
| `sec3_monaco_0.7.0/0.8.0.pdf` | 0 | — | rejected:below-threshold |
| `sec3_tearex_report.pdf` | 11 | none | rejected:wrong-language — Solidity contracts (`TradingCore`, `calldataProcessor`), verified in the text |
| `sec3_udm_report.pdf` | 0 | `unqclub/unique-program-library` | rejected:below-threshold |

**Taken from this source: 0.** The remaining Sec3 Solana surface is now *exhausted* rather than
unworked: for every report with a Critical/High/Medium finding, either the report names no public
repository at all (`lulo`, `carrot`, `defenders`, `hedge`, `huma` ×2, `invariant`), or the client is
a panel program (`kamino`), a private repository (`monaco`) or a non-Solana language (`tearex`).

## B. Local `UNIT-SOURCE` Solana checkouts — scanned, not assumed

Scanned the whole `…\audit\PROTOCOLS` tree for Solana manifests (158 directories carry a
`Cargo.toml` with `anchor-lang`/`solana-program`/`anchor-spl`/an `Anchor.toml`). The Solana programs
with an `audits/` folder are only these:

| repo | audit material | verdict |
|---|---|---|
| `gmsol-labs/gmx-solana` | 14 units already sealed in v3; 10 more held by the cluster cap | rejected:cluster-cap — `gmx-zenith` is 14/71 = 19.7 % of the pooled primary set and is the one cluster R4 must not grow (R4-R1) |
| `m0-foundation/solana-extensions` (local dir `KAST/solana-m-extensions`) | 5 reports: OtterSec, Adevar ×2, Halborn ×2 | **taken:3** (`sol-m0ext-adv00`, `sol-m0ext-adv01`, `sol-m0ext-setfee`) |
| `paxosglobal/solana-programs` | Zellic Mint Controller + patch | rejected:below-threshold — all findings Informational (R3 row); re-checked: still none at Medium or above |
| `dexalot/contracts` (`solana/`) | 5 SCAudit reports (2021-2022) | rejected:no-status-locatable-fix — the reports list findings but no commit and no post-audit revision; the public repo's history does not contain a reviewable fix for any of them |
| `orca-so/xorca` | Sec3 2025-09-24 | rejected:unusable-gt — one High, whole-program remediation commit (R3 row, not re-opened) |
| `zynk-protocol-solana-programs.public` | no `audits/` folder; no published report located (`gh api` search for a Zynk audit returns nothing) | rejected:no-report |
| `onre-finance/onre-sol` | no `audits/` folder, no published report located | rejected:no-report |
| `raydium-io/raydium-amm`, `raydium-cp-swap` | no `audits/` folder in the checkout | rejected:exposed-panel-family — the Raydium family is a panel/exposed program family |
| GMTRADE / gmtrade-* checkouts | same audit archive as GMX | rejected:duplicate-source |

The m0 folders also carry the audit material for a **second** m0 repository, which is why the portal
unit below exists:

| repo | audit material | verdict |
|---|---|---|
| `m0-foundation/solana-m` (Portal program) | `adevar_v2_audit.pdf` M01, and `halborn_v2_audit.pdf` | **taken:1** (`sol-m0portal-redeem-ratelimit`) |

## C. CodeHawks First Flight — a judged-contest platform R3 never opened

R3's S2 conclusion ("judged contests exhausted: Sherlock, Code4rena, Cantina") was correct **for those
three platforms only**. The realism-gate lead list named CodeHawks First Flight #36 (`2025-03-rustfund`),
which led to the platform. `orgs/CodeHawks-Contests/repos` lists 41 contest repositories; exactly two
are Rust, and both are Solana:

| contest | repo | judged findings | verdict |
|---|---|---|---|
| First Flight #36 RustFund | `CodeHawks-Contests/2025-03-rustfund` @ `13a54b4` | 4 High groups, 3 Medium groups, 4 Low groups (18 selected issues, 337 submissions) | **taken:4** (see the dedupe rows in §E) |
| First Flight #41 SSSwap | `CodeHawks-Contests/2025-05-ssswap` @ `27a2ef8` | 5 High, 3 Medium, 1 Low | **taken:5** |

Method: the results page is server-rendered with the whole judged payload embedded; the archived page
was fetched once per contest (`web.archive.org`, 2026-01 snapshots) and parsed locally. Each unit's
`gt_source` is `writeup-permalink`: the judged results page is the outcome and the submission's own
cited file/function is the location. There is **no sponsor fix commit** for a First Flight (the
repository is a contest snapshot and is not updated), so the fix-commit route was not available.

The other 39 CodeHawks repositories are Solidity, Vyper, Python, TypeScript, Cairo or Move: not
Solana. The one further Rust-adjacent candidate (`2025-05-ssswap`) is already taken above.

## D. Solana Audit Arena backlog — 10 held issues re-checked

R3 mapped 10 further maintainer-validated issues and held them for the cluster cap. Re-checked all
10 this round (issue bodies + labels via the API):

| issue | label | language | verdict |
|---|---|---|---|
| #143 | Valid, Critical | Solana (Week 4) | **taken** (`sol-arena-143`) |
| #153 | Valid, Medium | Solana | **taken** (`sol-arena-153`) |
| #156 | Valid, Medium | Solana | **taken** (`sol-arena-156`) |
| #165 | Valid, Medium | Solana | **taken** (`sol-arena-165`) |
| #203 | Valid, Medium (title says High) | Solana | **taken** (`sol-arena-203`) |
| #166 | Valid, Medium (title says High) | Solana | rejected:duplicate-span — it names `stake_v2::initialize` **and** `stake_v2::unstake`, both already a unit's span |
| #233, #235, #236, #243 | Valid, Critical/Medium/High | **EVM** (Week 5, Permit2) | rejected:wrong-language — the arena holds EVM weeks too, so its issue numbers are not a Solana list |

5 taken, 1 span-duplicate, 4 not Solana. The cluster is now 12/71 = 16.9 % of the pooled primary set,
under the 25 % global cap R4-R1 proposes (R3's separate 15 % arena cap is what had blocked it).

## E. Per-finding dedupe decisions (this is where units were *not* added)

Everything below is a real, judged, High/Medium finding that was **not** sealed as its own unit
because it maps to a span another unit already owns. Recorded so the count can be audited.

| source finding | severity | why not a unit |
|---|---|---|
| RustFund "Creators Can Withdraw Funds Without Meeting Campaign Goals" | High | same span as `sol-ch36-withdraw` (the `withdraw` handler): one instruction, two judged groups |
| RustFund "Withdrawal doesn't reset amount_raised" | Medium | same span as `sol-ch36-withdraw` |
| RustFund "Fund Creator Can't Withdraw If Someone Has Refunded…" | Medium | same span as `sol-ch36-withdraw` |
| SSSwap "Lack of Deposit Slippage Protection in provide_liquidity" | High | same span as `sol-ch41-provide-liquidity` |
| SSSwap "Incorrect LP Token Minting Due to Stale Vault State…" | High | same span as `sol-ch41-provide-liquidity` |
| SSSwap "Unsafe Casting from u128 to u64" | Medium | GT is `liquidity_calculation`, a helper: it would be `gt-unmapped` exactly like `zenith-gmx-2503-m12` (see `../recall-sol-v3/GT_UNMAPPED_RECHECK.md`). Not sealed rather than sealed-and-unscoreable |
| SSSwap "Attacker Can DoS Protocol … PDA Collisions" | Medium | the cited context is `InitializePool`, whose accounts struct is already `sol-ch41-initialize-accounts` |
| m0 Adevar Finding #1 (missing admin access control) | Critical | same finding as OtterSec `OS-MSE-ADV-00`, already `sol-m0ext-adv00` |
| m0 Adevar Finding #3 (imprecise multiplier calculus) | Medium | GT is `crates/…/utils/conversion.rs::calculate_new_multiplier`, a helper outside any instruction: `gt-unmapped` class |
| m0 Adevar Finding #4 (same-token swap not forbidden) | Medium | same instruction (`swap`) as `sol-m0ext-adv01`; the span would overlap at instruction granularity |
| m0 Halborn HIGH (whitelist access control) | High | same finding as `OS-MSE-ADV-00` |
| m0 Halborn LOW / INFO ×4 | Low/Info | below threshold |

## F. Sources opened and **not** worked, with the reason

- **Other firm archives** (Zellic, Halborn PublicReports, Neodyme, OtterSec, Ackee, OffsideLabs,
  Accretion, MadShield, Kudelski): not reached this round. The local `UNIT-SOURCE` audit folders
  already in hand (OtterSec, Adevar, Halborn, Zellic, SCAudit) were worked instead, because they come
  with the client repository and its full history. This is a **not-attempted** row, not exhaustion.
- **realism-gate lead lists** (`solana-poc-v3`, `solana-poc-v6`): one list was used as a *pointer* —
  it is where the CodeHawks First Flight #36 contest came from. Its 81 arena rows and 47 CodeHawks
  rows are mostly the same findings as the two corpora's units; the remaining 5 `zolldyk`
  teaching-repo rows are not a judged outcome and were not taken. No GT was located from the lists
  directly.
- **Solidity**: pointer-only, no time spent, as briefed.
- **GATE candidates**: see `_orchestration/SUSPECT_R4_REQUESTS.md` R4-R3 — the research session
  awaits the build session's scan request.

## G. GATE screening (no candidate proposed yet)

Recorded so the work is not repeated: the four R3 GATE programs (`openbook-v2`, `clockwork`,
`stable-swap`, `light-protocol`) remain GATE and are not unit sources in v4. `gmx-solana`, the two
CodeHawks contest repositories, `m0-foundation/solana-extensions`, `m0-foundation/solana-m` and the
arena repository are now **unit sources**, so they can never be GATE candidates.

## H. Split and seal

The corpus was sealed in commit `d798eb5` (salt committed with zero units) before the first unit was
collected. Splits are computed from that salt; nothing was moved after the fact.
