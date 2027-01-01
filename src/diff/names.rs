use std::collections::{BTreeMap, BTreeSet};

use proc_macro2::{Spacing, TokenStream, TokenTree};

use crate::ir::Program;

const DECLARES_THE_NEXT_WORD: [&str; 8] = [
    "const", "static", "struct", "enum", "type", "trait", "fn", "mod",
];

#[derive(Default)]
struct Names {
    used: BTreeSet<String>,
    declared: BTreeSet<String>,
}

pub(super) struct Identifiers {
    old: Names,
    new: Names,
}

impl Identifiers {
    pub(super) fn of(old: &Program, new: &Program) -> Self {
        Identifiers {
            old: names_of(old),
            new: names_of(new),
        }
    }

    pub(super) fn is_a_rename(&self, old: &str, new: &str) -> bool {
        let (old, new) = (words(old), words(new));
        let mut renamed: BTreeMap<&str, &str> = BTreeMap::new();
        old.len() == new.len()
            && old != new
            && old.iter().zip(&new).all(|(a, b)| {
                a == b
                    || self.old.declared.contains(*a)
                        && self.new.declared.contains(*b)
                        && !self.new.used.contains(*a)
                        && !self.old.used.contains(*b)
                        && *renamed.entry(a).or_insert(b) == *b
            })
    }
}

fn names_of(program: &Program) -> Names {
    let mut out = Names::default();
    for (_, source) in &program.sources {
        match source.parse::<TokenStream>() {
            Ok(tokens) => collect(tokens, &mut out),
            Err(_) => {
                for word in words(source) {
                    out.used.insert(word.to_string());
                    out.declared.insert(word.to_string());
                }
            }
        }
    }
    out
}

fn collect(tokens: TokenStream, out: &mut Names) {
    let mut before = String::new();
    let mut tokens = tokens.into_iter().peekable();
    while let Some(token) = tokens.next() {
        let word = token.to_string();
        match token {
            TokenTree::Group(group) => collect(group.stream(), out),
            TokenTree::Ident(_) => {
                if is_a_single_colon(tokens.peek())
                    || DECLARES_THE_NEXT_WORD.contains(&before.as_str())
                {
                    out.declared.insert(word.clone());
                }
                out.used.insert(word.clone());
            }
            TokenTree::Punct(_) | TokenTree::Literal(_) => {}
        }
        before = word;
    }
}

const A_KEY: &str = "Pubkey";
const NUMBERS_AND_FLAGS: [&str; 11] = [
    "u8", "u16", "u32", "u64", "u128", "i8", "i16", "i32", "i64", "i128", "bool",
];

pub(super) struct Keys {
    names: BTreeSet<String>,
}

impl Keys {
    pub(super) fn of(program: &Program) -> Self {
        let (mut names, mut others) = (BTreeSet::new(), BTreeSet::new());
        for (_, source) in &program.sources {
            if let Ok(tokens) = source.parse::<TokenStream>() {
                sort_by_type(tokens, &mut names, &mut others);
            }
        }
        names.retain(|name| !others.contains(name));
        Keys { names }
    }

    pub(super) fn are_compared_in(&self, comparison: &str) -> bool {
        [" == ", " != "]
            .iter()
            .filter_map(|operator| comparison.split_once(operator))
            .any(|(left, right)| self.is_one(left) || self.is_one(right))
    }

    fn is_one(&self, side: &str) -> bool {
        let element_of = side
            .strip_suffix(']')
            .and_then(|list| list.rsplit_once('['))
            .map_or(side, |(list, _)| list);
        side.ends_with(".key()")
            || side.ends_with("::ID")
            || side.ends_with("::id()")
            || words(element_of)
                .last()
                .is_some_and(|name| self.names.contains(*name))
    }
}

fn sort_by_type(tokens: TokenStream, keys: &mut BTreeSet<String>, others: &mut BTreeSet<String>) {
    let mut tokens = tokens.into_iter().peekable();
    while let Some(token) = tokens.next() {
        match token {
            TokenTree::Group(group) => sort_by_type(group.stream(), keys, others),
            TokenTree::Ident(name) if is_a_single_colon(tokens.peek()) => {
                let type_words: TokenStream =
                    tokens.clone().skip(1).take_while(is_in_a_type).collect();
                let type_text = type_words.to_string();
                let type_words = words(&type_text);
                if type_words.contains(&A_KEY) {
                    keys.insert(name.to_string());
                } else if type_words.iter().any(|w| NUMBERS_AND_FLAGS.contains(w)) {
                    others.insert(name.to_string());
                }
            }
            TokenTree::Ident(_) | TokenTree::Punct(_) | TokenTree::Literal(_) => {}
        }
    }
}

fn is_in_a_type(token: &TokenTree) -> bool {
    !matches!(token, TokenTree::Punct(p) if matches!(p.as_char(), ',' | ';' | '='))
}

fn is_a_single_colon(token: Option<&TokenTree>) -> bool {
    matches!(token, Some(TokenTree::Punct(p)) if p.as_char() == ':' && p.spacing() == Spacing::Alone)
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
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
                    && !old.is_empty()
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

pub(super) fn names_account(text: &str, account: &str) -> bool {
    let without = BTreeMap::from([(account.to_string(), String::new())]);
    with_accounts_renamed(text, &without) != text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_a_key_when_every_declaration_that_is_a_number_or_a_key_is_a_key() {
        let mut program = Program::empty(crate::ir::Framework::Anchor);
        program.sources = vec![
            (
                "a.rs".into(),
                "struct A { count: u64, voter: Pubkey, many: Vec<Pubkey>, maybe: Option<Pubkey>, both: Pubkey, kind: Kind }
                 const LIMIT: u64 = of(Pubkey::new()); const HOME: Pubkey = at(1u64);
                 fn f(to: &Pubkey, paid: bool) { let held: Held; let x: Pubkey = y; }"
                    .into(),
            ),
            ("b.rs".into(), "struct B { both: u8 } enum E { Other = 1 }".into()),
            ("c.rs".into(), "fn (".into()),
        ];
        let keys = Keys::of(&program);
        assert_eq!(
            keys.names.iter().map(String::as_str).collect::<Vec<_>>(),
            ["HOME", "many", "maybe", "to", "voter", "x"]
        );
        for (comparison, compares) in [
            ("a.voter == b", true),
            ("b != a.voter", true),
            ("a.many[i] == b", true),
            ("a.many[a.count] == 1", true),
            ("a.list[a.voter] == 1", false),
            ("a.count == 1", false),
            ("a.voter < b", false),
            ("a.voter", false),
            ("a.voter.len() == 1", false),
            ("x.y.key() == b", true),
            ("b == system_program::ID", true),
            ("b == token::id()", true),
            ("a.valid() == b", false),
        ] {
            assert_eq!(keys.are_compared_in(comparison), compares, "{comparison}");
        }
    }

    fn ids(old: &[&str], new: &[&str]) -> Identifiers {
        let names = |words: &[&str]| {
            let words: BTreeSet<String> = words.iter().map(|w| w.to_string()).collect();
            Names {
                used: words.clone(),
                declared: words,
            }
        };
        Identifiers {
            old: names(old),
            new: names(new),
        }
    }

    #[test]
    fn a_name_is_declared_by_a_keyword_or_by_the_type_after_it() {
        let mut names = Names::default();
        let source = "const ADMIN: Pubkey = other::ID; struct Vault { owner: Pubkey }
            fn go(n: u64) { if n == LIMIT { spl_token::check(n) } }";
        collect(source.parse().unwrap(), &mut names);
        let declared: Vec<&str> = names.declared.iter().map(String::as_str).collect();
        assert_eq!(declared, ["ADMIN", "Vault", "go", "n", "owner"]);
        for used in ["ADMIN", "other", "ID", "LIMIT", "spl_token", "check"] {
            assert!(names.used.contains(used), "{used}");
        }
    }

    #[test]
    fn a_name_from_outside_the_files_is_never_a_rename() {
        let mut ids = ids(&["who", "spl_token"], &["who", "other_token"]);
        assert!(ids.is_a_rename("who.key() == spl_token::ID", "who.key() == other_token::ID"));
        ids.new.declared.remove("other_token");
        assert!(!ids.is_a_rename("who.key() == spl_token::ID", "who.key() == other_token::ID"));
        ids.new.declared.insert("other_token".to_string());
        ids.old.declared.remove("spl_token");
        assert!(!ids.is_a_rename("who.key() == spl_token::ID", "who.key() == other_token::ID"));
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
