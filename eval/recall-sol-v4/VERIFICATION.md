# recall-sol-v4 — verification log (research §1.3, R3 §5)

Written 2026-12-02 by the R4 research session. **No quote text is reproduced here**: only the URL,
the date, the check mark and the locator, so the build session can verify a quote without reading a
sealed label. Quotes themselves are in `_orchestration/private/suspect-labels/recall-sol-v4.json`.

## 1. Confirmation-quote check, per unit

Every unit's confirmation quote was checked against the page or report it names, on 2026-12-02.
`loc` is where in the source the quote sits (section / group / page).

| unit | source URL (checked 2026-12-02) | loc | ✓ |
|---|---|---|---|
| `sol-ch36-withdraw` | `https://web.archive.org/web/20260128075213id_/https://codehawks.cyfrin.io/c/2025-03-rustfund/results` | High Risk Findings group, selected submission | ✓ |
| `sol-ch36-contribute` | same | High Risk Findings group | ✓ |
| `sol-ch36-set-deadline` | same | Medium Risk Findings group | ✓ |
| `sol-ch36-refund` | same | High Risk Findings group | ✓ |
| `sol-ch41-provide-liquidity` | `https://web.archive.org/web/20260130032108id_/https://codehawks.cyfrin.io/c/2025-05-ssswap/results` | High Risk Findings group | ✓ |
| `sol-ch41-initialize-pool` | same | High Risk Findings group | ✓ |
| `sol-ch41-initialize-accounts` | same | Medium Risk Findings group | ✓ |
| `sol-ch41-swap-fee-precision` | same | Medium Risk Findings group | ✓ |
| `sol-ch41-remove-liquidity` | same | High Risk Findings group | ✓ |
| `sol-m0ext-adv00` | `https://github.com/m0-platform/solana-m-extensions/commit/5119c10aad52b75c3495859e4d423480e69ad9e5` | see §4 — report text, not this URL | ✓ (report) |
| `sol-m0ext-adv01` | `https://github.com/m0-platform/solana-m-extensions/commit/74a06ab` | see §4 | ✓ (report) |
| `sol-m0ext-setfee` | `https://github.com/m0-platform/solana-m-extensions/commit/81b61ad` | see §4 | ✓ (report) |
| `sol-m0portal-redeem-ratelimit` | `https://github.com/m0-platform/solana-m/pull/161` | see §4 | ✓ (report) |
| `sol-arena-143` | `https://github.com/Frankcastleauditor/Solana-Audit-Arena/issues/143` | issue body, `Severity:` line + summary | ✓ |
| `sol-arena-153` | same repo, `/issues/153` | issue body, `Affected function:` + description | ✓ |
| `sol-arena-156` | same repo, `/issues/156` | issue body, description first sentence | ✓ |
| `sol-arena-165` | same repo, `/issues/165` | issue body, description | ✓ |
| `sol-arena-203` | same repo, `/issues/203` | issue body, title + `Affected function:` | ✓ |

18 of 18 checked, 18 ✓, 0 ✗.

## 2. Severity check, per unit

Severity is `severity_at_source`, verbatim, from the line the source uses for it:

- CodeHawks (9 units): the results-page severity of the **group** the submission was selected into
  (`high` / `medium`), not the submitter's own severity field. The results page states 4 High and 3
  Medium for RustFund and 5 High / 3 Medium / 1 Low for SSSwap; every v4 CodeHawks unit is High or
  Medium. The one Low group in SSSwap is not taken.
- m0 (4 units): OtterSec `OS-MSE-ADV-00` CRITICAL and `OS-MSE-ADV-01` MEDIUM (vulnerability table,
  page 5 of the report); Adevar `[Finding #2] [Medium]` and `M01` `Severity: Medium`.
- Arena (5 units): the **maintainer label**, which is the platform severity (`Critical`, `Medium`).
  Issues #166 and #203 carry "High" in their titles but `Medium` in the labels; both are recorded as
  Medium, and #166 is not a unit at all (span duplicate — `SEARCH_LOG.md` §D).

No unit is below Medium. `below-threshold` is empty.

## 3. Pin re-fetch (the seeded 10 % sample, exceeded)

Sampled one `vuln_commit` per source repository — 5 of 5 repositories, i.e. **5/18 units = 28 %**,
above the 10 % rule — and re-fetched each through the GitHub commits API on 2026-12-02:

| repo | commit | API result |
|---|---|---|
| `CodeHawks-Contests/2025-03-rustfund` | `13a54b4` | `13a54b40cbbba0878870b274f2cdd2b73b9ab7e0` MATCH |
| `CodeHawks-Contests/2025-05-ssswap` | `27a2ef8` | `27a2ef878023b0111ec4acc33503d99ae1ae36fa` MATCH |
| `m0-platform/solana-m-extensions` | `5119c10a` | MATCH |
| `m0-platform/solana-m` | `eb4e7929` | MATCH |
| `Frankcastleauditor/Solana-Audit-Arena` | `81eaf902` | MATCH |

5/5 MATCH. `tree_sha1` was computed locally with `git rev-parse <vuln>^{tree}` in a
`--no-checkout` clone for every unit.

## 4. The four m0 units: an honest limitation

The quotes for `sol-m0ext-*` and `sol-m0portal-*` come from five audit reports
(`ottersec_m_extensions_audit_report.pdf`, `adevar_m_extensions_audit_report.pdf`,
`adevar_v2_audit.pdf`, `halborn_m_extensions_audit_report.pdf`, `halborn_v2_audit.pdf`) that sit in
the local `UNIT-SOURCE` checkout's `audits/` folder. **No public URL for those PDFs was located** in
this session (`otter-sec/publications`, `AdevarLabs/publications`, `m0-foundation/audits` are all
404). Their `confirmation_url` therefore points at the **fix** the report cites — a public commit or
PR — and the report quote itself cannot be re-verified from a public URL by the build session.

What *is* publicly verifiable for those four units is the fix:
- `sol-m0ext-adv00` → PR#20 merge `5119c10`, which adds `has_one = admin @ SwapError::NotAuthorized`
  to the four whitelist accounts structs (diff read at the vuln commit);
- `sol-m0ext-adv01` → PR#21 merge `74a06ab`, one line: the `from_token_account` constraint switches
  `to_token_program` → `from_token_program`;
- `sol-m0ext-setfee` → `81b61ad`, "fix: sync multiplier before setting fee";
- `sol-m0portal-redeem-ratelimit` → PR#161 merge `ceda3ad`, `5b07893`, "fix: ensure rate limit checks
  work correctly when threshold > 1".

If the build session's rule is "a quote must be publicly checkable", these four units should be
counted as **quote-unverified** and, if that disqualifies them, dropped: they are flagged, not
hidden.

## 5. Structural checks

- **Split recomputed** from the committed salt; no mismatch (`SEVERITY_AND_STRATA.md`).
- **Cluster shares** inside the caps proposed in `_orchestration/SUSPECT_R4_REQUESTS.md`: the
  largest cluster is `gmx-zenith` at 14/71 primary = 19.7 % (< 25 %), `arena-franksol` 12/71 =
  16.9 %; DEV's largest are `gmx-zenith` and `arena-franksol` at 5/25 = 20 % each (< 30 %).
- **Dedupe by repo + commit + span**: applied; every merge and rejection is in `SEARCH_LOG.md` §E.
- **Canonical names**: the two m0 repositories resolve to `m0-platform/*` (`gh api repos/<o>/<n>
  --jq .full_name`) and are recorded under the canonical name; the CodeHawks and arena repositories
  were already canonical. Ledger rows and cache entries are committed.
- **`roles_check.py` reports one open problem, and it is a rule conflict, not a data error** — §7.
- **No `suspect` run** was made on any unit in this corpus, and no build-session result was read.

## 6. What the build session still has to run

1. `eval/tools/fetch.py --check` on `recall-sol-v4` (the research session does not run it: it needs
   the pinned clones and it is a build-owned tool).
2. `roles_check.py --canonical-cache eval/repo_roles.canonical.json` — currently **red on one rule**,
   see §7.
3. Confirm that the two CodeHawks Wayback snapshot URLs still resolve.

## 7. Open conflict: a unit sourced from a `TUNE` repository

`eval/recall-sol-v3/roles_check.py` rule 4 fails:

    unit(s) ['sol-m0ext-adv00', 'sol-m0ext-adv01', 'sol-m0ext-setfee']
      are sourced from TUNE repo github.com/m0-platform/solana-m-extensions

The facts: `eval/repo_roles.json` marks `m0-platform/solana-m-extensions` **TUNE** and lists it in
`forced_dev`; the three units are therefore `split: DEV` with an `exposure` string set and
`split_by_hash` kept. The R3 prompt's rule (§1.1, R2-D3) says a unit sourced from an exposed repo
**moves to DEV** and is recorded as burned — which is what was done. The check's rule 4 is stricter:
it forbids *any* unit from a TUNE repo. The two rules cannot both hold.

The research session did **not** edit the check to make its own data pass. The decision belongs to
the build session's Amendment 4 (raised as R4-R5 in
`_orchestration/SUSPECT_R4_REQUESTS.md`). If the strict reading stands, delete `sol-m0ext-adv00`,
`sol-m0ext-adv01` and `sol-m0ext-setfee`: v4 falls to 15 units and primary DEV falls to 22.
