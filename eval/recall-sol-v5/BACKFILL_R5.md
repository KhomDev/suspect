# BACKFILL_R5: per-unit fields on v1-v5

Fields added to every unit of v1-v5: `runnable_tests`, `runnable_test_path`, `toolchain_hint`; `program_kind` added to v1-v3 (v4 had it); `instruction_level` on the new v5 units only. Additive only: ids, pins, splits, tree hashes, labels and strata of v1-v4 are unchanged (checked mechanically before the commit). Derived from repo contents at each unit's `vuln_commit` only (shallow fetch of the pinned commit); never from labels or results.

## runnable_tests (heuristic, read the caveat)

`yes` means: at `vuln_commit` the repo has Rust test infrastructure (solana-program-test, LiteSVM, Mollusk, Anchor Rust client, BanksClient) in a test file that also contains a token of the GT instruction (function name, CamelCase instruction name, or a hand-set override list for handlers whose name differs). `no`: Rust test infra present but the GT instruction is not invoked. `unknown`: only TypeScript tests, or no tests, or none the grep could classify. **The match is a token grep: `runnable_test_path` is the nearest hit, not proof that the failing path is exercised. Treat `yes` as a lead for the feasibility spike, not as a guarantee.**

Counts: all corpora {'yes': 40, 'no': 27, 'unknown': 36}; by corpus {'v1': {'yes': 4, 'no': 1, 'unknown': 10}, 'v2': {'unknown': 16, 'no': 7, 'yes': 3}, 'v3': {'yes': 6, 'no': 10}, 'v4': {'unknown': 7, 'no': 8, 'yes': 3}, 'v5': {'yes': 24, 'unknown': 3, 'no': 1}}; production DEV {'yes': 13, 'unknown': 10, 'no': 5}.

## toolchain_hint

Versions read from `Cargo.toml` / `Anchor.toml` / `rust-toolchain*` (anchor_version, solana_version, rust, and the dependency pins). Old pins are common (Solido and Mango v3 are Solana 1.7-1.9 era): the build's feasibility spike should expect to need old toolchains for those.

## program_kind rule for v1-v3

`production` = code of a protocol deployed (or about to be deployed) by its own team, whatever the report source (firm report, advisory, incident, or a judged contest of the team's code: Sherlock Orderly/WOOFi, Code4rena Pump.science/Jupiter Lend). `training` = arena, CodeHawks First Flight, CTF. Under this rule all of v1 and v3 are production, v2 is production except `arena-franksol` (training). Judged-contest tier J units labelled production: if the build wants the strict reading (firm reports, advisories and incidents only), filter `tier != "J"`: production DEV falls from 28 to 26.
