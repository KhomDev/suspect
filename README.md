# suspect

[![Indexed on TensorBlock MCP Index](https://mcp-index.tensorblock.co/v1/servers/github-khomdev-suspect-9ff4b2e2/badge.svg)](https://www.tensorblock.co/mcp/servers/github-khomdev-suspect-9ff4b2e2)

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
- **Only Anchor is in the default build.** Native Solana, Pinocchio, Solidity, Vyper, Move and CosmWasm are behind `--features experimental` (off by default): no accuracy
  was measured for them in this version, and the output says so.

All known gaps are in [docs/limitations.md](https://github.com/KhomDev/suspect/blob/main/docs/limitations.md).

## Install

**1.0.0 is not published yet.** crates.io still has 0.4.0, which has no `suspect diff` and no `suspect.map/v2`. Until 1.0.0 is
there, build the current source (Rust 1.95 or newer):

```bash
cargo install --locked --git https://github.com/KhomDev/suspect suspect
```

After that, `cargo install suspect --locked` is enough. The GitHub workflow below installs 1.0.0, so it works only then.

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
other checked accounts not tied to another account (signer, program, sysvar, PDA or constant): 1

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
suspect diff --git main..HEAD --fail-on loss               # exit code 3 on any lost, weakened, replaced or unclear check
```

With `--fail-on`, the exit code is 2 when a changed file could not be parsed, because then the answer is not known.

[docs/github-action/suspect-diff.yml](https://github.com/KhomDev/suspect/blob/main/docs/github-action/suspect-diff.yml) runs
it on every pull request.

## Measured accuracy

The rules and thresholds were written down before the first run
([eval/v1/PROTOCOL.md](https://github.com/KhomDev/suspect/blob/main/eval/v1/PROTOCOL.md)). The thresholds are engineering
judgement, not an industry standard. The labels come from AI readers who quote the deciding line of source.

**Is what the map says true?** Every round used 12 public Anchor repositories that had not been used before. After a failed round
the causes were fixed and a new round was drawn. To pass, 90% of the claims must be correct, the lower end of the 95% interval
must reach 80%, and each kind of claim 85%.

| Round | Claims | Correct | 95% interval from | Result |
|---|---|---|---|---|
| 1 | 85 | 74 (87.1%) | 78.3% | failed |
| 2 | 81 | 74 (91.4%) | 83.2% | failed: 15 of 20 "could not be followed" claims |
| 3 | 83 | 80 (96.4%) | 89.9% | failed: 2 of 3 "no signer" claims |
| 4 | 76 | 75 (98.7%) | 92.9% | passed, but labelled too fast: see below |
| 5 | 84 | 81 (96.4%) | 90.0% | passed: 17 of 20 "no check was found" claims, exactly the bar of 85% |

**Do not lean on rounds 3 and 4.** Two readers of round 5 were replaced because they had written 57 and 49 labels in about three
minutes, about 20 a minute, too fast for reading each source. By the agents' logs, the readers of rounds 3 and 4 worked at 17 to
22 a minute, so their labels are no better founded. Rounds 1 and 2 were labelled at 11 to 15 a minute, and round 5 at 10. Round 4 had
already been replaced by round 5, which alone decides the release. The logs are not in this repository.

Round 5 was run on the engine of commit `1b3d301`. One thing in the map changed since: an instruction whose accounts struct was not
found is no longer said to need no signer. On the 101 programs of the protocol the JSON is the same, byte for byte. The three wrong claims
of round 5 are one defect: Anchor itself refuses some accounts as the target of `close = ..`, and the tool said "no check was found".

The sample takes up to 20 claims of each kind, so the share is not that of all lines the tool prints. "No signer" claims are rare:
round 5 had four. The two readers agreed on 81 of 84 claims, but they are the same model, so that does not show they are right. A
check by a person (30 claims of round 5) is **not done yet**.

Between rounds 4 and 5 the tool learned to say under which condition a check runs. Two samples were drawn of only the lines that were
new, on repositories used before. In the first, 45 of 64 were correct (70.3%); the causes were fixed. In the second, 61 of
66 were (92.4%, interval from 83.5%), and 17 of 20 of its conditions. So read a condition as a pointer to the line, not as proof.

**Does the diff show a removed or added check?** In 13 of 16 public commits that add a missing check (81%, bar 70%), the diff named the
right account in the right instruction. A reader called 7 of the 16 weak examples; they are counted.

As a second look, not a gate: 108 `require_keys_eq!` statements were deleted one at a time from 32 programs, and the diff listed 98.

**Is the diff quiet otherwise?** For 50 of 50 commits that change no access check, from 14 repositories, it printed no change
(bar 90%).

**Does it hold up?** No crash or hang on 101 public programs, and the same bytes on two runs.

**How fast is it?** It depends on the program, not only on its size:

| Program | Lines | Time | For 25,000 lines |
|---|---|---|---|
| nearest to 25,000 lines, the one the gate uses | 22,322 | 0.33 s | 0.37 s |
| slowest for its size | 13,993 | 2.5 s | 4.6 s |
| largest | 148,919 | 8.2 s | 1.4 s |

The gate asks for less than 1 s and looks at the first program only, which is a favourable one. With three programs running at once,
24 of the 73 with at least 2,000 lines needed more than 1 s for 25,000 lines.

What was not measured: how many checks the tool fails to follow and lists as undecided, and anything about frameworks other than
Anchor. Results, samples and pinned commits are in [eval/v1](https://github.com/KhomDev/suspect/tree/main/eval/v1).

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

With `SUSPECT_MCP_ROOT` set, the server refuses a path that resolves outside that directory, and a repository whose git data
leads outside it. It is not a sandbox:
[what it does not stop](https://github.com/KhomDev/suspect/blob/main/docs/limitations.md#what-suspect_mcp_root-does-not-stop).
[skills/suspect/SKILL.md](https://github.com/KhomDev/suspect/blob/main/skills/suspect/SKILL.md)
tells an agent how to run it and how to read a line.

mcp-name: io.github.KhomDev/suspect

## Related tools

None of these was run against `suspect`, so there is no comparison here, only links:
[Slither `vars-and-auth`](https://github.com/crytic/slither/wiki/Printer-documentation#variables-written-and-authorization)
(Solidity), [Trail of Bits `entry-point-analyzer`](https://github.com/trailofbits/skills),
[Radar](https://github.com/Auditware/radar) and [Sec3 X-ray](https://github.com/sec3-product/x-ray) (Solana).

## History

`suspect` began as a bug guesser. That part did not work: on known production bugs it found 0 of 17 where a plain checklist
found 3. It is frozen and moved behind `--features experimental` (off by default). The measurements are in
[docs/benchmark.md](https://github.com/KhomDev/suspect/blob/main/docs/benchmark.md) and the round-by-round reports in
[docs/history](https://github.com/KhomDev/suspect/tree/main/docs/history).

## Licence

MITNC-1.1 (MIT + No Capture). See [LICENSE](https://github.com/KhomDev/suspect/blob/main/LICENSE).
