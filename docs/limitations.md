# Limitations

What `suspect` 1.0 does not do, or does badly. Measured error rates are in the [README](../README.md#measured-accuracy).

## Support

| Frontend | State |
|---|---|
| Anchor | supported; the only one with measured accuracy |
| Native Solana, Pinocchio, Solidity (Foundry), Vyper (Moccasin, Titanoboa), Move (Sui, Aptos), CosmWasm | experimental. An older and simpler engine reads them. It does not say on which paths a check runs, so a check that only some calls reach is printed like one that always runs. No accuracy was measured in this version. |
| `scan`, `explain`, `falsify`, `confirm`, `card`, `coverage` | frozen, hidden from `--help`, experimental. The hypotheses did worse than a plain checklist ([benchmark](benchmark.md)). |

An Anchor crate that also has a native `entrypoint!` is read as an Anchor program. Its native instructions go through the
experimental engine.

## What no source reader can see

- Deployed state: stored settings, live oracle accounts, the upgrade authority, the hash of the deployed program.
- The client, and which accounts it passes.
- Whether a difference is intended.

## What the map does not follow in Anchor programs

Each of these is listed as `not followed` with its place, and an account it may concern gets the status `unknown` instead of
"no check found":

- bodies in other crates, also crates of the same workspace that lie outside the directory you pass;
- trait objects, generic calls and any method for which the files hold several bodies of that name;
- instructions and accounts that a macro generates;
- what happens to accounts taken from `remaining_accounts`; they have no name, so they are never in the list of accounts;
- checks written in a form the engine does not read, for example a key that is hashed or packed before it is compared;
- calls deeper than 16 levels, a function that calls itself more than twice, and an instruction that needs more than
  400,000 steps.

## What the map says less about than you may expect

- **Checks in called programs** are known only for the calls in `data/cpi_contracts.json` (SPL Token, Token-2022, the system program, associated token accounts, token metadata). For any
  other call the map says that the account is passed on, not what happens to it.
- **"Only its type is checked"** means any account of that type is accepted. That is often right, for example for the
  recipient of a payment.
- **A test that only picks a branch** (`if a.key() == b { return Ok(()) }`) is listed as `compared`, not as a check.
- **`sometimes: <condition>`** quotes the condition from the source and shortens nothing in JSON. It does not say whether
  the condition can be reached.
- **Disagreements** cover one shape: a stored field that some instructions always compare with an account, a field or a
  constant, and that another instruction, which takes the same state type as `mut`, does not. Two accounts of one state type
  in one instruction are looked at one by one. Relations that fewer than half of the comparable instructions enforce are
  only in the JSON output, under `minority_relations`.
- **`no signer`** is printed when tokens or lamports move, or another program is called that may move them, and nobody has
  to sign. Many instructions are meant to be callable by anyone.
- **Amounts, times, arithmetic and ordering** are printed as conditions when they reject a call. Nothing is said about
  whether they are right.

## What the diff does not show

- A change to a condition that limits only amounts, times or flags.
- A changed condition around a check, unless the check stops or starts to run on every path.
- A new account that is already tied to something.
- Checks on accounts from `remaining_accounts`.
- Which of two similar instructions was renamed, when several fit. Renames that it matched are listed in the output.

On 72 real commits that did change a check, the diff was silent on 28. Most of those changed only amounts or times
(`eval/v1/g5_control.json`).

## Repository checks

The fuzz targets run weekly in CI, not on Windows. The recall corpora under `eval/` belong to the frozen generators; their
V1, V2 and FINAL splits were never opened, so no recall number is claimed.
