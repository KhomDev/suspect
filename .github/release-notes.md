Release candidate for 1.0.0. `suspect map` shows which checks bind each account of an Anchor program, and `suspect diff` shows
which checks a change removes. Both run offline and give no verdicts.

**Not done yet: gate G3.** A person has not scored the 30 sampled claims. All accuracy labels so far come from AI readers, so
the accuracy numbers in the README are not confirmed by a person. 1.0.0 will not be released before that gate passes.

**Read before you rely on it**

- The accuracy gate passed in round 5 on commit `1b3d301`: 81 of 84 sampled claims were correct. Claims that no check was found
  were at 17 of 20, exactly the bar. Rounds 1 to 3 failed and round 4 passed. Changes to the engine after that commit have not
  been sampled.
- Conditions ("this check runs only when ..") were sampled apart, on an earlier engine: 17 of 20 were right.
- A condition points to the line to read. It is not proof that the check runs.
- Only Anchor is supported. Everything else is marked experimental.

Coming from 0.4.0: `docs/migration-1.0.md`. All changes: `CHANGELOG.md`. Checksums: `SHA256SUMS`.
