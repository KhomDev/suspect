# Reading and parsing the output

What the tool cannot do is in [limitations.md](limitations.md). Changes since 0.4.0 are in
[migration-1.0.md](migration-1.0.md).

## `suspect map`

Without a flag it prints one screen, at most a few rows per section, and only sections that have a row:

| Section | Meaning |
|---|---|
| `no check found for these accounts` | nothing in the lines that were examined looks at the account |
| `a check was found, but none says which account this must be` | for example only `key != Pubkey::default()` |
| `tested only to pick a branch; ...` | the account is compared, but the comparison rejects nothing by itself |
| `only the type of these accounts is checked` | any account of that type is accepted |
| `checked only on some paths` | every tie to another account or constant depends on a condition |
| `compared only with a value the caller passes` | the account is compared only with an instruction argument or caller-chosen value |
| `no signer is required` | tokens or lamports move, or another program is called that may move them, and nobody has to sign |
| `instructions that disagree` | some instructions always enforce a relation on a state type and others do not |
| `could not be decided from this source` | a place that was not followed may hold a check on the account |
| `experimental: a native entry point; ...` | read by the experimental native engine |
| `instruction bodies not read`, `source that was not read` | nothing is said about these |

`--instruction <name>` and `--full` print each account like this:

```text
  <account>  <kind>  writable|read-only, signer, optional  [file:line]
      by type:    what the Anchor type alone guarantees
      constraint: an #[account(...)] attribute, as written
      guard:      a condition that holds when the instruction succeeds, and where it is checked
      compared:   a test that only picks a branch
      bound to:   the accounts this one is tied to, and by what
      unknown:    why its status could not be decided
```

- `at attribute`, `at handler`, `at helper` and `at cpi-callee` say where the check is made. `cpi-callee` means that the
  called program makes it, according to `data/cpi_contracts.json`.
- No qualifier means every path that succeeds. `sometimes: <condition>` means only when the condition holds.
- A condition is printed as what holds after the check passed: `if a != b { return Err(..) }` is `a == b`.
- In a check or a condition, `x[..]` is some element of a list, `(a or b)` is a value that is one or the other depending on the
  path, "x is `P`" means that x matches the pattern P, and `any(..)`, `all(..)`, `x.is_some_and(..)` ask about the elements or
  the inner value. After a loop, `any(..)` means that it held in some round.
- `inside a loop that may not run` means that the check is made in each round of a loop that can have none. Any other words of
  such a condition are about that round: `a && inside a loop that may not run` is made in the rounds where a holds.
  `a loop makes at least one round` stands for a success returned from inside a loop.
- `examined` lists the lines behind an absence. `not followed` lists places that may hide a check.

## `suspect diff`

| Kind | Meaning |
|---|---|
| `removed` | a check is gone |
| `weakened` | it ran on every path and now runs only on some |
| `unbound` | an account was tied to something and is not any more, or is new and has no check |
| `no-signer` | nobody has to sign any more |
| `changed` | a check was replaced by another one about the same thing |
| `unclear` | a check is gone from view, but a place that could not be followed may hold it |
| `added`, `strengthened` | the reverse of the first two |
| `instruction-removed`, `instruction-added` | |

A check is compared when it is about who or what an account is: a signature, a type, an address, a comparison with a key, or an
equality between something read from two different accounts, such as `batch.index == proposal.index`.

| Exit code | Meaning |
|---|---|
| 0 | the versions were compared; with `--fail-on`, no change of those kinds was found |
| 2 | an error. With `--fail-on` also: a file of the new version could not be opened or parsed, so the answer is not known |
| 3 | `--fail-on <kind>[,<kind>]` was given and there is a change of that kind |

Use `--fail-on loss` to stop on every kind that can hide a lost or undecidable check (`removed`, `weakened`, `unbound`,
`no-signer`, `changed`, `unclear`). Individual kinds still work when you want a narrower filter.

A file that could not be read is named in every format, with the version it belongs to. An instruction that was declared in it is
`unclear`, not `instruction-removed`. A file that is unreadable in the same way in both versions, byte for byte, is named too but
does not stop `--fail-on`, because it holds no change.

With `--git old..new` both versions are read from the repository; the working tree is not touched.

## JSON

- `suspect map --json` follows [`suspect.map/v2`](../schemas/suspect.map.v2.schema.json), `suspect diff --json` follows
  [`suspect.diff/v1`](../schemas/suspect.diff.v1.schema.json). Fields may be added within a major version; none is removed
  or changes its meaning.
- `--sarif` prints SARIF 2.1.0. Every result has level `note`.
- Two runs on the same files give the same bytes.
- There is no severity, score or verdict in any format.
