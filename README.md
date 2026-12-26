# suspect

**Lists every account check in a Solana program, and shows where the program's own instructions disagree about one.**

`suspect map` reads the source of an Anchor or native program. For each instruction it prints every account, what checks it, and the accounts nothing checks. Then it compares instructions: if one enforces a relation on an account type and another that writes the same type does not, it names both. It gives no severity and no verdict. You decide whether the difference matters.

It works offline and does not run the program.

## Install

```bash
cargo install --git https://github.com/KhomDev/suspect --locked   # Rust 1.95 or newer
suspect map path/to/program
```

It is not on crates.io.

## Example

Both instructions pay out of the same vault. Only the first checks who owns it:

<!-- BEGIN GENERATED MAP SOURCE -->
```rust
#[derive(Accounts)]
pub struct Withdraw<'info> {
    #[account(mut, has_one = authority)]
    pub vault: Account<'info, Vault>,
    #[account(mut)]
    pub authority: Signer<'info>,
}

#[derive(Accounts)]
pub struct WithdrawFees<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    #[account(mut)]
    pub authority: Signer<'info>,
}
```
<!-- END GENERATED MAP SOURCE -->

The end of what `suspect map examples/two-withdraws` prints:

<!-- BEGIN GENERATED MAP EXAMPLE -->
```text
cross-instruction disagreements
  Vault: authority == authority.key()
    enforced in: withdraw
    missing in:  withdraw_fees
    your code disagrees with itself here: at least one instruction enforces this relation and at least one writer of the same state type does not. Both sides are listed; this is not a finding.

coverage: 14 of 14 cells read; the map runs no generator, so none is hypothesised over
blind spot: a map, not a verdict: it states what each instruction checks and what it does not, and grades nothing
blind spot: offline: deployed state (admin-set config, live oracle accounts, upgrade authority, deployed program hashes) is invisible
blind spot: deterministic and offline: no network, no LLM, no wall-clock field
blind spot: 4 IR Unknown(s): an account or a check the frontend did not resolve is missing above; `suspect scan <target> --dump-ir` lists each with its reason
```
<!-- END GENERATED MAP EXAMPLE -->

## What the map cannot tell you

- **It is not a bug list.** A difference can be intended, and two instructions that are both wrong agree with each other.
- **A short map is not a clean result.** Code the parser could not follow is counted at the end of the output. Zero-copy programs with no `#[account(...)]` checks give a short map.
- **It cannot see deployed state:** admin settings, oracle accounts, upgrade authority.
- **No one has measured how often a map line is right.** What has been measured is whether it can read real programs: on 8 Anchor programs (194,203 lines) it resolved every instruction body, and 195 of 2,170 cells (9.0%) were reported as not examined, each with a reason.

More in [docs/limitations.md](docs/limitations.md) and [docs/map.md](docs/map.md).

## Experimental: generators, off by default

`suspect scan --experimental` also guesses where a bug might be. **The guesses do not work**, so every generator is off by default:

| Test (all on data used during development) | suspect | plain checklist |
|---|---|---|
| Known bugs found in the top 25 guesses, 39 cases | 5 of 39 | 6 of 39 |
| The same, production programs only, 17 cases | 0 of 17 | 3 of 17 |
| Planted bugs found in production code, 320 cases | 10 of 320 (3.1%) | not recorded |

The full tables and every earlier round are in [docs/benchmark.md](docs/benchmark.md). Why the work stopped is in [SUSPECT_CEILING_R5.md](SUSPECT_CEILING_R5.md).

## Commands

| command | what it does |
|---|---|
| `suspect map <target> [--json]` | the account map ([output contract](docs/map.md), [JSON schema](schemas/suspect.map.v1.schema.json)) |
| `suspect coverage <target>` | which instructions could be read, and why not |
| `suspect scan <target> --experimental` | the generators above; without the flag it prints no guesses |
| `suspect explain <SXnn>` | why a generator exists and how it can be wrong |
| `suspect falsify <id> --emit <dir>` | the test that would disprove a guess, as files for [realism-gate](https://github.com/KhomDev/realism-gate) and [priorart](https://github.com/KhomDev/priorart) |
| `suspect confirm <id> --program <dir> --emit <dir> --location local` | runs that test for one kind of guess; [very narrow](docs/limitations.md) |

How the three tools fit together is in [docs/pipeline.md](docs/pipeline.md).

## Status

**0.2.0.** The map is the product. No held-out test has been run, so no recall number is claimed. The Solidity frontend and the MCP server are not implemented. Changes are in [CHANGELOG.md](CHANGELOG.md).

## Licence

MITNC-1.1 (MIT + No Capture). See [LICENSE](LICENSE).
