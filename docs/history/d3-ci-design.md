# D3 in public CI: design (E7)

R4 could not run D3 (the unlabeled scale corpus) on this host: free memory was
1.4 GB at session start against the project's 2 GB floor, the same block as R2
(E3) and R3 (B7). This is the one-page design the prompt asks for instead of a
number. **No live target ever runs in public CI.**

## What D3 measures

For every in-scope repository at HEAD, on the release build:

| column | source |
|---|---|
| `repo_id` | a salted-hash id from `eval/repo_roles.json`; never a local path |
| `loc` | lines read |
| `seconds`, `peak_mb` | wall time and peak RSS, against the 60 s / 1.5 GB budget |
| `hypotheses`, `hypotheses_per_kloc` | volume |
| `cells_not_examined` | coverage honesty |
| `unknown_reasons` | the `Unknown` histogram |
| `deterministic` | two runs, byte-identical JSON |

Hypothesis **text is private** (`_orchestration/private/suspect-leads/`). Only
aggregates are committed.

## Why it must be public-repo-only

The local `PROTOCOLS/` checkouts include live bug-bounty targets. A CI runner is
a public machine: cloning them there would publish the fact that they were
scanned, and the aggregates would be derived from unpublished code. So D3 in CI
uses **only public, pinned, non-live repositories**, cloned at a commit into a
gitignored `.corpus/`, exactly as `measure.py --scale` already expects.

## The job

```yaml
  d3-scale:
    name: D3 scale (public repos only)
    if: github.event_name == 'workflow_dispatch'   # never on every push
    runs-on: ubuntu-latest
    timeout-minutes: 90
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@1.95.0
      - name: Build the release binary
        run: cargo build --release --bin suspect
      - name: Fetch the public scale set (pins in the manifest)
        run: python3 eval/tools/scale_fetch.py --manifest eval/d3_public.json --dest .corpus/d3
      - name: Measure (aggregates only)
        run: |
          python3 eval/tools/measure.py --scale .corpus/d3/manifest.json \
            --binary target/release/suspect --out eval/results/d3-public.json
      - name: Refuse a private or live repo in the manifest
        run: python3 eval/tools/contamination_check.py --root . --scale-manifest eval/d3_public.json
      - uses: actions/upload-artifact@v4
        with:
          name: d3-public
          path: eval/results/d3-public.json
```

## The scale set (public, non-live, not a unit source)

| repo | why it is safe |
|---|---|
| `coral-xyz/anchor` — `tests/` example programs | MIT, never deployed as a protocol |
| `solana-labs/solana-program-library` — `token/program` | the canonical SPL library |
| `solana-program/token-2022` | public reference program |
| the 7 GATE candidates research proposed in R4 (`psyoptions`, `anchor-multisig-demo`, `token-sale`, `Simple-AMM-on-Solana`, `sopa-solana`, `nft-mint`, the thin marketplace) | public, not unit sources; they are `GATE` because they are *not* tuned on |
| the panel programs | **excluded**: TUNE, live bounty targets |

`eval/d3_public.json` holds `{repo, pin, tree_sha1}` rows only — no local path, no
hypothesis text. A repository whose `eval/repo_roles.json` role is `UNIT-SOURCE`
or that appears in `eval/panel/pins.json` is rejected by the manifest check.

## What this design does not deliver

- It does not measure the 19 local Solana repos or the 46 Solidity repos: those
  are not public-safe and are not in CI. Their D3 numbers stay **NOT RUN**.
- It does not remove the host limit: the local run still needs 2 GB free.
- It is a design, not a measurement. No D3 number is claimed in R4.
