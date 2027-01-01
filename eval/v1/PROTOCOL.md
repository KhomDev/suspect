# Measurement protocol for suspect 1.0

Committed before the first run on any repository in `frame.json`. The thresholds are in `gates.json`. They are
engineering judgement, not an industry standard. Neither file changes after a result has been seen.

## Repositories

`candidates.py` draws them. The pool is 1,324 public repositories found on 2026-12-28 and 2026-12-29 with GitHub
repository search (Solana and Anchor topics), GitHub code search (four queries for Anchor source) and a hand list of
known Anchor programs. `used_repos.txt` holds every repository this project has used before; none can be drawn. The
script filters by size, stars and history, rejects tutorials, stubs, vendored code and copies, and takes the first 50 in
the order of `sha256(seed|name)`. `.corpus/v1/metadata.json` (stars, size, default-branch commit) is not committed; the
commits it led to are in `frame.json`.

| Position in `frame.json` | Used for |
|---|---|
| 1 to 12 | G2, round 1 |
| 13 to 24 | G2, round 2, only if round 1 fails |
| 25 to 36 | G2, round 3, only if round 2 fails |
| 37 to 50 | G5 |
| 51 to 62 | G2, round 4, only if round 3 fails; added after round 3, see below |
| 63 to 74 | G2, round 5, on the engine of the release candidate; added after round 4, see below |

The five programs in `sweep.json` were read while fixing the tool, so they are in no gate.

## G2: accuracy

`sample.py` maps the `root` directory of each repository and draws 20 claims of each type: it goes round the
repositories in seeded order and takes the next claim, in seeded order, from each. A claim that several instructions
share because they use the same accounts struct counts once. If fewer than 20 exist, all are taken and that is reported.

A claim is **correct** when all of it is true of the pinned source:

- `binding`: the source ties the two accounts in the way stated, at the place stated. "Always" means on every path that
  succeeds. "Sometimes" needs the stated condition to be right.
- `unbound`: nothing in the program's own source checks the account: no attribute, no comparison in the handler or in a
  helper, no address derived and compared, no type that fixes its address. A check made only by a program that is called
  does not make the claim wrong, because the claim is about this program's source.
- `disagreement`: the relation is enforced on every successful path of the instructions named as enforcing it (readers
  check up to three), and the named instruction writes the same state type and does not enforce that relation (or, where
  the claim says so, enforces it only under the stated condition). A different check that makes the gap harmless does not
  make the claim wrong.
- `no_signer`: the instruction can move tokens or lamports, and it succeeds without any account having signed.
- `unknown`: the cited line holds the thing described, and the tool could not have read its answer from that line alone.

**Wrong**: any part is false. **Ambiguous**: the source does not settle it, or the claim can be read two ways; counts as
not correct in the strict figure.

Two readers label every claim. Each is a separate AI agent with a fresh context, reads the pinned clone, and sees neither
the other's labels nor any expected answer. Each label quotes the `file:line` that decides it. Raw agreement is reported
before adjudication. Where the readers differ, the source is read again, and the reason is written down.

## G3: human check

30 claims drawn from the G2 sample by `sha256(seed|G3|id)`. The owner scores them blind. The sheet holds no AI label.

## G4: the diff finds real fixes

Candidates come from GitHub commit search with these queries, first 100 hits each, `sort=committer-date`:
`anchor "missing signer"`, `anchor "signer check"`, `solana "missing has_one"`, `anchor "add has_one"`,
`solana "missing owner check"`, `anchor "add constraint" authority`, `solana "account validation" fix`,
`anchor "access control" fix`. Repositories in `used_repos.txt`, `sweep.json` or positions 1 to 36 are dropped. The rest are
read in the order of `sha256(seed|G4|commit)`, at most two per repository. A pair is accepted when the patch adds a check
on an account or a signer to an instruction that existed before, in an Anchor program. The instruction, the account and
the added check are written down from the patch before the tool runs. Reading stops at 20 accepted pairs. Fewer than 15
fails the gate.

A pair is **found** when `suspect diff` reports a check added or strengthened on that account, or an account that is no
longer unbound, or a signer that is now required, at that instruction.

Fixed before the first run, together with the 16 accepted pairs in `g4_pairs.json`:

- `run_fixes.py` decides "found" without a reader: a change of kind `added` or `strengthened` that lists the instruction and
  names the account, as its account or as a word in the text of the new check. `changed`, `unclear` and `instruction-added`
  do not count.
- The reader called seven of the 16 weak (20, 24, 34, 35, 64, 80, 81: the account is itself new, or the check adds little).
  They stay in, because the written rule accepts them.
- Pair 4 moves the program to another directory, so its old path differs from its new path.

## G5: the diff is quiet

All commits without a merge that change `.rs` files under the `root` of repositories 37 to 50, at most 400 changed lines
in those files, in seeded order, one repository after the other. A reader sees the patch only and says whether it changes
access checks: an instruction added or removed, an account or its type or attributes changed, or a condition that can make
an instruction fail added, removed or changed. The first 50 that do not are the sample, fixed before the tool runs. A
commit **passes** when the diff holds no change of any kind.

## G6: robustness

- Every repository in `eval/panel/pins.json` that still fetches, and every clone used above: exit code 0 or 2 within 60
  seconds, no panic, and two runs with identical bytes.
- Each fuzz target runs for 10 minutes without a crash.
- Speed: of all programs in this protocol and in `sweep.json`, the one whose size is nearest to 25,000 lines by the map's
  own count. Median of five runs of the release build, scaled to 25,000 lines.

## G7

Every CI job passes on the release commit, including coverage and every mutation shard.

## Changes after G2 round 1, before round 2 was drawn

Round 1 failed (`g2_round1_result.json`). The thresholds, the seed, the repositories and the definitions of correct, wrong
and ambiguous are unchanged. The tool now says some things differently, so the claims do too:

- `unbound` has a second form: "the only checks found are ..., and none of them says which account it must be". It is
  correct when those checks exist, when there is no other check on the account, and when none of them fixes its address,
  ties it to another account or a signer, or fixes its type.
- `disagreement` says "takes this state type as writable" instead of "writes this state type". It is correct when the
  named account has that state type and is marked `mut`.
- `binding` names every place that makes the check. It is correct when each place makes it and the condition says when at
  least one of them runs.

## Changes after G2 round 2, before round 3 was drawn

Round 2 failed on `unknown`, 15 of 20 (`g2_round2_result.json`). Thresholds, seed, repositories and the definitions of correct,
wrong and ambiguous are unchanged. The tool, and so the claims, now say:

- `unknown`: "the files read hold no body of ..." or "the files read hold N bodies named ..., and which one runs here is not
  known". "The files read" are the `.rs` files under the program directory named in the claim. The claim is wrong when a body
  exists there and the claim says none does, or when the count is wrong. A body is a function with a block: free, in an
  `impl`, a default in a `trait`, or inside a `macro_rules!`.
- `unbound` has a third form: "no check that rejects account X was found; it only takes part in `...`, which picks a branch and
  rejects nothing by itself". It is correct when that test exists, when a false or a true result of it is not by itself an
  error, and when there is no other check on the account.
- `disagreement`: "only sometimes: one of" is said only when one of the alternatives is the relation itself.

Practice claims drawn from the 24 repositories of rounds 1 and 2 (other seeds, read by the author, counted nowhere) showed
three more false statements, fixed before round 3 was drawn:

- `if a == b { .. } else { require!(c) }` was called a test that "rejects nothing by itself". It does reject: it is now a
  check that holds "sometimes: !(c)", or "sometimes: no other branch passes its own checks" when that text would be long.
  A comparison that only leads to an early `return Ok(())` is still called a test that picks a branch.
- `match condition { true => .., false => .. }` was not read as an `if`, which gave conditions that repeat the statement.
- For a raw `AccountInfo`, a stored `owner` field and the program that owns the account were both printed as `x.owner`. The
  second is now printed as "program that owns x".

Round 3 uses the last repositories set aside for G2 (positions 25 to 36). If it fails, new ones have to be drawn from the
candidate list, and that is written here before it happens.

## Changes after G2 round 3, before any repository of round 4 was drawn

Round 3 failed (`g2_round3_result.json`): 80 of 83 claims were correct, but only 2 of the 3 `no_signer` claims, and each
type needs 85%. Thresholds, seed and the definitions of correct, wrong and ambiguous are unchanged, except that `no_signer` is
made precise for calls to programs that are not in the files, as said below. The claim that failed would still fail.

**How round 4 is drawn.** `candidates.py --extend 12` goes on where the first draw stopped: the same metadata file, the same
filters, the same seeded order, the next 12 repositories that pass. No new search is made. Repositories whose fixes are in
G4 (`g4_pairs.json`) are skipped, because the tool was run on them. If fewer than 12 are left, round 4 uses those that are, as
long as there are at least 5; the claims per type stay 20, or all if fewer exist.

The draw first gave four repositories that the rule against copies, stubs and vendored code excludes but the script did not
notice: `base/bridge`, `hkirat/raydium-clmm`, `streamflow-finance/rust-sdk` and `sham789/solend-liquidator`. They were taken out,
with the reason in `candidates.py`, and the draw went on, before the tool was run on any of the new repositories.

A fifth, `LayerZero-Labs/LayerZero-v2`, was noticed after a sample had been drawn: its endpoint is the program that failed
round 3. No claim of that sample had been read. The repository was replaced by the next one in the order and the sample
drawn again. `copies.py` now compares the source files of every drawn program with all earlier ones; it finds no other copy.

**What the tool now says differently:**

- The program that a derived address belongs to (`seeds::program`, or the program argument of `find_program_address` and
  `create_program_address`) counts as tied to that address.
- `no_signer` is not claimed when every account handed to the calls is checked to be read-only, when the instruction builds an
  accounts struct itself with `try_accounts`, or when it takes no `Context<..>` that can be read.
- A `no_signer` claim uses the tool's own words. For a call whose effect is not known these are "calls another program, which
  may move tokens or lamports"; the sample used to say "tokens or lamports move" for both kinds. Such a claim is correct when
  nobody has to sign and the called program gets at least one account that is not checked to be read-only. When the effect of
  the called program is in the files, that effect decides.

Before the draw, the author read every `no_signer` claim on positions 1 to 50 in the source: 14, of which two were false. One is the
claim that failed round 3, the other was an accounts struct built with `try_accounts`. Both are fixed. These readings are
counted nowhere.

`fix_pairs.py` first treated a rate limit as "no result", which emptied six of the eight searches. It now waits and
repeats, or stops with an error. The candidate list was made again, before anyone had read it.

## After G2 round 4: what the engine says since then

G2 passed on the engine of commit `342371b` with one later fix. The engine was changed after that, because mutation testing (G7) and the cases written for
it showed false conditions that no reader of round 4 had met. Two things are therefore measured on the later engine. Neither
replaces a gate, and no threshold changes.

- `still_printed.py` compares every claim labelled in rounds 1 to 4 with what the later engine prints for the same
  repositories (`g2_still_printed.json`).
- `new_claims.py` draws from what the later engine prints for the 62 repositories and the engine of round 4 did not: up to 20
  each of `binding`, `disagreement` and `unknown`, with the claim texts of G2, and up to 20 of a further type, `condition`: a check
  printed with "sometimes" and its condition. A `condition` claim is correct when the check exists at the place named and,
  on every path that succeeds and on which the condition holds, the check has passed. A condition that repeats the check, that
  can never hold or that is written the wrong way round makes it wrong. Two separate AI readers label the sample, as in G2, and the numbers of G2
  (90% correct, lower bound 80%) are used to say whether it is good enough. This text was written before the draw.

### Sample 1: failed

45 of 64 correct (70.3%, lower bound 58.2%). By type: binding 13 of 20, condition 8 of 20, disagreement 4 of 4, unknown 20 of
20. Most wrong claims were about checks in loops: a round that goes on with `continue` was read as a refusal, the test of a
`while` as a check, and a check that sets a "found" flag as one that is not always needed. The rest: an old Anchor account
wrapper whose `owner` field was read as the owning program, checks after an early `return Ok(..)`, and one check that cannot run
because its account was created a moment before (`n-035`), which is still printed.

Changes made after reading it: the engine keeps the way through each round, the exits already passed and the flags that a loop sets.
A condition over 400 characters is now replaced by a number, which 7% of the conditions on the 62 repositories were. This hides
long conditions that may be right as well as ones that may be wrong, so sample 2 is not a like-for-like repeat of sample 1.

### Sample 2: written before the draw

`new_claims.py --number 2` draws from the later engine in the same way, with another seed, and leaves out every claim text of
sample 1. The rules for the readers are the same, with the meaning of `any(..)` after a loop and of a condition replaced by a
number added. A claim whose condition is replaced by a number is correct when the check exists at that place and at least one path
succeeds without it. The repositories are the same as before, and the engine was changed after reading claims about them, so a pass
says less than one on new repositories would.

### Sample 2: 61 of 66 correct

92.4%, lower bound 83.5%. By type: binding 18 of 20, condition 17 of 20, disagreement 6 of 6, unknown 20 of 20. These numbers are
over the marks of G2, but this is not a gate, and `condition` was never a type of G2. The readers gave the same label to 64 of 66.
They differed on `n-034` and `n-036`, one fact read from both sides; the source was read again and both were counted as wrong.

- `n-034`, `n-036`: the condition of a check in a round said "no element differs" where "no element is the same" is true.
- `n-063`: the program that owns an account of `remaining_accounts` was printed like a stored field.
- `n-032`, `n-064`: a check that no successful call can reach, because of the length of a list and of the values of an account that
  was created a moment before. The tool does not follow either, and [limitations.md](../../docs/limitations.md) says so.

The first three were fixed after this. Going through the same code by hand then showed two things that no reader had reported: a
check that an account is *not* in a list was left out of the map, and a module or a macro at the level of a file that was not read
was not listed. Both are fixed. No sample was drawn after these changes, so their effect on the share of correct claims is not
measured.

## G2, round 5: the engine of the release candidate, written before the draw

Round 4 passed on an engine that has changed a lot since, and samples 1 and 2 used repositories that were known by then. So G2 is
run once more, in full, on the engine that is released and on repositories the tool has not been run on. **This round
decides G2 for the release, whatever round 4 said.** If it fails, G2 is reported as failed.

The first pool has 4 repositories left. Round 5 therefore takes repositories with 1 to 4 stars from the same metadata file: the same filters
otherwise, the same seed and order, the first 12 that pass (`candidates.py --extend 12 --second-pool`). `copies.py` is run before
any sample is drawn, and a copy is replaced by the next one in the order. Types, 20 claims per type, definitions, two readers
and thresholds are those of rounds 1 to 4. The engine is not changed between the draw and the result.

The draw first gave three copies of the Whirlpool program with renamed or changed files, which the comparison of whole files does not
find, and an early version of the MetaDAO program. All four programs were used before. They were taken out, with the reason in
`candidates.py`, before the tool was run on any of the 12. `copies.py` now also compares line by line; it finds no copy among the 74.

### Result

Passed, on the engine of commit `1b3d301`: 81 of 84 claims are correct (96.4%), the lower end of the 95% interval is 90.0%.

| Kind | Correct | Share |
|---|---|---|
| binding | 20 of 20 | 100% |
| unbound | 17 of 20 | 85%, exactly the bar |
| disagreement | 20 of 20 | 100% |
| no_signer | 4 of 4, all that the tool printed on these repositories | 100% |
| unknown | 20 of 20 | 100% |

- The readers agreed on 81 of 84 claims before adjudication. Reader A called all 84 correct. Reader B called three "unbound" claims
  ambiguous, and neither called one wrong.
- The three are one defect in one program: "no check was found" for an account that is the target of `close = receiver`. Anchor
  generates a comparison there that refuses the closed account itself. Anchor's source was read to settle it, and the three were
  counted as wrong. One more wrong "unbound" claim would have failed the gate.
- The other 17 "unbound" claims were read again for checks that Anchor generates. None was found.
- Claim `r2-076` of round 2 is the same case, and both readers of that round called it correct. Round 2 had failed anyway; its
  numbers are left as they were. So the readers can miss a check that is not written in the source.
- The first two readers were cut off after 57 and 49 labels. They had written them within about three minutes, too fast for reading
  each source, so none was used. All 106 said "correct". Two new readers labelled all 84 claims.
- Changes to the engine after `1b3d301` are not measured by this round.

## After round 5

The diff was changed after round 5: it compares every check of a key and every equality between two accounts, and names files that
could not be read. One thing changed in the map: no "no signer" for an instruction whose accounts struct was not found. `map --json`
of `1b3d301` and of `a976a08` gave the same bytes on all 101 programs of this protocol (`same_maps.py`), so round 5 was not repeated.

| Commit | G4 | G5 | What was wrong with it |
|---|---|---|---|
| `7053ce5`, run 8 | 13 of 16 | 50 of 50 | two checks on one line were taken for each other; mutation testing found it |
| `ce86238`, run 9 | 13 of 16 | 50 of 50 | it also compared amounts that were read from an account; neither gate showed it |
| `a976a08`, run 10 | 13 of 16 | 50 of 50 | |

- The same pairs are found as in run 7. The wider rule was going to be taken back if G5 had failed.
- The control, which is not a gate: 46 of 72 commits have changes; before, 44.
- `delete_checks.py`, which is not a gate either, was written after the rule. It deletes one check at a time from the programs above.
  Listed: 98 of 108 key checks and 1 of 97 amount checks; that one compares two keys.
- G6 was run again on a quiet computer, on `7053ce5`. `robust.py` now also times the slowest program for its size and the largest
  one, because the one program that the gate looks at is a favourable one. The gate was not changed.
