mod compare;
pub mod git;
mod names;
mod render;

use serde::{Deserialize, Serialize};

use crate::ir::{FileNotRead, Program};
use crate::map::{self, Map};
use crate::run::Tool;
use crate::span::Span;
pub(crate) use render::{
    FILES_NOT_READ, SECTIONS, files_not_read, headline, instructions, kind_name,
};
pub use render::{json, text};

pub const SCHEMA: &str = "suspect.diff/v1";

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    clap::ValueEnum,
)]
#[serde(rename_all = "kebab-case")]
pub enum ChangeKind {
    Removed,
    Weakened,
    Unbound,
    NoSigner,
    Changed,
    Unclear,
    Added,
    Strengthened,
    InstructionRemoved,
    InstructionAdded,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Change {
    pub kind: ChangeKind,
    pub instructions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_span: Option<Span>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_span: Option<Span>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Rename {
    pub what: String,
    pub instruction: String,
    pub old: String,
    pub new: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    pub label: String,
    pub instructions: usize,
    pub bodies_read: usize,
    pub unresolved: usize,
    pub loc: usize,
    pub files_not_read: Vec<FileNotRead>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diff {
    pub schema: String,
    pub tool: Tool,
    pub framework: String,
    pub support: String,
    pub old: Version,
    pub new: Version,
    pub changes: Vec<Change>,
    pub matched_as_renames: Vec<Rename>,
    pub blind_spots: Vec<String>,
}

impl Diff {
    pub fn new_files_not_compared(&self) -> Vec<&FileNotRead> {
        let unchanged = |file: &&FileNotRead| self.old.files_not_read.contains(file);
        self.new
            .files_not_read
            .iter()
            .filter(|file| !unchanged(file))
            .collect()
    }

    pub fn has_any(&self, kinds: &[ChangeKind]) -> bool {
        self.changes.iter().any(|c| kinds.contains(&c.kind))
    }
}

pub struct Source<'a> {
    pub label: &'a str,
    pub program: &'a Program,
}

pub fn build(old: &Source, new: &Source) -> anyhow::Result<Diff> {
    if old.program.framework != new.program.framework {
        anyhow::bail!(
            "the two versions were read as different frameworks ({} and {}); pass --framework",
            map::framework_name(old.program.framework),
            map::framework_name(new.program.framework)
        );
    }
    let (old_map, new_map) = (map::build(old.program), map::build(new.program));
    let (changes, matched_as_renames) =
        compare::programs((old.program, &old_map), (new.program, &new_map));
    Ok(Diff {
        schema: SCHEMA.to_string(),
        tool: new_map.tool.clone(),
        framework: new_map.framework.clone(),
        support: new_map.support.clone(),
        old: version(old, &old_map),
        new: version(new, &new_map),
        changes,
        matched_as_renames,
        blind_spots: vec![
            "it compares the checks this tool can read; a line here is a question about the \
             change, not a finding, and an empty diff is not proof that nothing changed"
                .to_string(),
            "a condition that only limits amounts, times or flags is not compared, unless it is an \
             equality between values of two different accounts"
                .to_string(),
            "accounts taken from `remaining_accounts` have no declared name, so a new check on them \
             is not listed, and a removed one only when it compares a key"
                .to_string(),
            "a new account is listed only when nothing ties it to another account, a signer or a \
             fixed address"
                .to_string(),
            "a change to the condition under which a check runs is reported only when the check \
             stops or starts running on every path"
                .to_string(),
        ],
    })
}

fn version(source: &Source, map: &Map) -> Version {
    Version {
        label: source.label.to_string(),
        instructions: map.summary.instructions,
        bodies_read: map.summary.bodies_read,
        unresolved: map.summary.unresolved,
        loc: map.loc,
        files_not_read: source.program.files_not_read.clone(),
    }
}
