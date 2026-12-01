# suspect

**Which assumption can an attacker break?**

`suspect` reads a Solana program (Anchor first, then native and Pinocchio) or a
Solidity codebase and emits a short, ranked list of **falsifiable hypotheses**.
Each hypothesis names the assumption it inverts, the deterministic evidence that
produced it, the value-moving sink it can reach, and the experiment that would
kill it. It also ships stubs that `realism-gate` and `priorart` already consume.

The pipeline it completes:

```
suspect (generate) -> PoC (falsify) -> realism-gate check -> priorart check
```

## Stance

- **Hypotheses, never findings.** Output carries no severity, no "vulnerable"
  verdict and no exploitability score. It carries a conjecture, its evidence, its
  falsifier and a rank. This is the same stance as `priorart` (a reading list,
  not a duplicate verdict) and `realism-gate` (a clean result does not mean the
  bug is real).
- **Few and sharp beats many.** The goal is the smallest hypothesis set that
  still contains the real bug. Every run reports hypotheses per kLOC, and the
  default budget is a fixed top-K.
- **Offline and deterministic by default.** No network call, no LLM call and no
  wall-clock field in the default path. Two runs on the same tree give
  byte-identical JSON. The LLM is the agent that *calls* the tool; it is never
  inside the tool.
- **Honest coverage.** Every run prints what it did not examine. The output never
  says or implies "nothing found".
- **Offline means blind to deployed state.** Admin-set config, live oracle
  accounts, upgrade authority and deployed program hashes are invisible. The
  output says so.

## Status

**In development.** Version 0.1.0 has not been released. No measured number is
published here until its benchmark round is run and verified.

## Licence

MIT. See [LICENSE](LICENSE).
