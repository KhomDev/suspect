# Mutant survivors (B6)

`cargo-mutants` runs in CI over the files changed since `origin/main`, split into
four shards (`i % 4` over the sorted changed-file list). A red shard means at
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
| 1 | 506 | **197** | `src/frontend/anchor.rs` | **open** — the R2-era frontend backlog, a fixture-writing job |
| 2 | 269 | **77** | `params.rs` 15, `generators/sx01.rs` 38, `generators/sx21.rs` 24 | `params.rs` 15 closed in this batch; **62 open** |
| 3 | 594 | **128** | `frontend/native.rs` 118, `scan.rs` 10 | the 22 `scan.rs`/`sx02.rs` survivors of the 52-entry list are closed; the ten other `scan.rs` survivors (`load_program`'s framework choice, `tree_has_native_entrypoint`, `cells_not_examined > 0`) and the 118 in `frontend/native.rs` are **open** |

So 402 `MISSED` mutants exist on this branch at `9fb6886`; this batch closes 67 of
them (52 from the list, 15 in `params.rs`) and excludes the 3 that can only hang.
**The job is still red** on 387: 197 in `frontend/anchor.rs`, 118 in
`frontend/native.rs`, 38 in `generators/sx01.rs`, 24 in `generators/sx21.rs` and
10 in `scan.rs`. None of those is judged equivalent — they are uncovered
branches, mostly in the two Rust frontends, and closing them is the
fixture-writing job the R2 section below describes.

The 62 open `sx01.rs`/`sx21.rs` mutants are **not equivalent**. They are
uncovered branches in `target_bound_elsewhere`, `same_role`, `role_group_size`,
`bound_another_way`, `written_fields`, `is_privileged_field`, `authority_bound`,
`mint_lifecycle` and the two `generate` functions; each is a real branch that a
fixture reaching that shape would kill. The same is true of the 197 in
`anchor.rs` and the 118 in `native.rs`. They are recorded here rather than
closed, so nobody reads a green shard 0 as a green job.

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
