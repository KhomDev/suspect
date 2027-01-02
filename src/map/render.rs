use super::{
    AccountMap, AccountStatus, Disagreement, EnforcedAt, Enforcement, Gap, InstructionMap, Map,
    Site,
};
use crate::span::Span;

const READ_BY_THE_NATIVE_ENGINE: &str =
    "experimental: a native entry point; its checks and gaps may be wrong";
const ROWS_PER_SECTION: usize = 8;
const NAMES_PER_ROW: usize = 6;
const CHARACTERS_PER_CONDITION: usize = 240;

pub fn json(map: &Map) -> anyhow::Result<String> {
    let mut s = serde_json::to_string_pretty(map)?;
    s.push('\n');
    Ok(s)
}

fn heading(map: &Map) -> String {
    let label = if map.support == "experimental" {
        " (experimental: checks and gaps may be wrong)"
    } else {
        ""
    };
    format!(
        "suspect map - account-constraint map (suspect {})\n\
         framework: {}{label}; {} instructions; {} accounts; {} unbound; {} LOC\n",
        map.tool.version,
        map.framework,
        map.summary.instructions,
        map.summary.accounts,
        map.summary.unbound_accounts,
        map.loc
    )
}

pub fn summary(map: &Map) -> String {
    let mut s = heading(map);
    s.push_str(&format!(
        "bodies read: {} of {}; places that could not be followed: {}\n",
        map.summary.bodies_read, map.summary.instructions, map.summary.unresolved
    ));

    let other_checked: usize = map
        .instructions
        .iter()
        .flat_map(|ins| ins.accounts.iter())
        .filter(|a| a.is_other_checked())
        .count();
    if other_checked > 0 {
        s.push_str(&format!(
            "other checked accounts not tied to another account (signer, program, sysvar, PDA or constant): {other_checked}\n"
        ));
    }
    let by_status = |status: AccountStatus| -> Vec<String> {
        map.instructions
            .iter()
            .filter_map(|ins| {
                let names: Vec<&str> = ins
                    .accounts
                    .iter()
                    .filter(|a| a.status == status)
                    .filter(|a| a.checks_that_name_no_identity().is_empty())
                    .filter(|a| a.only_picks_a_branch().is_none())
                    .map(|a| a.name.as_str())
                    .collect();
                (!names.is_empty())
                    .then(|| format!("{}: {} [{}]", ins.name, some(&names), ins.span.display()))
            })
            .collect()
    };
    let without_identity: Vec<String> = map
        .instructions
        .iter()
        .flat_map(|ins| ins.accounts.iter().map(move |a| (ins, a)))
        .filter_map(|(ins, a)| {
            let checks = a.checks_that_name_no_identity();
            let more = match checks.len() {
                0 => return None,
                1 => String::new(),
                n => format!(" and {} more", n - 1),
            };
            Some(format!(
                "{}: {} [{}] has only `{}`{more}",
                ins.name,
                a.name,
                a.span.display(),
                shown(checks[0])
            ))
        })
        .collect();
    let only_compared = map
        .instructions
        .iter()
        .flat_map(|ins| ins.accounts.iter().map(move |a| (ins, a)))
        .filter_map(|(ins, a)| {
            let test = a.only_picks_a_branch()?;
            Some(format!(
                "{}: {} [{}] in `{}` [{}]",
                ins.name,
                a.name,
                a.span.display(),
                shown(&test.detail),
                test.span.display()
            ))
        })
        .collect();
    let no_signer = map
        .instructions
        .iter()
        .filter_map(|ins| {
            let n = ins.no_signer.as_ref()?;
            Some(format!("{}: {} at {}", ins.name, n.sink, n.span.display()))
        })
        .collect();
    let disagreements = map
        .disagreements
        .iter()
        .map(|d| {
            let mut row = format!(
                "{}: `{}` is always enforced in {} place(s)",
                d.state_type,
                d.relation,
                d.enforced_in.len()
            );
            for (title, names) in d.places_without_it() {
                row.push_str(&format!("; {title}: {}", some(&names)));
            }
            row
        })
        .collect();
    let native_entry_points = map
        .instructions
        .iter()
        .filter(|i| i.experimental)
        .map(|i| format!("{} [{}]", i.name, i.span.display()))
        .collect();
    let unread: Vec<String> = map
        .instructions
        .iter()
        .filter(|i| !i.body_resolved)
        .map(|i| format!("{} [{}]", i.name, i.span.display()))
        .collect();
    let sections = [
        (
            "no check found for these accounts",
            by_status(AccountStatus::Unbound),
        ),
        (
            "a check was found, but none says which account this must be",
            without_identity,
        ),
        (
            "tested only to pick a branch; the test rejects nothing by itself",
            only_compared,
        ),
        (
            "only the type of these accounts is checked",
            by_status(AccountStatus::TypeOnly),
        ),
        (
            "checked only on some paths",
            by_status(AccountStatus::Sometimes),
        ),
        (
            "compared only with a value the caller passes",
            map.instructions
                .iter()
                .flat_map(|ins| ins.accounts.iter().map(move |a| (ins, a)))
                .filter_map(|(ins, a)| {
                    let g = a.checked_only_against_caller()?;
                    Some(format!(
                        "{}: {} [{}] in `{}` [{}]",
                        ins.name,
                        a.name,
                        a.span.display(),
                        shown(&g.detail),
                        g.span.display()
                    ))
                })
                .collect(),
        ),
        ("no signer is required", no_signer),
        ("instructions that disagree", disagreements),
        (
            "could not be decided from this source",
            by_status(AccountStatus::Unknown),
        ),
        (READ_BY_THE_NATIVE_ENGINE, native_entry_points),
        ("instruction bodies not read", unread),
        ("source that was not read", map.not_read.clone()),
    ];
    for (title, rows) in sections {
        if rows.is_empty() {
            continue;
        }
        s.push_str(&format!("\n{title}\n"));
        for row in rows.iter().take(ROWS_PER_SECTION) {
            s.push_str(&format!("  {row}\n"));
        }
        if let more @ 1.. = rows.len().saturating_sub(ROWS_PER_SECTION) {
            s.push_str(&format!("  and {more} more\n"));
        }
    }
    s.push_str(
        "\nThese are questions to answer in the source, not findings. `--full` prints every \
         account, its checks and the lines that were examined.\n",
    );
    s
}

fn shown(text: &str) -> String {
    if text.chars().count() <= CHARACTERS_PER_CONDITION {
        return text.to_string();
    }
    let head: String = text.chars().take(CHARACTERS_PER_CONDITION).collect();
    format!("{head} ... (cut here; the JSON output has all of it)")
}

fn places(span: &Span, also_at: &[Span]) -> String {
    std::iter::once(span)
        .chain(also_at)
        .map(Span::display)
        .collect::<Vec<_>>()
        .join(" and ")
}

fn some(names: &[&str]) -> String {
    let mut out = names
        .iter()
        .take(NAMES_PER_ROW)
        .copied()
        .collect::<Vec<_>>()
        .join(", ");
    if names.len() > NAMES_PER_ROW {
        out.push_str(&format!(" and {} more", names.len() - NAMES_PER_ROW));
    }
    out
}

pub fn text(map: &Map) -> String {
    let mut s = heading(map);
    for ins in &map.instructions {
        instruction(ins, &mut s);
    }
    s.push_str("\ncross-instruction disagreements\n");
    if map.disagreements.is_empty() {
        s.push_str(
            "  none: no relation is enforced by at least half of the comparable instructions of a \
             state type and left out by another\n",
        );
    }
    for d in &map.disagreements {
        disagreement(d, &mut s);
    }
    if !map.minority_relations.is_empty() {
        s.push_str(&format!(
            "  {} more relation(s) are enforced by fewer than half of the comparable instructions; \
             they are in the JSON output under `minority_relations`\n",
            map.minority_relations.len()
        ));
    }
    s.push_str(&format!(
        "\nbodies read: {} of {}; places that could not be followed: {}\n",
        map.summary.bodies_read, map.summary.instructions, map.summary.unresolved
    ));
    for file in &map.not_read {
        s.push_str(&format!("not read: {file}\n"));
    }
    for spot in &map.blind_spots {
        s.push_str(&format!("blind spot: {spot}\n"));
    }
    s
}

pub fn one_instruction(map: &Map, name: &str) -> anyhow::Result<String> {
    let is_named = |full: &str| full == name || full.rsplit("::").next() == Some(name);
    let found: Vec<&InstructionMap> = map
        .instructions
        .iter()
        .filter(|ins| is_named(&ins.name))
        .collect();
    if found.is_empty() {
        let names: Vec<&str> = map.instructions.iter().map(|i| i.name.as_str()).collect();
        anyhow::bail!(
            "no instruction named {name:?}; this program has: {}",
            names.join(", ")
        );
    }
    let mut s = heading(map);
    for ins in found {
        instruction(ins, &mut s);
    }
    let mut about: Vec<&Disagreement> = map
        .disagreements
        .iter()
        .chain(&map.minority_relations)
        .collect();
    about.retain(|d| {
        [
            &d.enforced_in,
            &d.missing_in,
            &d.sometimes_in,
            &d.unknown_in,
        ]
        .into_iter()
        .flatten()
        .any(|site| is_named(&site.instruction))
    });
    if !about.is_empty() {
        s.push_str("\ndisagreements that name this instruction\n");
    }
    for d in about {
        disagreement(d, &mut s);
    }
    Ok(s)
}

pub fn unresolved(map: &Map) -> String {
    let mut s = heading(map);
    s.push_str(&format!(
        "bodies read: {} of {}; places that could not be followed: {}\n",
        map.summary.bodies_read, map.summary.instructions, map.summary.unresolved
    ));
    for ins in &map.instructions {
        if ins.body_resolved && ins.unresolved.is_empty() {
            continue;
        }
        s.push_str(&format!("\n{} [{}]\n", ins.name, ins.span.display()));
        if !ins.body_resolved {
            s.push_str("  the body of this instruction was not read\n");
        }
        for gap in &ins.unresolved {
            let about = if gap.accounts.is_empty() {
                String::new()
            } else {
                format!("; may concern: {}", gap.accounts.join(", "))
            };
            s.push_str(&format!(
                "  {} [{}]{about}\n",
                gap.reason,
                gap.span.display()
            ));
        }
    }
    s.push('\n');
    for file in &map.not_read {
        s.push_str(&format!("not read: {file}\n"));
    }
    for spot in &map.blind_spots {
        s.push_str(&format!("blind spot: {spot}\n"));
    }
    s
}

pub(crate) fn instruction(ins: &InstructionMap, s: &mut String) {
    s.push_str(&format!(
        "\ninstruction {} [{}]\n",
        ins.name,
        ins.span.display()
    ));
    if !ins.body_resolved {
        s.push_str(
            "  body not resolved: this instruction's accounts are listed, its checks are not\n",
        );
    }
    for a in &ins.accounts {
        account(a, s);
    }
    if !ins.unbound_accounts.is_empty() {
        s.push_str(&format!(
            "  accounts with no binding to anything: {}\n",
            ins.unbound_accounts.join(", ")
        ));
    }
    if ins.experimental {
        s.push_str(&format!("  {READ_BY_THE_NATIVE_ENGINE}\n"));
    }
    if ins.called_by_chain {
        s.push_str("  called by: the chain\n");
    }
    for signer in &ins.signers {
        s.push_str(&format!(
            "  required signer: {} [{}] at {}{}\n",
            signer.account,
            signer.span.display(),
            site(signer.enforced_at),
            when(&signer.enforcement)
        ));
    }
    if let Some(n) = &ins.no_signer {
        s.push_str(&format!("  no signer: {} [{}]\n", n.note, n.span.display()));
    }
    for gap in ins.unresolved.iter().filter(|gap| gap.leaves_a_question) {
        s.push_str(&format!("  not followed: {}\n", gap_text(gap)));
    }
    let settled = ins
        .unresolved
        .iter()
        .filter(|gap| !gap.leaves_a_question)
        .count();
    if settled > 0 {
        s.push_str(&format!(
            "  not followed: {settled} other place(s) that touch only accounts already bound or \
             checked; they are in the JSON output\n"
        ));
    }
    let examined = ins.no_signer.as_ref().map(|n| &n.examined).or_else(|| {
        ins.accounts
            .iter()
            .map(|a| &a.examined)
            .find(|e| !e.is_empty())
    });
    if let Some(examined) = examined {
        s.push_str(&format!("  examined: {}\n", examined.join(", ")));
    }
}

fn gap_text(gap: &Gap) -> String {
    format!("{} [{}]", gap.reason, gap.span.display())
}

fn when(enforcement: &Enforcement) -> String {
    match enforcement {
        Enforcement::Always => String::new(),
        Enforcement::Sometimes { condition, span } => {
            format!("; sometimes: {} [{}]", shown(condition), span.display())
        }
        Enforcement::Unknown { reason } => format!("; unknown: {reason}"),
    }
}

fn account(a: &AccountMap, s: &mut String) {
    let mut flags = vec![if a.writable { "writable" } else { "read-only" }];
    if a.signer {
        flags.push("signer");
    }
    if a.optional {
        flags.push("optional");
    }
    s.push_str(&format!(
        "  {:<24} {:<28} {}  [{}]\n",
        a.name,
        a.kind,
        flags.join(", "),
        a.span.display()
    ));
    if let Some(by_type) = &a.by_type {
        s.push_str(&format!("      by type:    {by_type}\n"));
    }
    for c in &a.constraints {
        s.push_str(&format!(
            "      constraint: {:<40} [{}] at {}{}\n",
            c.detail,
            c.span.display(),
            site(c.enforced_at),
            when(&c.enforcement)
        ));
    }
    for g in &a.guards {
        s.push_str(&format!(
            "      guard:      {:<40} [{}] at {}{}\n",
            shown(&g.detail),
            places(&g.span, &g.also_at),
            site(g.enforced_at),
            when(&g.enforcement)
        ));
    }
    for c in &a.compared {
        s.push_str(&format!(
            "      compared:   {:<40} [{}]; it only picks a branch and rejects nothing by itself\n",
            shown(&c.detail),
            c.span.display()
        ));
    }
    if !a.bound_to.is_empty() {
        let list: Vec<String> = a
            .bound_to
            .iter()
            .map(|b| {
                let at = if b.enforcement.is_always() && b.also_at.is_empty() {
                    String::new()
                } else {
                    format!(" at {}", places(&b.span, &b.also_at))
                };
                format!("{} ({}){at}{}", b.account, b.via, when(&b.enforcement))
            })
            .collect();
        s.push_str(&format!("      bound to:   {}\n", list.join("; ")));
    }
    let passed_to = || -> String {
        a.passed_to
            .iter()
            .map(|c| format!("; it is passed to {} [{}]", c.callee, c.span.display()))
            .collect()
    };
    match a.status {
        AccountStatus::Unbound => {
            s.push_str(&format!("      bound to:   nothing{}\n", passed_to()))
        }
        AccountStatus::TypeOnly if !a.checks_that_name_no_identity().is_empty() => {
            s.push_str(&format!("      bound to:   nothing{}\n", passed_to()))
        }
        AccountStatus::TypeOnly => s.push_str(&format!(
            "      bound to:   nothing; only its type is checked{}\n",
            passed_to()
        )),
        AccountStatus::Unknown => {
            for gap in &a.unresolved {
                s.push_str(&format!("      unknown:    {}\n", gap_text(gap)));
            }
        }
        AccountStatus::Bound | AccountStatus::Checked | AccountStatus::Sometimes => {}
    }
}

fn sites(label: &str, sites: &[Site], s: &mut String) {
    for at in sites {
        let condition = at
            .condition
            .as_ref()
            .map(|c| format!("; {}", shown(c)))
            .unwrap_or_default();
        let partner = at
            .partner
            .as_ref()
            .map(|p| format!(" with {p}"))
            .unwrap_or_default();
        s.push_str(&format!(
            "    {label:<13} {} ({}{partner}) [{}]{condition}\n",
            at.instruction,
            at.account,
            at.span.display()
        ));
    }
}

fn disagreement(d: &Disagreement, s: &mut String) {
    s.push_str(&format!("  {}: {}\n", d.state_type, d.relation));
    sites("enforced in:", &d.enforced_in, s);
    sites("missing in:", &d.missing_in, s);
    sites("sometimes in:", &d.sometimes_in, s);
    sites("unknown in:", &d.unknown_in, s);
    s.push_str(&format!("    {}\n", d.note));
}

fn site(at: EnforcedAt) -> &'static str {
    match at {
        EnforcedAt::Attribute => "attribute",
        EnforcedAt::Handler => "handler",
        EnforcedAt::Helper => "helper",
        EnforcedAt::CpiCallee => "cpi-callee",
    }
}
