# Limitations

What `suspect` 1.0 does not do, or does badly. Measured error rates are in the [README](../README.md#measured-accuracy).

## Support

| Frontend | State |
|---|---|
| Anchor | supported; the only one with measured accuracy |
| Native Solana, Pinocchio, Solidity (Foundry), Vyper (Moccasin, Titanoboa), Move (Sui, Aptos), CosmWasm | behind `--features experimental` (off by default). An older and simpler engine reads them. It does not say on which paths a check runs, so a check that only some calls reach is printed like one that always runs. No accuracy was measured in this version. |
| `scan`, `explain`, `falsify`, `confirm`, `card`, `coverage` | behind `--features experimental` (off by default); frozen and hidden from `--help`. The hypotheses did worse than a plain checklist ([benchmark](benchmark.md)). |

An Anchor crate that also has a native `entrypoint!` is read as an Anchor program. In the default build, the native part is
not read and is reported as a warning and unresolved note; rebuild with `--features experimental` to read it through the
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
- a module whose file is not in the directory you pass, and a macro that may declare instructions or accounts: one inside the
  `#[program]` module, or one with `program`, `account`, `Accounts` or `Context` in its input. What another macro declares is
  listed where an instruction uses it;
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
- **`sometimes: <condition>`** is put together from the branches, matches and early returns on the way to the check. It does not
  say whether the condition can be reached: a list that another check forces to be empty, or a counter in an account that was
  created a moment before, can make it impossible. Some are given without their content, in JSON too: "on some paths only", "no other
  branch passes its own checks", "no earlier pattern matches x", conditions over 400 characters and other texts over 2,000.
  Such a text is printed as "an expression too long to print" with a number that stays the same while the text does.
- **Raw account bytes** are printed with the place they are read from (`x.data[0]`, `x.data[8..40]`), and the comparison is also
  listed as not followed, because the tool does not know which field those bytes are.
- **Disagreements** cover one shape: a stored field that some instructions always compare with an account, a field or a
  constant, and that another instruction, which takes the same state type as `mut`, does not. Two accounts of one state type
  in one instruction are looked at one by one. Relations that fewer than half of the comparable instructions enforce are
  only in the JSON output, under `minority_relations`.
- **`no signer`** is printed when tokens or lamports move, or another program is called that may move them, and nobody has
  to sign. Many instructions are meant to be callable by anyone.
- **The target of `close = ..`** can be listed with "no check was found" although Anchor itself refuses one value for it: the
  account that is being closed. The attribute says nothing else about who receives the rent.
- **Amounts, times, arithmetic and ordering** are printed as conditions when they reject a call. Nothing is said about
  whether they are right.

## What the diff does not show

- A change to a condition that limits only amounts, times or flags. An equality between values of two different accounts is
  compared; a `<`, `>` or `!=` between them is not.
- A removed check that an account is still empty, such as `constraint = x.try_borrow_data()?[..8] == [0u8; 8]`. The map lists it; the
  diff does not, because neither side is a key or a value of a second account. Without it, an account that is already in use may be
  set up again, so look for it by hand.
- A changed condition around a check, unless the check stops or starts to run on every path. So when two branches make the same
  check and one of them loses it, nothing is listed.
- A new account that is already tied to something.
- A new check on an account from `remaining_accounts`. A removed one is listed only when it compares a key.
- A removed comparison with a key that the tool does not recognise as one. It knows `x.key()`, `X::ID` and a name that the source
  declares with the type `Pubkey`.
- Which of two similar instructions was renamed, when several fit. Renames that it matched are listed in the output.

On 72 real commits that a reader said change access, the diff was silent on 26 (`eval/v1/g5_control.json`). By the reader's notes,
about ten of those changed only amounts, times or counts. The others changed what this section lists, or something that is not a
check, such as the accounts passed to another program.

108 `require_keys_eq!` statements were deleted one at a time from 32 real programs, and the diff listed 98. Of the other ten, nine
were at places that are not in the map either, and one was the case with two branches above. Of 97 deleted `require_gt!` and
`require_gte!` statements it listed one, which compares two keys (`eval/v1/delete_checks_result.json`).

## What `SUSPECT_MCP_ROOT` does not stop

Before a repository is read, the server follows its git folder, every link in it and every alternate object store, also alternates of
alternates. If one of them leads outside the directory or cannot be opened, the repository is refused. So is an alternate that is
written in quotes, or with `..` after a folder name. Links in `hooks`, `lfs` and `modules` are allowed, because a diff does not read
them. `GIT_DIR`, `GIT_COMMON_DIR`, `GIT_OBJECT_DIRECTORY` and `GIT_ALTERNATE_OBJECT_DIRECTORIES` are not passed on to git.

It is a check of paths, not a sandbox. It does not stop:

- A program that changes the files between the check and the read.
- A hard link, or a folder that is mounted inside the directory. Both look like ordinary files there.
- Git reading its own configuration, which can lie outside the directory, and files that this configuration includes.

To keep the server away from other files for certain, run it as a user that cannot read them.

## Repository checks

The fuzz targets run weekly in CI, not on Windows. The recall corpora under `eval/` belong to the frozen generators; their
V1, V2 and FINAL splits were never opened, so no recall number is claimed.
