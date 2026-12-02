#!/usr/bin/env python3
"""Build data/cpi_contracts.json from the pinned callee sources (R5 E2).

    cpi_contracts_build.py CLONES_DIR            writes data/cpi_contracts.json
    cpi_contracts_build.py CLONES_DIR --check    verifies the committed file

CLONES_DIR holds one clone per `sources` entry, named by its key, checked out at
the pinned commit. Every claim below carries a `needle`: a short substring that
must appear on the cited line, found inside the named function. `--check` fails if
a cited line no longer contains its needle, so a citation cannot drift silently.
The table states what each callee validates and what it does NOT; it is a set of
facts about the callee's source, never a verdict about a caller.
"""
import json
import subprocess
import sys
from pathlib import Path

SOURCES = {
    "spl_token": ("https://github.com/solana-program/token", "4b648c592f08d080c42dacad765ce6f8e39c8bee", "token"),
    "spl_token_2022": ("https://github.com/solana-program/token-2022", "82b27f08934328081b742da93fc132b0372a3465", "token-2022"),
    "system": ("https://github.com/anza-xyz/agave", "8fe92e1e425c8cde384e7894424af1ff910cfc03", "agave"),
    "associated_token": ("https://github.com/solana-program/associated-token-account", "6df5f27a328ef4c433c006ccbd9a824585a991ad", "associated-token-account"),
    "token_metadata": ("https://github.com/metaplex-foundation/mpl-token-metadata", "7ce760f9e010cb9819ffd7dd86986a44691bd1f8", "mplmd"),
}
FILES = {
    "spl_token": "program/src/processor.rs",
    "spl_token_2022": "program/src/processor.rs",
    "system": "programs/system/src/system_processor.rs",
    "associated_token": "program/src/processor.rs",
}


def C(source, fn, needle, file=None):
    return {"source": source, "file": file or FILES[source], "fn": fn, "needle": needle}


def V(kind, between, text, cite):
    return {"kind": kind, "between": between, "text": text, "cite": cite}


def token_family(src, own, fnname_of):
    """The SPL Token and Token-2022 processors share their validation shape."""
    t = lambda fn, needle: C(src, fnname_of[fn], needle)
    owner_call = "Self::validate_owner("
    return [
        {
            "callee": f"{own}::transfer",
            "also": [f"{own}::transfer_checked"],
            "accounts": ["source", "destination", "authority"],
            "validates": [
                V("relation", ["authority", "source"], "authority.key == source.owner (or its delegate), and authority signed or a multisig quorum signed", t("transfer", owner_call)),
                V("relation", ["destination", "source"], "destination.mint == source.mint", t("transfer", "MintMismatch")),
                V("state", ["source"], "source and destination unpack as initialised token accounts and are not frozen", t("transfer", "is_frozen()")),
                V("amount", ["source"], "source.amount >= amount", t("transfer", "InsufficientFunds")),
            ],
            "does_not_validate": [
                "that source or destination is the account the caller meant (no relation to any caller state)",
                "who owns destination (any token account of the same mint is accepted)",
                "the caller's own business rule on amount or direction",
            ],
        },
        {
            "callee": f"{own}::mint_to",
            "also": [f"{own}::mint_to_checked"],
            "accounts": ["mint", "destination", "authority"],
            "validates": [
                V("relation", ["authority", "mint"], "authority.key == mint.mint_authority, and it signed or a multisig quorum signed", t("mint_to", owner_call)),
                V("relation", ["destination", "mint"], "destination.mint == mint.key", t("mint_to", "MintMismatch")),
            ],
            "does_not_validate": [
                "that mint is the mint the caller meant",
                "who owns destination",
            ],
        },
        {
            "callee": f"{own}::burn",
            "also": [f"{own}::burn_checked"],
            "accounts": ["source", "mint", "authority"],
            "validates": [
                V("relation", ["authority", "source"], "authority.key == source.owner (or its delegate), and it signed or a multisig quorum signed", t("burn", owner_call)),
                V("relation", ["source", "mint"], "source.mint == mint.key", t("burn", "MintMismatch")),
            ],
            "does_not_validate": [
                "that source is the account the caller meant",
            ],
        },
        {
            "callee": f"{own}::close_account",
            "accounts": ["source", "destination", "authority"],
            "validates": [
                V("relation", ["authority", "source"], "authority.key == source.close_authority, or source.owner when none is set, and it signed", t("close_account", owner_call)),
                V("state", ["source"], "a non-native source must have amount == 0", t("close_account", "is_native()")),
            ],
            "does_not_validate": [
                "who destination is: the lamports go to whichever account the caller passes",
            ],
        },
        {
            "callee": f"{own}::set_authority",
            "accounts": ["account_or_mint", "current_authority"],
            "validates": [
                V("relation", ["current_authority", "account_or_mint"], "current_authority.key == the current authority of the selected authority type, and it signed", t("set_authority", owner_call)),
            ],
            "does_not_validate": [
                "the new authority (any key, or none, is accepted)",
            ],
        },
        {
            "callee": f"{own}::approve",
            "also": [f"{own}::approve_checked"],
            "accounts": ["source", "delegate", "owner"],
            "validates": [
                V("relation", ["owner", "source"], "owner.key == source.owner, and it signed", t("approve", owner_call)),
            ],
            "does_not_validate": [
                "who the delegate is (any key is accepted)",
            ],
        },
        {
            "callee": f"{own}::revoke",
            "accounts": ["source", "owner"],
            "validates": [
                V("relation", ["owner", "source"], "owner.key == source.owner, and it signed", t("revoke", owner_call)),
            ],
            "does_not_validate": [],
        },
    ]


def entries():
    tok = token_family(
        "spl_token", "spl_token",
        {"transfer": "pub fn process_transfer", "mint_to": "pub fn process_mint_to", "burn": "pub fn process_burn",
         "close_account": "pub fn process_close_account", "set_authority": "pub fn process_set_authority",
         "approve": "pub fn process_approve", "revoke": "pub fn process_revoke"},
    )
    t22 = token_family(
        "spl_token_2022", "spl_token_2022",
        {"transfer": "fn process_transfer", "mint_to": "fn process_mint_to", "burn": "fn process_burn",
         "close_account": "fn process_close_account", "set_authority": "fn process_set_authority",
         "approve": "fn process_approve", "revoke": "fn process_revoke"},
    )
    system = [
        {
            "callee": "system::transfer",
            "accounts": ["from", "to"],
            "validates": [
                V("signer", ["from"], "from must have signed", C("system", "fn transfer(", "is_instruction_account_signer(from_account_index)")),
                V("state", ["from"], "from must carry no data", C("system", "fn transfer_verified(", "from.get_data().is_empty()")),
                V("amount", ["from"], "from.lamports >= amount", C("system", "fn transfer_verified(", "lamports > from.get_lamports()")),
            ],
            "does_not_validate": ["that to is the account the caller meant", "any relation between from and the caller's state"],
        },
        {
            "callee": "system::create_account",
            "accounts": ["from", "to"],
            "validates": [
                V("state", ["to"], "to must hold no lamports yet", C("system", "fn create_account(", "to.get_lamports() > 0")),
                V("signer", ["to"], "to must have signed (a PDA signs through invoke_signed)", C("system", "fn allocate(", "address.is_signer(signers)")),
                V("state", ["to"], "to must be empty and owned by the system program", C("system", "fn allocate(", "system_program::check_id(account.get_owner())")),
                V("signer", ["from"], "from must have signed (through its transfer)", C("system", "fn transfer(", "is_instruction_account_signer(from_account_index)")),
            ],
            "does_not_validate": ["that the new owner program is the one the caller meant", "any derivation of to's address"],
        },
        {
            "callee": "system::assign",
            "accounts": ["account"],
            "validates": [
                V("signer", ["account"], "account must have signed (unless it is already owned by the new owner)", C("system", "fn assign(", "address.is_signer(signers)")),
            ],
            "does_not_validate": ["the new owner"],
        },
        {
            "callee": "system::allocate",
            "accounts": ["account"],
            "validates": [
                V("signer", ["account"], "account must have signed", C("system", "fn allocate(", "address.is_signer(signers)")),
                V("state", ["account"], "account must be empty and system-owned", C("system", "fn allocate(", "AccountAlreadyInUse")),
            ],
            "does_not_validate": ["that space is the size the caller's type needs"],
        },
    ]
    ata = []
    for name, also in (("create", None), ("create_idempotent", None)):
        e = {
            "callee": f"associated_token::{name}",
            "accounts": ["funder", "associated_token_account", "wallet", "mint", "system_program", "token_program"],
            "validates": [
                V("derivation", ["associated_token_account", "wallet", "mint", "token_program"], "associated_token_account == the address derived from [wallet, token_program, mint]", C("associated_token", "fn process_create_associated_token_account", "InvalidSeeds")),
                V("state", ["associated_token_account"], "a new account must be system-owned", C("associated_token", "fn process_create_associated_token_account", "IllegalOwner")),
            ],
            "does_not_validate": [
                "that token_program is the real Token or Token-2022 program: the id is only used in the derivation and invoked",
                "that wallet or mint are the accounts the caller meant",
                "that funder is a signer the caller controls (the system program checks the signature)",
            ],
        }
        if name == "create_idempotent":
            e["validates"].append(V("relation", ["associated_token_account", "wallet"], "an existing token account must have owner == wallet and mint == mint", C("associated_token", "fn process_create_associated_token_account", "InvalidOwner")))
        ata.append(e)
    return tok + t22 + system + ata


def resolve(c, clones):
    path = Path(clones) / SOURCES[c["source"]][2] / c["file"]
    lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    start = next((i for i, l in enumerate(lines) if c["fn"] in l), None)
    if start is None:
        raise SystemExit(f"{c['source']}: function {c['fn']!r} not found in {c['file']}")
    for j in range(start, min(start + 220, len(lines))):
        if c["needle"] in lines[j]:
            return j + 1
    raise SystemExit(f"{c['source']}: {c['needle']!r} not found within 220 lines of {c['fn']!r}")


def build(clones):
    for key, (url, commit, d) in SOURCES.items():
        head = subprocess.check_output(["git", "-C", str(Path(clones) / d), "rev-parse", "HEAD"], text=True).strip()
        if head != commit:
            raise SystemExit(f"{key}: clone is at {head}, pinned {commit}")
    out = []
    for e in entries():
        for v in e["validates"]:
            c = v["cite"]
            v["cite"] = {"source": c["source"], "file": c["file"], "line": resolve(c, clones), "fn": c["fn"], "needle": c["needle"]}
        out.append(e)
    return {
        "schema": "suspect.cpi_contracts/v1",
        "note": "What each callee validates about the accounts it is passed, and what it does not. Facts about the callee's source at a pinned commit, never a verdict about a caller. Roles are positional names; `between` lists the roles a validation relates.",
        "sources": {k: {"url": u, "commit": c} for k, (u, c, _) in SOURCES.items()},
        "contracts": out,
        "not_modelled": ["token_metadata (Metaplex) instructions: see data/cpi_contracts.md (not yet tabulated; no claim is made for them)"],
    }


def main():
    clones = sys.argv[1]
    committed = Path("data/cpi_contracts.json")
    built = build(clones)
    if "--check" in sys.argv:
        have = json.loads(committed.read_text(encoding="utf-8"))
        if have != built:
            raise SystemExit("data/cpi_contracts.json differs from the pinned sources")
        print(f"cpi_contracts: {len(built['contracts'])} contracts, every citation verified")
    else:
        committed.write_text(json.dumps(built, indent=2) + "\n", encoding="utf-8")
        print(f"wrote {committed}: {len(built['contracts'])} contracts")


if __name__ == "__main__":
    main()
