use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Span {
    pub file: String,
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub fn new(file: impl Into<String>, start: u32, end: u32) -> Self {
        Span {
            file: file.into().replace('\\', "/"),
            start,
            end,
        }
    }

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
