Release candidate for 1.0.0. `suspect map` shows which checks bind each account of an Anchor program, and `suspect diff` shows
which checks a change removes. Both run offline and give no verdicts.

**Not done yet: gate G3.** A person has not scored the 30 sampled claims. All accuracy labels so far come from AI readers, so
the accuracy numbers in the README are not confirmed by a person. 1.0.0 will not be released before that gate passes.

**Read before you rely on it**

- The accuracy gate passed in round 4, after three failed rounds. The engine has changed since: it now says under which
  condition a check runs. Two samples of the lines that are new since then had 45 of 64 and 61 of 66 correct. Later fixes have
  not been sampled.
- A condition points to the line to read. It is not proof that the check runs.
- Only Anchor is supported. Everything else is marked experimental.

Coming from 0.4.0: `docs/migration-1.0.md`. All changes: `CHANGELOG.md`. Checksums: `SHA256SUMS`.
