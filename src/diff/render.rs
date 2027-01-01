use super::{Change, ChangeKind, Diff};
use crate::ir::FileNotRead;
use crate::span::Span;

const NAMES_PER_ROW: usize = 6;

pub(crate) const SECTIONS: [(ChangeKind, &str); 10] = [
    (ChangeKind::Removed, "checks removed"),
    (
        ChangeKind::Weakened,
        "checks that no longer run on every path",
    ),
    (
        ChangeKind::Unbound,
        "accounts no longer tied to anything, or new with no check",
    ),
    (
        ChangeKind::NoSigner,
        "instructions that move value and now require no signer",
    ),
    (ChangeKind::Changed, "checks replaced by a different one"),
    (
        ChangeKind::Unclear,
        "could not be decided in the new version",
    ),
    (ChangeKind::Added, "checks added"),
    (
        ChangeKind::Strengthened,
        "checks that now run on every path",
    ),
    (ChangeKind::InstructionRemoved, "instructions removed"),
    (ChangeKind::InstructionAdded, "instructions added"),
];

pub(crate) const FILES_NOT_READ: &str =
    "files that were not read, so a change in them is not shown";

pub(crate) fn files_not_read(diff: &Diff) -> impl Iterator<Item = (&'static str, &FileNotRead)> {
    [("old", &diff.old), ("new", &diff.new)]
        .into_iter()
        .flat_map(|(name, version)| version.files_not_read.iter().map(move |file| (name, file)))
}

pub fn json(diff: &Diff) -> anyhow::Result<String> {
    let mut s = serde_json::to_string_pretty(diff)?;
    s.push('\n');
    Ok(s)
}

pub fn text(diff: &Diff) -> String {
    let label = if diff.support == "experimental" {
        " (experimental: changes may be missed or wrong)"
    } else {
        ""
    };
    let mut s = format!(
        "suspect diff - what changed in the account checks (suspect {})\n\
         framework: {}{label}\n\
         old: {}; {} instructions\n\
         new: {}; {} instructions\n",
        diff.tool.version,
        diff.framework,
        diff.old.label,
        diff.old.instructions,
        diff.new.label,
        diff.new.instructions,
    );
    let unread: Vec<String> = files_not_read(diff)
        .map(|(version, file)| format!("  {version}: {}: {}\n", file.file, file.reason))
        .collect();
    if !unread.is_empty() {
        s.push_str(&format!("\n{FILES_NOT_READ}\n{}", unread.concat()));
    }
    if diff.changes.is_empty() {
        s.push_str("\nno change found in the checks this tool can read\n");
    }
    for (kind, title) in SECTIONS {
        let rows: Vec<&Change> = diff.changes.iter().filter(|c| c.kind == kind).collect();
        if rows.is_empty() {
            continue;
        }
        s.push_str(&format!("\n{title}\n"));
        for change in rows {
            row(change, &mut s);
        }
    }
    if !diff.matched_as_renames.is_empty() {
        let mut pairs: Vec<String> = diff
            .matched_as_renames
            .iter()
            .map(|r| format!("{} {} -> {}", r.what, r.old, r.new))
            .collect();
        pairs.sort();
        pairs.dedup();
        s.push_str(&format!("\ntreated as renames: {}\n", pairs.join("; ")));
    }
    s.push_str(&format!(
        "\nplaces that could not be followed: {} before, {} now; bodies read: {} of {} before, \
         {} of {} now\n",
        diff.old.unresolved,
        diff.new.unresolved,
        diff.old.bodies_read,
        diff.old.instructions,
        diff.new.bodies_read,
        diff.new.instructions,
    ));
    for spot in &diff.blind_spots {
        s.push_str(&format!("blind spot: {spot}\n"));
    }
    s
}

pub(crate) fn kind_name(kind: ChangeKind) -> String {
    use clap::ValueEnum;
    kind.to_possible_value()
        .map(|v| v.get_name().to_string())
        .unwrap_or_default()
}

pub(crate) fn headline(change: &Change) -> String {
    let account = change.account.as_deref().unwrap_or_default();
    let was = change.was.as_deref().unwrap_or_default();
    let now = change.now.as_deref().unwrap_or_default();
    match change.kind {
        ChangeKind::Removed => was.to_string(),
        ChangeKind::Weakened | ChangeKind::Changed | ChangeKind::Strengthened if was != now => {
            format!("{was}  ->  {now}")
        }
        ChangeKind::Weakened | ChangeKind::Changed | ChangeKind::Strengthened => was.to_string(),
        ChangeKind::Unbound if was.is_empty() => format!("{account}: new; {now}"),
        ChangeKind::Unbound => format!("{account}: was {was}; {now}"),
        ChangeKind::Unclear if was.is_empty() => account.to_string(),
        ChangeKind::Unclear => format!("{was}  ->  not found, and not provably gone"),
        ChangeKind::NoSigner | ChangeKind::Added => now.to_string(),
        ChangeKind::InstructionRemoved | ChangeKind::InstructionAdded => String::new(),
    }
}

pub(crate) fn instructions(change: &Change) -> String {
    let shown = change
        .instructions
        .iter()
        .take(NAMES_PER_ROW)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    match change.instructions.len().checked_sub(NAMES_PER_ROW) {
        Some(more) if more > 0 => format!("{shown} and {more} more"),
        _ => shown,
    }
}

fn row(change: &Change, s: &mut String) {
    let headline = headline(change);
    if headline.is_empty() {
        s.push_str(&format!("  {}\n", instructions(change)));
    } else {
        s.push_str(&format!(
            "  {headline}\n      in: {}\n",
            instructions(change)
        ));
    }
    if let Some(reason) = &change.reason {
        s.push_str(&format!("      {reason}\n"));
    }
    let at = |label: &str, span: &Option<Span>| {
        span.as_ref()
            .map(|span| format!("{label} [{}]", span.display()))
    };
    let places: Vec<String> = [at("old", &change.old_span), at("new", &change.new_span)]
        .into_iter()
        .flatten()
        .collect();
    if !places.is_empty() {
        s.push_str(&format!("      {}\n", places.join("  ")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(kind: ChangeKind, was: Option<&str>, now: Option<&str>) -> Change {
        Change {
            kind,
            instructions: vec!["go".into()],
            account: Some("vault".into()),
            was: was.map(str::to_string),
            now: now.map(str::to_string),
            reason: None,
            old_span: None,
            new_span: None,
        }
    }

    #[test]
    fn a_headline_names_what_was_and_what_is() {
        for (kind, was, now, expected) in [
            (ChangeKind::Removed, Some("a"), None, "a"),
            (ChangeKind::Weakened, Some("a"), Some("b"), "a  ->  b"),
            (ChangeKind::Weakened, Some("a"), Some("a"), "a"),
            (ChangeKind::Changed, Some("a"), Some("b"), "a  ->  b"),
            (ChangeKind::Strengthened, Some("a"), Some("a"), "a"),
            (ChangeKind::Unbound, None, Some("n"), "vault: new; n"),
            (ChangeKind::Unbound, Some("a"), Some("n"), "vault: was a; n"),
            (ChangeKind::Unclear, None, None, "vault"),
            (
                ChangeKind::Unclear,
                Some("a"),
                None,
                "a  ->  not found, and not provably gone",
            ),
            (ChangeKind::Added, None, Some("b"), "b"),
            (ChangeKind::InstructionAdded, None, None, ""),
        ] {
            assert_eq!(headline(&change(kind, was, now)), expected, "{kind:?}");
        }
    }

    #[test]
    fn only_the_names_that_do_not_fit_are_counted() {
        for (count, expected) in [
            (5, "i0, i1, i2, i3, i4"),
            (6, "i0, i1, i2, i3, i4, i5"),
            (7, "i0, i1, i2, i3, i4, i5 and 1 more"),
        ] {
            let mut change = change(ChangeKind::Removed, None, None);
            change.instructions = (0..count).map(|i| format!("i{i}")).collect();
            assert_eq!(instructions(&change), expected);
        }
    }
}
