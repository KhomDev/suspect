//! SX-V: the mechanism vocabulary.
//!
//! The closed set is priorart's 20 root-cause ids, verbatim, plus the Solana
//! extensions. `vocab/mechanisms.yaml` is the committed human-readable copy and
//! the mapping table; this module is what the code enforces. A unit test keeps
//! the two in sync by checking counts and the mapping targets.

/// priorart's 20 root-cause ids, verbatim, in the order `vocab/taxonomy.yaml`
/// lists them.
pub const PRIORART: [&str; 20] = [
    "reentrancy",
    "rounding-precision",
    "oracle-staleness",
    "oracle-manipulation",
    "access-control",
    "accounting-desync",
    "signature-replay",
    "unchecked-return",
    "dos-unbounded-loop",
    "frontrunning-mev",
    "initialisation",
    "upgrade-storage-collision",
    "fee-on-transfer",
    "rebasing-token",
    "liquidation-logic",
    "arithmetic-overflow",
    "delegatecall",
    "price-impact",
    "donation-inflation",
    "pause-freeze",
];

/// Solana extensions, each mapping to one priorart root cause.
pub const SOLANA_EXTENSIONS: [(&str, &str); 16] = [
    ("account-owner-unchecked", "access-control"),
    ("account-type-confusion", "access-control"),
    ("signer-missing", "access-control"),
    ("pda-seed-collision", "access-control"),
    ("pda-noncanonical-bump", "access-control"),
    ("account-relation-unchecked", "access-control"),
    ("duplicate-mutable-account", "accounting-desync"),
    ("remaining-accounts-unchecked", "access-control"),
    ("arbitrary-cpi", "access-control"),
    ("account-revival", "initialisation"),
    ("instruction-introspection", "access-control"),
    ("token2022-extension", "fee-on-transfer"),
    ("cpi-signer-escalation", "access-control"),
    ("compute-dos", "dos-unbounded-loop"),
    ("account-mutability", "access-control"),
    ("stale-state", "accounting-desync"),
];

/// Every mechanism id, priorart first then extensions.
pub fn all() -> impl Iterator<Item = &'static str> {
    PRIORART
        .into_iter()
        .chain(SOLANA_EXTENSIONS.into_iter().map(|(id, _)| id))
}

/// Whether `id` is in the closed vocabulary.
pub fn is_known(id: &str) -> bool {
    all().any(|k| k == id)
}

/// Collapse a mechanism to its priorart root cause. A priorart id maps to
/// itself; an extension maps through the committed table; anything unknown
/// falls back to `access-control` is NOT acceptable, so this returns `None` and
/// the caller must treat the hypothesis as invalid.
pub fn maps_to(id: &str) -> Option<&'static str> {
    if let Some(p) = PRIORART.into_iter().find(|k| *k == id) {
        return Some(p);
    }
    SOLANA_EXTENSIONS
        .into_iter()
        .find(|(k, _)| *k == id)
        .map(|(_, p)| p)
}

/// A short, human definition for a mechanism (used in `explain` and cards).
pub fn definition(id: &str) -> &'static str {
    match id {
        "account-owner-unchecked" => {
            "A trusted account is used without checking its owner program."
        }
        "account-type-confusion" => {
            "Two account layouts collide because no discriminator tells them apart."
        }
        "signer-missing" => "An authority is trusted although nothing binds it to a signature.",
        "pda-seed-collision" => "PDA seeds are not unique across the values they must separate.",
        "pda-noncanonical-bump" => "A bump is accepted without checking it is the canonical one.",
        "account-relation-unchecked" => "A has_one or key-equality relation is not enforced.",
        "duplicate-mutable-account" => {
            "Two writable accounts of one type alias each other with no key-inequality check."
        }
        "remaining-accounts-unchecked" => {
            "ctx.remaining_accounts is used without owner, type or key checks."
        }
        "arbitrary-cpi" => "A CPI target program id is not constrained to the expected program.",
        "account-revival" => {
            "A closed account can be revived or reinitialised, or realloc leaves uninitialised bytes."
        }
        "instruction-introspection" => "Instruction sysvar data is read unsafely.",
        "token2022-extension" => "A Token-2022 extension changes a transfer and is not handled.",
        "cpi-signer-escalation" => {
            "Signer seeds are forwarded to a CPI whose program id the caller partly controls."
        }
        "compute-dos" => {
            "User-growable input drives unbounded work toward the compute or size limit."
        }
        "account-mutability" => {
            "An account a path must write is accepted without the writability its use requires."
        }
        "stale-state" => {
            "A stored value is used without checking it is current for its counterpart."
        }
        "accounting-desync" => "Two related accounting quantities are updated inconsistently.",
        "rounding-precision" => {
            "Integer division or rounding drifts a value away from what is owed."
        }
        "initialisation" => {
            "An account or storage value can be initialised twice or in the wrong order."
        }
        "access-control" => "A privilege check is missing or insufficient.",
        "oracle-staleness" => "A price is used without a freshness check.",
        "oracle-manipulation" => "A price that an attacker can move is trusted.",
        "reentrancy" => "An external call re-enters before local state is consistent.",
        "signature-replay" => {
            "A signature or message can be replayed because its nonce or domain is not bound."
        }
        "unchecked-return" => "A call's failure is ignored and execution continues.",
        "dos-unbounded-loop" => "User-controlled input drives work that can exhaust a limit.",
        "frontrunning-mev" => "A value-moving action can be reordered or sandwiched for profit.",
        "upgrade-storage-collision" => {
            "An upgrade reuses a storage slot with an incompatible layout."
        }
        "fee-on-transfer" => {
            "A transfer moves less than the recorded amount because a fee is deducted."
        }
        "rebasing-token" => "A balance changes without a transfer, so a cached amount is stale.",
        "liquidation-logic" => "Liquidation thresholds or payouts are computed unsafely.",
        "arithmetic-overflow" => "An arithmetic operation can wrap or truncate on a value path.",
        "delegatecall" => "A delegatecall reaches code the caller does not control or verify.",
        "price-impact" => {
            "A trade's own price impact is not accounted for in the amount it trusts."
        }
        "donation-inflation" => {
            "A direct balance donation changes a share price that the code assumes is earned."
        }
        "pause-freeze" => "A pause or freeze path can strand funds or be bypassed.",
        _ => "See vocab/mechanisms.yaml.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twenty_priorart_and_sixteen_extensions() {
        assert_eq!(PRIORART.len(), 20);
        assert_eq!(SOLANA_EXTENSIONS.len(), 16);
        assert_eq!(all().count(), 36);
    }

    #[test]
    fn every_extension_maps_to_a_priorart_id() {
        for (ext, target) in SOLANA_EXTENSIONS {
            assert!(is_known(ext), "extension {ext} not known");
            assert!(PRIORART.contains(&target), "{ext} maps to unknown {target}");
            assert_eq!(maps_to(ext), Some(target));
        }
    }

    #[test]
    fn priorart_ids_are_known_and_map_to_themselves() {
        for id in PRIORART {
            assert!(is_known(id));
            assert_eq!(maps_to(id), Some(id));
        }
    }

    #[test]
    fn every_mechanism_has_a_distinct_definition() {
        // A deleted match arm falls back to the catch-all string, so both the
        // fallback check and uniqueness catch it.
        let mut seen = std::collections::BTreeSet::new();
        for id in all() {
            let d = definition(id);
            assert!(!d.is_empty(), "{id} has no definition");
            assert_ne!(d, "See vocab/mechanisms.yaml.", "{id} fell through");
            assert!(seen.insert(d), "{id} reuses another definition");
        }
        assert!(definition("account-relation-unchecked").contains("has_one"));
        assert_eq!(definition("not-a-mechanism"), "See vocab/mechanisms.yaml.");
    }

    #[test]
    fn unknown_is_not_known() {
        assert!(!is_known("not-a-mechanism"));
        assert_eq!(maps_to("not-a-mechanism"), None);
    }
}
