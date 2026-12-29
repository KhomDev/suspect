# suspect

**Shows which checks bind each account in a Solana Anchor program, and which checks a change removes.**

- `suspect map` lists, for each instruction, every account, what checks it, on which paths, and the accounts it found no
  check for.
- `suspect diff` compares two versions and lists the checks that were removed, weakened or added.

It reads source files, works offline, builds nothing and runs nothing. It gives no severity and no verdict: every line is a
question for the person who reviews the code.

## Limits first

- **It is wrong sometimes.** The measured rates are [below](#measured-accuracy). Open the cited line before you rely on one.
- **An empty map or diff does not mean the program is safe.** Two instructions that are both wrong agree with each other.
- **It sees source only.** Deployed state, the client, the upgrade authority and the code of other programs are invisible.
- **It does not judge arithmetic, amounts, times or the order of operations.** The diff does not compare conditions on them.
- **What it cannot follow it lists as unknown**, for example macros that generate code, trait objects and bodies in other
  crates. `suspect map --unresolved` prints those places.
- **Only Anchor is supported.** Native Solana, Pinocchio, Solidity, Vyper, Move and CosmWasm are experimental: no accuracy
  was measured for them in this version, and the output says so.

All known gaps are in [docs/limitations.md](https://github.com/KhomDev/suspect/blob/main/docs/limitations.md).

## Install

```bash
cargo install suspect --locked   # Rust 1.95 or newer
```

## A map

Both instructions pay out of the same vault. Only the first one checks who owns it:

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

`suspect map examples/two-withdraws` prints:

<!-- BEGIN GENERATED MAP EXAMPLE -->
```text
suspect map - account-constraint map (suspect 1.0.0-rc.1)
framework: anchor; 2 instructions; 4 accounts; 0 unbound; 46 LOC
bodies read: 2 of 2; places that could not be followed: 0

only the type of these accounts is checked
  withdraw_fees: vault [src/lib.rs:16-18]

instructions that disagree
  Vault: `authority == authority.key()` is always enforced in 1 place(s); not in: withdraw_fees

These are questions to answer in the source, not findings. `--full` prints every account, its checks and the lines that were examined.
```
<!-- END GENERATED MAP EXAMPLE -->

`suspect map --instruction withdraw_fees` prints one instruction in full, and `--full` prints all of them.

## A diff

Someone moves `skim` to a new accounts struct and the `has_one = authority` does not come along.
`suspect diff examples/vault-anchor-fixed examples/vault-anchor` prints:

<!-- BEGIN GENERATED DIFF EXAMPLE -->
```text
suspect diff - what changed in the account checks (suspect 1.0.0-rc.1)
framework: anchor
old: examples/vault-anchor-fixed; 5 instructions
new: examples/vault-anchor; 5 instructions

checks removed
  vault.authority == authority.key()
      in: skim
      old [programs/vault/src/lib.rs:64]  new [programs/vault/src/lib.rs:71]

accounts no longer tied to anything, or new with no check
  vault: was bound to authority; only its type is checked
      in: skim
      old [programs/vault/src/lib.rs:64]  new [programs/vault/src/lib.rs:71]

places that could not be followed: 0 before, 0 now; bodies read: 5 of 5 before, 5 of 5 now
```
<!-- END GENERATED DIFF EXAMPLE -->

In a repository, compare two revisions without touching the working tree:

```bash
suspect diff --git main..HEAD
suspect diff --git main..HEAD --fail-on removed,weakened   # exit code 3 when a check went away
```

[docs/github-action/suspect-diff.yml](https://github.com/KhomDev/suspect/blob/main/docs/github-action/suspect-diff.yml) runs
it on every pull request.

## Measured accuracy

@@RESULTS@@

## Commands

| Command | What it does |
|---|---|
| `suspect map [path]` | one-screen summary; `--full`, `--instruction <name>`, `--unresolved`, `--json`, `--sarif` |
| `suspect diff <old> <new>` or `suspect diff --git <old>..<new> [repository]` | what changed in the checks; `--fail-on <kind>`, `--json`, `--sarif` |

The output formats are described in [docs/map.md](https://github.com/KhomDev/suspect/blob/main/docs/map.md), with schemas for
[the map](https://github.com/KhomDev/suspect/blob/main/schemas/suspect.map.v2.schema.json) and
[the diff](https://github.com/KhomDev/suspect/blob/main/schemas/suspect.diff.v1.schema.json). Coming from 0.4.0? Read
[docs/migration-1.0.md](https://github.com/KhomDev/suspect/blob/main/docs/migration-1.0.md).

## MCP server and agent skill

The same install puts `suspect-mcp` on your `PATH`; `suspect mcp` starts it too. It speaks MCP over stdio and has three
tools: `suspect_map`, `suspect_diff` and `suspect_coverage`.

```json
{
  "mcpServers": {
    "suspect": {
      "command": "suspect-mcp",
      "env": { "SUSPECT_MCP_ROOT": "/path/to/your/code" }
    }
  }
}
```

With `SUSPECT_MCP_ROOT` set, the server refuses every path outside that directory. [skills/suspect/SKILL.md](https://github.com/KhomDev/suspect/blob/main/skills/suspect/SKILL.md)
tells an agent how to run it and how to read a line.

mcp-name: io.github.KhomDev/suspect

## Related tools

None of these was run against `suspect`, so there is no comparison here, only links:
[Slither `vars-and-auth`](https://github.com/crytic/slither/wiki/Printer-documentation#variables-written-and-authorization)
(Solidity), [Trail of Bits `entry-point-analyzer`](https://github.com/trailofbits/skills),
[Radar](https://github.com/Auditware/radar) and [Sec3 X-ray](https://github.com/sec3-product/x-ray) (Solana).

## History

`suspect` began as a bug guesser. That part did not work: on known production bugs it found 0 of 17 where a plain checklist
found 3. It is frozen, hidden from `--help`, and needs `--experimental`. The measurements are in
[docs/benchmark.md](https://github.com/KhomDev/suspect/blob/main/docs/benchmark.md) and the round-by-round reports in
[docs/history](https://github.com/KhomDev/suspect/tree/main/docs/history).

## Licence

MITNC-1.1 (MIT + No Capture). See [LICENSE](https://github.com/KhomDev/suspect/blob/main/LICENSE).
