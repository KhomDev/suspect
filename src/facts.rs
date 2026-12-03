//! SX-A4: deterministic facts and the value-sink reach cone.
//!
//! A hypothesis that reaches no value sink and no state a value sink reads is
//! *parked*: listed in the coverage map, never in the ranked list.
//!
//! The cone is (account type, field) granularity as of review item R1-4. A
//! field is sink-reaching when an entry point with a sink writes it, or when an
//! entry point with a sink reads it, or when an entry point that reaches a
//! sink writes or reads the whole account type. This keeps a write to an
//! unrelated field of a sink-touching account from automatically ranking.

use std::collections::{BTreeMap, BTreeSet};

use crate::hypothesis::SinkRef;
use crate::ir::{EntryPoint, Framework, Program, Sink, SinkKind};
use crate::span::Span;

/// Value-sink facts derived from the IR.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    /// State type names touched by an entry point that has a value sink.
    sink_types: BTreeSet<String>,
    /// Fields touched by an entry point that has a value sink.
    sink_fields: BTreeSet<(String, String)>,
    /// First (entry point, sink) that reaches a sink through a state type.
    type_sink: BTreeMap<String, ReachedSink>,
    /// First (entry point, sink) that reaches a sink through a field.
    field_sink: BTreeMap<(String, String), ReachedSink>,
}

#[derive(Debug, Clone)]
struct ReachedSink {
    entry_point: String,
    kind: String,
    target: String,
    span: Option<Span>,
}

impl Facts {
    pub fn build(program: &Program) -> Self {
        let mut facts = Facts::default();
        for ep in &program.entry_points {
            if !ep.has_sink() {
                continue;
            }
            let first = &ep.sinks[0];
            let reached = ReachedSink {
                entry_point: ep.name.clone(),
                kind: sink_kind_str(&first.kind),
                target: first.target.clone(),
                span: Some(first.span.clone()),
            };
            for ty in touched_types(ep) {
                facts.sink_types.insert(ty.clone());
                facts.type_sink.entry(ty).or_insert_with(|| reached.clone());
            }
            for (ty, field) in touched_fields(ep) {
                facts.sink_fields.insert((ty.clone(), field.clone()));
                facts
                    .field_sink
                    .entry((ty, field))
                    .or_insert_with(|| reached.clone());
            }
        }
        facts
    }

    /// The sink reference for a hypothesis about `ep`, optionally about a
    /// (state type, field). `reason` explains parking when nothing is reached.
    pub fn sink_ref(&self, ep: &EntryPoint, ty: Option<&str>, reason: &str) -> SinkRef {
        self.sink_ref_field(ep, ty, None, reason)
    }

    /// Field-granular cone (R1-4).
    pub fn sink_ref_field(
        &self,
        ep: &EntryPoint,
        ty: Option<&str>,
        field: Option<&str>,
        reason: &str,
    ) -> SinkRef {
        if let Some(s) = ep.sinks.first() {
            return SinkRef::Reached {
                entry_point: ep.name.clone(),
                kind: sink_kind_str(&s.kind),
                target: s.target.clone(),
                span: Some(s.span.clone()),
            };
        }
        if let (Some(ty), Some(field)) = (ty, field)
            && let Some(r) = self.field_sink.get(&(ty.to_string(), field.to_string()))
        {
            return SinkRef::Reached {
                entry_point: r.entry_point.clone(),
                kind: r.kind.clone(),
                target: r.target.clone(),
                span: r.span.clone(),
            };
        }
        if field.is_none()
            && let Some(ty) = ty
            && let Some(r) = self.type_sink.get(ty)
        {
            return SinkRef::Reached {
                entry_point: r.entry_point.clone(),
                kind: r.kind.clone(),
                target: r.target.clone(),
                span: r.span.clone(),
            };
        }
        SinkRef::Parked {
            reason: reason.to_string(),
        }
    }

    pub fn is_sink_type(&self, ty: &str) -> bool {
        self.sink_types.contains(ty)
    }
}

fn touched_types(ep: &EntryPoint) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for a in &ep.accounts {
        if let Some(t) = a.state_type() {
            out.insert(t.to_string());
        }
    }
    // Writes cannot add a type the account loop did not already cover.
    out
}

fn touched_fields(ep: &EntryPoint) -> BTreeSet<(String, String)> {
    let mut out = BTreeSet::new();
    for r in ep.writes.iter().chain(ep.reads.iter()) {
        if let Some(a) = ep.accounts.iter().find(|a| a.name == r.account)
            && let Some(t) = a.state_type()
        {
            out.insert((t.to_string(), r.field.clone()));
        }
    }
    out
}

pub fn sink_kind_str(k: &SinkKind) -> String {
    match k {
        SinkKind::TokenTransfer => "token-transfer".into(),
        SinkKind::TokenTransferChecked => "token-transfer-checked".into(),
        SinkKind::SystemTransfer => "system-transfer".into(),
        SinkKind::Invoke => "invoke".into(),
        SinkKind::InvokeSigned => "invoke-signed".into(),
        SinkKind::CallValue => "call-value".into(),
        SinkKind::Erc20Transfer => "erc20-transfer".into(),
        SinkKind::Other { name } => format!("other:{name}"),
    }
}

/// Whether a framework is supported by the current build. Solidity is the only
/// one still unimplemented (R3 B8, stretch).
pub fn is_supported(f: Framework) -> bool {
    matches!(
        f,
        Framework::Anchor | Framework::Native | Framework::Pinocchio
    )
}

pub fn first_sink(ep: &EntryPoint) -> Option<&Sink> {
    ep.sinks.first()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::anchor::parse_files;
    use crate::ir::Framework;

    const SRC: &str = r#"
#[program]
pub mod demo {
    use super::*;
    pub fn pay(ctx: Context<Pay>, amount: u64) -> Result<()> {
        token::transfer(ctx.accounts.cpi(), amount)?;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Pay<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub authority: Pubkey, pub total: u64 }
"#;

    const NO_SINK: &str = r#"
#[program]
pub mod demo {
    use super::*;
    pub fn go(ctx: Context<Go>) -> Result<()> {
        ctx.accounts.vault.total = 1;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Go<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub total: u64 }
"#;

    #[test]
    fn a_program_without_a_sink_has_no_sink_types() {
        let p = parse_files(&[("src/lib.rs".into(), NO_SINK.into())], None);
        let f = Facts::build(&p);
        assert!(!f.is_sink_type("Vault"));
        assert!(!f.is_sink_type("Anything"));
        assert!(first_sink(&p.entry_points[0]).is_none());
        assert_eq!(touched_types(&p.entry_points[0]).len(), 1);
        assert!(touched_types(&p.entry_points[0]).contains("Vault"));
    }

    #[test]
    fn entry_point_with_sink_reaches() {
        let p = parse_files(&[("src/lib.rs".into(), SRC.into())], None);
        let f = Facts::build(&p);
        let ep = &p.entry_points[0];
        let r = f.sink_ref(ep, Some("Vault"), "no sink");
        assert!(r.is_reached());
        assert!(f.is_sink_type("Vault"));
        assert!(first_sink(ep).is_some());
    }

    #[test]
    fn field_cone_reaches_a_field_written_by_a_sink_entry_point() {
        let src = r#"
#[program]
pub mod demo {
    use super::*;
    pub fn pay(ctx: Context<Pay>) -> Result<()> {
        ctx.accounts.vault.total = 1;
        token::transfer(ctx.accounts.cpi(), 1)?;
        Ok(())
    }
    pub fn touch(ctx: Context<Pay>) -> Result<()> {
        ctx.accounts.vault.other = 1;
        Ok(())
    }
}
#[derive(Accounts)]
pub struct Pay<'info> {
    #[account(mut)]
    pub vault: Account<'info, Vault>,
    pub authority: Signer<'info>,
}
#[account]
pub struct Vault { pub authority: Pubkey, pub total: u64, pub other: u64 }
"#;
        let p = parse_files(&[("src/lib.rs".into(), src.into())], None);
        let f = Facts::build(&p);
        let touch = p.entry_points.iter().find(|e| e.name == "touch").unwrap();
        let reached = f.sink_ref_field(touch, Some("Vault"), Some("total"), "no sink");
        assert!(reached.is_reached(), "field written by a sink entry point");
        let other = f.sink_ref_field(touch, Some("Vault"), Some("other"), "no sink");
        assert!(
            !other.is_reached(),
            "unrelated field must not inherit the cone"
        );
    }

    #[test]
    fn empty_program_parks() {
        let p = Program::empty(Framework::Anchor);
        let f = Facts::build(&p);
        assert!(f.sink_types.is_empty());
    }
}
