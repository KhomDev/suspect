# Pre-registration Amendment 7: redaction of hunt-target names in prose

Date: 2026-12-11. This is a record of a wording-only change. It does not amend any hypothesis, threshold, rule or number.

## What changed

Hunt-target names that appeared in prose were replaced with generic ids (`target-01` to `target-09`). The id-to-name mapping is kept outside the repository and is not committed. The generic ids are the same ones used by the earlier docs redaction (merged in #9), plus two new ids for names that had no id yet.

| File | Pre-registered? | Lines changed | sha256 before | sha256 after |
|---|---|---|---|---|
| `eval/PREREGISTRATION_AMENDMENT_2.md` | yes (Amendment 2, exposure list) | 3 | `ffee12e51fb2a8d4f43b73e64e85881143b4bd13924ae3719e737e9489748c43` | `d66f497e889896e6a167d21fb014204c019618f0e96efd41e6b4e9654bc79bb8` |
| `eval/late_sealed_declaration.md` | yes (declaration under Amendment 2 A2.2) | 1 | `6656eaf81559589c905388fa9d93a9b9adc80b60b05d96bb2bc30c64829c3e8d` | `d9d6ed68e7df476b9d29fd570fad6a2dfa2fe65942ef9f5a5be32603ba9a9a3e` |

Other prose files changed in the same commit, which are not pre-registration text:

| File | Lines changed |
|---|---|
| `eval/recall-sol-v2/README.md` | 4 |
| `eval/recall-sol-v1/SEARCH_LOG.md` | 1 |
| `eval/recall-sol-v3/SEARCH_LOG.md` | 1 |
| `eval/recall-sol-v4/SEARCH_LOG.md` | 3 |

Total: 13 lines in 6 files, plus this record.

## Statement

Only hunt-target names in prose were replaced with generic ids. No hypothesis, threshold, rule, decision or number changed. The list of programs in the exposure list is the same set, written with ids. Backticked repository identifiers next to the names (for example `owner/repo`) are functional data fields and were left unchanged.

The original text of every changed file stays in git history, in the parent commit of this change. The sha256 values above identify the before and after bytes exactly.
