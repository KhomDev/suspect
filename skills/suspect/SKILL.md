---
name: suspect
description: Run deterministic, offline account-constraint and access-control mapping on Solana (Anchor, Native, Pinocchio), Foundry (Solidity), Titanoboa/Moccasin (Vyper), Move (Sui/Aptos), and CosmWasm smart contracts via the suspect CLI or suspect-mcp server.
---

# suspect — Smart-Contract Constraint Map

`suspect` produces a deterministic, offline relation map of every entry point in a smart-contract codebase: what state/accounts it touches, which guards/modifiers/assertions bind them, which inputs are unbound, which value-moving or external-call sinks lack a caller/signer check, and where writers of the same state disagree. **It is a map, never a verdict.**

## Supported Frontends

| Frontend | Auto-detected by | Explicit flag |
| --- | --- | --- |
| Solana Anchor | `#[program]` / `anchor_lang` | `--frontend anchor` |
| Solana Native Rust | `.rs` entrypoint | `--frontend native` |
| Solana Pinocchio | `program_entrypoint!` / `AccountView` | `--frontend pinocchio` |
| Foundry (Solidity) | `foundry.toml` + `src/**/*.sol` | `--frontend foundry` (or `solidity`) |
| Titanoboa / Moccasin (Vyper) | `moccasin.toml` + `src/**/*.vy` or `*.vy` | `--frontend vyper` (or `moccasin`) |
| Move (Sui & Aptos) | `Move.toml` + `sources/**/*.move` or `*.move` | `--frontend move` (or `sui`, `aptos`) |
| CosmWasm (Rust) | `Cargo.toml` with `cosmwasm-std` | `--frontend cosmwasm` (or `cw`) |

No external compiler (`solc`, `forge`, `vyper`, `mox`) is required for `suspect map` — all frontends run pure-Rust parsers offline.

## CLI Quick Reference

```bash
# Human-readable map (auto-detects Solana, Foundry, Moccasin/Vyper, Move, or CosmWasm)
suspect map <path>

# Force a specific frontend
suspect map <path> --frontend foundry
suspect map <path> --frontend vyper
suspect map <path> --frontend move
suspect map <path> --frontend cosmwasm

# Machine-readable JSON or SARIF 2.1.0 (for CI / GitHub Code Scanning)
suspect map <path> --json
suspect map <path> --sarif

# Confirmation harness (requires local toolchain: LiteSVM/cargo, forge, or mox/pytest)
suspect confirm <HYPOTHESIS_ID> --program <path> --emit <out_dir> --location local --emit-only
```

## MCP Server (`suspect-mcp`)

Install from crates.io or source:

```bash
cargo install suspect
```

Configure your MCP client to launch `suspect-mcp` over `stdio`:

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

Exposed tools:
- `suspect_map` — `{ target, framework?, format?: "json" | "text" | "sarif" }`
- `suspect_scan` — `{ target, framework?, budget?, experimental?, format? }`
- `suspect_confirm` — `{ id, program, emit, location?, emit_only? }`

## Interpreting Output

- **`unbound_accounts`**: Accounts or address parameters with no binding constraint or guard in that entry point. Review whether an attacker can substitute an arbitrary address/account.
- **`no_signer`**: Entry point reaches a value-moving or external-call sink (`token-transfer`, `call-value`, `erc20-transfer`, `delegatecall`, `selfdestruct`, `raw_call`, `send`) with no verified signer or caller authorization.
- **`disagreements`**: One writer of a state type enforces a relation (e.g. `self.owner == msg_sender`) while another writer of the same state type omits it.
- **`blind_spots`**: Explicit scope limits (offline state, unresolved bodies, IR unknowns). Always read blind spots before concluding coverage is complete.
