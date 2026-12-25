pub mod sx01;
pub mod sx02;
pub mod sx06;
pub mod sx07;
pub mod sx08;
pub mod sx21;
pub mod sx22;

use crate::facts::Facts;
use crate::hypothesis::Hypothesis;
use crate::ir::Program;

pub fn run_all(program: &Program, facts: &Facts) -> Vec<Hypothesis> {
    let mut out = Vec::new();
    out.extend(sx01::generate(program, facts));
    out.extend(sx02::generate(program, facts));
    out.extend(sx06::generate(program, facts));
    out.extend(sx07::generate(program, facts));
    out.extend(sx08::generate(program, facts));
    out.extend(sx21::generate(program, facts));
    out.extend(sx22::generate(program, facts));
    out
}

pub(crate) fn is_authority_field(name: &str) -> bool {
    matches!(
        name,
        "authority"
            | "owner"
            | "admin"
            | "admin_authority"
            | "governance"
            | "treasury"
            | "paused_by"
            | "manager"
            | "operator"
    )
}

pub fn implemented_ids() -> &'static [&'static str] {
    &["SX01", "SX02", "SX06", "SX07", "SX08", "SX21", "SX22"]
}

pub(crate) fn spans_with(
    ep: &crate::ir::EntryPoint,
    extra: &[crate::span::Span],
) -> Vec<crate::span::Span> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for s in sx01::hypothesis_spans(ep).iter().chain(extra.iter()) {
        if seen.insert(s.clone()) {
            out.push(s.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authority_fields_are_a_closed_list() {
        assert!(is_authority_field("authority"));
        assert!(is_authority_field("owner"));
        assert!(is_authority_field("admin"));
        assert!(!is_authority_field("amount"));
        assert!(!is_authority_field("risk_admin"));
    }

    #[test]
    fn spans_with_keeps_the_instruction_and_the_account_span_once() {
        let src = r#"
use anchor_lang::prelude::*;
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> { Ok(()) }
}
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(mut, has_one = authority)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub authority: Pubkey, pub total: u64 }
"#;
        let p = crate::frontend::anchor::parse_files(&[("src/lib.rs".into(), src.into())], None);
        let ep = &p.entry_points[0];
        let vault = &ep.accounts[0];
        let spans = spans_with(ep, std::slice::from_ref(&vault.span));
        assert!(spans.contains(&ep.span), "{spans:?}");
        assert!(
            spans.contains(&vault.span),
            "the account attribute line must be in `where`: {spans:?}"
        );
        let unique: std::collections::BTreeSet<_> = spans.iter().collect();
        assert_eq!(unique.len(), spans.len(), "no duplicated span: {spans:?}");
    }
}
