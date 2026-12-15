# PREREGISTRATION AMENDMENT 10: Route L fixture build, pre-fund amount, and the secure twin with no hypothesis (approved by KhomDev on 2026-12-15 via the R6 instruction "if A9 didn't pre-register that case, write a short follow-up amendment, merge it first, then measure"; merged before any measurement it governs)

Amendment 9 assumed both SX08 twins could be built and that the secure twin would carry an `initialisation` hypothesis to refute. Neither holds. This file closes those gaps before any Route L run. Nothing below has been measured; no harness has been executed against either twin.

## A10.1 Fixture build (engineering)

The committed twins are scan fixtures, not buildable programs. `eval/tools/route_l_fixture_build.sh <scratch>` builds them in a scratch directory (never committed) with Solana CLI 2.1.21 `cargo-build-sbf`, `anchor-lang =0.31.1` (feature `init-if-needed`) and the committed lockfile `eval/tools/route_l_fixture.Cargo.lock`. The build copy differs from the committed source in exactly three ways, none in `create_pool` or in the insecure `CreatePool` struct:

1. `declare_id!`: the committed ids contain `0`, which is not base58. Each twin gets a fixed id, base58 of sha256("suspect-route-l/<fixture>").
2. `Grow` gains `system_program: Program<'info, System>` (Anchor 0.31 requires it beside a non-optional `realloc`).
3. Secure twin only: `<acct>.lamports == 0` is spelled `<acct>.to_account_info().lamports() == 0` (`Account<T>` has no `lamports` field). The intent of the guard is unchanged.

The committed fixtures and every scan snapshot stay as they are. Hypothesis ids do not depend on `declare_id!`.

Gate: realism-gate v1.6.0 (`cargo install --locked --git https://github.com/KhomDev/realism-gate --tag v1.6.0 realism-gate`). The runner is the one `suspect confirm` writes (litesvm =0.6.1, solana-sdk =2.2.1).

## A10.2 Pre-fund amount (replaces "1 lamport" in A9.2)

The runtime rejects a transfer that leaves a new account below rent exemption, so a 1-lamport pre-fund cannot be sent. The attack pre-funds the PDA with the rent-exempt minimum for a 0-byte account (`minimum_balance_for_rent_exemption(0)`), then calls the same init. A failure in harness setup (program load, airdrop or pre-fund) is `unconfirmed` / `inconclusive-effect`, never confirmed or refuted. The rest of the A9.2 table is unchanged.

## A10.3 The secure twin emits no `initialisation` hypothesis

`suspect scan --experimental` on `examples/sx08-lifecycle-fixed` emits no `initialisation` hypothesis (its `CreatePool` carries a lamports guard), so there is no id to pass to `suspect confirm`. A9.4 did not cover this. For the secure twin:

1. **Scan level (primary).** Recorded as `no addressable hypothesis`. This counts as *not confirmed*.
2. **Cross-run (fixture-only diagnostic).** The harness `suspect confirm` emits for the insecure twin's `initialisation` hypothesis (same entry `create_pool`, seed, account order and discriminator) is run unchanged except for the program id and `.so` path, which point at the secure twin's build. Its `control=` / `attack=` lines are classified with the A9.2 table as amended by A10.2 and with the same gate rule. This is done by `eval/tools/a10_route_l_fixtures.py`, never by `suspect` itself.

**Polarity (replaces the secure-twin half of A9.4 for this case).** Polarity holds iff the insecure twin is `confirmed` **and** the secure twin is not `confirmed` at both levels. A9.4's "secure twin must be refuted" is undefined without a hypothesis and is not used.

**D_fix** keeps denominator 2; the secure twin counts as decided iff its cross-run is `confirmed` or `refuted`.

## A10.4 Predictions (written before any run; A9.5 predictions stand and are scored as written)

- Insecure twin: `refuted` [Likely]. Anchor 0.31 `init` on a PDA that already holds lamports takes a transfer/allocate/assign path instead of `create_account`, so the attack init is expected to succeed. If so, polarity fails.
- Secure twin cross-run: `unconfirmed` / `control-failed` [Likely]. Anchor checks the raw `constraint` after `init` has funded the account, so the lamports guard is expected to reject the control call too.
- D_fix = 1/2 [Likely]. realism-gate passes the emitted harness [Likely].

## A10.5 Decision rules

A9.6 applies unchanged. In particular, if polarity fails (insecure twin not `confirmed`), no DEV confirm run is made in R6; D_dev, refutation share and confirmed-first recall@5 are reported **not measured (polarity failed)**. Any follow-up that changes SX08 generator or ranking behaviour is opened as a PR and held for review, not merged.

## A10.6 Commands

```
export PATH="$HOME/.local/share/solana/install/active_release/bin:$PATH"
export OPENSSL_LIB_DIR=/usr/lib/x86_64-linux-gnu OPENSSL_INCLUDE_DIR=/usr/include
eval/tools/route_l_fixture_build.sh <scratch>/fxbuild
python3 eval/tools/a10_route_l_fixtures.py --build <scratch>/fxbuild --suspect target/release/suspect --out eval/results/confirm-a10-fixtures-r6.json
```
