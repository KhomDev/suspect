# `suspect confirm`: sandbox design note (R6 Phase A2)

> **Status, 2026-12-22.** `suspect confirm` exists since #20 and covers a small part of this design: Route L for the
> `initialisation` mechanism only. What it does, what it was measured on and which rules below it does not enforce yet are
> in [limitations.md](limitations.md#what-suspect-confirm-does-today). The rest of this note is the design as written
> before that build, including the sentences that say nothing is built.

Status when written: **design only**. Nothing in this note had been
implemented, run or measured, and nothing here is a result. It is the contract the Phase B build
and its pre-registration (Amendment 6 A6.5, then a placeholder) must follow.

`confirm` never produces a verdict. It does not say "vulnerable", "bug" or a severity. `confirmed`
means exactly: *the experiment the hypothesis named produced the predicted effect in a local
sandbox.* It is an executed fact about one harness, not a finding about the program.

## 1. What A1 measured, and what it decides

A1 built and tested the 39 DEV units in public CI (pre-registration: Amendment 6 A6.3 and its A1
addendum, `eval/PREREGISTRATION_AMENDMENT_6_ADDENDUM_A1.md`).

| quantity | value |
|---|---|
| E = units where at least one test ran end to end | **13 / 39 = 33.3%**, Wilson 95% 20.6% to 49.0% |
| decision rule (A6.3) | E < 30% selects LiteSVM/Mollusk harnesses; E >= 30%, so **Phase B may use the repos' own tests where they run** |
| prediction (A6.3) | E between 20% and 45%: inside |
| public-benchmark units / deferred-live units | 29 / 10 |
| E_public (secondary, never used by the rule) | 13 / 29 = 44.8%, Wilson 95% 28.4% to 62.5% |
| built / tests passed (of 39) | 11 / 12 |
| grep census, for comparison | 17 yes, 9 no, 13 unknown |

The 16 public units that did not execute: 7 failed to build, 6 needed a Solana release the
installer no longer offers (1.8.1 to 1.14.10), 1 built but ran no test, and 2 have no row because
their CI job failed in the package-install step before the script ran (an infrastructure failure; the
addendum counts a missing row as not executed). The 10 deferred-live units are counted as not
executed by rule.

**Provenance of these numbers.** They come from CI run 48665921947 on branch `s/r6-a1-exec`
(head `cc9057d`), artifact `c0-exec-r6`. `eval/results/c0-exec-r6.json` is committed (#8); `python3 eval/tools/a1_exec.py aggregate --rows <rows> --out
eval/results/c0-exec-r6.json` over the run's `a1-row-*` artifacts reproduces it.

What the decision means for the design:

- E >= 30% lets `confirm` prefer **Route R**, the repo's own passing test (section 4.1), on the units
  that ran. It does not make Route R general. 26 of 39 units ran no test, and the A1 toolchain
  failures mean 13/39 is a lower bound on what these repos' own tests can do.
- **Route L**, a LiteSVM or Mollusk harness built from the IDL and the program binary (section 4.2),
  stays in the design for units with no runnable test and for the fixtures. It was the rule's
  alternative; it is not retired.
- Solidity/Foundry is out of scope for R6. The EVM corpus is empty. The same sandbox rules apply when it is added.

## 2. Where confirmation may run

This is the location rule from Amendment 6 A6.1, restated as a design constraint. It is law for `confirm`.

| the target is | may run in | never |
|---|---|---|
| a public benchmark bug (bug, fix commit and report already public), a fixture, or a MAP-PUBLIC program | **public CI runners**, WSL, or the operator's PC | |
| a live or private target (an ongoing bounty or engagement, or any private code) | **WSL or the operator's own machine only** | any public runner; committing its inputs, logs, harnesses or results |
| a target whose status is unclear | treated as live | |

Consequences for the design:

1. **Fail closed.** `confirm` takes the location it runs in (`--location public-ci` or `--location local`).
   In `public-ci` mode it refuses to start unless the unit appears in a committed allow-list as
   public-benchmark, fixture or MAP-PUBLIC. An unknown unit is refused, because unclear means live.
   The refusal is a recorded `unconfirmed` with reason `location-refused`, never a silent skip.
2. **Live runs leave no trace in the repo.** Hypotheses, harnesses, transaction logs and results for a live
   target go to the operator's private leads folder (outside this repository) and are never committed,
   pushed or quoted in a doc. Only public, fixed bugs appear in the repo.
3. **A1 applied the same rule.** Of the 39 DEV units, 10 were classified live and deferred; they were not
   built in CI. Whether to build and confirm them in WSL is an open owner decision (section 9).
4. `confirm` copies the target tree and works on the copy. It never writes inside the target tree and
   never changes its git state.
5. No network. The sandbox opens no connection to a live cluster. A harness that references a non-local RPC
   endpoint is rejected by the harness gate (section 6).

## 3. From a hypothesis to an executable check

Input: a hypothesis id and a program directory (`suspect confirm <hypothesis-id> --program <dir>`). A
hypothesis already names an entry point, a mechanism and an attacker capability (`suspect falsify` reads the
same fields today). `confirm` adds an executed step; it does not reinterpret the hypothesis.

```
hypothesis -> experiment spec -> harness (written to disk) -> control run -> attack run
           -> harness gate (realism-gate check) -> record: confirmed | refuted | unconfirmed
```

1. **Experiment spec.** A small, deterministic structure derived from the hypothesis: the instruction under
   test, the one account (or one argument) the hypothesis says is not bound, the attacker-controlled
   replacement, and the predicted effect (a named balance change, a named state field change, or
   success of an instruction that should have been rejected). If the effect cannot be stated as an assertion on
   observable state, the hypothesis is `unconfirmed: no-checkable-effect`. A hypothesis is never reworded to fit.
2. **Harness on disk.** The harness is always a file the operator can read and re-run. No in-memory-only experiment.
3. **Control first.** The honest path (all accounts as the program expects) must succeed and produce the baseline
   that the effect is measured against. A failed control is `unconfirmed: control-failed`, not `refuted`.
4. **Attack run.** Same setup, one change: the substitution the spec names, sent by a separate attacker key.
5. **Harness gate.** `realism-gate check` runs on the harness (section 6). A `confirmed` is allowed only if it passes.
6. **Record.** Status, reason, harness hash, toolchain, transaction log and state delta (section 7).

Mechanism classes the first build targets are the account-relation classes the generators already name
(missing binding of a signer, owner, seeds or mint constraint: SX01, SX02, SX21, SX22) and arithmetic direction
(SX07, a property check with no program build). Classes with no generator stay out of scope.

## 4. The two routes

### 4.1 Route R: the repo's own test, one account substituted

Only for units A1 found runnable (`tests_run = true`).

1. Find a **passing project test** that calls the hypothesised instruction (by IDL or instruction name).
2. Copy the test (and the tree) into a scratch directory. Re-run it with **one** account replaced by an
   attacker-controlled look-alike, as the hypothesis's inversion specifies (same data layout with an attacker
   key or owner, or a different mint or authority).
3. `confirmed`: the instruction still succeeds and the named effect happens. `refuted`: it fails with a
   constraint or ownership error (the error code is recorded). Anything else: `unconfirmed`, with the reason.

Limits that follow from A1: the toolchain is whatever the unit pins (Solana releases that the installer no
longer offers make a unit unrunnable), runs take minutes, and a unit whose test passes but never calls the
instruction is `unconfirmed: no-suitable-test`. Route R inherits the repo test's own setup, so the harness gate
must also look at what that setup does (section 6).

### 4.2 Route L: LiteSVM or Mollusk from the IDL and program binary

For units with no runnable own test, and for fixtures. `confirm` generates a Rust harness that loads the
program binary built at the pinned commit, builds accounts with the program's own initialisation
instructions where they exist, and sends the control and attack transactions. LiteSVM is the default;
Mollusk is for single-instruction checks. Build and execution run where they work: CI Linux runners or WSL. The
Windows host here has no MSVC linker and cannot build Solana programs. The program binary comes from
`cargo build-sbf` (A1 shows which units that works for); a unit that does not build is
`unconfirmed: build-failed`.

## 5. What the experiment may set up, and may never do

The line that matters is the **attack path**: everything from the first transaction the attacker key signs through
the assertion of the effect. Before it is **setup**: building the world the program expects.

**May set up** (setup only, and always recorded in the ledger of section 7):

- Deploy the program under test at the pinned commit; deploy the standard programs it calls (system, SPL token,
  associated token) as the harness provides them.
- Create mints, token accounts and the program's own state by sending the program's **own initialisation
  instructions**, signed by whoever the program requires. A privileged signer used here is setup and is
  recorded as such.
- Fund wallets with lamports (an airdrop to the attacker, victim and payer wallets). Mint test tokens to
  user wallets through the mint authority the harness created for a mint it created itself.
- Write an account directly only when it is a **fixture the program itself would initialise** and an
  initialisation instruction of the program also exists (the realism-gate labelling rubric treats this as not a finding).
  The write is recorded with the reason.
- Set the clock or slot only when the hypothesis names a time precondition. The value is recorded.

**May never do:**

- **Privileged writes the program could not make.** No direct write to an account owned by the program under test,
  and no balance or data injection into a protocol-owned token account, on or before the attack path, except the
  fixture case above. This is the analogue of `vm.store` and `deal()` (RG04, RG06).
- **Account-data pokes on the attack path.** The attack is a transaction the program processes. The attacker
  never edits account data, owner, lamports or the executable flag to create the condition the hypothesis
  claims the program fails to check.
- **Granting the attacker privilege.** The attacker key is fresh. It is never the deployer, the payer, an admin or
  authority, a signer of a PDA, or the holder of a role field the harness set (RG01, RG02, RG03). Taking the role
  *through the bug* is the exploit, not a grant.
- **Replacing code or inventing results.** No replacing a dependency's program, no mocked or stubbed CPI results,
  no upgrading the program under test (RG05, RG07).
- **Skipping checks.** No bypassing signature verification, no unsigned-as-signed accounts, no disabling the runtime's account checks.
- **Weak assertions.** A test that asserts nothing, an assertion that cannot fail, a gain with no before-value,
  or a revert as the only evidence is not an experiment (RG08, RG09, RG10, RG18).
- **Implausible amounts.** No amounts above the realism-gate bounds, and no profit that ignores a fee the
  test measures (RG15, RG16).
- **Touching the outside.** No live cluster, no network, no write into the target tree, no use of a live program's accounts.

A harness that needs any item on the second list is not run. The status is `unconfirmed: needs-privileged-setup`,
with the exact item named. Declining to confirm is correct; manufacturing the condition is not.

## 6. realism-gate's rules applied to generated harnesses

suspect writes the harness, so it can satisfy the rules by construction and then check that it did. Both are
required: construction (the generator cannot emit the pattern) and the gate (`realism-gate check` on the
file on disk). The gate reads source text and does not run it.

| rule | what it flags | how the generator complies |
|---|---|---|
| RG01 attacker-holds-privilege | harness grants the attacker a role | the attacker key is fresh and given no role, authority or field value |
| RG02 privileged-step-in-exploit | exploit pranks as a role or protocol contract | the attack transaction is signed by the attacker key only |
| RG03 deployer-is-attacker | deployer or payer used as the attacker | separate deployer, payer and attacker keys |
| RG04 storage-write | direct write into a program-owned account | no `set_account` on program-owned accounts on the attack path (section 5) |
| RG05 code-replacement | a dependency replaced | only the real program binaries are loaded |
| RG06 balance-injection | protocol balance written directly | tokens reach protocol accounts only through instructions |
| RG07 mocked-call | invented return value | not applicable to Solana harnesses; no mocks emitted |
| RG08, RG09, RG18 | no assertion, tautology, revert-only | the effect is an assertion on balances or fields, compared with the control |
| RG10 no-baseline | gain with no before-value | the control run records the before-value; reads precede the attack |
| RG11 unpinned-fork | fork without a block | no forks; local programs only |
| RG12-RG14 | `realism.yaml` boundaries | a `realism.yaml` is written next to the harness and declares the attacker |
| RG15-RG17 | profit ignoring cost, implausible amounts, unevidenced setup | amounts come from the control; setup instructions are the program's own and are listed |
| RG19 setup-hides-storage-write | privileged setup next to a storage write | the setup ledger lists both; any privileged setup next to a write is `needs-privileged-setup` |
| RG20 missing-citation | cited path or function absent at the commit | `claims.yaml` cites only what exists at the pinned commit, checked with `--target --target-commit` |

**The gate requirement.** The prompt says a harness "passes `realism-gate check` with no harness-only
finding before a `confirmed` is allowed". "Harness-only finding" is not defined there. This note proposes
the definition below, to be fixed in the Phase B pre-registration before the first run (owner decision, section 9):

- no `error` or `warn` finding from RG01-RG07 or RG19, anywhere in the generated harness;
- no `error` finding from any other rule;
- `note` findings are recorded in the result and do not block.

**Limits of the gate, stated now.**

- realism-gate's own measurement on Solana PoCs shows its identity rules (RG01, RG02, RG04, RG06) are mostly
  wrong on exploit PoCs: it reads 1 of 12 judged contest PoCs, and 72 of 82 exploit-by-construction ones. For a
  harness suspect itself generated, the situation is different (the shape is known), but **passing the gate is
  necessary, not sufficient**.
- Mollusk tests build every account by design, and their account lists are not read for RG04 or RG06. For a Mollusk
  harness the generator's own setup ledger (section 7) is the check, and it is audited by a suspect-side lint
  that rejects any account written outside a declared initialisation.
- The tool never runs the harness; `confirm` does. The gate checks the file, not the run.
- The L19 human labels cover **realism-gate only**, not suspect hypotheses (A6.4). They can support statements
  about the gate and about the rule that a `confirmed` harness passes it. They are never `confirmed`-precision labels.

## 7. What `confirm` records

Per hypothesis, written next to the run (never inside the target tree):

- `status`: `confirmed`, `refuted` or `unconfirmed`, and for `unconfirmed` exactly one reason:
  `no-suitable-test`, `build-failed`, `toolchain-unavailable`, `control-failed`, `no-checkable-effect`,
  `needs-privileged-setup`, `harness-gate-failed`, `timeout`, `inconclusive-effect`, `location-refused`.
- `method` (`route-r` or `route-l`), `test` (the source test, for Route R), `observed` (the assertion result),
  `error_code` (for `refuted`).
- The **transaction log** (each transaction's instructions, signers, program logs, result) and the **state delta**
  (the accounts that changed between control and attack, before and after).
- The **setup ledger**: every account written, every privileged signer used, every sysvar set, each with its reason.
- Toolchain (Rust, Solana, Anchor), harness file hash, `realism-gate` version and result, wall time, location mode.
- A statement that the result is an executed fact about one harness. No severity, no exploitability, no "vulnerable".

Meaning of the statuses:

- `confirmed`: the control passed, the attack produced the named effect that differs from the control, and the gate passed.
- `refuted`: the control passed and the attack was rejected by a program constraint or ownership check. It means this
  harness did not reproduce the effect. It is **not** a claim that the program is safe.
- `unconfirmed`: everything else, always with a reason.

Ranking: `confirmed` first, `unconfirmed` next, `refuted` in a separate list. `falsify --emit` writes the confirmed harness as
the PoC skeleton that realism-gate then checks (the existing hand-off in `docs/pipeline.md`; today that skeleton is
text with `todo!()` bodies and is not compiled here).

## 8. Targets and what A1 changes about measuring them

The prompt's Phase B targets are **proposed**, not pre-registered (A6.5 is a placeholder):

- Confirmation reaches `confirmed` or `refuted` on at least 30% of the DEV units A1 found runnable. A1 found 13 runnable
  units, all public; the denominator is therefore 13 unless the owner decides to run the deferred-live units in WSL.
  At n = 13 the interval is wide; a stratum with n < 5 is reported as a count.
- Two-reader precision of `confirmed` results at least 80%, with at least one human reader. Amendment 6 A6.4 says no
  new human reader is contacted in R6, so this is reported as **not measured**, never met. Two AI readers do not satisfy it.
- Measure the point of it: with `--experimental` generators plus `confirm`, how many of the K=25 hypotheses per
  DEV unit are refuted, and does ranking `confirmed` first move recall@5 against B1. Both need the runnable set and a
  pre-registered prediction first.

Roles still bind. `confirm` runs on DEV, TUNE and PLANT-TUNE data while building. V1, V2, FINAL, GATE and PLANT-TEST are
opened only by a frozen binary under a committed freeze.

## 9. Not done, and decisions needed

Not done: everything in this note is unbuilt and unmeasured. `confirm` has no code, no pre-registration, no
fixture twins (an insecure and a secure version of a fixture, to show confirm and refute), and no run.

Owner decisions this note depends on:

1. **Deferred-live units.** Build and confirm the 10 deferred-live units in WSL or on the operator's PC (inputs and results
   private, never committed), or leave them not executed. This changes the Phase B denominator.
2. **Definition of "harness-only finding"** (section 6), to be written into the Phase B amendment before the first run.
3. **The A1 result file.** Done: committed in #8.
4. **The 2 infrastructure-failed A1 units.** Rerun them or leave them as not executed. The decision rule does not depend on
   them: a rerun can only raise E (to at most 15/39 = 38.5%), so the rule stays on the same side.
5. **Human reader for `confirmed` precision.** None is available in R6 under A6.4, so the target stays not measured.
6. **Pinned toolchains.** Several units pin a Solana release the official installer no longer serves. Phase B can
   skip them (smaller denominator), or the build can fetch a pinned release from source.
