# Generators

Each generator has a stable id (gaps are on purpose: SX12 is built as SX-A4).
Ids are never reused. `suspect explain <SXnn>` prints the same rationale.

## The enable gate (item E1)

`scan` emits only generators whose `enabled` field is true in the committed
`data/generator_gate.json` (schema: `schemas/generator_gate.schema.json`). The
field records the generator's construction precision on the committed gate set:
sample size, real count, rate, Wilson interval, reader kappa and decision.

A generator is enabled only when the Wilson lower bound of its construction
precision is at least 50% on the gate set (operator decision 1, 2026-12-01). A
generator whose entry is missing, or whose sample is smaller than 5, is gated
off. `decision: "none"` is the recorded state of a generator that has **no gate
decision yet** (no fresh GATE set exists): it gates the generator off in both
modes and is never read as a pass.

`--experimental` adds the gated-off generators. Every hypothesis they emit
carries `experimental: true` and the same gate numbers, so a reader can see why
it is off. The run's blind-spot footer names the gated-off generators in both
modes.

At the time of writing, **SX01, SX02 and SX06 are all gated off** (SX01 4/13,
Wilson lower 12.7%; SX06 7/9, 45.3%; SX02 n=1). A default scan emits no
hypotheses from them; `--experimental` is how their output is measured for the
§11 verdict, per Amendment 2 A2.1.

## Operating points (R3, Amendment 3 A3.5)

Every generator has two named settings in `data/operating_points.json`, over the
named parameters in `data/generator_params.json`:

- `experimental` — the setting the §11 verdict measures: maximise PLANT-TUNE
  detection subject to TUNE construction precision ≥ 30% and ≤ 25 ranked
  hypotheses per program;
- `default` — the setting a fresh GATE sample must pass (Wilson lower bound of
  construction precision ≥ 50%).

The R3 sweep (`eval/results/operating-point-sweep.json`) found **no setting whose
PLANT-TUNE detection is above zero** (0/10 on the fixed Squads slice; 0/12 across
the TUNE repos), and the seeded 18-item precision sample is **0/18 real**
(0/6 per generator, Wilson [0%, 39%], one reader, kappa NOT MEASURED). The
"no setting satisfies the experimental constraint" state is recorded explicitly
in `data/operating_points.json` (`constraint_met: false`) rather than papered
over with a passing-looking point. Neither point is enabled; the gate decision
for `default` is still `none` because no fresh GATE set exists.

What the sweep does establish: the SX01 and SX06 parameters are inert on this
data (0.5 sibling share removes 4 of 260 hypotheses; `min_support` 5 removes 5),
while `SX02.untyped_value_path` is the whole of the emission — off, volume falls
from 0.62 to 0.04 hypotheses/kLOC and DEV recall@25 from 2/11 to 0/11.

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

A candidate must be an explicit `has_one` field or an authority-named field
(`authority`, `owner`, `admin`, ...). A body-only equality on an unrelated field
is not a relation every writer of the account must re-check (R2 E4).
Direction-dependent constraints are normalised: if every branch of an `if/else`
binds the account, it counts as bound.

Failure modes: the relation may be enforced in a helper the frontend does not
follow (a `require_*` method in another crate is the known case); two logical
accounts can share a type; `init` accounts establish rather than check the
relation (excluded); the role grouping is a heuristic over signer names and
present relations.

Parameters (R3 B2.2, named in `data/generator_params.json`):
`SX01.sibling_share_min` (default 0.0), `SX01.require_target_present` (1),
`SX01.require_sink` (0), `SX01.max_per_group` (0 = no cap). A sweep over the
first two is in `eval/results/operating-point-sweep.json`.

### SX02 - missing-constraint baseline

Per account, compare the constraints its role needs with what is enforced:
writable untyped accounts need an owner, address, seed or token binding *and a
state write through that account*; a PDA needs a canonical bump only when the
bump is a caller-supplied parameter (`bump = state.bump` is Anchor's stored
canonical bump and is not a finding); a writable state account with an
authority field needs that field bound to the present signer by any relation
mechanism.

R3 adds one rule (review R2-D7, DEV unit `arena-162`): a writable
`UncheckedAccount`/`AccountInfo` whose only constraint is `mut`, on an entry
point that reaches a value sink, is `account-owner-unchecked` even when the body
never writes it — the withdraw/close destination that receives value is exactly
this shape, and the earlier rule required a body write through the account so it
could never fire. It is switched by `SX02.untyped_value_path` (default on) and
it is the noisiest rule in the build: a CPI-only account that the called program
validates also matches. Its cost is measured in the sweep.

Failure modes: a manually written `require!` the frontend did not model can
enforce the same check; a field named like an authority may not be one; a
writable untyped account used only as a lamport recipient is not state; a
`UncheckedAccount` passed only so a CPI can validate it is not a missing check
on this program.

Parameters: `SX02.untyped_value_path`, `SX02.caller_bump`,
`SX02.authority_field_binding`, `SX02.exclude_seed_bound`,
`SX02.exclude_address_bound` (all default 1).

### SX06 - deviant co-update mining

Engler et al. (SOSP 2001) on DeFi state: mine co-update rules from the program's
own write sets ("in N of M entry points that write `a`, `b` is also written");
the deviant entry point is a shadow-accounting hypothesis. Rules with support < 3
are not used; confidence must be >= 0.75. Only numeric, non-padding state fields
participate, and one hypothesis is emitted per (state type, deviant entry point):
the strongest rule names the deviation, so small write sets do not flood the
list.

Writes are followed through `&mut`/`RefMut` parameters, struct-literal
arguments and `impl` methods (`self.*` writes attributed to the one account of
that state type in the instruction), so a swap path that records fees in a
helper counts as a writer (`update_after_swap` -> `update_fee`).

Failure modes: the fields may be independent by design on that path (the known
false class: `fund_fees_token_0` and `fee_growth_global_0_x64`); a write in an
unfollowed helper or a write behind an ambiguous receiver is missed; a small
program yields no rule; two unrelated numeric fields can move together often
enough to look like a rule.

### SX21 - privileged-state and authority lifecycle

Mechanism: `signer-missing` (maps to `access-control`). Two rules:

1. **Authority write with no bound signer.** For each writable, non-`init`
   state account, the fields the instruction body writes are filtered to
   privileged ones: named like an authority (`authority`, `admin`, `owner`,
   `mint_authority`, `freeze_authority`, `updater`, `manager`, ...) and typed
   as a key (`Pubkey`). If no signer the instruction passes is bound to that
   field - no `has_one = field` with a `Signer`, no `field == signer.key()`
   constraint or body guard, no helper authorisation on the signer - the write
   overwrites a privileged slot with no proof of the current holder.
2. **Mint/freeze authority left set where a sibling revokes it.** If any
   instruction of the program issues `set_authority(.., None)` (a revoke), a
   creation path that `init`s a mint with `mint::authority` or
   `mint::freeze_authority` set and does not revoke it is the deviant. This is
   the cross-instruction shape SX01 cannot express: the relation is a CPI
   argument, not an account constraint.

Failure modes:

- an authorisation in a helper the frontend does not follow (a `require_*` in
  another crate) is invisible, so a guarded write looks unbound;
- a field named like an authority may hold something else (a treasury key that
  is deliberately rotated by anyone who can pay);
- a multisig or program-signed authority is a legitimate holder whose check is a
  CPI, not a key equality;
- rule 2 is text-based: it reads the resolved handler lines for
  `set_authority(.., None)` because the IR normalises CPI *targets*, not their
  arguments. A revoke built through a wrapper (`revoke_freeze(...)`) is only
  seen when the frontend resolves that helper's body;
- a program with no revoke path anywhere has no deviant sibling, so rule 2 is
  silent (the deliberate precision direction: a permanently held mint authority
  is a design choice, not a deviation).

Parameters: `SX21.authority_write`, `SX21.identity_only`,
`SX21.mint_lifecycle` (all default on).

### SX08 - lifecycle and initialisation

Mechanism: `account-revival` / `initialisation` (maps to `initialisation`).
Four shapes, all read from account constraints and body write sets:

1. **`init_if_needed`** - a later call re-initialises live state (authority,
   balances, counters);
2. **pre-funded `init`** on a PDA whose lamports no constraint checks - anyone
   can send lamports to the derived address first and the create then fails (a
   griefing lock-out) or inherits a squatter's account;
3. **close with a live re-init path** - an instruction closes an account
   without a body write to it and some instruction can `init` the same state
   type, which is the revival pair;
4. **`realloc` without a write** - the account grows and the new bytes are not
   the program's.

Failure modes:

- Anchor >= 0.29 zeroes a closed account's data and its discriminator, which
  removes the classic revival; rule 3 is then a false positive and says so in
  its kill conditions;
- the runtime does zero realloc'd bytes, so rule 4 is a false positive on
  current Anchor;
- a pre-funding guard written as a helper call (`require!(v.lamports == 0)`)
  is seen only if the frontend records it as a guard; a `lamports` mention in
  any `constraint =` expression suppresses the hypothesis;
- `init_if_needed` is often used deliberately for idempotent setup, and then
  the re-initialised fields are not attacker-chosen (a kill condition).

Parameters: `SX08.init_if_needed`, `SX08.prefunded_init`,
`SX08.close_reinit`, `SX08.realloc` (all default on).

## Not yet implemented

SX03 duplicate mutable accounts, SX04 `remaining_accounts`, SX05 arbitrary CPI,
SX07 rounding direction, SX09 Token-2022, SX10 oracle matrix, SX11 instruction
introspection, SX13 value-assumption inversion, SX14 ordering, SX15 fork-diff
prior, SX16 git prior, SX17 shape library, SX18 test-intent demoter, SX19
compute/size DoS, SX20 mutation-derived, SX22 account mutability. See the session
prompt §6 for each definition.
