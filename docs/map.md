# `suspect map`: the account-constraint map

`suspect map <target> [--json] [--framework auto|anchor|native|pinocchio|solidity]`

The map is the product; the generators are experimental. What was measured is
in the README. The map is not the hypothesis generator: it reports what the IR
resolved, and nothing beyond it.

## What it prints, per instruction

1. **Every account**, its kind and writability (`Account<Vault>`, `Signer`,
   `UncheckedAccount`, `TokenAccount`, `Program<Token>`, `Sysvar<Clock>`, ...).
2. **The constraints and guards bound to it**, each with its span and where it
   was enforced:
   - `attribute` — an `#[account(...)]` constraint;
   - `handler` — a check in the instruction function body;
   - `helper` — a check in a resolved callee body;
   - `cpi-callee` — a check the called program enforces, from the committed
     callee table `data/cpi_contracts.json`; the span is the call site
     (`src/map.rs`, `tests/cpi_callee.rs`).

   A check is listed even when some successful calls skip it, for example after
   an earlier `return Ok(())` or inside an `if`. The map does not mark such a
   check. See "How a check is read" in `limitations.md`.
3. **The accounts with no binding to anything**: no own check, no relation, and
   no implicit framework check (a typed account's owner + discriminator, a
   signer, a token account or a sysvar are implicit checks and are not listed as
   "unbound"). An account whose key or owner is compared with anything, also a
   constant, is not listed. `Program<..>` and `SystemAccount` accounts are
   listed, although Anchor checks a program's address and a system account's
   owner.
4. **An instruction that moves value and has no signer**: one `no signer:` line
   when the instruction moves tokens or lamports and no account is declared or
   checked as a signer. A generic `invoke` gets different words, because the map
   does not read what it does. It is a fact, not a finding: many instructions
   are meant to be callable by anyone. See "What the signer line cannot see".
5. **The cross-instruction disagreements**: for each state type and relation,
   which instructions enforce it and which writers of the same state type do
   not. The sentence is fixed — *"your code disagrees with itself here"* — and
   both sides are named. It is not a finding, and it carries no grade. An
   instruction counts as enforcing a relation even when some calls skip the check.
6. **The coverage map**: "N of M cells read; H of M hypothesised over" ("read" means the instruction body was resolved and the map states what it checks; "hypothesised over" means a generator ran on that cell; the map runs no generator), with the reason per row.

## Output contract

- JSON conforms to `schemas/suspect.map.v1.schema.json` (`suspect.map/v1`).
- Text is the default; `--json` is the machine form.
- **Deterministic**: two runs on the same tree are byte-identical. Every
  collection is in source order or explicitly sorted; there is no hash-map
  iteration order in the output.
- **No verdict**: the output contains no severity, no exploitability score and
  no "vulnerable" wording. `tests/map.rs` enforces that as a substring test over
  every committed fixture, in both renderers, so the guarantee cannot regress
  silently.

## What the signer line cannot see

A signer is a `Signer` account, a `signer` constraint, or an `is_signer` read in
a resolved body. So the line is **absent** when it might matter:

- some account signs, but not the one that should (a fee payer next to an
  unchecked `authority: AccountInfo`);
- the body reads `is_signer` without rejecting on it;
- the body was not resolved (the map prints that instead);
- lamports move in a form the frontend does not record.

And it is **present** where a signature may still be required:

- the called program checks one itself, as the SPL Token program does for the
  transfer authority;
- the check is in code the map could not follow (listed as an `Unknown`), or on
  an account taken from `remaining_accounts`.

## What the map is not

- It is not a hypothesis list. For ranked, falsifiable hypotheses (every one
  gated off and labelled experimental) use `suspect scan
  --experimental`.
- It does not see deployed state: an admin-set config, a live oracle account, an
  upgrade authority or a deployed program hash is invisible offline, and the
  footer says so.
- An account or a check the frontend could not resolve is missing from the map.
  The footer counts them as IR `Unknown`s, and `suspect scan <target> --dump-ir`
  lists each with its reason.

## Range, honestly

On the eight-program Anchor panel the IR resolves 100% of handler bodies and 0%
of accounts are `Other`. On a repository with zero-copy `AccountLoader` entry
points and no `#[account(...)]` clause (Meteora DLMM, Drift) the map is short
because the frontend is short: it reports what it resolved and the coverage line
says how much it did not. A short map on such a tree is **silence, not a clean
result** — the same rule the run output follows.
