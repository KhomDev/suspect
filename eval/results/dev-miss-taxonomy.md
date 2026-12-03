# DEV miss taxonomy and the shape-level ceiling (R3, Amendment 3 A3.4)

DEV only. In-sample by rule (base prompt §0.3). This file is not a recall
number and never enters the §11 verdict.

Every DEV unit in `recall-sol-v1` (3) and `recall-sol-v2` (8) is listed with the
reason it is missed, confirmed from the code and the IR at the R3 binary
(`31203ae`), not from the R2 review's first pass. Kinds:

- `frontend` — the IR cannot see the code;
- `no-generator` — no implemented generator expresses this shape;
- `rule-too-strict` — a generator expresses the shape but a filter suppresses it;
- `rank` — emitted, but beyond K = 25;
- `gt-unmapped` — the GT span maps to no resolved instruction;
- `unsupported` — the framework is not implemented.

| unit | mechanism | status at K=25 | reason | evidence |
|---|---|---|---|---|
| `sol-ghsa-metaplex-3` | signer-missing | miss | `unsupported` | framework is `solana-native`; the native frontend is not implemented (B4 not done), so every cell is "not examined" and Amendment 1 M1.3 counts it as a miss |
| `sol-sherlock-orderly-1` | account-relation-unchecked | miss | `no-generator` | body resolves (13 accounts, 2 sinks). The bug is a wrong value in a dedupe/nonce record (`vault_authority.deposit_nonce` is read and written; `VaultAuthority` has no authority field and no `has_one`). No constraint is missing, so SX01 (cross-instruction relation diff) and SX02 (role baseline) cannot express it |
| `sol-sherlock-orderly-4` | access-control | miss | `rule-too-strict` | `set_rate_limit` has `admin: Signer` with no constraint, `peer` writable with only `seeds`, and `oapp_config` (read-only, `has_one`) carries the stored authority. SX02 rule (c) fires only for a **writable, touched** state account with an authority-named field; this shape binds a signer to nothing and reads the authority from a read-only config, so the filter suppresses it |
| `sol-arena-franksol-140` | rounding-precision | miss (7 hypotheses) | `no-generator` | the rounding site `sol_to_franksol` is in the IR as an arithmetic site (`utils.rs`); SX07 (rounding direction) is not implemented. The 7 hypotheses are SX02/SX06 elsewhere in the same tree |
| `sol-arena-franksol-141` | account-mutability | miss (7 hypotheses) | `no-generator` | the shape is "an account the program writes, or passes as writable to a CPI, is missing `mut`"; SX22 is not implemented. The vocabulary extension `account-mutability` exists since `cc7b391` but no generator emits it |
| `sol-arena-franksol-150` | initialisation | **gt-unmapped** | `frontend` | the accounts of `Initialize` resolve (9 accounts, both programs), but the body does not: the wrapper calls `instructions::initialize::handler` and the tree holds several programs with a function of that qualified name, so resolution returns `Unknown("ambiguous crate call")` and records no handler span in `initialize.rs`. The GT span therefore maps to no instruction — R2-D5 is **not** fixed by B1, it changed cause from "context unresolved" to "ambiguous handler name in a multi-program tree" |
| `sol-arena-franksol-162` | account-owner-unchecked | **hit at rank 3** | — | `withdraw` passes `destination_vault: UncheckedAccount` with only `mut` on a path with value sinks. SX02 rule (a2) (new in R3) fires at `withdraw` and the mechanism matches exactly |
| `sol-pashov-pumpscience-h03` | access-control (freeze authority not revoked in `create_pool`) | counted as a hit | `no-generator` | the hit is a **mechanism-mapping coincidence**: an SX02 `account-owner-unchecked` item on `create_pool` maps to `access-control` through `vocab/mechanisms.yaml`, which is the unit's class. It does not describe the root cause (a missing `set_authority` on the mint/freeze authority where sibling migration paths revoke it). SX21 is not implemented |
| `sol-c4-pumpscience-m03` | accounting-desync (`calculate_fee` formula) | miss (28 hypotheses) | `no-generator` | the site is a pure-math fee formula in `curve.rs`; SX06 (co-update deviation) has no write-set rule for it and nothing else expresses arithmetic formulas |
| `sol-sec3-helium-m51` | account-relation-unchecked (wrong key stored in a dedupe set) | miss (9 hypotheses) | `no-generator` | `resolve_vote_weight` writes a derived value into a record; no constraint is missing and no relation is declared, so SX01's declared-relation candidates and SX02's role rules cannot express it |
| `sol-sec3-helium-m61` | stale-state | miss (9 hypotheses) | `no-generator` | `stale-state` exists in the vocabulary but no generator emits it. R2-D4 also says this unit is **Low** severity and must not be a primary unit; it is counted here because the inventory still carries it |

## Shape-level ceiling (replaces the class-level 63.6%)

A unit counts toward the ceiling only when the **shape of the code** is one an
implemented generator's rule can emit — not merely when the mechanism class
matches. Implemented generators: SX01, SX02 (three rules), SX06.

| expressible? | units | n |
|---|---|---|
| yes, and hit | `arena-franksol-162` | 1 |
| yes, not hit | none | 0 |
| no | metaplex-3, orderly-1, orderly-4, franksol-140, franksol-141, franksol-150, pumpscience-h03, pumpscience-m03, helium-m51, helium-m61 | 10 |

**Shape-level ceiling: 1/11 = 9.1%** (Wilson 95%: n<5 — counts only). The
class-level figure of 63.6% (7 of 11 whose mechanism class some generator can
name) was misleading: six of the seven carry shapes no implemented rule can
express, and the seventh (`h03`) is only "covered" through a vocabulary mapping.

## What this implies

Reaching the §11 recall target needs generators for shapes, not more vocabulary:
authority-lifecycle and privileged-state omission (SX21, `h03`), rounding
direction (SX07, `fransol-140`), account mutability (SX22, `fransol-141`),
lifecycle/init squatting (SX08, `fransol-150`), and a rule that binds a signer to
a read-only config authority (orderly-4). Two units (`orderly-1`,
`helium-m51`) are semantic and no constraint-diff generator will ever express
them; they belong in the honest ceiling as unreachable by this approach.

The DEV set is also small (n=11) and four units share one FrankSol tree, so one
tree's resolution quality moves four units at once. That is a property of the
data, not of the tool, and it is why the same tree's `handler` ambiguity costs
four units in this table.
