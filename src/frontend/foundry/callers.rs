use std::collections::{BTreeMap, BTreeSet};

use super::{
    ParsedContract, ParsedFunction, ParsedModifier, Tok, block_after, branch_has_sink_tokens,
    find_branch_end, find_matching, has_msg_sender, has_msg_sender_or_alias, is_ident_word,
    is_revert_token, split_top_level_op, strip_outer_parens, tokens_to_expr_str,
};
use crate::ir::Unknown;
use crate::span::Span;

pub(crate) const CALLER_CHECK_NOT_RESOLVED: &str = "caller check not resolved: ";

const PAYS_ITS_ARGUMENT: [&str; 8] = [
    "transfer",
    "safeTransfer",
    "send",
    "mint",
    "safeMint",
    "approve",
    "push",
    "sendValue",
];
const LANGUAGE_WORDS: [&str; 26] = [
    "abi",
    "addmod",
    "address",
    "assembly",
    "assert",
    "blobhash",
    "blockhash",
    "bool",
    "catch",
    "ecrecover",
    "for",
    "function",
    "gasleft",
    "if",
    "keccak256",
    "mapping",
    "mulmod",
    "payable",
    "require",
    "return",
    "returns",
    "revert",
    "ripemd160",
    "selfdestruct",
    "sha256",
    "while",
];
const SIZED_TYPES: [&str; 5] = ["uint", "int", "bytes", "string", "type"];

#[derive(Debug, Clone)]
pub(super) struct Call {
    name: String,
    text: String,
    span: Span,
    outside: bool,
    given_the_caller: bool,
    in_a_check: bool,
}

pub(super) struct Functions<'a> {
    by_name: BTreeMap<&'a str, Vec<&'a ParsedFunction>>,
    read_the_caller: BTreeSet<&'a str>,
    can_reject: BTreeSet<&'a str>,
}

impl<'a> Functions<'a> {
    pub(super) fn of(contract: usize, all: &'a [ParsedContract], bases: &[Vec<usize>]) -> Self {
        let mut by_name: BTreeMap<&str, Vec<&ParsedFunction>> = BTreeMap::new();
        let mut seen = BTreeSet::new();
        let mut queue = vec![contract];
        while let Some(at) = queue.pop() {
            if seen.insert(at) {
                for f in all[at].functions.iter().filter(|f| f.body_resolved) {
                    by_name.entry(&f.name).or_default().push(f);
                }
                queue.extend(&bases[at]);
            }
        }
        let read_the_caller = names_reaching(&by_name, |f| has_msg_sender(&f.body_tokens));
        let can_reject = names_reaching(&by_name, |f| {
            f.body_tokens.iter().any(|t| {
                is_revert_token(&t.text) || matches!(t.text.as_str(), "require" | "assert")
            })
        });
        Functions {
            by_name,
            read_the_caller,
            can_reject,
        }
    }

    fn reads_the_caller(&self, tokens: &[Tok]) -> bool {
        has_msg_sender(tokens)
            || names_called(tokens).any(|name| self.read_the_caller.contains(name))
    }

    pub(super) fn unresolved(&self, calls: &[Call], modifiers: &[&ParsedModifier]) -> Vec<Unknown> {
        let mut out: Vec<Unknown> = modifiers
            .iter()
            .filter_map(|m| self.body_behind_the_caller(m))
            .collect();
        let handed_on: Vec<&Call> = calls
            .iter()
            .filter(|c| c.given_the_caller && self.may_check_what_it_is_given(c))
            .collect();
        let named: Vec<&Call> = if handed_on.is_empty() {
            calls
                .iter()
                .filter(|c| self.may_read_and_check(c))
                .collect()
        } else {
            handed_on
        };
        for call in named {
            let reason = format!("{CALLER_CHECK_NOT_RESOLVED}{}", call.text);
            if !out.iter().any(|u| u.reason == reason) {
                out.push(Unknown::at(reason, call.span.clone()));
            }
        }
        out
    }

    fn may_check_what_it_is_given(&self, call: &Call) -> bool {
        call.outside
            || call.in_a_check
            || self.is_missing(call)
            || self.can_reject.contains(call.name.as_str())
    }

    fn may_read_and_check(&self, call: &Call) -> bool {
        if call.outside {
            return false;
        }
        if self.is_missing(call) {
            return true;
        }
        let name = call.name.as_str();
        let was_followed = self.by_name[name].len() == 1
            && matches!(
                self.by_name[name][0].visibility.as_str(),
                "internal" | "private"
            );
        self.read_the_caller.contains(name)
            && (call.in_a_check || !was_followed && self.can_reject.contains(name))
    }

    fn is_missing(&self, call: &Call) -> bool {
        !call.outside && !self.by_name.contains_key(call.name.as_str())
    }

    fn body_behind_the_caller(&self, modifier: &ParsedModifier) -> Option<Unknown> {
        let tokens = &modifier.body_tokens;
        let is_the_body = |at: usize| {
            tokens[at].text == "_" && tokens.get(at + 1).is_some_and(|next| next.text == ";")
        };
        let holds_the_body = |from: usize, to: usize| (from..to).any(is_the_body);
        for at in 0..tokens.len() {
            if tokens[at].text != "if" {
                continue;
            }
            let Some(close) = find_matching(tokens, at + 1, "(", ")") else {
                continue;
            };
            let then_end = find_branch_end(tokens, close + 1).min(tokens.len());
            let else_end = if tokens.get(then_end).is_some_and(|t| t.text == "else") {
                find_branch_end(tokens, then_end + 1).min(tokens.len())
            } else {
                then_end
            };
            let condition = &tokens[at + 2..close];
            let on_one_side = holds_the_body(close, then_end) != holds_the_body(then_end, else_end);
            if on_one_side && self.reads_the_caller(condition) {
                return Some(Unknown::at(
                    format!(
                        "{CALLER_CHECK_NOT_RESOLVED}modifier `{}` runs the function on one side of `{}`",
                        modifier.name,
                        tokens_to_expr_str(condition)
                    ),
                    Span::new(&modifier.span.file, tokens[at].line, tokens[close].line),
                ));
            }
        }
        None
    }
}

fn names_reaching<'a>(
    by_name: &BTreeMap<&'a str, Vec<&'a ParsedFunction>>,
    has_it: impl Fn(&ParsedFunction) -> bool,
) -> BTreeSet<&'a str> {
    let mut out: BTreeSet<&str> = by_name
        .iter()
        .filter(|(_, bodies)| bodies.iter().any(|f| has_it(f)))
        .map(|(name, _)| *name)
        .collect();
    for _ in by_name {
        let known = out.len();
        let more: Vec<&str> = by_name
            .iter()
            .filter(|(_, bodies)| {
                bodies
                    .iter()
                    .any(|f| names_called(&f.body_tokens).any(|called| out.contains(called)))
            })
            .map(|(name, _)| *name)
            .collect();
        out.extend(more);
        if out.len() == known {
            break;
        }
    }
    out
}

fn is_a_call(tokens: &[Tok], at: usize) -> bool {
    is_ident_word(&tokens[at].text) && tokens.get(at + 1).is_some_and(|t| t.text == "(")
}

fn names_called(tokens: &[Tok]) -> impl Iterator<Item = &str> {
    (0..tokens.len())
        .filter(|at| is_a_call(tokens, *at))
        .map(|at| tokens[at].text.as_str())
}

fn may_be_a_function(name: &str) -> bool {
    name.starts_with(|c: char| c == '_' || c.is_ascii_lowercase())
        && !LANGUAGE_WORDS.contains(&name)
        && !SIZED_TYPES.iter().any(|ty| {
            name.strip_prefix(ty)
                .is_some_and(|size| size.chars().all(|c| c.is_ascii_digit()))
        })
}

fn only_reports(tokens: &[Tok], at: usize) -> bool {
    let start = tokens[..at]
        .iter()
        .rposition(|t| matches!(t.text.as_str(), ";" | "{" | "}"))
        .map_or(0, |i| i + 1);
    matches!(tokens[start].text.as_str(), "emit" | "revert")
}

pub(super) fn call_at(
    file: &str,
    tokens: &[Tok],
    at: usize,
    callers: &BTreeSet<String>,
    in_a_check: bool,
) -> Option<Call> {
    if !is_a_call(tokens, at) || only_reports(tokens, at) {
        return None;
    }
    let close = find_matching(tokens, at + 1, "(", ")")?;
    let name = tokens[at].text.as_str();
    let before = |back: usize| at.checked_sub(back).map(|i| tokens[i].text.as_str());
    let of_parent = before(1) == Some(".") && before(2) == Some("super");
    let outside = before(1) == Some(".") && !of_parent;
    let given_the_caller = has_msg_sender_or_alias(&tokens[at + 2..close], callers);
    let matters = if outside {
        given_the_caller
            && !PAYS_ITS_ARGUMENT.contains(&name)
            && !matches!(before(2), Some("abi" | "type" | "string" | "bytes"))
    } else {
        before(1) != Some("new") && name != "_msgSender" && may_be_a_function(name)
    };
    let start = if outside {
        start_of_receiver(tokens, at)
    } else {
        at
    };
    matters.then(|| Call {
        name: name.to_string(),
        text: tokens_to_expr_str(&tokens[start..=close]),
        span: Span::new(file, tokens[at].line, tokens[close].line),
        outside,
        given_the_caller,
        in_a_check,
    })
}

pub(super) fn in_a_try(
    file: &str,
    tokens: &[Tok],
    at: usize,
    callers: &BTreeSet<String>,
) -> (Vec<Call>, Option<Unknown>) {
    let mut blocks = Vec::from_iter(block_after(tokens, at));
    let Some(&(first, _)) = blocks.first() else {
        return (Vec::new(), None);
    };
    while let Some(&(_, end)) = blocks.last()
        && tokens.get(end + 1).is_some_and(|t| t.text == "catch")
        && let Some(next) = block_after(tokens, end)
    {
        blocks.push(next);
    }
    let calls = (at..first)
        .skip(1)
        .filter_map(|i| call_at(file, tokens, i, callers, false))
        .collect();
    let tests_the_caller = |&(open, close): &(usize, usize)| {
        (open..close).any(|i| {
            matches!(tokens[i].text.as_str(), "if" | "require" | "assert")
                && find_matching(tokens, i + 1, "(", ")")
                    .is_some_and(|end| has_msg_sender_or_alias(&tokens[i..end], callers))
        })
    };
    let may_stop = |&(open, close): &(usize, usize)| {
        let stops = |t: &Tok| t.text == "return" || is_revert_token(&t.text);
        tokens[open..close].iter().any(stops)
    };
    let pays = |&(open, close): &(usize, usize)| branch_has_sink_tokens(tokens, open, close);
    let is_tested = blocks.iter().any(tests_the_caller)
        && blocks
            .iter()
            .all(|block| tests_the_caller(block) || may_stop(block))
        || blocks
            .iter()
            .any(|block| tests_the_caller(block) && pays(block));
    let unknown = is_tested.then(|| {
        Unknown::at(
            format!("{CALLER_CHECK_NOT_RESOLVED}a `try` whose blocks test the caller"),
            Span::new(file, tokens[at].line, tokens[at].line),
        )
    });
    (calls, unknown)
}

fn start_of_receiver(tokens: &[Tok], method: usize) -> usize {
    let mut open_groups = 0_usize;
    for at in (0..method).rev() {
        let (text, next) = (tokens[at].text.as_str(), tokens[at + 1].text.as_str());
        let closes = matches!(text, ")" | "]");
        let is_followed_by_more = matches!(next, "." | "(" | "[");
        let is_a_part = text == "." || is_followed_by_more && (closes || is_ident_word(text));
        if open_groups == 0 && !is_a_part {
            return at + 1;
        }
        if closes {
            open_groups += 1;
        } else if matches!(text, "(" | "[") {
            open_groups -= 1;
        }
    }
    0
}

pub(super) fn calls_that_must_agree(
    file: &str,
    condition: &[Tok],
    must_hold: bool,
    callers: &BTreeSet<String>,
) -> Vec<Call> {
    let condition = strip_outer_parens(condition);
    let (all_of, any_of) = if must_hold {
        ("&&", "||")
    } else {
        ("||", "&&")
    };
    split_top_level_op(condition, all_of)
        .into_iter()
        .filter(|part| {
            split_top_level_op(part, any_of).len() == 1 && !part.iter().any(|t| t.text == "?")
        })
        .flat_map(|part| {
            (0..part.len()).filter_map(move |at| call_at(file, part, at, callers, true))
        })
        .collect()
}
