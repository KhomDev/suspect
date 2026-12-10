# GATE candidates (R5)

Ten fresh production Anchor programs, each canonicalised by `gh api` full_name, pinned at the default-branch head on 2026-12-02. Each was grepped against every file under `_orchestration/`, `eval/` and the suspect repo's docs and source for its `owner/repo` string before being kept: **no suspect artefact names any of them** (candidates that were named were dropped: `blockworks-foundation/voter-stake-registry`, `mithraiclabs/psyoptions`, `reserve-protocol/reserve-index-dtfs-solana`, `LayerZero-Labs/LayerZero-v2`, `invariant-labs/protocol`, and `metaDAOproject/programs`, which became a unit source). None is a unit source, on the panel, or in the ledger.

| # | repo (canonical) | pin | domain | anchor / notes |
|---|---|---|---|---|
| 1 | github.com/jito-foundation/stakenet | `cad5228658cd5530a6039c5b3534175613ecb7a8` | staking | anchor-lang 0.31.1; **same org as the jito-restaking unit source** (different repo) |
| 2 | github.com/jito-foundation/jito-programs | `2bac56d030eda2d138235b9916813d7df7b7bba8` | MEV tip payment | 0.31.1; same Jito org caveat |
| 3 | github.com/zeta-chain/protocol-contracts-solana | `0ee7e43827292efc5a098a5b1bebc44f6c2fb1cc` | bridge | =0.31.1 |
| 4 | github.com/Clone-Protocol/clone-protocol | `bd0f5353e9626dd2089f479de9428c1bbed21ca6` | synthetics/perps | 0.26.0 |
| 5 | github.com/Privacy-Cash/privacy-cash | `f79b82ffccdbdc086da80dc18a3d99f43b5aa52c` | payments (ZK privacy) | 0.31.0; small (5 .rs files); also a rejected unit source (fix commits not in public history) |
| 6 | github.com/solana-labs/governance-program-library | `c7a49fa2a663c9bdf1260827c0d9b15790ebf24b` | governance | 0.30.1; archived; plugins for spl-governance (panel family) so some lineage overlap |
| 7 | github.com/coral-xyz/xnft | `232865c7d88aa89ec780e2a35b53f41cb071abd4` | NFT (executable NFT and marketplace) | 0.28.0 |
| 8 | github.com/QuarryProtocol/quarry | `df6a75aa7fe53236cf41fa8ba7f87657bd9ec7ae` | staking rewards / liquidity mining | 0.22-0.25 (Anchor.toml 0.24.2); Saber team, same as the existing GATE stable-swap |
| 9 | github.com/magicblock-labs/delegation-program | `7f3017e0c1384cbcf2b9b7ea6592333f0d9fb0f7` | infrastructure (rollup delegation) | 0.30.0 and 0.31.1; active |
| 10 | github.com/GokiProtocol/goki | `87aff0569301acd16f3bdcbfec09cae6ba3e62cc` | wallet / multisig | 0.22-0.24 (Anchor.toml 0.24.2); Saber team |

**Domain gaps:** no lending (Jet 404, Solend 404, Port native, target-02/marginfi panel), no AMM (Invariant was named by a v3/v4 search log), no perps beyond Clone. Five of the ten sit in the Anchor 0.22-0.26 range; the corpus window is 0.24-0.31.

## Role assignment

**Not assigned yet.** The prompt says the build session returns aggregate emission counts and research then assigns `GATE` to the 4-6 it selects and `TUNE` to the rest. This session cannot read build results (rule), and the build session's R5 report holds no emission counts for these ten. Until then they stay unrecorded in `eval/repo_roles.json` (no role invented). When the counts arrive: selected 4-6 -> GATE, the rest -> TUNE (they are exposed once scanned).
