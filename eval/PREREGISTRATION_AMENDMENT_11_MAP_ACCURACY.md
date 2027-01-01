# Preregistration Amendment 11: R7 Map-Cell Accuracy, Runtime, and Confirm Polarity

Committed on `s/r7-integration` before any R7 map-cell labelling or engineering edits. Amends nothing in prior sealed split rules (`V1`, `V2`, `FINAL` remain sealed and unopened).

## 1. Purpose

Prior rounds established that `suspect map` achieves 100% entry-point body resolution on the 8-program Anchor panel and 46/46 on 9 native programs, while generators stay disabled (`enabled: false`). However, **map-cell correctness against ground-truth source code has never been measured**. This amendment preregisters the R7 measurement protocol for map accuracy, runtime/memory per kLOC, and `confirm` A10 polarity diagnosis.

## 2. Sampling Protocol (MAP-PUBLIC)

- **Population:** Programs assigned role `MAP-PUBLIC` in `eval/repo_roles.json` (plus pinned public programs from `data/public_map_pins.json` that are publicly licensed, non-bounty, and not in any sealed split, if any `MAP-PUBLIC` repo is unavailable offline—any fallback must be logged before labelling).
- **Fixed seed:** `20261225`.
- **Stratification:** Sample across all five claim types (`binding`, `unbound`, `disagreement`, `no_signer`, `unknown`) and both frameworks (`anchor`, `native`), targeting **n >= 60 sampled cells** (at least 10 per claim type where the population contains >= 10, otherwise 100% census of that stratum).
- **Packet builder:** Committed deterministic script `eval/tools/r7_map_packet.py` writes the blind sampling packet and records its SHA-256 hash before labelling.

## 3. Blind Dual-Reader Protocol

- Two independent blind readers (`reader-a`, `reader-b`) label each sampled cell against the program's Rust source code (`correct`, `incorrect`, `ambiguous`) without seeing each other's labels.
- **Honesty disclosure:** Because no external human auditor is available during this automated session, readers are explicitly recorded as `reader_kind: "ai"` and reported as **"AI readers, not human"** in every table, README note, and research report.
- **Agreement:** Report Cohen's kappa across all non-skipped cells; adjudicate disagreements only after computing raw kappa, recording both raw and adjudicated numbers.
- **Precision gate (engineering target):** Overall map-cell accuracy >= 90% with Wilson 95% lower bound >= 80%, and every `incorrect` cell classified by root cause (`frontend_gap`, `relation_norm`, `implicit_check`, `rendering`) and handed to Engineering for concrete fixes.

## 4. Re-measurement Protocol

After Engineering fixes and Testing regressions are merged onto `s/r7-integration`, re-run `suspect map` on the exact same sampled cells (plus a fresh non-overlapping verification sample with seed `20261226`, n >= 30) to measure before/after accuracy delta and verify zero regressions.

## 5. Runtime / Memory Benchmark & Confirm Polarity Diagnosis

- **Runtime:** Measure median wall-clock time (ms) and peak RSS (MB) per program and normalized per kLOC across available pinned public programs using the release binary (`target/release/suspect map --json`).
- **Confirm polarity (A10):** Reproduce or diagnose the A10 Route L fixture polarity failure on Linux (checking Anchor `init` pre-funded PDA behavior and whether pre-init lamports/account-state checks separate the insecure and secure twins). Document findings before any `src/confirm.rs` behavior change.
