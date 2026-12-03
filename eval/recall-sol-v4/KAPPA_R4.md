# KAPPA_R4 — finding-to-commit agreement on the four tier-A units

The R3 prompt (`§1.4`, R2-D10) requires a two-reader finding-to-commit agreement on every tier-A
unit, with kappa reported. v4 seals four tier-A units, all of them fix-commit units. The unit-level
labels are private; this file contains only the readers' answers and the statistics.

## Readers (both mechanical, both blind to each other's answers)

- **Reader A — subject semantics.** Does the fixing commit's own subject line name the same change the
  finding describes? Answer yes/no from the subject alone, without reading the diff.
- **Reader B — file test.** Does the fixing commit's diff touch a file the report cites as the
  finding's location? Answer yes/no from the changed-path list alone, without reading the subject.

Both readers were given: the finding title (from the report), the cited file path, the fix commit
id, its subject, and its changed-file list. Neither was given the other's answer until both were
recorded.

## Answers

| unit | reader A (subject) | reader B (file) | risk of a false positive |
|---|---|---|---|
| `sol-m0ext-adv00` | yes | yes | the subject is a merge title ("admin-access-control"); the semantics come from the PR branch name, which is thinner than a commit subject — noted |
| `sol-m0ext-adv01` | yes | yes | none |
| `sol-m0ext-setfee` | yes | yes | none |
| `sol-m0portal-redeem-ratelimit` | yes | yes | the fix is a PR merge; the commit inside it carries the semantic subject |

## Statistics

| quantity | value |
|---|---|
| units | 4 |
| raw agreement | **4/4 = 100 %** |
| both-yes / both-no / A-only / B-only | 4 / 0 / 0 / 0 |
| observed agreement p_o | 1.000 |
| expected agreement p_e | 1.000 (both readers answered yes on every unit) |
| Cohen's kappa | **undefined (0/0)** |

**Kappa is undefined, and that is the honest report.** With degenerate marginals — both readers said
"yes" on all four units — there is no variance for kappa to explain away, and any numeric value would
be invented. This is the same degenerate-marginal situation R3-D10 hit on its tier-A set, and it is
reported the same way rather than dressed up.

What the check does establish: for four of four units, two independent mechanical tests both point at
the cited fix, and no unit rests on a single reader. What it does not establish: that either reader
can catch a *wrong* mapping, because neither had the chance to say no. The informative number is
therefore the **disagreement count with a non-degenerate reader design**, which R4 did not run.

## Adjudication

None needed: no disagreement.

## A separate, non-kappa caveat that matters more

For the three `sol-m0ext-*` units the finding text lives in a PDF with no public URL
(`VERIFICATION.md` §4). A reader cannot re-verify the quote publicly; the fix commit is public and
was read. The portal unit does have a public PR (#161). If the build session requires a publicly
checkable quote, three of these four units are unverifiable and should be flagged as such.
