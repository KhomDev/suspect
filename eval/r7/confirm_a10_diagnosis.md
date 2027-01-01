# confirm A10 polarity diagnosis (Linux rerun, baseline 3a81a32)

Scope: diagnose the Amendment 10 Route L fixture polarity failure. src/confirm.rs was read and not edited. Fixtures were built into /workspace/suspect-r7/corpora/a10/fxbuild, outside git.

## Reproduction

Commands (from the research worktree):

    export PATH="$HOME/.local/share/solana/install/active_release/bin:$PATH"
    eval/tools/route_l_fixture_build.sh /workspace/suspect-r7/corpora/a10/fxbuild
    python3 eval/tools/a10_route_l_fixtures.py --build /workspace/suspect-r7/corpora/a10/fxbuild --suspect /workspace/suspect-r7/baseline-suspect --out /workspace/suspect-r7/corpora/a10/confirm-a10-rerun.json

The build script printed a platform-tools extraction error (bzip2 is not installed), but both pool.so files were produced and loaded. The rerun matches eval/results/confirm-a10-fixtures-r6.json exactly [Certain]:

| Twin | control | attack | status |
|---|---|---|---|
| insecure (examples/sx08-lifecycle) | ok | ok | refuted |
| secure (examples/sx08-lifecycle-fixed), cross-run of the insecure harness | err:InstructionError(0, Custom(2003)) | err:InstructionError(0, Custom(2003)) | unconfirmed / control-failed |

polarity_holds = false, D_fix = 1/2.

## What the harness does

src/confirm.rs render_initialisation_harness builds one instruction, create_pool, with accounts [pool PDA (seeds = [b"pool"]), payer signer, authority signer, system program]. run_once(prefund=false) is the control. run_once(prefund=true) is the attack: the payer first transfers minimum_balance_for_rent_exemption(0) lamports to the PDA (A10.2), then sends the same create_pool.

interpret_initialisation classifies, after the control check:
- attack ok, or attack error text containing "lamport" or "Constraint" -> refuted
- any other attack err -> confirmed

So the rule treats "the pre-funded init succeeded" as refutation and "the pre-funded init failed with an error that is not a constraint error" as confirmation.

## Mechanism 1: insecure twin refuted

Probe of the insecure harness with program logs and PDA state (scratch copy under /workspace/suspect-r7/corpora/a10/probe/insecure):

- control: PDA absent before the call; one System Program CPI; success. PDA after: 1,169,280 lamports, 40 bytes, owned by the program.
- attack: PDA before the call holds 890,880 lamports, 0 bytes, owned by the System Program. Three System Program CPIs (transfer the shortfall, allocate, assign); success. PDA after: 1,169,280 lamports, 40 bytes, owned by the program, discriminator written.

The pre-funded init succeeds and writes the pool. That is the pre-funding behaviour SX08 describes, yet attack=ok is classified refuted. The insecure twin is refuted because the classifier reads a successful attack init as evidence against the hypothesis, while for this mechanism a successful attack init is the effect the hypothesis predicts [Certain from the logs and the classifier code].

## Mechanism 2: secure twin control-failed

The secure CreatePool adds constraint = pool.lamports == 0, built as pool.to_account_info().lamports() == 0 (A10.1 item 3).

- control: PDA absent before the call. Log: System Program CPI success, then "AnchorError caused by account: pool. Error Code: ConstraintRaw. Error Number: 2003". PDA after the error: absent (rolled back).
- attack: PDA before holds 890,880 lamports, 0 bytes, System Program owned. Three System Program CPIs succeed, then the same ConstraintRaw 2003. PDA after the error: still 890,880 lamports, 0 bytes, System Program owned.

Anchor evaluates a raw constraint after init has created and funded the account, so pool.lamports() is the rent-exempt balance of the new account (1,169,280) even on a fresh control init. The guard pool.lamports() == 0 is therefore false on every call, including the legitimate first init. The control fails, and interpret_initialisation returns unconfirmed / control-failed before looking at the attack [Certain].

This matches the A10.4 prediction for the secure twin.

## Do pre-init lamports or pre-init account state separate the twins?

Observed pre-instruction PDA state is identical across twins:

| Path | PDA before create_pool |
|---|---|
| control, both twins | absent (no account, 0 lamports) |
| attack, both twins | 890,880 lamports, 0 data bytes, owner System Program |

So pre-init lamports separate the control path from the attack path, and they do not separate the insecure twin from the secure twin: both twins see the same pre-init state. What separates the twins is the program's response, and the secure twin's response does not separate control from attack either, because its guard rejects both.

A guard that separated them would have to observe the account before Anchor's init funds it. As written, the post-init lamports constraint cannot do that. Two consequences for any confirm change, neither implemented here:

1. The secure twin as built is not a working fix: its own control init fails with ConstraintRaw 2003. A secure twin needs a check that runs before init, or a different condition (for example rejecting an already-funded, system-owned PDA before creation, if Anchor exposes that point), otherwise no harness can show control=ok on it.
2. The classifier maps attack=ok to refuted. For initialisation pre-funding, attack=ok means the pre-funded init went through. Until that mapping is reconsidered, an insecure twin whose pre-funded init succeeds will keep being refuted. Changing it is a behaviour change to src/confirm.rs and needs its own preregistration.

Also note the secure attack error contains "ConstraintRaw", and the classifier treats attack text containing "Constraint" as refuted. Here the control check fires first, so that branch is not reached, but a secure twin whose control passed and whose attack failed with ConstraintRaw would be scored refuted rather than confirmed.

## Not verified

- The exact Anchor 0.31.1 generated code order (init, then constraints) was inferred from the logs: the System Program CPI completes before ConstraintRaw. The generated code was not read [Likely].
- No DEV confirm run was made; A10.5 forbids it while polarity fails.
