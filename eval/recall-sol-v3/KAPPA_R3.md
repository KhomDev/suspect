# Kappa reports, R3

Numbers only. Every label behind them is private
(`_orchestration/private/suspect-labels/`); `relabel-packet/result-hashes.json` commits a hash per
unit so the private file can be checked without being published.

Two tasks: the R2-D1 relabel (D1) and the R2-D10 finding-to-commit agreement (D10).

## Honesty note on what a "reader" is here

Both readers in both tasks are **AI passes executed by the research session**, not humans, and the
session's own labels are what they are. D1 separates them by **lens** (fix-shape vs reported
symptom) and D10 separates them by **evidence projection** (commit message vs changed-file list),
so neither reader sees the other's input. That is a weaker blinding than two independent model
runs and it is reported as such.

## D1 - relabel to the `b6a1cf9` vocabulary (R2-D1)

Packet: `eval/recall-sol-v3/relabel-packet/packet.json`. Unit set: every V1/V2/FINAL unit in
`recall-sol-v1` and `recall-sol-v2` whose sealed mechanism label is not an id in
`vocab/mechanisms.yaml` at `b6a1cf9`. v1 contributes 0 (all its labels are vocabulary ids); v2
contributes 12 of its 18 V/FINAL units.

| quantity | value |
|---|---|
| n units | 12 |
| raw agreement | 8 / 12 = 66.7% |
| expected agreement p_e | 0.201 |
| **Cohen's kappa** | **0.583** |
| disagreements | 4 |
| settled by adjudication (written reason) | 4 |
| unresolved (would need a third reader) | 0 |

The 4 disagreements are all one shape: reader A names the code-level defect the fix removes, reader
B names the harm the reporter describes. Each was adjudicated to A's label with a one-line reason
recorded privately, because the fix diff is the stronger evidence of root cause.

**What the number means.** kappa 0.58 is "moderate". It is also the measure of a vocabulary gap:
11 of the 12 sealed labels were ids that do not exist in the vocabulary at all, and reader A needed
`accounting-desync` for 7 of the 12 units. A vocabulary that collapses two thirds of a
contested-finding sample into one priorart id cannot discriminate generator output on it. That is
an argument for the R3 vocabulary work, not for the labels.

## D10 - finding-to-commit agreement on every tier-A unit (R2-D10)

Unit set: all 12 tier-A units in v1 and v2 (2 from `recall-sol-v1`: the two Sec3 UXD units; 10 from
`recall-sol-v2`: six Sec3 Helium, four Pashov Pump Science). Reader A saw only the fix commit's
message; reader B only its changed-file list, checked against the file(s) the finding cites. Fix
commits were read through `gh api repos/<repo>/commits/<sha>` (message plus file list).

| quantity | value |
|---|---|
| n units | 12 |
| raw agreement | 3 / 12 = 25.0% |
| expected agreement p_e | 0.250 |
| **Cohen's kappa (3 categories: yes / no / unclear)** | **0.000** |
| units where reader A answered yes or no (both readers committed) | 4 |
| raw agreement on those 4 | 3 / 4 = 75.0% |
| **Cohen's kappa on those 4** | **0.000** (p_e = 0.750) |
| units adjudicated | 8 |
| units moved to `gt_source: writeup` | 0 |

**Why the kappa is 0, and why that is the result rather than a bug.** Reader B has **zero
variance**: 12 of 12 fix commits contain the file the finding cites, because that file is how the
commit was located in the first place. A kappa with a degenerate marginal is 0 by construction;
the raw agreement (75% on the 4 units where A committed) is the informative number, and even that
is inflated by the same construction. The real finding is Reader A's: in **8 of 12** cases the fix
commit's message is a squashed audit batch ("Fix audit findings", "More bugs", "Soteria Audit re
review (v3.0.2)") that names **no finding at all**, so finding-to-commit cannot be confirmed from
the commit itself. The one substantive disagreement is `sol-pashov-pumpscience-h01`, whose fix
commit is labelled `[H-05]` while the finding is `[H-01]`; adjudication settled it (the diff makes
exactly the change the finding describes, and `[H-05]` is an artefact of the audit's internal
numbering), so it stays `gt_source: fix`.

Consequence for the corpus, recorded honestly: for the 8 squashed-commit units the fix commit is
*asserted by the collector and confirmed only by file-level evidence*, not by a message that names
the finding. Their `reader_kappa_ref` is `r3-d10`; a round that wants a stronger claim should
re-derive those spans from the report's own line citations instead.

## Reproduce

    python eval/recall-sol-v3/kappa_r3.py --check

Recomputes both tables from the committed `relabel-packet/packet.json` and the private label files
(`_orchestration/private/suspect-labels/relabel-r3.json`, `kappa-r3-d10.json`) and asserts the
stored numbers. Offline; no network. The D10 commit metadata is cached under
`_orchestration/private/suspect-labels/commits/` (`gh api repos/<repo>/commits/<sha>` output for
the eight distinct fix commits, kept private because it is evidence and not a corpus input).
