#!/usr/bin/env python3
"""Plant single, minimal, known-class bugs in an Anchor program (prompt 3.4).

A planted bug removes one protection of a known mechanism class at a known
location, in a clone at a pinned commit. It measures detection of removed
protections. It is never reported as real-bug recall and never enters the
section 11 verdict.

Operators are written from the mechanism vocabulary's class definitions, not
from the generator code. Each operator returns candidate single edits; the
mutant is the original source with exactly one edit applied. The mutant must
still parse: `structural_ok` checks balanced delimiters outside strings,
chars and comments (a static check; no compile).

    plant.py --repo <path> --repo-id <id> --repo-url <url> \
        --roles eval/repo_roles.json --out-dir <dir> --private <manifest> --public <public>
    plant.py --self-test
    plant.py --materialize <private-manifest> --mutant <mutant_id> --dest <dir>

Splits: a TUNE repo yields PLANT-TUNE mutants; a PLANT-TEST repo yields
PLANT-TEST mutants. Any other role is refused. The public manifest carries
hashes and repo ids only, never a local path.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import sys
from dataclasses import dataclass
from pathlib import Path

# The operator vocabulary. `class` is a mechanism id from vocab/mechanisms.yaml.
#
# Each operator is written from the mechanism's definition, not from any
# generator's matching rule, so that a generator that keys on a different
# surface of the same shape still has to find it.
OPERATORS = {
    "drop_has_one": "account-relation-unchecked",
    "drop_constraint_key_eq": "account-relation-unchecked",
    "drop_require_keys_eq": "account-relation-unchecked",
    "signer_to_unchecked": "signer-missing",
    "account_to_unchecked": "account-owner-unchecked",
    "drop_seeds": "pda-seed-collision",
    "bump_from_literal": "pda-noncanonical-bump",
    "drop_close": "account-revival",
    "init_to_init_if_needed": "account-revival",
    # `rounding-precision`: "an integer division's truncated result is used as
    # if it were exact". Inverting a multiply-then-divide into
    # divide-then-multiply makes the truncation happen before the scale.
    "reverse_mul_div": "rounding-precision",
    # `account-mutability`: "an account a path must write is accepted without
    # the writability its use requires". Dropping the `mut` clause from an
    # `#[account(...)]` attribute removes exactly that grant.
    "drop_account_mut": "account-mutability",
    # R5 production forms (written from the mechanism definitions and the forms
    # production Anchor code uses; no generator source was consulted for the
    # patterns, but the same session built the generators, which the report
    # states as a limit).
    #
    # `account-relation-unchecked`: an account the instruction trusts is no
    # longer tied to the account or constant it was tied to.
    "drop_address": "account-relation-unchecked",
    "drop_token_authority": "account-relation-unchecked",
    "drop_token_mint": "account-relation-unchecked",
    "drop_require_cmp": "account-relation-unchecked",
    "cpi_authority_swap": "account-relation-unchecked",
    # `account-owner-unchecked`: a typed or loaded account becomes a raw one.
    "boxed_account_to_unchecked": "account-owner-unchecked",
    "loader_to_unchecked": "account-owner-unchecked",
}


@dataclass
class Edit:
    start: int
    end: int
    replacement: str
    operator: str
    note: str


def sha256(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def line_of(text: str, offset: int) -> int:
    return text.count("\n", 0, offset) + 1


def structural_ok(text: str) -> bool:
    """Balanced (), [], {} outside strings, char literals, line and block comments."""
    stack = []
    i = 0
    n = len(text)
    while i < n:
        c = text[i]
        if c == "/" and i + 1 < n and text[i + 1] == "/":
            j = text.find("\n", i)
            i = n if j < 0 else j + 1
            continue
        if c == "/" and i + 1 < n and text[i + 1] == "*":
            j = text.find("*/", i + 2)
            i = n if j < 0 else j + 2
            continue
        if c == '"':
            i += 1
            while i < n:
                if text[i] == "\\":
                    i += 2
                    continue
                if text[i] == '"':
                    i += 1
                    break
                i += 1
            continue
        if c == "'":
            # char literal or lifetime; a lifetime has no closing quote nearby
            j = i + 1
            if j < n and text[j] == "\\":
                j += 2
            else:
                j += 1
            if j < n and text[j] == "'":
                i = j + 1
                continue
            i += 1
            continue
        if c in "([{":
            stack.append(c)
        elif c in ")]}":
            if not stack or "([{".index(stack.pop()) != ")]}".index(c):
                return False
        i += 1
    return not stack


def in_code(text: str, offset: int) -> bool:
    """Whether `offset` is outside comments and string/char literals.

    A text-rewriting operator must not edit a doc comment or a log message; the
    scanner mirrors `structural_ok`'s lexer.
    """
    i = 0
    n = len(text)
    while i < n:
        c = text[i]
        if c == "/" and i + 1 < n and text[i + 1] == "/":
            j = text.find("\n", i)
            end = n if j < 0 else j + 1
            if i < offset < end:
                return False
            i = end
            continue
        if c == "/" and i + 1 < n and text[i + 1] == "*":
            j = text.find("*/", i + 2)
            end = n if j < 0 else j + 2
            if i < offset < end:
                return False
            i = end
            continue
        if c == '"':
            j = i + 1
            while j < n:
                if text[j] == "\\":
                    j += 2
                    continue
                if text[j] == '"':
                    j += 1
                    break
                j += 1
            if i < offset < j:
                return False
            i = j
            continue
        if i == offset:
            return True
        i += 1
    return offset >= n


def _balanced(text: str, open_at: int, open_c: str, close_c: str) -> int:
    """Index just past the matching close char, or -1."""
    depth = 0
    i = open_at
    while i < len(text):
        if text[i] == open_c:
            depth += 1
        elif text[i] == close_c:
            depth -= 1
            if depth == 0:
                return i + 1
        i += 1
    return -1


def _attributes(text: str):
    """Yield (start, end) of every `#[account(...)]` attribute body."""
    for m in re.finditer(r"#\[account\s*\(", text):
        start = m.end() - 1  # at '('
        end = _balanced(text, start, "(", ")")
        if end > 0:
            yield start, end


def _drop_clause(attr: str, pattern: str) -> str | None:
    """Remove one comma-separated clause matching `pattern` from an attribute body."""
    m = re.search(pattern, attr)
    if not m:
        return None
    s, e = m.span()
    # Eat a following comma and whitespace, or a preceding comma if last.
    rest = attr[e:]
    m2 = re.match(r"\s*,\s*", rest)
    if m2:
        e += m2.end()
    else:
        before = re.search(r",\s*$", attr[:s])
        if before:
            s = before.start()
    return attr[:s] + attr[e:]


def _toplevel_clause(body: str, key_pattern: str):
    """Span (start, end) of a top-level `key = value` clause of an attribute
    body `( ... )`, including one separating comma, or None. `value` may contain
    nested brackets, strings and `::` paths; only a depth-0 comma ends it."""
    inner_depth = 0
    i = 1
    n = len(body)
    clause_start = i
    clauses = []
    while i < n - 1:
        c = body[i]
        if c == '"':
            i += 1
            while i < n - 1 and body[i] != '"':
                i += 2 if body[i] == "\\" else 1
        elif c in "([{":
            inner_depth += 1
        elif c in ")]}":
            inner_depth -= 1
        elif c == "," and inner_depth == 0:
            clauses.append((clause_start, i))
            clause_start = i + 1
        i += 1
    clauses.append((clause_start, n - 1))
    for k, (a, b) in enumerate(clauses):
        text = body[a:b]
        if re.match(rf"\s*(?:{key_pattern})\s*=", text):
            if k + 1 < len(clauses):
                return a, clauses[k + 1][0]
            if k > 0:
                return clauses[k - 1][1], b
            return a, b
    return None


def edits_for(text: str) -> list[Edit]:
    out: list[Edit] = []
    for start, end in _attributes(text):
        body = text[start:end]
        # has_one = target
        new = _drop_clause(body, r"\bhas_one\s*=\s*[A-Za-z_][A-Za-z0-9_]*(\s*@\s*[^,\]]+)?")
        if new is not None:
            out.append(Edit(start, end, new, "drop_has_one", "removed a has_one relation"))
        # constraint = a == b.key() (drop one conjunct)
        m = re.search(r"\bconstraint\s*=\s*", body)
        if m:
            cstart = m.end()
            cend = cstart
            depth = 0
            while cend < len(body):
                ch = body[cend]
                if ch in "([{":
                    depth += 1
                elif ch in ")]}":
                    if depth == 0:
                        break
                    depth -= 1
                elif ch == "," and depth == 0:
                    break
                cend += 1
            expr = body[cstart:cend]
            parts = re.split(r"(\s*&&\s*)", expr)
            for i in range(0, len(parts), 2):
                if re.search(r"\.\s*key\s*\(\s*\)", parts[i]) and "==" in parts[i]:
                    kept = [p for j, p in enumerate(parts) if j != i and j != i + 1]
                    newexpr = "".join(kept).strip()
                    if newexpr:
                        out.append(
                            Edit(
                                start + cstart,
                                start + cend,
                                newexpr,
                                "drop_constraint_key_eq",
                                "removed a key-equality conjunct from a constraint",
                            )
                        )
                    break
        # seeds = [..] (+ bump)
        new = _drop_clause(body, r"\bseeds\s*=\s*\[[^\]]*\](\s*,\s*bump(\s*=\s*[^,\]]+)?)?")
        if new is not None:
            out.append(Edit(start, end, new, "drop_seeds", "removed a seeds/bump binding"))
        # bump -> bump = 1u8
        m = re.search(r"(?<![A-Za-z0-9_])bump(?![A-Za-z0-9_])(?!\s*=)", body)
        if m and "seeds" in body:
            out.append(
                Edit(
                    start + m.start(),
                    start + m.end(),
                    "bump = 1u8",
                    "bump_from_literal",
                    "replaced a canonical/explicit bump with a literal",
                )
            )
        # close = expr
        new = _drop_clause(body, r"\bclose\s*=\s*[^,\])]+")
        if new is not None:
            out.append(Edit(start, end, new, "drop_close", "removed a close constraint"))
        # init -> init_if_needed (the account can be re-initialised later)
        m = re.search(r"(?<![A-Za-z0-9_])init(?![A-Za-z0-9_])", body)
        if m:
            out.append(
                Edit(
                    start + m.start(),
                    start + m.end(),
                    "init_if_needed",
                    "init_to_init_if_needed",
                    "made an initialisation idempotent (a second call re-initialises live state)",
                )
            )
        # R5 production forms inside `#[account(..)]`.
        for op, key, note in (
            ("drop_address", r"address", "removed an `address =` pin"),
            (
                "drop_token_authority",
                r"(?:associated_)?token::authority|associated_token::authority",
                "removed a token-account authority binding",
            ),
            (
                "drop_token_mint",
                r"(?:associated_)?token::mint|associated_token::mint",
                "removed a token-account mint binding",
            ),
        ):
            span = _toplevel_clause(body, key)
            if span is not None:
                a, b = span
                out.append(Edit(start + a, start + b, "", op, note))
        # mut -> (nothing): the account the path must write is no longer granted
        # writability. `init`, `close` and `realloc` imply `mut`, so removing the
        # token there changes nothing and is skipped.
        implied = re.search(r"\b(init|init_if_needed|close|realloc)\b", body)
        if not implied:
            new = _drop_clause(body, r"(?<![A-Za-z0-9_.])mut(?![A-Za-z0-9_])")
            if new is not None:
                out.append(
                    Edit(
                        start,
                        end,
                        new,
                        "drop_account_mut",
                        "dropped `mut`: an account the path writes is now accepted read-only",
                    )
                )
    # require_keys_eq!(..);
    for m in re.finditer(r"require_keys_eq!\s*\(", text):
        open_at = m.end() - 1
        end = _balanced(text, open_at, "(", ")")
        if end > 0 and end < len(text) and text[end] == ";":
            end += 1
        if end > 0:
            out.append(
                Edit(m.start(), end, "", "drop_require_keys_eq", "removed a require_keys_eq! guard")
            )
    # R5: a handler-level `require!(a.key() == b.field, ..)` comparison deleted.
    for m in re.finditer(r"\brequire(?:_eq)?!\s*\(", text):
        open_at = m.end() - 1
        end = _balanced(text, open_at, "(", ")")
        if end > 0 and end < len(text) and text[end] == ";":
            end += 1
        if end > 0 and in_code(text, m.start()):
            inner = text[open_at:end]
            first = re.split(r",\s*(?![^()]*\))", inner[1:], maxsplit=1)[0]
            if re.search(r"\.\s*key\s*\(\s*\)", first) and "==" in first:
                out.append(
                    Edit(m.start(), end, "", "drop_require_cmp", "removed a require! key comparison")
                )
    # R5: a CPI account struct's `authority` swapped with its `to` account.
    for m in re.finditer(r"\b(?:Transfer|TransferChecked|MintTo|Burn)\s*(?:<[^>{]*>)?\s*\{", text):
        open_at = m.end() - 1
        end = _balanced(text, open_at, "{", "}")
        if end < 0 or not in_code(text, m.start()):
            continue
        body = text[open_at + 1 : end - 1]
        auth = re.search(r"\bauthority\s*:\s*([^,]+?)\s*(?:,|$)", body)
        other = re.search(r"(?<![A-Za-z0-9_])to\s*:\s*([^,]+?)\s*(?:,|$)", body)
        if auth and other and auth.group(1) != other.group(1):
            a0, a1 = open_at + 1 + auth.start(1), open_at + 1 + auth.end(1)
            o0, o1 = open_at + 1 + other.start(1), open_at + 1 + other.end(1)
            lo, hi = sorted([(a0, a1), (o0, o1)])
            av, ov = text[a0:a1], text[o0:o1]
            first, second = (av, ov) if (a0, a1) == lo else (ov, av)
            out.append(
                Edit(
                    lo[0],
                    hi[1],
                    second + text[lo[1] : hi[0]] + first,
                    "cpi_authority_swap",
                    "swapped the CPI authority account with another account of the call",
                )
            )
    # R5: Box<Account<'info, T>> and AccountLoader<'info, T> to a raw account.
    for m in re.finditer(r"\bBox\s*<\s*Account\s*<\s*'info\s*,\s*[A-Za-z_][A-Za-z0-9_:]*\s*>\s*>", text):
        out.append(
            Edit(m.start(), m.end(), "UncheckedAccount<'info>", "boxed_account_to_unchecked", "dropped a boxed typed-account owner/discriminator check")
        )
    for m in re.finditer(r"\bAccountLoader\s*<\s*'info\s*,\s*[A-Za-z_][A-Za-z0-9_:]*\s*>", text):
        out.append(
            Edit(m.start(), m.end(), "UncheckedAccount<'info>", "loader_to_unchecked", "dropped a zero-copy loader's owner/discriminator check")
        )
    # `a * b / c` -> `(a / c) * b`: the multiply-then-divide order (safe) is
    # inverted so the truncated quotient is scaled afterwards.
    ident = r"[A-Za-z_][A-Za-z0-9_]*(?:\.(?:get\s*\(\s*\)|[A-Za-z_][A-Za-z0-9_]*))?"
    for m in re.finditer(
        rf"(?P<a>{ident})\s*\*\s*(?P<b>{ident})\s*/\s*(?P<c>{ident})", text
    ):
        if not in_code(text, m.start()):
            continue
        out.append(
            Edit(
                m.start(),
                m.end(),
                f"({m.group('a')} / {m.group('c')}) * {m.group('b')}",
                "reverse_mul_div",
                "divided before multiplying: the truncation now happens before the scale",
            )
        )
    # `.checked_mul(x).checked_div(y)` -> `.checked_div(y).checked_mul(x)`: the
    # method-chain form of the same inversion.
    for m in re.finditer(
        r"\.checked_mul\(\s*(?P<b>[^()]*?)\s*\)\s*\.\s*checked_div\(\s*(?P<c>[^()]*?)\s*\)", text
    ):
        if not in_code(text, m.start()):
            continue
        out.append(
            Edit(
                m.start(),
                m.end(),
                f".checked_div({m.group('c')}).checked_mul({m.group('b')})",
                "reverse_mul_div",
                "checked division now runs before the multiplication",
            )
        )
    # Signer<'info> -> UncheckedAccount<'info>
    for m in re.finditer(r"\bSigner\s*<\s*'info\s*>", text):
        out.append(
            Edit(m.start(), m.end(), "UncheckedAccount<'info>", "signer_to_unchecked", "dropped a Signer guarantee")
        )
    # Account<'info, T> -> UncheckedAccount<'info>
    for m in re.finditer(r"\bAccount\s*<\s*'info\s*,\s*[A-Za-z_][A-Za-z0-9_:]*\s*>", text):
        if re.search(r"Box\s*<\s*$", text[: m.start()]):
            continue  # reported by `boxed_account_to_unchecked`
        out.append(
            Edit(m.start(), m.end(), "UncheckedAccount<'info>", "account_to_unchecked", "dropped a typed-account owner/discriminator check")
        )
    # Keep only edits that produce a balanced file and a real change, and dedupe
    # by (operator, file content hash) at the caller.
    ok = []
    for e in out:
        mutant = text[: e.start] + e.replacement + text[e.end :]
        if mutant != text and structural_ok(mutant):
            ok.append(e)
    return ok


def enclosing_fn(text: str, offset: int) -> str:
    """Best-effort enclosing function name by scanning backwards for `fn name(`."""
    head = text[:offset]
    for m in reversed(list(re.finditer(r"\bfn\s+([A-Za-z_][A-Za-z0-9_]*)", head))):
        return m.group(1)
    return ""


def norm_repo(url: str) -> str:
    return (
        url.strip()
        .rstrip("/")
        .removesuffix(".git")
        .lower()
        .removeprefix("https://")
        .removeprefix("http://")
    )


def role_split(roles: dict, repo_url: str) -> str:
    want = norm_repo(repo_url)
    for r in roles.get("repos", []):
        if norm_repo(r["repo"]) == want:
            if r["role"] == "TUNE":
                return "PLANT-TUNE"
            if r["role"] == "PLANT-TEST":
                return "PLANT-TEST"
            raise SystemExit(f"{repo_url}: role {r['role']} cannot carry planted mutants")
    raise SystemExit(f"{repo_url}: not in eval/repo_roles.json")


def plant_repo(
    repo: Path,
    repo_id: str,
    repo_url: str,
    roles: dict,
    out_dir: Path,
) -> tuple[list[dict], list[dict]]:
    split = role_split(roles, repo_url)
    private, public = [], []
    seen: set[str] = set()
    for dirpath, dirnames, files in os.walk(repo):
        dirnames[:] = [d for d in dirnames if d not in {".git", "target", "node_modules", "vendor"}]
        for fn in sorted(files):
            if not fn.endswith(".rs"):
                continue
            path = Path(dirpath) / fn
            rel = path.relative_to(repo).as_posix()
            try:
                text = path.read_text(encoding="utf-8")
            except (OSError, UnicodeDecodeError):
                continue
            has_attr_site = (
                "#[account" in text
                or "require_keys_eq!" in text
                or "Signer<" in text
                or "checked_div" in text
            )
            has_arith_site = any("*" in line and "/" in line for line in text.splitlines())
            if not has_attr_site and not has_arith_site:
                continue
            for e in edits_for(text):
                mutant = text[: e.start] + e.replacement + text[e.end :]
                h = sha256(mutant)
                key = f"{e.operator}:{h}"
                if key in seen:
                    continue
                seen.add(key)
                mid = f"{e.operator}-{h[:12]}"
                line = line_of(text, e.start)
                private.append(
                    {
                        "mutant_id": mid,
                        "operator": e.operator,
                        "class": OPERATORS[e.operator],
                        "repo_id": repo_id,
                        "file": rel,
                        "line_start": line,
                        "line_end": line_of(text, max(e.start, e.end)),
                        "function": enclosing_fn(text, e.start),
                        "note": e.note,
                        "original_sha256": sha256(text),
                        "mutant_sha256": h,
                        "split": split,
                        "original": str(repo.resolve()),
                        "mutant_file": mutant,
                    }
                )
                public.append(
                    {k: v for k, v in private[-1].items() if k not in ("original", "mutant_file")}
                )
    out_dir.mkdir(parents=True, exist_ok=True)
    (out_dir / "private.json").write_text(
        json.dumps({"schema": "suspect.planted_manifest/v1", "mutants": private}, indent=2) + "\n",
        encoding="utf-8",
        newline="\n",
    )
    (out_dir / "public.json").write_text(
        json.dumps({"schema": "suspect.planted_manifest/v1", "public": True, "mutants": public}, indent=2)
        + "\n",
        encoding="utf-8",
        newline="\n",
    )
    return private, public


def materialize(manifest: dict, mutant_id: str, dest: Path) -> None:
    entry = next((m for m in manifest["mutants"] if m["mutant_id"] == mutant_id), None)
    if entry is None:
        raise SystemExit(f"{mutant_id}: not in manifest")
    src = Path(entry["original"])
    if dest.exists() and any(dest.iterdir()):
        raise SystemExit(f"{dest}: destination is not empty")
    # Hardlink the tree (cheap, read-only on the original), then write the edit.
    for dirpath, dirnames, files in os.walk(src):
        dirnames[:] = [d for d in dirnames if d not in {".git", "target", "node_modules", "vendor"}]
        rel_dir = Path(dirpath).relative_to(src)
        (dest / rel_dir).mkdir(parents=True, exist_ok=True)
        for fn in files:
            s = Path(dirpath) / fn
            d = dest / rel_dir / fn
            try:
                os.link(s, d)
            except OSError:
                d.write_bytes(s.read_bytes())
    target = dest / entry["file"]
    target.parent.mkdir(parents=True, exist_ok=True)
    if target.exists():
        target.unlink()
    target.write_text(entry["mutant_file"], encoding="utf-8", newline="")
    if sha256(target.read_text(encoding="utf-8")) != entry["mutant_sha256"]:
        raise SystemExit("materialized mutant hash mismatch")


def self_test() -> int:
    fixture = """
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> {
        require_keys_eq!(ctx.accounts.vault.authority, ctx.accounts.authority.key());
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(mut, has_one = authority, seeds = [b"v", authority.key().as_ref()], bump)]
    pub vault: Account<'info, Vault>,
    #[account(mut, constraint = vault.owner == owner.key() && vault.mint == mint.key())]
    pub other: Account<'info, Vault>,
    #[account(close = authority)]
    pub closed: Account<'info, Vault>,
    #[account(init, payer = authority, space = 40)]
    pub fresh: Account<'info, Vault>,
    pub authority: Signer<'info>,
    pub owner: Signer<'info>,
    pub mint: Account<'info, Mint>,
    #[account(address = config.treasury, mut)]
    pub treasury: UncheckedAccount<'info>,
    #[account(mut, token::authority = authority, token::mint = mint)]
    pub vault_ta: Account<'info, TokenAccount>,
    pub big: Box<Account<'info, Vault>>,
    pub zc: AccountLoader<'info, Zc>,
    pub config: Account<'info, Vault>,
}
#[account]
pub struct Vault { pub authority: Pubkey, pub owner: Pubkey, pub mint: Pubkey }

pub fn pay(ctx: Context<Go>, amount: u64) -> Result<()> {
    require!(ctx.accounts.vault.owner == ctx.accounts.owner.key(), Err::Bad);
    require!(amount > 0, Err::Zero);
    token::transfer(
        CpiContext::new(
            ctx.accounts.token_program.to_account_info(),
            Transfer {
                from: ctx.accounts.vault_ta.to_account_info(),
                to: ctx.accounts.dest.to_account_info(),
                authority: ctx.accounts.authority.to_account_info(),
            },
        ),
        amount,
    )
}

pub fn share(amount: u64, total: u64, supply: u64) -> u64 {
    let out = amount * supply / total;
    let chained = (amount as u128).checked_mul(supply as u128).checked_div(total as u128);
    out + chained.unwrap_or(0) as u64
}
"""
    assert structural_ok(fixture)
    edits = edits_for(fixture)
    by_op: dict[str, int] = {}
    for e in edits:
        by_op[e.operator] = by_op.get(e.operator, 0) + 1
        mutant = fixture[: e.start] + e.replacement + fixture[e.end :]
        assert mutant != fixture
        assert structural_ok(mutant), (e.operator, e.start)
    # Every operator must have a positive site.
    for op in OPERATORS:
        assert by_op.get(op, 0) >= 1, f"{op}: no positive site ({by_op})"
    # Negative: a clean program with no constraint yields no edit.
    clean = "#[program] pub mod x { use super::*; pub fn a() {} }\npub struct S { pub x: u64 }\n"
    assert not edits_for(clean), edits_for(clean)
    # Negatives for the R5 forms: a numeric require, an address-less attribute,
    # a plain (unboxed) Account and a struct with one account role only.
    neg = (
        "#[derive(Accounts)] pub struct A<'info> { #[account(mut)] pub v: Account<'info, V>, }\n"
        "pub fn f(ctx: Context<A>, n: u64) -> Result<()> { require!(n > 0, E::Z); Ok(()) }\n"
        "pub fn g() { let t = Transfer { authority: a }; }\n"
    )
    ops = {e.operator for e in edits_for(neg)}
    for op in (
        "drop_address",
        "drop_token_authority",
        "drop_token_mint",
        "drop_require_cmp",
        "cpi_authority_swap",
        "boxed_account_to_unchecked",
        "loader_to_unchecked",
    ):
        assert op not in ops, f"{op} fired on a negative fixture"
    # `address` is not matched inside another clause name, and a `drop_address`
    # edit removes exactly the clause.
    one = [e for e in edits_for(fixture) if e.operator == "drop_address"]
    assert len(one) == 1 and fixture[one[0].start : one[0].end].strip().startswith("address"), one
    swap = [e for e in edits_for(fixture) if e.operator == "cpi_authority_swap"]
    assert len(swap) == 1 and "authority: ctx.accounts.dest" in (
        fixture[: swap[0].start] + swap[0].replacement + fixture[swap[0].end :]
    ), swap
    # Plant -> unplant restores the original bytes exactly.
    e = edits[0]
    mutant = fixture[: e.start] + e.replacement + fixture[e.end :]
    restored = mutant[: e.start] + fixture[e.start : e.end] + mutant[e.start + len(e.replacement) :]
    assert restored == fixture
    # Content-hash dedupe: identical (operator, mutant) pairs hash equal.
    assert sha256(fixture[: e.start] + e.replacement + fixture[e.end :]) == sha256(mutant)
    # Structural check rejects a broken file.
    assert not structural_ok("fn a() { let x = (1; }")
    print(f"plant.py --self-test OK ({len(edits)} edits, {len(by_op)} operators)")
    return 0


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--repo")
    ap.add_argument("--repo-id")
    ap.add_argument("--repo-url")
    ap.add_argument("--roles", default="eval/repo_roles.json")
    ap.add_argument("--out-dir")
    ap.add_argument("--materialize")
    ap.add_argument("--mutant")
    ap.add_argument("--dest")
    args = ap.parse_args()
    if args.self_test:
        return self_test()
    if args.materialize:
        manifest = json.loads(Path(args.materialize).read_text(encoding="utf-8"))
        materialize(manifest, args.mutant, Path(args.dest))
        print(f"materialized {args.mutant} -> {args.dest}")
        return 0
    if not (args.repo and args.repo_id and args.repo_url and args.out_dir):
        ap.error("--repo, --repo-id, --repo-url and --out-dir are required")
    roles = json.loads(Path(args.roles).read_text(encoding="utf-8"))
    private, public = plant_repo(
        Path(args.repo), args.repo_id, args.repo_url, roles, Path(args.out_dir)
    )
    print(f"planted {len(private)} mutants ({len(public)} public) in {args.out_dir}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
