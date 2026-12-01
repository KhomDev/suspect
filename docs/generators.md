# Generators

Each generator has a stable id (gaps are on purpose: SX12 is built as SX-A4).
Ids are never reused. `suspect explain <SXnn>` prints the same rationale.

## Implemented

### SX01 - constraint lattice, cross-instruction consistency diff

For each logical account type, compute the enforced relation set of every
instruction that touches it (the `relations` lattice: `has_one`, `constraint =
a.x == b.key()`, `address`, seeds that include a key, token constraints, and
body guards), then diff within a signer-role group. An instruction that writes
the account but skips a relation its same-role siblings enforce is a
hypothesis, but only when the relation's target account is actually passed by
that instruction. An account already bound by a seed that includes the target
is treated as bound.

Failure modes: the relation may be enforced in a helper the frontend does not
follow; two logical accounts can share a type; `init` accounts establish rather
than check the relation (excluded); the role grouping is a heuristic over
signer names and present relations.

### SX02 - missing-constraint baseline

Per account, compare the constraints its role needs with what is enforced:
writable untyped accounts need an owner, address, seed or token binding *and a
state write through that account*; a PDA needs a canonical bump only when the
bump is a caller-supplied parameter (`bump = state.bump` is Anchor's stored
canonical bump and is not a finding); a writable state account with an
authority field needs that field bound to the present signer by any relation
mechanism.

Failure modes: a manually written `require!` the frontend did not model can
enforce the same check; a field named like an authority may not be one; a
writable untyped account used only as a lamport recipient is not state.

### SX06 - deviant co-update mining

Engler et al. (SOSP 2001) on DeFi state: mine co-update rules from the program's
own write sets ("in N of M entry points that write `a`, `b` is also written");
the deviant entry point is a shadow-accounting hypothesis. Rules with support < 3
are not used; confidence must be >= 0.75. Only numeric, non-padding state fields
participate, and one hypothesis is emitted per (state type, deviant entry point):
the strongest rule names the deviation, so small write sets do not flood the
list.

Failure modes: the fields may be independent by design on that path; a write in
an unfollowed helper is missed; a small program yields no rule; two fields can
move together for an unrelated reason.

## Not yet implemented

SX03 duplicate mutable accounts, SX04 `remaining_accounts`, SX05 arbitrary CPI,
SX07 rounding direction, SX08 lifecycle, SX09 Token-2022, SX10 oracle matrix,
SX11 instruction introspection, SX13 value-assumption inversion, SX14 ordering,
SX15 fork-diff prior, SX16 git prior, SX17 shape library, SX18 test-intent
demoter, SX19 compute/size DoS, SX20 mutation-derived. See the session prompt
§6 for each definition.
