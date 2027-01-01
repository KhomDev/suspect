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

At the time of writing, **every implemented generator is gated off**: SX01,
SX02, SX06, SX08 and SX21 from the R3 GATE set (`gate-sol-r3`; SX08 0/30
Wilson lower 0.0%, the rest `insufficient` with n < 5), and SX07 and SX22 with
**`gate_set: "none-yet"`, `decision: "none"`** because no fresh GATE sample
exists for them (they were built after the R3 GATE set was drawn and labelled).
`decision: "none"` gates a generator off in both modes and is never read as a
pass. A default scan emits no hypotheses from any of them; `--experimental` is
how their output is measured for the §11 verdict, per Amendment 2 A2.1.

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

R3 B3 items 3-4 added SX07 and SX22 to the same file under the same rule. Their
measured state is worse than the three earlier generators, not better:

| generator | PLANT-TUNE (examined TUNE repos) | TUNE precision (seeded, 1 reader) | panel volume | DEV recall@25 |
|---|---|---|---|---|
| SX07 | 0/7 (`reverse_mul_div`) | 0/10 post-fix, 0/9 pre-fix | 17 items, 0.088/kLOC | 1 unit at rank 12 |
| SX22 | 3/17 (`drop_account_mut`) | NOT MEASURED (0 panel items; 0/2 pre-fix) | 0 | 0 (rank 38; rank 25 at `--budget 25`) |

`constraint_met` is `false` for both, and both carry `gate_set: "none-yet"`,
`decision: "none"`, `enabled: false`: no fresh GATE sample exists, so they are
gated off in both modes and `--experimental` is the only way to see them.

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
`SX08.close_reinit`, `SX08.realloc` (all default on except
`SX08.prefunded_init`, off since R6: Anchor's init accepts an already-funded
address, and Route L refuted the shape on its own fixture under Amendment 10).

### SX07 - rounding direction on value paths

Mechanism: `rounding-precision` (priorart's own id, not an extension). Two
shapes, both read from the IR's arithmetic sites:

1. **Divide before multiply.** `(a / b) * c` truncates `a / b` and then scales
   the truncated quotient, so the result is `floor(a / b) * c` instead of
   `floor(a * c / b)` and is short by up to `c - 1` units *per call*. The
   frontend records the order as `ArithKind::DivMul`, for the operator form and
   for the method-chain form (`x.checked_div(d)?.checked_mul(m)?`), which the
   `/`-only rule cannot see. The hypothesis names the direction: the party that
   receives the quantity loses the remainder, repeatably.
2. **Narrowing cast of a quotient.** A division result narrowed with an
   unchecked `as u8`..`as u64` (or `as usize`/`as isize`) throws the high bits
   away with no check. Widening casts (`as u128`) are not this shape.

Failure modes:

- the truncation is intended and unclaimable (a metric, a share price, a
  bootstrap branch where `b <= a` so no remainder exists);
- the multiply-first form would overflow the narrower type, and rounding down
  before scaling is the documented, deliberate floor;
- a bound check on the quotient before the cast (`require!(x <= u64::MAX)`) is
  recorded as a generic guard, not as a bound on this value, so the cast rule
  fires on a checked conversion;
- an arithmetic site inside a helper whose body the frontend did not resolve is
  invisible, as is a division computed in another crate;
- the IR records the order, not the operands' provenance: a `b` that provably
  divides `a` (a power-of-two fraction, a 1:1 bootstrap ratio) still fires and
  is left to the falsifier.

Parameters (R3 B2.2, named in `data/generator_params.json`):
`SX07.div_before_mul` (1), `SX07.narrowing_cast` (1), `SX07.require_sink` (1),
`SX07.max_per_entry` (0 = no cap).

### SX22 - account mutability

Mechanism: `account-mutability` (maps to `access-control`). Three shapes:

1. **Body write without `mut`.** The instruction writes a field of an account it
   declares without `mut` (and without `init`/`close`/`realloc`, which imply
   writability). The runtime rejects a data write to a read-only account, or a
   native path drops it, so the update the program believes it made never lands.
2. **`mut` account passed read-only to a CPI.** Anchor v2 ("anchor-next") builds
   a CPI account meta with `cpi_handle()` (immutable) or `cpi_handle_mut()`
   (writable). An instruction that declares an account `mut` and hands it to a
   CPI through `cpi_handle()`, while the same account set uses
   `cpi_handle_mut()` for other accounts, is passing a debited vault read-only:
   the callee cannot move the lamports it is told to move.
3. **Read-only account passed writable to a CPI.** The mirror: an account
   without `mut` is handed over through `cpi_handle_mut()`, so the caller never
   granted the writability the CPI is told to use.

Failure modes:

- the callee validates its own metas, so the mismatch is a hard error rather
  than a silent skip (the value impact is then availability, not loss);
- a read-only handle on a `mut` account can be deliberate (the instruction needs
  the account writable for its own body and read-only in the CPI);
- rules 2 and 3 read the resolved handler text for the anchor-v2 accessors: a
  program on the older `.to_account_info()` API, a CPI built from manually
  assembled `AccountMeta`s, or a handle passed through an alias is silent, and
  silence there is **not a clean pass**;
- a write the frontend attributes to an account through an alias it could not
  follow is missed, and a zero-copy write committed by the runtime may be
  modelled as a plain write.

Parameters: `SX22.write_without_mut`, `SX22.cpi_readonly_for_mut`,
`SX22.cpi_writable_for_readonly`, `SX22.require_sink` (all default on) and
`SX22.min_sibling_mut_handles` (1: a read-only handle on a `mut` account is the
deviant shape only when at least one other account of the same instruction gets
the mutable handle; 0 reports every read-only handle).

## Example output

A synthetic first-party fixture (`examples/vault-anchor/`) with one deviant
co-update and one write that skips a `has_one` its siblings enforce. This is a
**demo, not a measurement**. The block is generated by scanning the committed
fixture with `--experimental` and is pinned by `tests/docs.rs`.

<!-- BEGIN GENERATED EXAMPLE -->
```text
suspect 1.0.0-rc.1 - hypotheses, not findings

RANKED HYPOTHESES (2) budget K=25
 1. SX06-cc4e1b1461707f18 [accounting-desync] [experimental: gate gate-sol-r3 insufficient] score=3.025
    where: programs/vault/src/lib.rs:46-50
    assumption: `total_assets` and `total_shares` on `Vault` are expected to move together: 3 of 4 writers update both.
    inversion: `skim` writes `total_assets` without `total_shares`, leaving the two accounting quantities inconsistent for a caller who takes this path.
    sink: deposit (token-transfer -> token-program)
    falsifier: Drive `total_assets` via `skim`, then check the invariant tying `total_assets` to `total_shares`. If the invariant holds for every input, the hypothesis is dead.
    evidence:
      - in 3 of 4 entry points that write `total_assets` on `Vault`, `total_shares` is also written (confidence 0.75) (programs/vault/src/lib.rs:46-50)
      - `initialize` writes both `total_assets` and `total_shares` (programs/vault/src/lib.rs:16-22)
      - `deposit` writes both `total_assets` and `total_shares` (programs/vault/src/lib.rs:24-30)
      - `withdraw` writes both `total_assets` and `total_shares` (programs/vault/src/lib.rs:32-38)
 2. SX06-6fc48d1f4fc6ef8e [accounting-desync] [experimental: gate gate-sol-r3 insufficient] score=2.775
    where: programs/vault/src/lib.rs:40-44
    assumption: `total_shares` and `total_assets` on `Vault` are expected to move together: 3 of 4 writers update both.
    inversion: `claim` writes `total_shares` without `total_assets`, leaving the two accounting quantities inconsistent for a caller who takes this path.
    sink: deposit (token-transfer -> token-program)
    falsifier: Drive `total_shares` via `claim`, then check the invariant tying `total_shares` to `total_assets`. If the invariant holds for every input, the hypothesis is dead.
    evidence:
      - in 3 of 4 entry points that write `total_shares` on `Vault`, `total_assets` is also written (confidence 0.75) (programs/vault/src/lib.rs:40-44)
      - `initialize` writes both `total_shares` and `total_assets` (programs/vault/src/lib.rs:16-22)
      - `deposit` writes both `total_shares` and `total_assets` (programs/vault/src/lib.rs:24-30)
      - `withdraw` writes both `total_shares` and `total_assets` (programs/vault/src/lib.rs:32-38)

PARKED (1)
  - SX01-c0f3f9f259d10f84 [account-relation-unchecked] [experimental: gate gate-sol-r3 insufficient]

BUDGET: 2 reached hypothesis(es), 24.691 per kLOC over 81 LOC; 0 beyond K

COVERAGE
  35 of 35 cells read; 35 of 35 hypothesised over
  initialize               examined
  deposit                  examined
  withdraw                 examined
  claim                    examined
  skim                     examined

BLIND SPOTS
  - hypotheses, not findings: no severity, no exploitability verdict, no score beyond the rank
  - offline: deployed state (admin-set config, live oracle accounts, upgrade authority, deployed program hashes) is invisible
  - deterministic and offline: no network, no LLM, no wall-clock field
  - experimental: SX01, SX02, SX06, SX07, SX08, SX21, SX22 generator(s) are gated off by default; their hypotheses carry `experimental: true` and their construction-precision numbers (--experimental)
```
<!-- END GENERATED EXAMPLE -->

## Not yet implemented

SX03 duplicate mutable accounts, SX04 `remaining_accounts`, SX05 arbitrary CPI,
SX09 Token-2022, SX10 oracle matrix, SX11 instruction introspection, SX13
value-assumption inversion, SX14 ordering, SX15 fork-diff prior, SX16 git
prior, SX17 shape library, SX18 test-intent demoter, SX19 compute/size DoS,
SX20 mutation-derived. See the session prompt §6 for each definition.
