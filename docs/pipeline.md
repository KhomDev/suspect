# The three-tool workflow

`suspect` is the first step. It emits hypotheses and the stubs the other two
tools read; it never claims a bug is real.

```
suspect (generate) -> PoC (falsify) -> realism-gate check -> priorart check
```

## On the synthetic fixture

```bash
# 1. generate ranked hypotheses
suspect scan examples/vault-anchor --json > run.json

# 2. emit the falsifier and the hand-off for one hypothesis
suspect falsify SX01-c0f3f9f259d10f84 --emit out/ --target examples/vault-anchor
#    out/FALSIFY.md      the experiment in words
#    out/claims.yaml     realism-gate.claims/v1
#    out/falsify_test.rs a skeleton with a separate attacker key and a control
#    out/finding-stub.md a DRAFT question for priorart check

# 3. realism-gate: does the PoC prove the claim?
#    (uses the pinned realism-gate binary; see below)
realism-gate check out --claims out/claims.yaml --report out/finding-stub.md

# 4. priorart: has this been found, is it excluded, can it be paid?
priorart check out/finding-stub.md --dossier dossier.json
```

## Status of the hand-off

- `claims.yaml` uses only keys in `realism-gate.claims/v1`
  (`attacker`, `impact`, `preconditions`, `cited`), so it parses with no unknown
  keys. The integration test against pinned realism-gate and priorart binaries is
  **NOT RUN in this build**; it belongs in Linux CI (§6.5).
- The emitted skeleton is text: it already follows the house fidelity rules
  (separate attacker key, a control test, the victim's balance asserted on both)
  but it is not compiled here. The skeleton compile matrix is CI-only.
