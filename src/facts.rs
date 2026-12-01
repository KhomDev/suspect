//! SX-A4: deterministic facts and the value-sink reach cone.
//!
//! A hypothesis that reaches no value sink and no state a value sink reads is
//! *parked*: listed in the coverage map, never in the ranked list.

use std::collections::{BTreeMap, BTreeSet};

use crate::hypothesis::SinkRef;
use crate::ir::{EntryPoint, Framework, Program, Sink, SinkKind};
use crate::span::Span;

/// Value-sink facts derived from the IR.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    /// State type names touched by an entry point that has a value sink.
    sink_types: BTreeSet<String>,
    /// First (entry point, sink) that reaches a value sink through a state type.
    type_sink: BTreeMap<String, ReachedSink>,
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
            for ty in touched_types(ep) {
                facts.sink_types.insert(ty.clone());
                facts.type_sink.entry(ty).or_insert_with(|| ReachedSink {
                    entry_point: ep.name.clone(),
                    kind: sink_kind_str(&first.kind),
                    target: first.target.clone(),
                    span: Some(first.span.clone()),
                });
            }
        }
        facts
    }

    /// The sink reference for a hypothesis about `ep`, optionally about a state
    /// type `ty`. `reason` explains parking when nothing is reached.
    pub fn sink_ref(&self, ep: &EntryPoint, ty: Option<&str>, reason: &str) -> SinkRef {
        if let Some(s) = ep.sinks.first() {
            return SinkRef::Reached {
                entry_point: ep.name.clone(),
                kind: sink_kind_str(&s.kind),
                target: s.target.clone(),
                span: Some(s.span.clone()),
            };
        }
        if let Some(ty) = ty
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
    for w in &ep.writes {
        if let Some(a) = ep.accounts.iter().find(|a| a.name == w.account)
            && let Some(t) = a.state_type()
        {
            out.insert(t.to_string());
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

/// Whether a framework is supported by the current build.
pub fn is_supported(f: Framework) -> bool {
    matches!(f, Framework::Anchor)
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

    #[test]
    fn entry_point_with_sink_reaches() {
        let p = parse_files(&[("src/lib.rs".into(), SRC.into())], None);
        let f = Facts::build(&p);
        let ep = &p.entry_points[0];
        let r = f.sink_ref(ep, Some("Vault"), "no sink");
        assert!(r.is_reached());
        assert!(f.is_sink_type("Vault"));
    }

    #[test]
    fn empty_program_parks() {
        let p = Program::empty(Framework::Anchor);
        let f = Facts::build(&p);
        assert!(f.sink_types.is_empty());
    }
}
