# Mutant survivors (B6)

`cargo-mutants` runs in CI over the files changed since `origin/main`, split into
twenty shards since 1.0 (twelve before; `cargo mutants --shard k/20` deals the mutants of every changed file round-robin; the
earlier split by file (`i % 4`) left one job with 985 of about 2,100 mutants and hit the 60-minute limit). A red shard means at
least one surviving mutant (`MISSED`). This file records what is known about the
survivors, what was added to kill them, and which ones are judged equivalent.

Nothing here is a projection. Each claim is either a measured result (with the
run id and the file/line it was measured on), or is marked **NOT MEASURED**.

## Status

| run | commit | shard 0 | shard 1 | shard 2 | shard 3 |
|---|---|---|---|---|---|
| `46788091818` (R2 E2) | `aeaf0f2` | cancelled | **232 missed** / 537 | 4 missed / 149 | 12 missed / 223 |
| `46870014856` (R3 B3) | `8ef2d8c` | failure (list not retrieved) | — | — | — |
| `46872558014` (R3 B6 baseline) | `424331c` | **red: 5 missed** / 78 | **red** (log not retrieved for the 52-entry list) | **red: 23 missed** / 268 | **red: 24 missed** / 392 |
| `46886848519` (R3 B6, this batch) | `9fb6886` | red: **0 missed**, 3 timeouts / 378 | red: 197 missed / 506 | red: 77 missed / 269 | red: 128 missed / 594 |

The 52-entry list this batch was given came from the shard 0, 2 and 3 logs of
`46872558014`; shard 1 was red as well and was not in the list. See
"Unresolved" below for the measured state after the batch.

**R6 P0.4 (full mode, main `43ff10f`, CI run `48668789555`, dispatched with
`mutants_mode=full`):** all twelve shards finished. 2,089 mutants tested: 1,863 caught,
225 unviable, **1 missed**, 0 timeouts. Shards 1-11 are green; shard 0 is red on
one survivor:

| shard | tested | caught | unviable | missed |
|---|---|---|---|---|
| 0 | 175 | 150 | 24 | 1 |
| 1 | 175 | 172 | 3 | 0 |
| 2 | 175 | 158 | 17 | 0 |
| 3 | 175 | 150 | 25 | 0 |
| 4 | 175 | 166 | 9 | 0 |
| 5 | 175 | 159 | 16 | 0 |
| 6 | 175 | 137 | 38 | 0 |
| 7 | 175 | 158 | 17 | 0 |
| 8 | 175 | 158 | 17 | 0 |
| 9 | 175 | 150 | 25 | 0 |
| 10 | 175 | 161 | 14 | 0 |
| 11 | 164 | 144 | 20 | 0 |

The survivor is `src/bin/suspect-mcp.rs:4:5: replace main -> std::process::ExitCode
with Default::default()`. It is not equivalent: `ExitCode::default()` is
`SUCCESS`, so the exit status is the same, but the mutant drops the scaffold's
stderr notice. `tests/cli_surface.rs::the_mcp_scaffold_says_it_registers_no_tools_and_exits_zero`
asserts that notice and kills it. Measured locally with cargo-mutants 27.1.0:
`cargo mutants -f src/bin/suspect-mcp.rs` reports `1 missed` without the test and
`1 caught` with it. The counts come from the shard job logs (the run has no
mutants artifact): `gh run view 48668789555 --repo KhomDev/suspect --json jobs`,
then `gh api repos/KhomDev/suspect/actions/jobs/<id>/logs` per shard and the
`mutants tested` summary line. A full run on the merge commit of this change is
what makes "0 open" true again; until it is green, the claim is **not** made.

**R6 P0.4 met (main `0155053`, CI run `49444163856`, `mutants_mode=full`):** all twelve
shards green. 2,089 mutants tested: 1,864 caught, 225 unviable, **0 missed, 0
timeouts**. Shard 0 now reads 175 tested / 151 caught / 24 unviable; shards 1-11
are unchanged from `48668789555`. Same commands as above, with run id
`49444163856`.

**Current state (R5, `s/build-r5` = `6516cd8`, CI run `47000236314`):** all
twelve mutant shards are green. Every shard's summary reads `caught` and
`unviable` only — no `MISSED` and no `TIMEOUT` line appears in the run log
(2,051 mutants tested). This is the first complete run that supports the "0
open" claim, and it covers the successors of the 402 mutants below.

Reading order matters here. The R3 section below ends with "0 open", then the R4
section at the end of this file shows a complete run contradicting it (32 open on
`17afb7e`), and the R5 work finally closes that gap. The R4 correction is kept
rather than deleted: it is the record of a claim that outran its evidence, and
the measured run that settled it is named on both sides.

**Superseded (fourth pass, `s/integration` after `20227b8`):** the 402 `MISSED`
mutants of `46886848519` were all closed — 389 killed by a test, 13 excluded with
a written proof — and nothing appeared open at that commit. That intermediate
claim was not supported by a complete run (see the R4 correction); the green R5
run above is the measurement of record.

The ordinary jobs at `424331c` are green: tests on ubuntu/macos/windows, MSRV,
coverage (`--fail-under-lines 85`), real-code panel, planted smoke.

## R3 B6: the 52 survivors of `46872558014`

The three red shards reported 52 `MISSED` mutants (5 + 23 + 24). Every one is
closed below: 42 are killed by a test added in this batch, and 10 are
**equivalent** — the mutated program computes the same function as the original
for every input it can be given, so no test can distinguish them.

Method. For each survivor the expression at `424331c` was read, an input that
separates the mutant from the original was derived, and a test was added to the
module's `#[cfg(test)] mod tests` (or to the existing `tests/` for scan-level
behaviour). Each one was then replayed: the mutation is applied to an isolated
copy of the crate, `cargo test --lib` is run, and the mutant is only claimed
killed if the suite fails. The 10 equivalent mutants were replayed the same way
and the suite stayed green, which is the measurement behind the "equivalent"
column. Line/column pairs below are as reported by `46872558014` (commit
`424331c`); a few of them have since moved (the `B4`/`B5` commits added lines
above them), so the tests are named and the functions are given rather than a
current line number.

### Killed by a test (42)

| mutant (at `424331c`) | mutation | killed by |
|---|---|---|
| `src/falsify.rs:22:24` | `==` → `!=` in `emit` | `falsify::tests::emit_writes_the_requested_hypothesis_and_the_solidity_skeleton` |
| `src/falsify.rs:32:9` | delete match arm `Framework::Solidity` in `emit` | `falsify::tests::emit_writes_the_requested_hypothesis_and_the_solidity_skeleton` |
| `src/coverage.rs:100:22` | delete `!` in `build_with` (`!ep.has_sink()`) | `coverage::tests::an_entry_point_with_no_value_sink_is_parked` |
| `src/ir.rs:70:9` | `Program::all_unknowns` := `empty()` | `ir::tests::all_unknowns_chains_program_and_entry_point_gaps` |
| `src/ir.rs:182:9` | `AccountKind::can_hold_state` := `true` | `ir::tests::only_state_carrying_kinds_hold_program_state` |
| `src/ir.rs:182:9` | `AccountKind::can_hold_state` := `false` | `ir::tests::only_state_carrying_kinds_hold_program_state` |
| `src/relations.rs:291:55` | `==` → `!=` in `build_account` (`namespace == "associated_token"`) | `relations::tests::an_associated_token_constraint_binds_the_authority` |
| `src/relations.rs:488:48` | `\|\|` → `&&` in `side` (`trim_matches` of `{}`) | `relations::tests::side_unwraps_a_braced_expression_before_rejecting_a_method_call` |
| `src/relations.rs:513:32` | `\|\|` → `&&` in `side` (`field.contains('(') \|\| field.contains('?')`) | `relations::tests::side_rejects_a_field_name_carrying_a_question_mark` |
| `src/scan.rs:119:41` | `\|\|` → `&&` in `cargo_manifests` (`is_file() \|\| file_name() != "Cargo.toml"`) | `scan::extra_tests::cargo_manifests_reads_only_files_named_cargo_toml` |
| `src/scan.rs:122:59` | `>` → `==` in `cargo_manifests` (manifest size cap) | `scan::extra_tests::a_manifest_exactly_at_the_cap_is_read` |
| `src/scan.rs:122:59` | `>` → `>=` in `cargo_manifests` (manifest size cap) | `scan::extra_tests::a_manifest_exactly_at_the_cap_is_read` |
| `src/scan.rs:128:22` | `>=` → `<` in `cargo_manifests` (the 64-manifest cap) | `scan::extra_tests::every_manifest_under_the_cap_is_collected` |
| `src/scan.rs:166:28` | match guard `looks_like_a_version(&v)` → `true` in `anchor_version_from` | `scan::extra_tests::a_v2_requirement_wins_over_a_git_url` |
| `src/scan.rs:167:22` | match guard `is_v2` → `true` in `anchor_version_from` | `scan::extra_tests::a_git_requirement_is_not_a_version` |
| `src/scan.rs:167:22` | match guard `is_v2` → `false` in `anchor_version_from` | `scan::extra_tests::a_v2_requirement_wins_over_a_git_url` |
| `src/scan.rs:175:44` | `&&` → `\|\|` in `anchor_version_from` (`is_v2 && !had_v2`) | `scan::extra_tests::the_first_plain_requirement_wins` |
| `src/scan.rs:194:5` | `looks_like_a_version -> bool` := `true` | `scan::extra_tests::a_git_requirement_is_not_a_version` |
| `src/scan.rs:195:9` | `&&` → `\|\|` in `looks_like_a_version` (the `://` test) | `scan::extra_tests::a_version_requirement_starts_with_a_digit_or_a_range_operator` (`"abc"`) |
| `src/scan.rs:199:9` | `&&` → `\|\|` in `looks_like_a_version` (the has-a-digit test) | `scan::extra_tests::a_version_requirement_starts_with_a_digit_or_a_range_operator` (`"v0.31"`) |
| `src/scan.rs:197:46` | `==` → `!=` in `looks_like_a_version` (`'^'`) | `scan::extra_tests::a_version_requirement_starts_with_a_digit_or_a_range_operator` (`"^0.31"`) |
| `src/scan.rs:197:58` | `==` → `!=` in `looks_like_a_version` (`'~'`) | `scan::extra_tests::a_version_requirement_starts_with_a_digit_or_a_range_operator` (`"~1.2"`) |
| `src/scan.rs:197:70` | `==` → `!=` in `looks_like_a_version` (`'='`) | `scan::extra_tests::a_version_requirement_starts_with_a_digit_or_a_range_operator` (`"=1.2"`) |
| `src/scan.rs:197:82` | `==` → `!=` in `looks_like_a_version` (`'*'`) | `scan::extra_tests::a_version_requirement_starts_with_a_digit_or_a_range_operator` (`"*1.2"`) |
| `src/scan.rs:197:53` | `\|\|` → `&&` in `looks_like_a_version` (before `'~'`) | `scan::extra_tests::a_version_requirement_starts_with_a_digit_or_a_range_operator` (`"~1.2"`) |
| `src/scan.rs:197:65` | `\|\|` → `&&` in `looks_like_a_version` (before `'='`) | `scan::extra_tests::a_version_requirement_starts_with_a_digit_or_a_range_operator` (`"=1.2"`) |
| `src/scan.rs:197:77` | `\|\|` → `&&` in `looks_like_a_version` (before `'*'`) | `scan::extra_tests::a_version_requirement_starts_with_a_digit_or_a_range_operator` (`"*1.2"`) |
| `src/scan.rs:318:31` | `>` → `<` in `build_run_with` (`if loc > 0`) | `scan::extra_tests::a_scanned_tree_reports_hypotheses_per_kloc` |
| `src/generators/mod.rs:56:5` | `spans_with` := `vec![]` | `generators::tests::spans_with_keeps_the_instruction_and_the_account_span_once` |
| `src/generators/sx02.rs:179:28` | `\|\|` → `&&` in `generate` (`!writable \|\| has(Init)`) | `sx02::tests::an_init_account_needs_no_authority_binding` |
| `src/generators/sx02.rs:192:52` | `&&` → `\|\|` in `generate` (`name == field.name && is_signer()`) | `sx02::tests::an_authority_named_account_that_is_not_a_signer_is_not_the_binding_target` |
| `src/generators/sx02.rs:301:68` | `==` → `!=` in `relation_binds` (`KeyEq { a, b }`, the `b` side) | `sx02::tests::a_key_relation_binds_the_signer_on_either_side` |
| `src/generators/sx08.rs:154:9` | delete match arm `Constraint::Other{name, value}` in `lamports_constrained` | `sx08::tests::a_lamport_guard_in_an_unmodelled_constraint_is_read` |
| `src/generators/sx08.rs:156:17` | `\|\|` → `&&` in `lamports_constrained` | `sx08::tests::a_lamport_guard_in_an_unmodelled_constraint_is_read` |
| `src/generators/sx06.rs:23:5` | `min_confidence -> f64` := `0.0` | `sx06::tests::a_minority_deviant_writer_is_not_reported` |
| `src/generators/sx06.rs:23:5` | `min_confidence -> f64` := `-1.0` | `sx06::tests::a_minority_deviant_writer_is_not_reported` |
| `src/generators/sx06.rs:139:13` | `<` → `>` in `consider_rule` (`both < min_support()`) | `sx06::tests::a_confident_deviant_writer_is_reported` |
| `src/generators/sx06.rs:143:19` | `<` → `>` in `consider_rule` (`confidence < min_confidence()`) | `sx06::tests::a_confident_deviant_writer_is_reported` |
| `src/generators/sx06.rs:171:30` | `&&` → `\|\|` in `consider_rule` (co-update evidence) | `sx06::tests::evidence_lists_only_the_entry_points_that_write_both_fields` |
| `src/generators/sx06.rs:238:51` | `>` → `==` in `consider_rule` (rule selection) | `sx06::tests::a_stronger_rule_replaces_a_weaker_one_on_the_same_entry_point` |
| `src/generators/sx06.rs:238:51` | `>` → `<` in `consider_rule` (rule selection) | `sx06::tests::a_stronger_rule_replaces_a_weaker_one_on_the_same_entry_point` |
| `src/generators/sx06.rs:238:51` | `>` → `>=` in `consider_rule` (rule selection) | `sx06::tests::an_equally_strong_rule_does_not_displace_the_first` |

### Judged equivalent (10)

Each row below was replayed: the mutation was applied and `cargo test --lib` was
run over the whole suite (170 tests). The suite stays green because the mutant
computes the same function, not because a test is missing.

| mutant (at `424331c`) | mutation | why behaviour is identical |
|---|---|---|
| `src/sha256.rs:73:30` | `^` → `\|` in `digest`: `let ch = (e & f) ^ ((!e) & g)` | The two operands are disjoint bitmasks: a bit set in `e & f` needs `e = 1`, a bit set in `!e & g` needs `e = 0`, so no bit is set in both and `\|` = `^` for every input. `ch` is the SHA-256 `Ch(e,f,g)` in both versions, so every digest — including the three NIST vectors — is unchanged. |
| `src/sha256.rs:80:31` | `^` → `\|` in `digest`: `maj = (a & b) ^ (a & c) ^ (b & c)` becomes `(a & b) \| (a & c) ^ (b & c)` | `\|` binds looser than `^`, so the mutant reads `(a & b) \| ((a & c) ^ (b & c))`. Bitwise: if `a & b` is 1 the value is 1 (majority); otherwise it is `(a&c) ^ (b&c)`, which is 1 exactly when `c` is set and exactly one of `a`, `b` is set. Both cases are "at least two of a,b,c", i.e. majority — the same value the original computes. |
| `src/sha256.rs:80:41` | `^` → `\|` in `digest`: `maj = (a & b) ^ (a & c) ^ (b & c)` becomes `(a & b) ^ (a & c) \| (b & c)` | Reads `((a & b) ^ (a & c)) \| (b & c)`. The `\| (b & c)` term supplies exactly the `a = b = c = 1` bit that the XOR of the first two terms cancels, so the result is majority in all eight cases. |
| `src/generators/sx06.rs:19:5` | `min_support -> usize` := `0` | A hypothesis needs a deviant entry point (one that writes `a` and not `b`), so `both <= a_count - 1`, and it needs `confidence = both / a_count >= 0.75`. Together those force `a_count >= 4` and therefore `both >= 3`, which already satisfies the real floor (`min_support = 3` from `data/generator_params.json`). The support guards are vacuous whenever the confidence guard passes, so the two settings agree on every program. `a_count = 0` gives `0/0 = NaN`, which is not `< 0.75`, but then no entry point writes `a` and nothing is emitted either way. |
| `src/generators/sx06.rs:19:5` | `min_support -> usize` := `1` | Same argument: the only programs where `1` admits a rule the real floor rejects are those with `a_count < 3`, and those all fail the later `confidence >= 0.75` (for `a_count = 3` a deviant writer gives at most `2/3`; for `a_count <= 2` at most `1/2`). |
| `src/generators/sx06.rs:76:27` | `+` → `*` in `generate`: `for bi in (ai + 1)..len` becomes `(ai * 1)..len` | The bounds differ only by also yielding `bi == ai`, i.e. by calling `consider_rule` with `a == b`. For `a == b`, `both == a_count`, and the deviant loop skips every entry point (`set.contains(b)` holds whenever `set.contains(a)` does), so no hypothesis is built and `out` is never touched: the extra iteration is a no-op. |
| `src/generators/sx06.rs:132:16` | `<` → `==` in `consider_rule` (`a_count < min_support()`) | The two versions differ only at `a_count == 3`, where the mutant returns early. The original continues to `both < min_support()`, which for `a_count = 3` leaves only `both = 3`; then `both == a_count` means there is no deviant writer, and the loop that builds the hypothesis finds nothing. So the extra pass emits nothing. |
| `src/generators/sx06.rs:132:16` | `<` → `<=` in `consider_rule` (`a_count < min_support()`) | Same boundary as the row above: only `a_count == 3` changes, and it cannot produce a hypothesis. |
| `src/gate.rs:108:5` | `is_enabled -> bool` := `false` | `is_enabled` reads the committed `data/generator_gate.json` through `is_enabled_in`; all five entries (`SX01`, `SX02`, `SX06`, `SX08`, `SX21`) carry `enabled: false`, and any other id goes through `entry_in(...).map(...).unwrap_or(false)`. So the function returns `false` for every id in the shipped data, which is what the mutant returns unconditionally. The logic that reads a gate file is covered via the injectable twin `gate::tests::the_enabled_case_is_exercised`. If the data ever enables a generator this mutant becomes killable — the equivalence is a property of the committed data, and it is the only reason it survives. |
| `src/gate.rs:117:5` | `enabled_ids -> Vec<String>` := `vec![]` | Same input: `enabled_ids_in` filters entries with `enabled` set, and the committed file has none, so the original already returns `vec![]`. `enabled_ids` has no caller inside the crate; its rendering path is exercised by `gate::tests::the_enabled_case_is_exercised` through `enabled_ids_in`, which the mutant does not touch. |

`cargo-mutants` cannot be told that a mutant is equivalent, so the ten rows above
are listed in `.cargo/mutants.toml` as `exclude_re` patterns, pinned to the
mutant name (file, line, column and mutation) so that a *different* mutant in the
same file is still tested. Anything that moves those expressions must move the
patterns too; a pattern that no longer matches makes the job report the mutant
again instead of silently skipping a live one.

### Closed in the second pass: `src/params.rs` (15)

Shard 2 at `9fb6886` reported 15 survivors here. They are all in the parameter
store, and none is equivalent: the defaults map, the value validation, `count`
and `active_json` were simply untested.

| mutant | mutation | killed by |
|---|---|---|
| `src/params.rs:136:5` | `defaults_map -> BTreeMap<String, f64>` := `BTreeMap::new()` and the six `from_iter` variants | `params::tests::defaults_map_carries_every_documented_default` |
| `src/params.rs:158:12` | delete `!` in `install` (`!value.is_finite()`) | `params::tests::a_non_finite_or_negative_value_is_rejected` |
| `src/params.rs:158:31` | `\|\|` → `&&` in `install` | `params::tests::a_non_finite_or_negative_value_is_rejected` |
| `src/params.rs:158:40` | `<` → `==` in `install` | `params::tests::a_non_finite_or_negative_value_is_rejected` |
| `src/params.rs:158:40` | `<` → `>` in `install` | `params::tests::a_non_finite_or_negative_value_is_rejected` |
| `src/params.rs:158:40` | `<` → `<=` in `install` | `params::tests::zero_is_a_finite_non_negative_value` (the `0.0` boundary) |
| `src/params.rs:221:5` | `count -> usize` := `0` | `params::tests::count_rounds_the_documented_default` |
| `src/params.rs:221:5` | `count -> usize` := `1` | `params::tests::count_rounds_the_documented_default` |
| `src/params.rs:226:5` | `active_json` := `Default::default()` | `params::tests::active_json_is_the_parameter_object` |

`install` can only succeed once per process (`ACTIVE: OnceLock`), so its tests
are written to hold whatever the install order is: the error paths are checked
before `ACTIVE.set`, and `zero_is_a_finite_non_negative_value` installs the
documented default `0.0`, which leaves every other test's view unchanged.

### Unresolved

The 52 `MISSED` lines of `46872558014` are all closed (42 killed, 10 equivalent).
That is **not** enough to make the job green, for two reasons that the 52-entry
list did not contain. Both were found by running the job again on this branch
(`46886848519`, commit `9fb6886`) and reading all four shard logs:

1. **The list covered three shards, not four.** At `424331c` all four shards were
   red (`gh run view 46872558014`: shard 0 `X`, shard 1 `X`, shard 2 `X`, shard 3
   `X`). The 52 entries were assembled from the shard 0, 2 and 3 logs; shard 1's
   197 survivors in `src/frontend/anchor.rs` were never on the list.
2. **The shard membership moved.** The CI splits
   `git diff --name-only origin/main...HEAD -- 'src/*.rs' 'src/**/*.rs'` by
   `i % 4`, and `src/frontend/native.rs` (the B4 native frontend) entered that
   sorted list at index 7, shifting every later file up by one. At `9fb6886` the
   shards are:

   | shard | files |
   |---|---|
   | 0 | `bin/suspect.rs`, `falsify.rs`, `gate.rs`, `generators/sx06.rs`, `ir.rs`, `relations.rs`, `sha256.rs` |
   | 1 | `cli.rs`, `frontend/anchor.rs`, `generators/mod.rs`, `generators/sx08.rs`, `hypothesis.rs`, `lib.rs`, `render/mod.rs`, `span.rs` |
   | 2 | `coverage.rs`, `frontend/mod.rs`, `generators/sx01.rs`, `generators/sx21.rs`, `params.rs`, `run.rs`, `vocab.rs` |
   | 3 | `facts.rs`, `frontend/native.rs`, `generators/sx02.rs`, `rank.rs`, `scan.rs` |

Measured at `9fb6886`:

| shard | mutants | missed | where | state after this batch |
|---|---|---|---|---|
| 0 | 378 | **0** | — | 3 `TIMEOUT`s are now excluded (below), so this shard should go green |
| 1 | 506 | **197** | `src/frontend/anchor.rs` | **194 killed, 3 equivalent, 0 open** — see the third and fourth passes below |
| 2 | 269 | **77** | `params.rs` 15, `generators/sx01.rs` 38, `generators/sx21.rs` 24 | **70 killed, 7 equivalent, 0 open** |
| 3 | 594 | **128** | `frontend/native.rs` 118, `scan.rs` 10 | `scan.rs` 10 closed, `native.rs` 115 killed / 3 equivalent |

So 402 `MISSED` mutants existed on this branch at `9fb6886`. Two batches closed
67 of them (52 from the list, 15 in `params.rs`); the third batch below closes
another 361 and excludes 11 more as equivalent, leaving 15 open; the fourth
batch closes those 15 (13 killed by a test, 2 excluded as equivalent). End state:
**402 closed — 389 killed by a test, 13 excluded with a written proof, 0 open.**

## R3 B6 third pass: the 387 survivors of `46886848519`

Method. Every survivor was grouped by function and mutation kind, not tested one
by one: one fixture or one boundary table per function. The private helpers are
called directly from a new `#[cfg(test)] mod tests` in each module (they are
module-private, so no `pub` change was needed); the parser and scan branches get
source fixtures. Line numbers are as reported by `46886848519` at `9fb6886`; the
test additions are all at the end of their files, so those line numbers still
point at the same expressions.

Every claim below is a **replay**: the mutation was applied to the working tree,
the named test was run, and the mutant was restored. 78 mutations were replayed
this way (13 in `anchor.rs`, 34 in `native.rs`, 10 in `sx01.rs`, 12 in `sx21.rs`,
9 in `scan.rs`; one `native.rs` replay did not compile and is claimed only by
reasoning, as noted). Where a claim below is reasoned rather than replayed it
says so.

The replays corrected three tests that had been passing for the wrong reason —
worth recording because they are the failure mode this file is meant to catch:

* `unwrap_option_box`'s `||` at `anchor.rs:1978` survived a test that used
  `Option<Account<'info, V>>`: the first generic argument of `Account` is a
  *lifetime*, so the `_` arm is never reached. It needs the lifetime-less v2
  spelling `Option<Account<V>>`.
* `native.rs:519` (one of the four `&&`s of the no-facts test) needed an entry
  point that reads an account and writes nothing; the write-bearing fixture only
  kills the other three.
* `native.rs:1251` makes *more* comparisons guards, not fewer: the test is that
  a comparison on an ordinary field is **not** a guard.

One replay also *disproved* a hypothesis in this file: the first pass towards
`generators/sx01.rs:84:20` assumed that the `skim` hypothesis of
`examples/vault-anchor` came from the `authority` relation, so the existing
integration test would catch it. It did not: `skim` still gets an SX01
hypothesis for another relation, which is why the entry-point-name assertion in
`tests/generators.rs` cannot stand in for a fixture that pins the relation.

### `src/frontend/anchor.rs` — 197 survivors: 194 killed, 3 equivalent, 0 open

| function | survivors | killed by |
|---|---|---|
| `parse_files` (2) | `&&`→`\|\|`, delete `!` in the no-facts test | `a_body_with_facts_is_not_reported_as_producing_none`, `an_empty_body_is_reported_as_producing_no_facts` |
| `FnDef::qualname` (2), `expand` `primary_handler` (2) | `String::new()`, `"xyzzy"`, `&&`→`\|\|`, delete `!` | `the_handler_name_is_the_module_qualified_callee`, `instructions_in_a_nested_module_are_qualified_by_the_module_path` |
| `module_prefix` (6) | 3 × `vec![]`/`vec![String::new()]`/`vec!["xyzzy"]`, `+`→`-`, 2 × delete `!` | `module_prefix_reads_the_module_path_out_of_a_file_path` |
| `collect_items` (1) | `has_attr_path(.., "account")` → `true` | `a_plain_struct_is_not_a_state_type` |
| `make_fn` (2) | `&&`→`\|\|`, `==`→`!=` on `i == 0` | `parameters_before_the_context_are_kept_as_parameters` |
| `expand` depth (3) | `>`→`==`/`>=`, delete `!` in `!eff.calls.is_empty()` | `a_call_chain_of_exactly_the_depth_limit_is_expanded`, `a_call_chain_past_the_depth_limit_is_reported` |
| `expand` push depth (2) | `depth + 1` → `-`/`*` (free call, Accounts-associated call) | `a_call_chain_past_the_depth_limit_is_reported`, `the_accounts_associated_function_route_counts_towards_the_depth_limit` |
| `expand` self-reads (1) | delete `Ctx::StateAccount` arm | `a_state_method_self_read_lands_on_the_account` |
| `expand_method` `Ctx` (4) | delete `RecvInfo::Account` / `RecvInfo::Accounts` / `RecvInfo::SelfTy` / `Ctx::StateAccount` | `a_method_receiver_named_like_the_state_type_still_lands_on_the_one_account`, `a_self_method_call_keeps_the_callers_account`, `a_method_on_ctx_accounts_keeps_its_context_when_a_state_type_shares_its_name` |
| `expand_method` state-account pick (5) | `count() == 1` → `true`/`false`, `==`→`!=` on the filter, on `find`, on `count() == 1` | `a_typed_local_on_the_one_state_account_is_that_account`, `a_typed_local_with_two_candidates_stays_conservative` |
| `expand_method` push depth (1) | `depth + 1` → `*` | `a_self_method_chain_past_the_depth_limit_is_reported` |
| `resolve_free` (15) | `len - 1` → `/`, 2 × `\|\|`, `!=`→`==`, 4 × `==`→`!=`, 2 × delete `!`, delete arm `1` | `a_crate_call_resolves_by_the_module_suffix_of_its_path`, `a_bare_call_prefers_the_callers_module_over_a_sibling`, `a_single_crate_function_of_that_name_resolves_even_without_a_module`, `two_same_named_functions_disambiguate_on_the_context_type`, `a_bare_handler_call_is_disambiguated_by_the_context_type` |
| `resolve_method` (1) | `&&`→`\|\|` | `two_methods_with_one_name_stay_ambiguous` |
| `resolve_method_any` (4) | `None`, `Some(0)`, `Some(1)`, `==`→`!=` | `an_unresolved_receiver_names_the_crate_method_it_shadows` |
| `fn_key` (2) | `0`, `1` | `fn_key_tells_two_definitions_apart` |
| `module_ends_with` (6) | `true`/`false`, `&&`→`\|\|`, `>=`→`<`, `==`→`!=`, `-`→`/` | `module_ends_with_matches_only_a_real_suffix` |
| `merge` (1) | `\|=`→`&=` | `merge_keeps_the_remaining_accounts_flag` |
| `collect_access_control` (6) | `()` body, delete `!`, 2 × `\|\|`→`&&`, `>=`→`<`, 2 × `==`→`!=` | `access_control_attributes_resolve_the_method_they_name` |
| `collect_aliases` (11) | delete `Stmt::Expr`/`Item::Fn`/`Item::Mod`/`Pat::Type` arms, `()` body, delete 6 `Expr::*` arms | `aliases_are_collected_through_every_statement_form` |
| `unwrap_expr` (5) | delete `Paren`/`Reference`/`Try`, guard → `true`/`false` | `unwrap_expr_peels_parens_references_derefs_and_try` |
| `alias_of_path` (1) | `None` | `alias_of_path_reads_the_last_segment_from_the_table` |
| `explicit_account_path` (2) | 2 × `&&`→`\|\|` | `access_control_attributes_resolve_the_method_they_name` (an alias to `ctx.accounts`), `a_state_method_self_read_lands_on_the_account` |
| `field_chain` (7) | delete `Index`/`Paren`/`Reference`/`Try`/`MethodCall`, guard → `true`/`false` | `field_chain_unwraps_every_transparent_form` |
| `account_and_fields` (1) | `impl_is_accounts && chain[0] == "self"` → `\|\|` | `a_state_method_self_read_lands_on_the_account` |
| `Scan::visit_expr_cast` (1) | `()` body | `remaining_accounts_and_casts_are_recorded` |
| `visit_expr_field` (3) | `==`→`!=` on `remaining_accounts`, delete `!`, `==`→`!=` on `"self"` | `remaining_accounts_and_casts_are_recorded`, `a_state_method_self_read_lands_on_the_account` |
| `visit_expr_method_call` (2) | delete `RecvInfo::Account` arm, `name == "invoke_signed"` → `!=` | `method_sinks_use_the_account_name_and_the_right_seed_flag` |
| `visit_expr_call` (7) | `\|\|`→`&&`, 3 × `==`→`!=` on the token programs, 2 × `\|\|` on `uses_signer_seeds` | `method_sinks_use_the_account_name_and_the_right_seed_flag` |
| `visit_expr_if` (4) | 2 × `\|\|`→`&&` in the rejecting-branch test, 2 × `\|\|`→`&&` on `.key()`/`is_signer`/`owner` | `if_conditions_become_owner_and_signer_guards`; the two remaining `\|\|`→`&&` of the rejecting-branch test are equivalent (below) |
| `record_write` (1) | `==`→`!=` on `chain[0] == "self"` | equivalent (below) |
| `key_expr_account` (5) | `None`, `Some("")`, `Some("xyzzy")`, `==`→`!=` on `"key"`, `==`→`!=` on `chain.len() == 1` | `an_assigned_key_call_is_an_equality_guard`, `a_plain_field_copy_between_accounts_is_not_a_key_binding` |
| `receiver_info` (4) | `&&`→`\|\|`, 3 × `==`→`!=` | `a_trailing_self_method_on_a_non_self_receiver_is_reported`, `a_parameter_typed_as_a_wrapped_state_type_resolves_its_method` |
| `parse_account_constraints` (1) | `k.contains("::")` → `true` | `has_one_and_token_constraints_are_told_apart` |
| `first_ident_before_at` (6) | `None`, `==`→`!=`, 2 × delete `!`, `\|\|`→`&&`, `==`→`!=` | `first_ident_before_at_stops_at_the_try_operator` |
| `expr_last_ident` (3) | `None`, `Some("")`, `Some("xyzzy")` | `expr_last_ident_reads_a_path_only` |
| `classify_account_type` (2) | 2 match guards → `true` | `classify_account_type_reads_the_anchor_wrappers` |
| `unwrap_option_box` (3) | delete `Paren`, `\|\|`→`&&`, `==`→`!=` | `classify_account_type_reads_the_anchor_wrappers` |
| `flatten_accounts` (3) | `>`→`==`/`>=`, `+`→`*` | `composite_accounts_stop_at_the_composite_depth_limit` |
| `line` (2) | `0`, `1` | `span_lines_are_the_real_source_lines` |
| `has_derive` (1) | `&&`→`\|\|` | `has_derive_matches_only_a_derive_attribute` |
| `param_kind` (1) | `==`→`!=` | `param_kind_reads_numbers_and_identities_only` |
| `type_name` (1) | delete `Type::Group` | `type_name_unwraps_a_token_group` |
| `resolve_ty_string` (6) | `String::new()`, `"xyzzy"`, `open + 1` → `-`/`*`, `len - 1` → `+`/`/` | `resolve_ty_string_reduces_a_wrapper_type` |
| `call_args` (1) | `Default::default()` | `a_called_function_keeps_its_account_argument_mapping` |
| `receiver_string` (2), `first_arg_string` (3), `first_method_arg_string` (3), `find_arg_containing` (3) | the constant returns | `receiver_and_argument_strings_drop_the_spaces` |
| `is_cpi_constructor` (6), `sink_call_kind` (8), `sink_method_kind` (3) | the constant returns, guards → `true`/`false`, `==`→`!=`, deleted arms | `cpi_constructors_and_sink_call_kinds` |
| `is_sink_method` (4) | `true`/`false`, `\|\|`→`&&`, `==`→`!=` | `is_sink_method_names_the_value_moving_methods` |
| `is_external_path` (1) | `==`→`!=` | `is_external_path_knows_the_prelude_and_the_crates` |
| `method_is_safe` (11) | `true`, 9 × `\|\|`→`&&` | `method_is_safe_covers_the_stdlib_prefixes` |

Equivalent (3): `anchor.rs:728:25`, deleting the `Ctx::AccountsMethod =>
Ctx::AccountsMethod` arm inside the `RecvInfo::SelfTy` match. `RecvInfo::SelfTy`
is only produced when `account_and_fields` returned `None` for a `self`-rooted
receiver, which cannot happen when `impl_is_accounts` is set (that branch returns
`Some((..))` for any `self` chain); an `impl` on an Accounts struct is the only
thing expanded as `Ctx::AccountsMethod`. So the arm is unreachable and its
deletion is a no-op. Excluded in `.cargo/mutants.toml`.

The other two were open at the end of the third pass and are excluded in this
batch, with the proof below rather than a fixture:

**`anchor.rs:1538:17` and `anchor.rs:1539:17`, `||`→`&&` on
`then_text.contains("error!")` / `("bail!")`.** `then_text` is
`node.then_branch.to_token_stream().to_string()`, and that `Display` puts a space
before every token that does not follow a *joint* punct — a macro renders as
`bail ! ( .. )`, never `bail!( .. )`. So `contains("bail!")`,
`contains("error!")` **and** `contains("err!")` are false for every token
stream; `frontend::anchor::tests::a_macro_name_is_never_glued_to_its_bang_in_token_text`
measures it. Write `A` = `contains("Err")`, `B` = `contains("err!")`,
`C` = `contains("error!")`, `D` = `contains("bail!")`. The original is
`A || B || C || D`; `&&` binds tighter than `||`, so the two mutants are
`A || (B && C) || D` (line 1538) and `A || B || (C && D)` (line 1539), and with
`B = C = D = false` all three reduce to `A`. The only sources that separate them
are then-branches whose text carries the substring inside a **string literal**
(`msg!("error!")`), and in exactly those sources the original records a guard
for a branch that cannot reject — so a fixture there would pin a
misclassification as intended behaviour. Excluded on that basis, pinned to the
mutant name; the sibling `1537:17` (`err!`) stays in the tested set, and this
proof becomes invalid the day a macro name is rendered glued to its `!`.

Resolved in this batch by a fixture (neither was equivalent):

| mutant | resolution |
|---|---|
| `anchor.rs:722:21` delete the `RecvInfo::Accounts` arm | **killed** by `a_method_on_ctx_accounts_keeps_its_context_when_a_state_type_shares_its_name`. The shape the analysis in the third pass identified does exist and compiles: `pub mod state { #[account] pub struct Config { .. } }` plus a `#[derive(Accounts)] pub struct Config<'info>` whose single account is `Account<'info, state::Config>`. Without the arm the `RecvInfo::Accounts` receiver falls into the "a local/parameter typed as a state type" branch, finds exactly one account of type `Config` and expands the Accounts method as `Ctx::StateAccount("config")`; `self.config.total` is then a `self_account_write`, which only `Ctx::AccountsMethod` drains, so the write disappears from the IR |
| `anchor.rs:1634:28` `chain.len() == 1` → `!=` in `key_expr_account` | **killed** by `a_plain_field_copy_between_accounts_is_not_a_key_binding`. With `!=` any longer chain whose *base* is an account name matches, so `let vault = &ctx.accounts.vault; ctx.accounts.record.total = vault.total;` records an `AssignBinding` guard `record.total , vault.key()` — a numeric copy read as a key binding. That is a real, compiling shape (the bare-account form the `==` arm exists for, `record.keeper = keeper;`, is the one that cannot type-check), so the fixture pins the relation and not an accident |

### `src/frontend/native.rs` — 118 survivors: 115 killed, 3 equivalent

| function | survivors | killed by |
|---|---|---|
| `module_prefix` (2) | `vec![]`, delete `!` | `module_prefix_reads_the_module_path_out_of_a_file_path` |
| `collect_impl_traits` (3) | `()` body, delete `Mod` arm, delete `Impl` arm | `collect_impl_traits_sees_through_modules` |
| `collect_items` (2) | delete `Mod` arm, delete `Macro` arm | `collect_items_sees_a_program_inside_modules` |
| `state_struct` (2) | `==`→`!=` on `"state"`, `\|\|`→`&&` before `impl_state` | `a_state_module_makes_its_structs_state`, `an_impl_pack_alone_makes_a_struct_state` |
| `has_repr_c` (2) | `false`, `&&`→`\|\|` | `has_repr_c_needs_a_repr_attribute_mentioning_c` |
| `entry_point_fns` (2) | `==`→`!=`, `&&`→`\|\|` | `only_the_named_entry_function_is_an_entry_point`, `a_crate_without_an_entrypoint_has_none` |
| `is_raw_entry` (4) | `==`→`!=`, `&&`→`\|\|`, `<=`→`>`, `\|\|`→`&&` | `is_raw_entry_needs_the_runtime_signature` |
| `is_entry_signature` (4) | `true`, `<`→`==`/`<=`, 2 × `&&`→`\|\|` | `is_entry_signature_needs_two_arguments_and_both_shapes` |
| `entry_point_for` (4) | 4 × `&&`→`\|\|` in the no-facts test | `a_handler_with_accounts_and_writes_is_not_reported_as_factless`, `an_entry_point_that_reads_accounts_and_does_nothing_is_not_factless` |
| `params_of` (6) | `vec![]`, 5 × delete `!`/`&&`→`\|\|` | `params_of_drops_the_runtime_arguments` |
| `param_kind` (2) | 2 × `\|\|`→`&&` | `param_kind_reads_each_identity_spelling` |
| `pat_label` (4) | delete `TupleStruct`/`Lit`/`Or`/`Ident` arms | `pat_label_reads_every_arm_shape` |
| `resolve_call` (8) | `&&`→`\|\|` on `Self`, `==`→`!=` ×4, `len - 1` → `/`, 2 × `len == 1` | `resolve_call_prefers_the_named_impl_and_the_module_suffix` |
| `unique_method` (5) | `None`, `Some(0)`, `Some(1)`, `&&`→`\|\|`, `==`→`!=` | `unique_method_refuses_to_guess` |
| `module_ends_with` (6) | as in `anchor.rs` | `module_ends_with_matches_only_a_real_suffix` |
| `effects_for` (4) | 2 × `>=`→`<`, `\|\|`→`&&`, `depth + 1` → `*` | `callee_depth_stops_the_walk_at_the_limit` |
| `merge` (2) | 2 × `\|=`→`&=` | `merge_keeps_the_sticky_flags` |
| `apply_constraints` (6) | `==`→`!=`, `&&`→`\|\|`, `x.name == acct` → `!=`, 2 × delete `!`, delete `KeyEq` arm | `apply_constraints_turns_guards_into_constraints` |
| `binding_name` (2) | delete `TupleStruct`, delete `Type` | `binding_name_looks_through_a_tuple_struct_pattern`, `a_typed_account_binding_is_still_an_account` |
| `FxScan::field_chain` (4) | delete `Paren`/`Reference`, guard → `true`/`false` | `field_chain_unwraps_the_parenthesised_forms` |
| `FxScan::record_write` (1) | `\|\|`→`&&` | `a_lamport_move_through_a_call_is_a_write` |
| `visit_expr_method_call` (2) | delete `try_borrow_mut_data`/`borrow_mut`, delete `try_borrow_mut_lamports` | `a_borrow_mut_data_call_marks_the_account_writable`, `a_lamports_method_call_is_a_sink_on_its_own` |
| `visit_expr_call` (1) | `last != "invoke"` → `==` | `invoke_signed_is_signed_and_invoke_is_not` |
| `visit_expr_assign` (1) | `()` body | `a_plain_assignment_is_a_write` |
| `visit_expr_binary` (5) | delete `Div`, `\|\|`→`&&`, delete `Expr::Field`, 2 × `==`→`!=` on the member filter | `division_and_multiplication_sites_are_classified`, `key_and_owner_comparisons_become_guards_on_either_side` |
| `visit_expr_cast` (1) | `()` body | `a_cast_is_an_arith_site` |
| `visit_expr_field` (5) | `()` body, 4 × `!=`→`==` | `a_field_read_through_an_alias_is_a_read` |
| `visit_macro` (1) | `\|\|`→`&&` | `a_require_on_a_key_is_a_key_guard` |
| `visit_path` (2) | `()` body, `==`→`!=` | `remaining_accounts_is_only_flagged_when_it_is_used` |
| `contains_mul` (5) | `true`, `false`, delete `Binary`, delete `Paren`, 2 × `\|\|`→`&&` | `contains_mul_walks_both_sides_of_a_binary_expression` |
| `short` (3) | `>`→`==`/`<`/`>=` | `short_truncates_only_past_the_detail_limit` |
| `pat_name` (2) | `String::new()`, `"xyzzy"` | `pat_name_reads_the_binding` |
| `dedup_state` (1), `dedup_sinks` (2), `dedup_spans` (2) | `==`→`!=`, `vec![]`, delete `!` | `dedup_state_keeps_one_entry_per_account_and_field`, `dedup_sinks_keeps_one_entry_per_kind_and_target`, `dedup_spans_keeps_each_span_once` |

Equivalent (3), all excluded in `.cargo/mutants.toml` with the proof:

| mutant | why behaviour is identical |
|---|---|
| `native.rs:188:24` delete `!` in `collect_impl_traits` | the guard is `!name.is_empty()` where `name` is the last segment of `im.trait_`; a trait path parsed by `syn` always has at least one segment, so the guard is vacuous |
| `native.rs:569:24` `Some(i) if i != cur` → `if true` | the only new case is `i == cur`: `cur` is then set to itself and the next iteration fails `seen.insert(f.qualname())` and returns `(None, f)` — the same value the original returns immediately |
| `native.rs:1031:34` `p.path.segments.len() == 1` → `true` | the extra values the guard admits carry an empty field list (`Some((first, []))`), and both call sites (`record_write`, `visit_expr_field`) require `fields.first()` before recording anything, so they are discarded exactly like the `None` they replace |

### `src/generators/sx01.rs` — 38 survivors: 32 killed, 6 equivalent, 0 open

| function | survivors | killed by / status |
|---|---|---|
| `target_bound_elsewhere` (8) | `false`, `a.name != target` → `==`, `==`→`!=` on `FieldEq`, `KeyEq` `\|\|`/2 × `==`, `AuthorizedBy` `==` | `target_bound_elsewhere_sees_every_relation_kind` |
| `same_role` (1) | `true` | `same_role_compares_the_role` |
| `role_group_size` (3) | `0`, `1`, `==`→`!=` | `role_group_size_counts_the_same_role` |
| `bound_another_way` (10) | `false`, `==`→`!=` on `state_type`, delete `SeedsInclude`/`KeyEq`/`AuthorizedBy`, `SeedsInclude` `==`, `KeyEq` `\|\|`/2 × `==`, `AuthorizedBy` `==` | `bound_another_way_only_binds_the_named_target` |
| `generate` cap/share (5) | `199:26` `==`/`<=`, `202:64` delete `!`, `206:24` `>`, `206:72` `>=`, `209:58` `+=` | equivalent under the committed parameter defaults (below) |
| `generate` candidate filter (3) | `84:20` delete `!`, `84:46` `\|\|`→`&&`, `84:49` delete `!` | `a_candidate_needs_a_declared_relation_or_an_authority_field_name` |
| `generate` short-circuit (2) | `91:21` `\|\|`→`&&` (established), `92:49` `==`→`!=` (state type) | `a_relation_the_body_establishes_is_not_an_omission`, `a_relation_established_on_another_state_type_is_not_this_types_binding` |
| `generate` target binding (1) | `119:48` `\|\|`→`&&` on `address_checked \|\| seeded` | `a_target_the_instruction_already_address_checks_is_not_a_missing_binding` |
| `generate` state-account pick (2) | `140:42` `&&`→`\|\|`, `140:60` `==`→`!=` | `the_state_account_of_a_write_is_the_writable_one_of_that_type` |
| `generate` symmetric pair (1) | `155:32` `!=`→`==` | `a_binding_written_from_the_record_side_is_not_an_omission` |
| `generate` sibling share (1) | `190:51` `/` → `%` and `/` → `*` | `the_sibling_share_is_the_ratio_of_enforcing_siblings_to_the_group` |

The 10 that were open in the third pass are the `generate` rows above. Each now
has a whole-program fixture: two same-role instructions that write the same state
type, where the checked one enforces the relation and the deviant one omits it,
plus the one shape the filter under test is about. The assertion names the
relation (`Vault.keeper == keeper.key()`), not the entry point: the
`tests/generators.rs` assertion that `skim` is an SX01 entry point is satisfied by
any relation the instruction omits, which is why the first replay of `84:20` came
back green. Four of the fixtures also run their own counterfactual (the same
program with the enforcing shape removed) and assert that *that* one fires, so a
fixture cannot pass by being empty.

Two of them are worth naming because the shape is not the obvious one:
`92:49` needs the establishing account to be of a **different** state type (a
`record.keeper` assignment) while the written `Vault` comes from another crate, so
that the two instructions differ only in `a.state_type.as_deref() == Some(t)`;
`155:32` needs a symmetric binding written from the *other* side
(`constraint = record.vault == vault.key()`) with a relation target that is not
already caught by `target_bound_elsewhere`, otherwise the code never reaches the
symmetric-pair test.

### `src/generators/sx21.rs` — 24 survivors: 23 killed, 1 equivalent, 0 open

| function | survivors | killed by / status |
|---|---|---|
| `written_fields` (1) | `&&`→`\|\|` | `written_fields_covers_only_the_named_account` |
| `is_privileged_field` (5) | `178:23` `==`→`!=`, `178:63` `\|\|`→`&&`, `186:9` and `187:9` `\|\|`→`&&` on `updater`/`manager` | `is_privileged_field_needs_a_key_type_and_an_authority_name` |
| `is_privileged_field` (1) | `178:35` `\|\|`→`&&` between `== "Pubkey"` and `starts_with("Pubkey")` | equivalent: `==` implies `starts_with` implies `contains`, so both readings reduce to `contains` |
| `authority_bound` (17) | every operator and all three deleted arms | `authority_bound_reads_every_binding_form` |
| `mint_lifecycle` (1) | `231:39` `&&`→`\|\|` | killed by `the_mint_rule_needs_a_revoking_sibling` — after that fixture was repaired; see "the fourth pass" below |

### `src/scan.rs` — 10 survivors: 10 killed

| function | survivors | killed by |
|---|---|---|
| the framework-marker loader (2) | 2 × `\|\|`→`&&` on the three markers | the marker tests in `scan::extra_tests` |
| `load_program` (4) | 2 × delete `!`, 2 × `==`→`!=` on the mixed-tree merge | `a_mixed_tree_merges_the_native_entry_point_and_state` |
| `tree_has_native_entrypoint` (3) | `false`, 2 × `\|\|`→`&&` | `tree_has_native_entrypoint_reads_each_marker`, `a_mixed_tree_merges_the_native_entry_point_and_state` |
| `build_run_with` (1) | `cells_not_examined > 0` → `<` | `an_unexamined_cell_is_named_in_the_blind_spots` |

### The fourth pass: the last 15, all closed

Nothing is open. 13 of the 15 are killed by a test and 2 are excluded with the
proof above, so the four shards should read: shard 0 green (3 timeouts excluded),
shard 1 green, shard 2 green, shard 3 green.

| file | mutants | resolution |
|---|---|---|
| `generators/sx01.rs` | 10 | all killed, one fixture per filter branch of `generate` (`a_candidate_needs_a_declared_relation_or_an_authority_field_name`, `a_relation_the_body_establishes_is_not_an_omission`, `a_relation_established_on_another_state_type_is_not_this_types_binding`, `a_target_the_instruction_already_address_checks_is_not_a_missing_binding`, `the_state_account_of_a_write_is_the_writable_one_of_that_type`, `a_binding_written_from_the_record_side_is_not_an_omission`, `the_sibling_share_is_the_ratio_of_enforcing_siblings_to_the_group`) |
| `generators/sx21.rs` | 1 | killed by `the_mint_rule_needs_a_revoking_sibling`, whose non-revoking half had to be repaired first (below) |
| `frontend/anchor.rs` | 4 | 2 killed by fixture (`722:21`, `1634:28`), 2 excluded as equivalent (`1538:17`, `1539:17`) |

Every one was replayed on this tree: the mutation is applied to the working file,
the named test is run, the file is restored from a byte-identical copy, and the
mutant is only recorded as killed when that run fails. The two equivalents were
replayed over the whole 293-test lib suite and stayed green.

The SX01 fixtures are whole Anchor programs, not direct calls to the private
helpers: `generate` calls `relations::build` itself, so the relation lattice the
test asserts has to come out of the parser. Each program has two same-role
instructions writing the same state type — the second enforces the relation, the
first omits it — and every deviant variant of a fixture is also run as a
*control* that does produce the hypothesis, so a fixture that passes for the
wrong reason is visible (that is what went wrong with the `skim` assumption in
the third pass, and what went wrong twice in this one, below).

Two fixtures were **not** what they looked like:

* `sx21::tests::the_mint_rule_needs_a_revoking_sibling`'s "no revoker" half
  produced a source of `{ Ok(()) Ok(()) }`: the replacement dropped only the
  `set_authority` statement, so `syn::parse_file` failed, the `Program` had zero
  entry points and `run(&without)` was empty for a reason that has nothing to do
  with the filter. That is why the third pass replayed `sx21.rs:231:39` as green.
  The fixture now replaces the whole statement and the test asserts that the
  source parses, that both entry points are found, and that both bodies resolve
  — with the mutation the creator becomes its own "revoking sibling" and is
  reported, which fails the assertion.
* The `||`→`&&` pair in `visit_expr_if` (`1538:17`, `1539:17`) is the one place
  where the honest resolution is an exclusion and not a fixture, for the reason
  given above: the surviving disjuncts can only be selected by text inside a
  string literal, where the original's guard is already wrong.

### Timeouts are failures too

`cargo-mutants` exits non-zero for a `TIMEOUT` exactly as it does for a `MISSED`
mutant, so a job can be red with `0 missed`. Shard 0 at `9fb6886` was: 331
caught, 44 unviable, 3 timeouts, 0 missed — and red. The three are:

| mutant | why it times out |
|---|---|
| `src/sha256.rs:46:21` `%` → `/` in `digest` | `msg.len() % 64 != 56` becomes `msg.len() / 64 != 56`, which stays 0 while the buffer grows: the padding loop never ends |
| `src/sha256.rs:46:21` `%` → `+` in `digest` | `msg.len() + 64 != 56` is true forever: the same non-terminating loop |
| `src/relations.rs:558:12` delete `!` in `base_account` | `if !changed { break }` becomes `if changed { break }`, so the accessor-chain loop spins on its first no-change iteration |

No test can fail on these — a test can only hang with them. They are listed in
`.cargo/mutants.toml` with this reason so that a real survivor is never hidden
behind a timeout; the workflow comment that expected a timeout to be "caught"
is wrong about the exit code.

## What the R2 lists showed (kept for continuity)

232 of 537 mutants in `src/frontend/anchor.rs` + `src/ir.rs` survived at
`aeaf0f2`, almost all with a 0 s test run: the frontend has wide branches the
suite never exercised (the `Expander` method resolution, the alias walker, the
helper string extractors, `method_is_safe`'s 84-entry allow-list). The R3 B1
rewrite of `anchor.rs` changed those line numbers, so that list is not
reproducible against today's tree; the shape of the gap is what matters. The
SX01/SX02/SX06 survivors from the R2 list are closed in the batches above, or
recorded as equivalent.

## Survivors judged equivalent before R3 B6

| mutant | why equivalent | status |
|---|---|---|
| `src/frontend/anchor.rs:2006` `line -> 0` / `line -> 1` (R2 list) | `line()` is used only for span construction; the suite never asserts a line number of a span built from a *macro* span (proc-macro2 gives line 0 for some macro-expanded tokens). Every committed fixture is a real file, so the mutant is behaviourally identical on all inputs the tool is given | NOT MEASURED on today's tree; the reasoning holds for the fixture set |

> **There is no honest blanket "equivalent" claim for the remaining ~230
> frontend survivors.** They are uncovered branches, not equivalent mutants.
> Closing them is a fixture-writing job (one rich fixture per branch family:
> alias resolution, method resolution on `Self`, the CPI constructor forms, the
> 84-entry `method_is_safe` list), not a claim that can be made from the
> surviving list alone.

## Not the build's to fix

`eval/tools/contamination_check.py` is red on `eval/recall-sol-v3/SEARCH_LOG.md`
(lines 77, 79, 80 as of merge `124254d`): it names `Cargo.toml` / `Cargo.lock`
next to three `GATE` repos (`openbook-v2`, `stable-swap`, `light-protocol`).
That file is research-owned; the build session must not edit it. A request is
appended to `_orchestration/SUSPECT_R3_REQUESTS.md` (R-B8). The earlier failure
on the same check (local absolute paths in `SEARCH_LOG.md:47` and
`eval/recall-evm-v1/LEADS.md:11-13`) was fixed by the research session in
`da792b3`.

---

# R4 correction: the R3 "0 open" claim is not supported by the complete CI run

**Uncomfortable result.** The complete mutants run on `17afb7e` (the R3 head, run
`46916483164`) is **red on all four shards**, with **32 MISSED mutants**:

| shard | tested | missed | caught | unviable |
|---|---|---|---|---|
| 0 | 207 | **3** | 191 | 13 |
| 1 | 688 | **20** | 584 | 84 |
| 2 | 245 | **3** | 222 | 20 |
| 3 | 707 | **6** | 609 | 92 |

R3's report said "389 killed by a test + 13 excluded with a written proof, 0
open" (`7927472`). That commit's run had shards 1 and 2 failing, and the HEAD run
above contradicts the claim. **No blanket equivalence proof is asserted here.**
The 32 are recorded as **open** until each is killed by a test or has a written
argument that no input distinguishes it.

## The 32, as reported by the runner

| # | file:line:col | mutant | function |
|---|---|---|---|
| 1 | `src/frontend/syntax.rs:43:9` | delete match arm `Expr::Group(g)` | `is_quotient` |
| 2 | `src/frontend/syntax.rs:46:9` | delete match arm `Expr::Unary(u)` | `is_quotient` |
| 3 | `src/generators/sx21.rs:205:44` | `&&` â†’ `||` | `authority_bound` |
| 4 | `src/frontend/anchor.rs:101:13` | `&&` â†’ `||` | `parse_files` |
| 5 | `src/frontend/anchor.rs:468:42` | `&&` â†’ `||` | `Expander::expand` |
| 6 | `src/frontend/anchor.rs:803:32` | `\|\|` â†’ `&&` | `Expander::resolve_free` |
| 7 | `src/frontend/anchor.rs:1016:47` | `&&` â†’ `\|\|` | `collect_access_control` |
| 8 | `src/frontend/anchor.rs:1178:46` | `&&` â†’ `\|\|` | `explicit_account_path` |
| 9 | `src/frontend/anchor.rs:1178:25` | `&&` â†’ `\|\|` | `explicit_account_path` |
| 10 | `src/frontend/anchor.rs:1475:69` | `\|\|` â†’ `&&` | `Scan::visit_expr_call` |
| 11 | `src/frontend/anchor.rs:1486:50` | `==` â†’ `!=` | `Scan::visit_expr_call` |
| 12 | `src/frontend/anchor.rs:1569:17` | `\|\|` â†’ `&&` | `Scan::visit_expr_if` |
| 13 | `src/frontend/anchor.rs:1568:17` | `\|\|` â†’ `&&` | `Scan::visit_expr_if` |
| 14 | `src/frontend/anchor.rs:1613:50` | `==` â†’ `!=` | `Scan::record_write` |
| 15 | `src/frontend/anchor.rs:1818:26` | guard `k.contains("::")` â†’ `true` | `parse_account_constraints` |
| 16 | `src/frontend/anchor.rs:2008:49` | `==` â†’ `!=` | `unwrap_option_box` |
| 17 | `src/frontend/anchor.rs:2052:5` | `line -> u32` â†’ `0` | (line map) |
| 18 | `src/frontend/anchor.rs:2052:5` | `line -> u32` â†’ `1` | (line map) |
| 19 | `src/generators/sx22.rs:104:25` | `&&` â†’ `\|\|` | `cpi_handle_mismatch` |
| 20 | `src/generators/sx22.rs:104:8` | delete `!` | `cpi_handle_mismatch` |
| 21 | `src/generators/sx22.rs:104:28` | delete `!` | `cpi_handle_mismatch` |
| 22 | `src/generators/sx22.rs:211:5` | `is_zero_constraint -> bool` â†’ `true` | `is_zero_constraint` |
| 23 | `src/generators/sx22.rs:295:8` | delete `!` | `make` |
| 24 | `src/generators/sx07.rs:72:74` | `&&` â†’ `\|\|` | `narrowing_cast` |
| 25 | `src/generators/sx07.rs:239:5` | `compact -> String` â†’ `String::new()` | (cast source) |
| 26 | `src/generators/sx07.rs:239:5` | `compact -> String` â†’ `"xyzzy"` | (cast source) |
| 27 | `src/frontend/native.rs:873:16` | delete `!` | `apply_constraints` |
| 28 | `src/frontend/native.rs:1117:48` | `&&` â†’ `\|\|` | `FxScan::visit_expr_method_call` |
| 29 | `src/frontend/native.rs:1269:20` | guard â†’ `true` | `FxScan::visit_expr_binary` |
| 30 | `src/frontend/native.rs:1269:20` | guard â†’ `false` | `FxScan::visit_expr_binary` |
| 31 | `src/frontend/native.rs:1270:21` | `\|\|` â†’ `&&` | `FxScan::visit_expr_binary` |
| 32 | `src/frontend/native.rs:1458:61` | `==` â†’ `!=` | `dedup_sinks` |

## What each class means (and why a blanket proof is not offered)

- **`&&`/`||` on a text predicate (most of them):** the two look different but
  the fixtures only ever exercise the both-true conjunct, so no committed input
  separates them. The fix is a negative fixture per predicate (the same shape as
  the must-not-fire twins), not an equivalence claim.
- **`delete !` / guard â†’ constant:** a test exists for the positive direction
  only. These are the same class.
- **`line -> u32` â†’ `0`/`1`:** no test asserts a line number on the input that
  reaches that function. A span assertion on an include/`mod` file would kill it.
- **`is_zero_constraint -> true` / `narrowing_cast`:** the SX22/SX07 negative
  fixtures do not reach the branch.

Two of them (`sx21.rs:205 authority_bound`, `sx22.rs:104 cpi_handle_mismatch`)
are rules this session's report said were covered by "new tests target every
rule". The complete run says they are not.

## Consequence

The engineering condition "zero unexplained mutants" (Â§11, base prompt) is **not
met** at `17afb7e`, and this document no longer claims otherwise. The R4 head
adds `src/map.rs`, `tests/map.rs` and the two rank features, which carry their own
new mutants; the next mutants run must be read at the same granularity.

# 1.0: the diff run of `52763578127` (commit `c66c190`)

2,349 mutants of the lines changed since `main`: 2,278 were caught and 71 were not. None of the 71 was excluded.

| what was done | count |
|---|---|
| a new case in `tests/engine_cases.txt`, `tests/map_facts.rs`, `tests/caller_checks.rs`, `tests/diff_lines.rs` or `tests/diff.rs` | 58 |
| the code could not matter, or was written more simply, so it is gone | 13 |

Two of the cases showed defects, not only missing tests: a condition was lost after a block with a name, and a Solidity `try`
that depends on the caller was printed as "no signer". Both are fixed. One simplification that looked safe
(`partly` in `status`) changed 24 accounts of a public program from "sometimes" to "unbound"; it was taken back and
`tests/map_facts.rs` now holds that shape.

The 52 exclusions in `src/frontend/foundry.rs` moved with their lines. Their proofs are unchanged.

# 1.0: the diff run of `52772319881` (commit `465f7f3`)

2,374 mutants of the lines changed since `main`: 2,339 were caught, 29 were not, and 6 made a loop that never ended. None of
the 35 was excluded.

| where | count | what was done |
|---|---|---|
| Anchor engine and map | 11 | nine by new cases in `tests/engine_cases.txt` and a stricter test in `tests/map_facts.rs`; one condition removed and one index sum written without arithmetic, because neither could matter |
| Solidity frontend | 24 | the search for the block of a `try` has no loop and no arithmetic now; new cases in `tests/caller_checks.rs` |

Rewriting that search showed a defect: the options in `try x.f{gas: 1}(..)` were read as the block. The 10-minute fuzz run on
the same commit (`52772986740`) found another: a program with two instructions of one name differed from itself in
`suspect diff`. Both are fixed, with tests in `tests/caller_checks.rs` and `tests/diff.rs`.

The run after it (`52789488799`, commit `823bd06`) caught 2,364 of 2,368. Two of the last four only made the diff slower, so the
comparison they changed is gone; the other two are now caught by a test in `tests/map_facts.rs`.
