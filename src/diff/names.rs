use std::collections::{BTreeMap, BTreeSet};

use proc_macro2::{TokenStream, TokenTree};

use crate::ir::Program;

#[derive(Default)]
pub(super) struct Identifiers {
    pub(super) old: BTreeSet<String>,
    pub(super) new: BTreeSet<String>,
}

impl Identifiers {
    pub(super) fn of(old: &Program, new: &Program) -> Self {
        Identifiers {
            old: identifiers(old),
            new: identifiers(new),
        }
    }

    pub(super) fn is_a_rename(&self, old: &str, new: &str) -> bool {
        let (old, new) = (words(old), words(new));
        let mut renamed: BTreeMap<&str, &str> = BTreeMap::new();
        old.len() == new.len()
            && old != new
            && old.iter().zip(&new).all(|(a, b)| {
                a == b
                    || is_identifier(a)
                        && is_identifier(b)
                        && !self.new.contains(*a)
                        && !self.old.contains(*b)
                        && *renamed.entry(a).or_insert(b) == *b
            })
    }
}

fn identifiers(program: &Program) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (_, source) in &program.sources {
        match source.parse::<TokenStream>() {
            Ok(tokens) => collect(tokens, &mut out),
            Err(_) => out.extend(
                words(source)
                    .into_iter()
                    .filter(|w| is_identifier(w))
                    .map(str::to_string),
            ),
        }
    }
    out
}

fn collect(tokens: TokenStream, out: &mut BTreeSet<String>) {
    for token in tokens {
        match token {
            TokenTree::Group(group) => collect(group.stream(), out),
            TokenTree::Ident(ident) => {
                out.insert(ident.to_string());
            }
            TokenTree::Punct(_) | TokenTree::Literal(_) => {}
        }
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_identifier(word: &str) -> bool {
    word.starts_with(|c: char| c.is_alphabetic() || c == '_')
}

fn words(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let len = if is_word_char(first) {
            rest.find(|c| !is_word_char(c)).unwrap_or(rest.len())
        } else {
            first.len_utf8()
        };
        let (word, tail) = rest.split_at(len);
        if !first.is_whitespace() {
            out.push(word);
        }
        rest = tail;
    }
    out
}

pub(super) fn with_accounts_renamed(text: &str, renames: &BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut previous = ' ';
    while let Some(c) = rest.chars().next() {
        let at_a_boundary = !is_word_char(previous) && previous != '.';
        let hit = renames
            .iter()
            .filter(|(old, _)| {
                at_a_boundary
                    && rest.starts_with(old.as_str())
                    && !rest[old.len()..].starts_with(is_word_char)
            })
            .max_by_key(|(old, _)| old.len());
        let taken = match hit {
            Some((old, new)) => {
                out.push_str(new);
                old.len()
            }
            None => {
                out.push(c);
                c.len_utf8()
            }
        };
        previous = rest[..taken].chars().next_back().unwrap_or(c);
        rest = &rest[taken..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(old: &[&str], new: &[&str]) -> Identifiers {
        let set = |words: &[&str]| words.iter().map(|w| w.to_string()).collect();
        Identifiers {
            old: set(old),
            new: set(new),
        }
    }

    #[test]
    fn a_name_that_is_gone_and_one_that_is_new_make_a_rename() {
        let ids = ids(&["vault", "authority"], &["vault", "admin"]);
        assert!(ids.is_a_rename("vault.authority == a.key()", "vault.admin == a.key()"));
    }

    #[test]
    fn a_name_that_still_exists_is_a_different_check_and_not_a_rename() {
        let ids = ids(
            &["vault", "authority", "operator"],
            &["vault", "authority", "operator"],
        );
        assert!(!ids.is_a_rename("vault.authority == a.key()", "vault.operator == a.key()"));
    }

    #[test]
    fn one_name_cannot_be_renamed_to_two_names() {
        let ids = ids(&["a"], &["b", "c"]);
        assert!(!ids.is_a_rename("a == a", "b == c"));
        assert!(ids.is_a_rename("a == a", "b == b"));
    }

    #[test]
    fn a_changed_number_or_operator_is_not_a_rename() {
        let ids = ids(&["x"], &["y"]);
        assert!(!ids.is_a_rename("x == 1", "y == 2"));
        assert!(!ids.is_a_rename("x == 1", "y != 1"));
    }

    #[test]
    fn accounts_are_renamed_only_where_the_whole_name_stands_first() {
        let renames = BTreeMap::from([("vault".to_string(), "pool".to_string())]);
        assert_eq!(
            with_accounts_renamed("vault.key() == my_vault.vault, [vault_x, vault]", &renames),
            "pool.key() == my_vault.vault, [vault_x, pool]"
        );
    }
}
