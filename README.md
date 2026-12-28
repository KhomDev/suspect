# suspect

[![Indexed on TensorBlock MCP Index](https://mcp-index.tensorblock.co/v1/servers/github-khomdev-suspect-9ff4b2e2/badge.svg)](https://www.tensorblock.co/mcp/servers/github-khomdev-suspect-9ff4b2e2)

**Lists every account or access-control check in a smart contract, and shows where the contract's own entry points disagree about one.**

`suspect map` reads the source of a Solana (Anchor, Native, Pinocchio), Foundry (Solidity), Titanoboa/Moccasin (Vyper), Move (Sui and Aptos), or CosmWasm project. For each instruction or entry point it prints every account or state item, what checks it, and the ones nothing checks. Then it compares entry points: if one enforces a relation on a state type and another that writes the same type does not, it names both. It gives no severity and no verdict. You decide whether the difference matters.

It works offline and does not run the program.

## Install

```bash
cargo install suspect --locked   # Rust 1.95 or newer (published on crates.io; or use --git https://github.com/KhomDev/suspect)
suspect map path/to/program
```

## MCP server

The same install also puts `suspect-mcp` on your `PATH`. It speaks MCP over stdio and exposes three tools: `suspect_map`, `suspect_scan`, and `suspect_confirm`. Point your MCP client at it:

```json
{
  "mcpServers": {
    "suspect": {
      "command": "suspect-mcp",
      "args": []
    }
  }
}
```

Its MCP Registry name is `io.github.khomdev/suspect` ([server.json](https://github.com/KhomDev/suspect/blob/main/server.json)).

## AI skill

[skills/suspect/SKILL.md](https://github.com/KhomDev/suspect/blob/main/skills/suspect/SKILL.md) tells an AI agent how to run `suspect`, which frontend flags exist, and how to read the output. Copy that folder into your agent's skills directory, for example:

```bash
mkdir -p ~/.claude/skills/suspect
curl -fsSL https://raw.githubusercontent.com/KhomDev/suspect/main/skills/suspect/SKILL.md -o ~/.claude/skills/suspect/SKILL.md
```

## Example

A Solana Anchor example. Both instructions pay out of the same vault. Only the first checks who owns it:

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
- **Map accuracy is being re-measured after audit fixes.** Earlier AI-adjudicated Solana packets reported 148/162 (91.4%) strict accuracy, but a subsequent audit found 11 native cells that printed the rejection condition inverted as if it were the enforced check (bringing that set to 84.6% overall and 48.3% on native), alongside fabricated `msg_sender` checks on unresolved Solidity `only*` modifiers. Those defects are now fixed; independent re-labeling on unseen repositories with human review is tracked separately before claiming a headline accuracy rate.

More in [docs/limitations.md](https://github.com/KhomDev/suspect/blob/main/docs/limitations.md) and [docs/map.md](https://github.com/KhomDev/suspect/blob/main/docs/map.md).

## Experimental: generators, off by default

`suspect scan --experimental` also guesses where a bug might be. **The guesses do not work**, so every generator is off by default:

| Test (all on data used during development) | suspect | plain checklist |
|---|---|---|
| Known bugs found in the top 25 guesses, 39 cases | 5 of 39 | 6 of 39 |
| The same, production programs only, 17 cases | 0 of 17 | 3 of 17 |
| Planted bugs found in production code, 320 cases | 10 of 320 (3.1%) | not recorded |

The full tables and every earlier round are in [docs/benchmark.md](https://github.com/KhomDev/suspect/blob/main/docs/benchmark.md). Why the work stopped is in [SUSPECT_CEILING_R5.md](https://github.com/KhomDev/suspect/blob/main/SUSPECT_CEILING_R5.md).

## Commands

| command | what it does |
|---|---|
| `suspect map <target> [--json] [--sarif] [--framework <name>]` | the account map ([output contract](https://github.com/KhomDev/suspect/blob/main/docs/map.md), [JSON schema](https://github.com/KhomDev/suspect/blob/main/schemas/suspect.map.v1.schema.json)) |
| `suspect coverage <target>` | which instructions could be read, and why not |
| `suspect scan <target> --experimental` | the generators above; without the flag it prints no guesses |
| `suspect explain <SXnn>` | why a generator exists and how it can be wrong |
| `suspect falsify <id> --emit <dir>` | the test that would disprove a guess, as files for [realism-gate](https://github.com/KhomDev/realism-gate) and [priorart](https://github.com/KhomDev/priorart) |
| `suspect confirm <id> --program <dir> --emit <dir> --location local` | runs that test for one kind of guess; [very narrow](https://github.com/KhomDev/suspect/blob/main/docs/limitations.md) |

How the three tools fit together is in [docs/pipeline.md](https://github.com/KhomDev/suspect/blob/main/docs/pipeline.md).

## Status

**0.4.0.** The map is the product, across Solana, Foundry (Solidity), Titanoboa/Moccasin (Vyper), Move (Sui and Aptos), and CosmWasm. No held-out test has been run, so no recall number is claimed. Changes are in [CHANGELOG.md](https://github.com/KhomDev/suspect/blob/main/CHANGELOG.md).

## Licence

MITNC-1.1 (MIT + No Capture). See [LICENSE](https://github.com/KhomDev/suspect/blob/main/LICENSE).
