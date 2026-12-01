//! Source spans. A span is repo-relative and line-based so the same value is
//! meaningful on every OS (no absolute host paths ever reach the output).

use serde::{Deserialize, Serialize};

/// A repo-relative source span, 1-based and inclusive.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Span {
    /// Repo-relative path, forward-slash separated.
    pub file: String,
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub fn new(file: impl Into<String>, start: u32, end: u32) -> Self {
        Span {
            file: file.into(),
            start,
            end,
        }
    }

    /// The enclosing symbol name, when the span was produced from a symbol.
    pub fn display(&self) -> String {
        if self.start == self.end {
            format!("{}:{}", self.file, self.start)
        } else {
            format!("{}:{}-{}", self.file, self.start, self.end)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_is_line_based() {
        assert_eq!(Span::new("src/lib.rs", 3, 3).display(), "src/lib.rs:3");
        assert_eq!(Span::new("src/lib.rs", 3, 9).display(), "src/lib.rs:3-9");
    }
}
