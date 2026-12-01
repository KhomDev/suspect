# Generators

Each generator has a stable id (gaps are on purpose: SX12 is built as SX-A4).
Ids are never reused. `suspect explain <SXnn>` prints the same rationale.

## Implemented

### SX01 - constraint lattice, cross-instruction consistency diff

For each logical account type, compute the `has_one` relation set each
instruction enforces on it, then diff. An instruction that writes the account but
skips a relation its siblings enforce is a hypothesis. Ranked by the number of
enforcing siblings and by sink reach.

Failure modes: the relation may be enforced in a helper the frontend does not
follow; two logical accounts can share a type; `init` accounts establish rather
than check the relation (excluded).

### SX02 - missing-constraint baseline

Per account, compare the constraints its role needs with what is enforced:
writable untyped accounts need an owner/address check; a PDA needs a canonical
bump; a writable state account with an authority field needs the same-named
signer bound by `has_one`.

Failure modes: a manually written `require!` the frontend did not model can
enforce the same check; a field named like an authority may not be one.

### SX06 - deviant co-update mining

Engler et al. (SOSP 2001) on DeFi state: mine co-update rules from the program's
own write sets ("in N of M entry points that write `a`, `b` is also written");
the deviant entry point is a shadow-accounting hypothesis. Rules with support < 3
are not used; confidence must be >= 0.75.

Failure modes: the fields may be independent by design on that path; a write in
an unfollowed helper is missed; a small program yields no rule.

## Not yet implemented

SX03 duplicate mutable accounts, SX04 `remaining_accounts`, SX05 arbitrary CPI,
SX07 rounding direction, SX08 lifecycle, SX09 Token-2022, SX10 oracle matrix,
SX11 instruction introspection, SX13 value-assumption inversion, SX14 ordering,
SX15 fork-diff prior, SX16 git prior, SX17 shape library, SX18 test-intent
demoter, SX19 compute/size DoS, SX20 mutation-derived. See the session prompt
§6 for each definition.
