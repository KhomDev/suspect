use std::collections::{BTreeMap, BTreeSet};

use super::guard_eval::{self, BoolExpr, GuardEvalResult, RequiredAtom, SyntaxStyle};
use crate::frontend::parse;
use crate::ir::{
    AccountKind, AccountParam, ArithKind, ArithSite, Constraint, EntryPoint, Framework, Guard,
    GuardKind, Param, ParamKind, Program, Sink, SinkArg, SinkKind, StateField, StateRef, StateType,
    Unknown,
};
use crate::span::Span;

#[derive(Debug, Clone)]
struct MoveParam {
    name: String,
    ty: String,
    is_mut_ref: bool,
    line: u32,
}

#[derive(Debug, Clone)]
struct MoveStruct {
    name: String,
    span: Span,
    fields: Vec<StateField>,
}

#[derive(Debug, Clone)]
struct MoveFunc {
    name: String,
    is_entry_candidate: bool,
    is_helper: bool,
    type_params: BTreeSet<String>,
    params: Vec<MoveParam>,
    span: Span,
    body_lines: Vec<(u32, String)>,
}

#[derive(Debug, Clone)]
struct MoveModule {
    name: String,
    full_name: String,
    file: String,
    imports: BTreeMap<String, String>,
    structs: Vec<MoveStruct>,
    functions: Vec<MoveFunc>,
}

#[derive(Debug, Clone, Default)]
struct MoveAnalysis {
    guards: Vec<Guard>,
    writes: Vec<StateRef>,
    reads: Vec<StateRef>,
    sinks: Vec<Sink>,
    arith: Vec<ArithSite>,
    sender_authorized: bool,
    sender_auth_fields: BTreeMap<String, BTreeSet<String>>,
    signer_auth_fields: BTreeMap<String, Vec<(String, String)>>,
    checked_accounts: BTreeSet<String>,
    global_mut_types: BTreeMap<String, u32>,
    global_read_types: BTreeMap<String, u32>,
    global_signer_binds: BTreeMap<String, String>,
    called_helpers: BTreeSet<String>,
    assert_helper_calls: Vec<(String, String, Span)>,
    cross_module_calls: Vec<(String, String, Span)>,
    unknowns: Vec<Unknown>,
}

pub fn detect_dialect(
    manifests: &[(String, String)],
    files: &[(String, String)],
) -> Option<String> {
    let mut sui_score = 0usize;
    let mut aptos_score = 0usize;

    for (_, text) in manifests {
        if text.contains("MystenLabs/sui")
            || text.contains("sui-framework")
            || text.contains("sui_framework")
            || text.lines().any(|l| {
                let t = l.trim();
                !t.starts_with('#') && (t.starts_with("Sui ") || t.starts_with("Sui="))
            })
        {
            sui_score += 4;
        }
        if text.contains("AptosFramework")
            || text.contains("AptosStdlib")
            || text.contains("aptos-core")
            || text.contains("aptos_framework")
        {
            aptos_score += 4;
        }
    }

    for (_, src) in files {
        if src.contains("sui::") || src.contains("TxContext") || src.contains("tx_context::") {
            sui_score += 2;
        }
        if src.contains("aptos_framework::")
            || src.contains("aptos_std::")
            || src.contains("signer::address_of")
            || src.contains("borrow_global_mut")
            || src.contains("&signer")
        {
            aptos_score += 2;
        }
    }

    if sui_score == 0 && aptos_score == 0 {
        Some("move".to_string())
    } else if aptos_score > sui_score {
        Some("aptos-move".to_string())
    } else {
        Some("sui-move".to_string())
    }
}

pub fn parse_files(files: &[(String, String)], variant: Option<String>) -> Program {
    let mut program = Program::empty(Framework::Move);
    program.framework_variant = variant;

    let mut modules = Vec::new();
    for (raw_path, src) in files {
        let path = raw_path.replace('\\', "/");
        program.files.push(path.clone());
        program.loc += src.lines().count();
        program.sources.push((path.clone(), src.clone()));
        if parse::nesting_too_deep(src) {
            program.unknowns.push(Unknown::new(format!(
                "{path}: nesting depth exceeds cap; skipped"
            )));
            continue;
        }
        modules.extend(parse_move_file(&path, src));
    }

    let multi_module = modules.len() > 1;
    let mut all_struct_modules: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for m in &modules {
        for s in &m.structs {
            all_struct_modules
                .entry(s.name.clone())
                .or_default()
                .push(m.name.clone());
        }
    }

    let scanned_modules: BTreeSet<String> = modules.iter().map(|m| m.name.clone()).collect();
    let mut all_helpers: BTreeMap<String, (String, MoveFunc, BTreeMap<String, String>)> =
        BTreeMap::new();
    let mut all_helpers_short: BTreeMap<String, String> = BTreeMap::new();
    let mut ambiguous_short: BTreeSet<String> = BTreeSet::new();
    for m in &modules {
        for f in &m.functions {
            let full_key = format!("{}::{}", m.full_name, f.name);
            all_helpers.insert(
                full_key.clone(),
                (m.full_name.clone(), f.clone(), m.imports.clone()),
            );
            let short_key = format!("{}::{}", m.name, f.name);
            if ambiguous_short.contains(&short_key) {
                continue;
            }
            match all_helpers_short.entry(short_key.clone()) {
                std::collections::btree_map::Entry::Occupied(e) => {
                    if e.get() != &full_key {
                        e.remove();
                        ambiguous_short.insert(short_key);
                    }
                }
                std::collections::btree_map::Entry::Vacant(e) => {
                    e.insert(full_key);
                }
            }
        }
    }

    let mut seen_state_types = BTreeSet::new();

    for m in &modules {
        for s in &m.structs {
            let st_name = if multi_module {
                format!("{}::{}", m.name, s.name)
            } else {
                s.name.clone()
            };
            if seen_state_types.insert(st_name.clone()) {
                program.state_types.push(StateType {
                    name: st_name,
                    span: s.span.clone(),
                    fields: s.fields.clone(),
                });
            }
        }

        let mut helpers: BTreeMap<String, MoveFunc> = BTreeMap::new();
        for f in &m.functions {
            if f.is_helper {
                helpers.insert(f.name.clone(), f.clone());
            }
        }

        for f in &m.functions {
            if !f.is_entry_candidate {
                continue;
            }
            let ep_name = if multi_module {
                format!("{}::{}", m.name, f.name)
            } else {
                f.name.clone()
            };
            let ep = build_entry_point(
                &ep_name,
                m,
                f,
                &helpers,
                &all_helpers,
                &all_helpers_short,
                &scanned_modules,
                multi_module,
                &all_struct_modules,
            );
            program.entry_points.push(ep);
        }
    }

    if program.entry_points.is_empty() && !files.is_empty() && program.unknowns.is_empty() {
        program.unknowns.push(Unknown::new(
            "no Move entry points found in scanned source files",
        ));
    }

    program.entry_points.sort_by(|a, b| {
        (&a.span.file, a.span.start, &a.name).cmp(&(&b.span.file, b.span.start, &b.name))
    });
    program.state_types.sort_by(|a, b| {
        (&a.span.file, a.span.start, &a.name).cmp(&(&b.span.file, b.span.start, &b.name))
    });
    program
}

fn strip_comments_preserving_lines(src: &str) -> String {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut in_string = false;
    let mut escaped = false;
    let mut in_line_comment = false;
    let mut block_depth = 0usize;
    let mut skip_next = false;

    for (i, ch) in src.char_indices() {
        if skip_next {
            skip_next = false;
            continue;
        }
        let next = bytes.get(i + 1).copied();
        if in_line_comment {
            if ch == '\n' {
                in_line_comment = false;
                out.push('\n');
            } else {
                out.push(' ');
            }
            continue;
        }
        if block_depth > 0 {
            if ch == '/' && next == Some(b'*') {
                block_depth += 1;
                out.push(' ');
                out.push(' ');
                skip_next = true;
            } else if ch == '*' && next == Some(b'/') {
                block_depth -= 1;
                out.push(' ');
                out.push(' ');
                skip_next = true;
            } else if ch == '\n' {
                out.push('\n');
            } else {
                out.push(' ');
            }
            continue;
        }
        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        if ch == '"' {
            in_string = true;
            out.push(ch);
            continue;
        }
        if ch == '/' && next == Some(b'/') {
            in_line_comment = true;
            out.push(' ');
            out.push(' ');
            skip_next = true;
            continue;
        }
        if ch == '/' && next == Some(b'*') {
            block_depth = 1;
            out.push(' ');
            out.push(' ');
            skip_next = true;
            continue;
        }
        out.push(ch);
    }
    out
}

fn is_test_attribute(attr: &str) -> bool {
    let compact: String = attr.chars().filter(|c| !c.is_whitespace()).collect();
    compact.contains("#[test]")
        || compact.contains("#[test(")
        || compact.contains("test_only")
        || compact.contains("expected_failure")
}

fn is_view_attribute(attr: &str) -> bool {
    let compact: String = attr.chars().filter(|c| !c.is_whitespace()).collect();
    compact == "#[view]" || compact.contains("#[view]")
}

fn brace_delta(line: &str) -> (usize, usize) {
    let mut opens = 0usize;
    let mut closes = 0usize;
    let mut in_str = false;
    let mut esc = false;
    for ch in line.chars() {
        if in_str {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '{' => opens += 1,
            '}' => closes += 1,
            _ => {}
        }
    }
    (opens, closes)
}

fn parse_move_file(path: &str, src: &str) -> Vec<MoveModule> {
    let cleaned = strip_comments_preserving_lines(src);
    let lines: Vec<String> = cleaned.lines().map(ToString::to_string).collect();
    let total = lines.len();
    let mut modules = Vec::new();
    let mut pending_attrs: Vec<String> = Vec::new();

    let mut current_module: Option<MoveModule> = None;
    let mut module_brace_depth: Option<usize> = None;
    let mut brace_depth = 0usize;
    let mut skip_until_depth: Option<usize> = None;

    let mut line_idx = 0usize;
    for _step in 0..=total {
        if line_idx >= total {
            break;
        }
        let trimmed = lines[line_idx].trim();

        if let Some(target_depth) = skip_until_depth {
            let (o, c) = brace_delta(trimmed);
            brace_depth = brace_depth.saturating_add(o).saturating_sub(c);
            if brace_depth <= target_depth {
                skip_until_depth = None;
            }
            line_idx += 1;
            continue;
        }

        if trimmed.is_empty() {
            line_idx += 1;
            continue;
        }

        if trimmed.starts_with("#[") {
            let mut attr = trimmed.to_string();
            let mut end_idx = line_idx;
            if !attr.contains(']') {
                for (next_idx, next_line) in lines.iter().enumerate().skip(line_idx + 1) {
                    attr.push(' ');
                    attr.push_str(next_line.trim());
                    end_idx = next_idx;
                    if next_line.contains(']') {
                        break;
                    }
                }
            }
            pending_attrs.push(attr);
            line_idx = end_idx + 1;
            continue;
        }

        if let Some((mod_full_name, mod_name)) = parse_module_header(trimmed) {
            let is_test_mod = pending_attrs.iter().any(|a| is_test_attribute(a));
            pending_attrs.clear();

            if let Some(prev) = current_module.take() {
                modules.push(prev);
            }

            let (o, c) = brace_delta(trimmed);
            let before_depth = brace_depth;
            brace_depth = brace_depth.saturating_add(o).saturating_sub(c);

            if is_test_mod {
                if o > c {
                    skip_until_depth = Some(before_depth);
                } else {
                    break;
                }
                line_idx += 1;
                continue;
            }

            module_brace_depth = if o > 0 { Some(before_depth) } else { None };
            current_module = Some(MoveModule {
                name: mod_name,
                full_name: mod_full_name,
                file: path.to_string(),
                imports: BTreeMap::new(),
                structs: Vec::new(),
                functions: Vec::new(),
            });
            line_idx += 1;
            continue;
        }

        let at_module_level = match module_brace_depth {
            Some(d) => brace_depth == d + 1,
            None => brace_depth == 0,
        };

        if at_module_level && trimmed.starts_with("use ") {
            if let Some(m) = current_module.as_mut() {
                parse_move_use_line(trimmed, &mut m.imports);
            }
            line_idx += 1;
            continue;
        }

        if at_module_level && looks_like_struct_start(trimmed) {
            let is_test_item = pending_attrs.iter().any(|a| is_test_attribute(a));
            pending_attrs.clear();
            let (parsed_struct, end_idx, new_depth) =
                collect_struct(&lines, line_idx, path, brace_depth);
            brace_depth = new_depth;
            if !is_test_item
                && let Some(st) = parsed_struct
                && let Some(m) = current_module.as_mut()
            {
                m.structs.push(st);
            }
            line_idx = end_idx + 1;
            continue;
        }

        if at_module_level && looks_like_fun_start(trimmed) {
            let is_test_item = pending_attrs.iter().any(|a| is_test_attribute(a));
            let is_view_item = pending_attrs.iter().any(|a| is_view_attribute(a));
            pending_attrs.clear();
            let (parsed_fun, end_idx, new_depth) =
                collect_function(&lines, line_idx, path, brace_depth, is_view_item);
            brace_depth = new_depth;
            if !is_test_item
                && let Some(func) = parsed_fun
                && let Some(m) = current_module.as_mut()
            {
                m.functions.push(func);
            }
            line_idx = end_idx + 1;
            continue;
        }

        if trimmed != "}" {
            pending_attrs.clear();
        }

        let (o, c) = brace_delta(trimmed);
        brace_depth = brace_depth.saturating_add(o).saturating_sub(c);
        if let Some(mod_d) = module_brace_depth
            && brace_depth <= mod_d
            && let Some(done) = current_module.take()
        {
            modules.push(done);
            module_brace_depth = None;
        }
        line_idx += 1;
    }

    if let Some(last) = current_module {
        modules.push(last);
    }
    modules
}

fn parse_module_header(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix("module ")?.trim();
    let name_part = rest.split(['{', ';']).next().unwrap_or("").trim();
    if name_part.is_empty() {
        return None;
    }
    let full: String = name_part.chars().filter(|c| !c.is_whitespace()).collect();
    let short = full.rsplit("::").next().unwrap_or(&full);
    if short.is_empty() {
        None
    } else {
        Some((full.clone(), short.to_string()))
    }
}

fn looks_like_struct_start(line: &str) -> bool {
    let words: Vec<&str> = line.split_whitespace().collect();
    matches!(
        words.as_slice(),
        ["struct", ..] | ["public", "struct", ..] | ["public(package)", "struct", ..]
    )
}

fn looks_like_fun_start(line: &str) -> bool {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    for (idx, tok) in tokens.iter().enumerate() {
        if *tok == "fun" {
            let prefix = &tokens[..idx];
            return prefix.iter().all(|p| {
                matches!(
                    *p,
                    "public" | "entry" | "native" | "public(friend)" | "public(package)" | "inline"
                ) || p.starts_with("public(")
            });
        }
    }
    false
}

fn collect_struct(
    lines: &[String],
    start_idx: usize,
    path: &str,
    mut brace_depth: usize,
) -> (Option<MoveStruct>, usize, usize) {
    let mut header = String::new();
    let mut end_idx = start_idx;
    let start_depth = brace_depth;
    let mut opened = false;
    let mut body_lines: Vec<String> = Vec::new();

    for (idx, raw) in lines.iter().enumerate().skip(start_idx) {
        end_idx = idx;
        let t = raw.trim();
        let (o, c) = brace_delta(t);
        if !opened {
            header.push(' ');
            header.push_str(t);
            if o > 0 {
                opened = true;
                if let Some((_, after)) = t.split_once('{') {
                    body_lines.push(after.to_string());
                }
            }
        } else {
            body_lines.push(t.to_string());
        }
        brace_depth = brace_depth.saturating_add(o).saturating_sub(c);
        if opened && brace_depth <= start_depth {
            break;
        }
        if !opened && t.ends_with(';') {
            break;
        }
    }

    let Some(name) = extract_ident_after_keyword(&header, "struct") else {
        return (None, end_idx, brace_depth);
    };

    let mut fields = Vec::new();
    let joined = body_lines.join("\n");
    let inner = joined.rsplit_once('}').map(|(l, _)| l).unwrap_or(&joined);
    for part in split_top_level(inner, ',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        if let Some((fname, fty)) = p.split_once(':') {
            let fname = fname.trim().trim_start_matches("public ").trim();
            let fty = fty.trim();
            if is_valid_ident(fname) && !fty.is_empty() {
                fields.push(StateField {
                    name: fname.to_string(),
                    ty: fty.to_string(),
                });
            }
        }
    }

    let span = Span::new(path, (start_idx + 1) as u32, (end_idx + 1) as u32);
    (
        Some(MoveStruct { name, span, fields }),
        end_idx,
        brace_depth,
    )
}

fn collect_function(
    lines: &[String],
    start_idx: usize,
    path: &str,
    mut brace_depth: usize,
    is_view: bool,
) -> (Option<MoveFunc>, usize, usize) {
    let mut sig_buf = String::new();
    let mut sig_lines: Vec<(u32, String)> = Vec::new();
    let mut body_lines: Vec<(u32, String)> = Vec::new();
    let mut end_idx = start_idx;
    let start_depth = brace_depth;
    let mut opened = false;

    for (idx, raw) in lines.iter().enumerate().skip(start_idx) {
        end_idx = idx;
        let line_no = (idx + 1) as u32;
        let t = raw.trim();
        let (o, c) = brace_delta(t);
        if !opened {
            if let Some((before, after)) = t.split_once('{') {
                sig_buf.push(' ');
                sig_buf.push_str(before);
                sig_lines.push((line_no, before.to_string()));
                opened = true;
                if !after.trim().is_empty() {
                    body_lines.push((line_no, after.trim().to_string()));
                }
            } else {
                sig_buf.push(' ');
                sig_buf.push_str(t);
                sig_lines.push((line_no, t.to_string()));
            }
        } else {
            body_lines.push((line_no, t.to_string()));
        }
        brace_depth = brace_depth.saturating_add(o).saturating_sub(c);
        if opened && brace_depth <= start_depth {
            break;
        }
        if !opened && t.ends_with(';') {
            break;
        }
    }

    if !opened {
        return (None, end_idx, brace_depth);
    }

    let Some(name) = extract_ident_after_keyword(&sig_buf, "fun") else {
        return (None, end_idx, brace_depth);
    };

    let before_fun = sig_buf.split("fun ").next().unwrap_or("");
    let is_public_friend =
        before_fun.contains("public(friend)") || before_fun.contains("public(package)");
    let is_public = before_fun.split_whitespace().any(|w| w == "public");
    let is_entry = before_fun.split_whitespace().any(|w| w == "entry");

    let is_entry_candidate =
        !is_view && !is_public_friend && name != "init" && (is_entry || is_public);
    let is_helper = !is_entry_candidate;

    let type_params = parse_move_type_params(&sig_buf, &name);
    let params = parse_move_params(&sig_buf, &sig_lines, (start_idx + 1) as u32);
    let span = Span::new(path, (start_idx + 1) as u32, (end_idx + 1) as u32);

    (
        Some(MoveFunc {
            name,
            is_entry_candidate,
            is_helper,
            type_params,
            params,
            span,
            body_lines,
        }),
        end_idx,
        brace_depth,
    )
}

fn extract_ident_after_keyword(s: &str, kw: &str) -> Option<String> {
    let mut iter = s.split_whitespace();
    while let Some(tok) = iter.next() {
        if tok == kw {
            let raw = iter.next()?;
            let ident: String = raw
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if is_valid_ident(&ident) {
                return Some(ident);
            }
            return None;
        }
    }
    None
}

fn is_valid_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn parse_move_type_params(sig: &str, fn_name: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let needle = format!("fun {fn_name}");
    let Some(pos) = sig.find(&needle) else {
        return out;
    };
    let after = sig[pos + needle.len()..].trim_start();
    if !after.starts_with('<') {
        return out;
    }
    let mut depth = 0usize;
    let mut close = None;
    for (idx, ch) in after.char_indices() {
        match ch {
            '<' => depth += 1,
            '>' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    close = Some(idx);
                    break;
                }
            }
            _ => {}
        }
    }
    let Some(end) = close else {
        return out;
    };
    for part in split_top_level(&after[1..end], ',') {
        let trimmed = part.trim();
        let trimmed = trimmed.strip_prefix("phantom ").unwrap_or(trimmed).trim();
        let ident = trimmed
            .split(|c: char| c == ':' || c.is_whitespace())
            .next()
            .unwrap_or("")
            .trim();
        if is_valid_ident(ident) {
            out.insert(ident.to_string());
        }
    }
    out
}

fn qualify_move_type(
    raw_ty: &str,
    base: &str,
    module: &MoveModule,
    multi_module: bool,
    all_struct_modules: &BTreeMap<String, Vec<String>>,
) -> String {
    if !multi_module {
        return base.to_string();
    }
    let cleaned = raw_ty
        .trim()
        .trim_start_matches("&mut ")
        .trim_start_matches('&')
        .trim();
    let no_gen = cleaned.split('<').next().unwrap_or(cleaned).trim();
    if let Some((prefix, ty_name)) = no_gen.rsplit_once("::") {
        let mod_seg = prefix.rsplit("::").next().unwrap_or(prefix).trim();
        if is_valid_ident(mod_seg) && is_valid_ident(ty_name.trim()) {
            return format!("{mod_seg}::{}", ty_name.trim());
        }
    }
    if module.structs.iter().any(|s| s.name == base) {
        return format!("{}::{base}", module.name);
    }
    if let Some(mods) = all_struct_modules.get(base)
        && mods.len() == 1
    {
        return format!("{}::{base}", mods[0]);
    }
    format!("{}::{base}", module.name)
}

fn parse_move_params(
    sig_buf: &str,
    sig_lines: &[(u32, String)],
    default_line: u32,
) -> Vec<MoveParam> {
    let Some(fun_pos) = sig_buf.find("fun ") else {
        return Vec::new();
    };
    let after_fun = &sig_buf[fun_pos + 4..];
    let Some(open_paren) = after_fun.find('(') else {
        return Vec::new();
    };
    let mut depth = 0usize;
    let mut close_paren = None;
    for (i, ch) in after_fun[open_paren..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    close_paren = Some(open_paren + i);
                    break;
                }
            }
            _ => {}
        }
    }
    let Some(close_paren) = close_paren else {
        return Vec::new();
    };
    let inner = &after_fun[open_paren + 1..close_paren];
    let mut params = Vec::new();
    for raw_param in split_top_level(inner, ',') {
        let p = raw_param.trim();
        if p.is_empty() {
            continue;
        }
        let Some((lhs, rhs)) = p.split_once(':') else {
            continue;
        };
        let raw_name = lhs.trim().trim_start_matches("mut ").trim();
        if !is_valid_ident(raw_name) {
            continue;
        }
        let ty_raw = rhs.trim();
        let is_mut_ref = ty_raw.starts_with("&mut ");
        let line = sig_lines
            .iter()
            .find(|(_, l)| l.contains(raw_name) && l.contains(':'))
            .map(|(ln, _)| *ln)
            .unwrap_or(default_line);
        params.push(MoveParam {
            name: raw_name.to_string(),
            ty: ty_raw.to_string(),
            is_mut_ref,
            line,
        });
    }
    params
}

fn split_top_level(s: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut angle = 0usize;
    let mut paren = 0usize;
    let mut bracket = 0usize;
    for ch in s.chars() {
        match ch {
            '<' => {
                angle += 1;
                cur.push(ch);
            }
            '>' => {
                angle = angle.saturating_sub(1);
                cur.push(ch);
            }
            '(' => {
                paren += 1;
                cur.push(ch);
            }
            ')' => {
                paren = paren.saturating_sub(1);
                cur.push(ch);
            }
            '[' => {
                bracket += 1;
                cur.push(ch);
            }
            ']' => {
                bracket = bracket.saturating_sub(1);
                cur.push(ch);
            }
            c if c == sep && angle == 0 && paren == 0 && bracket == 0 => {
                out.push(std::mem::take(&mut cur));
            }
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}

fn base_move_type(ty: &str) -> String {
    let t = ty
        .trim()
        .trim_start_matches("&mut ")
        .trim_start_matches('&')
        .trim();
    let no_gen = t.split('<').next().unwrap_or(t).trim();
    no_gen
        .rsplit("::")
        .next()
        .unwrap_or(no_gen)
        .trim()
        .to_string()
}

fn is_primitive_move_type(base: &str) -> bool {
    matches!(
        base,
        "u8" | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "u256"
            | "bool"
            | "vector"
            | "String"
            | "Option"
            | "ID"
            | "UID"
            | "TypeName"
            | "Ascii"
    )
}

fn is_tx_context_type(base: &str) -> bool {
    base == "TxContext"
}

fn is_sysvar_move_type(base: &str) -> bool {
    matches!(base, "Clock" | "Random" | "DenyList" | "UpgradeTicket")
}

fn is_token_move_type(base: &str) -> bool {
    matches!(
        base,
        "Coin" | "Balance" | "FungibleAsset" | "FungibleStore" | "Treasury"
    )
}

fn is_capability_type(base: &str) -> bool {
    base.ends_with("Cap")
        || base.ends_with("Capability")
        || base.ends_with("Witness")
        || base.ends_with("Badge")
        || base == "Publisher"
        || base.contains("AdminCap")
        || base.contains("OwnerCap")
        || base.contains("TreasuryCap")
        || base.contains("UpgradeCap")
        || base.contains("Authority")
        || base == "Admin"
        || base == "Owner"
}

fn classify_move_param_kind(base: &str) -> ParamKind {
    if matches!(base, "u8" | "u16" | "u32" | "u64" | "u128" | "u256") {
        ParamKind::Numeric
    } else if base == "address" || base == "ID" {
        ParamKind::Identity
    } else {
        ParamKind::Other
    }
}

fn to_snake_case(s: &str) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

fn resolve_move_helper_key(
    resolved_key: &str,
    cur_full_mod: &str,
    all_helpers: &BTreeMap<String, (String, MoveFunc, BTreeMap<String, String>)>,
    all_helpers_short: &BTreeMap<String, String>,
) -> Option<String> {
    if all_helpers.contains_key(resolved_key) {
        return Some(resolved_key.to_string());
    }
    if resolved_key.matches("::").count() == 1 {
        if let Some((pkg, _)) = cur_full_mod.rsplit_once("::") {
            let same_pkg = format!("{pkg}::{resolved_key}");
            if all_helpers.contains_key(&same_pkg) {
                return Some(same_pkg);
            }
        }
        return all_helpers_short.get(resolved_key).cloned();
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn enqueue_assert_helper_calls(
    assert_calls: Vec<(String, String, Span)>,
    cur_full_mod: &str,
    entry_full_mod: &str,
    imports: &BTreeMap<String, String>,
    helpers: &BTreeMap<String, MoveFunc>,
    all_helpers: &BTreeMap<String, (String, MoveFunc, BTreeMap<String, String>)>,
    all_helpers_short: &BTreeMap<String, String>,
    visited: &BTreeSet<String>,
    queue: &mut Vec<String>,
    unknowns: &mut Vec<Unknown>,
) {
    for (full_name, short_name, span) in assert_calls {
        let resolved_key = if full_name == short_name {
            if cur_full_mod == entry_full_mod && helpers.contains_key(&short_name) {
                Some(short_name)
            } else {
                let qual = format!("{cur_full_mod}::{short_name}");
                all_helpers.contains_key(&qual).then_some(qual)
            }
        } else {
            let mod_part = full_name.rsplit_once("::").map(|(m, _)| m).unwrap_or("");
            let resolved_mod = if mod_part.contains("::") {
                mod_part
            } else {
                imports
                    .get(mod_part)
                    .map(String::as_str)
                    .unwrap_or(mod_part)
            };
            let qual = format!("{resolved_mod}::{short_name}");
            resolve_move_helper_key(&qual, cur_full_mod, all_helpers, all_helpers_short)
        };
        if let Some(k) = resolved_key {
            if !visited.contains(&k) {
                queue.push(k);
            }
        } else if !unknowns.iter().any(|u| u.reason.contains(&full_name)) {
            unknowns.push(Unknown::at(
                format!("unresolved helper call `{full_name}`"),
                span,
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_entry_point(
    ep_name: &str,
    module: &MoveModule,
    func: &MoveFunc,
    helpers: &BTreeMap<String, MoveFunc>,
    all_helpers: &BTreeMap<String, (String, MoveFunc, BTreeMap<String, String>)>,
    all_helpers_short: &BTreeMap<String, String>,
    scanned_modules: &BTreeSet<String>,
    multi_module: bool,
    all_struct_modules: &BTreeMap<String, Vec<String>>,
) -> EntryPoint {
    let signer_params: BTreeSet<String> = func
        .params
        .iter()
        .filter(|p| base_move_type(&p.ty) == "signer")
        .map(|p| p.name.clone())
        .collect();
    let ctx_params: BTreeSet<String> = func
        .params
        .iter()
        .filter(|p| is_tx_context_type(&base_move_type(&p.ty)))
        .map(|p| p.name.clone())
        .collect();
    let account_names: BTreeSet<String> = func
        .params
        .iter()
        .filter(|p| {
            let b = base_move_type(&p.ty);
            !is_primitive_move_type(&b) && !is_tx_context_type(&b)
        })
        .map(|p| p.name.clone())
        .collect();

    let mut analysis = analyze_move_body(
        &module.file,
        &func.body_lines,
        &signer_params,
        &ctx_params,
        &account_names,
        &module.imports,
        scanned_modules,
    );

    let mut handler_spans = Vec::new();
    let mut visited = BTreeSet::new();
    let mut queue: Vec<String> = analysis.called_helpers.iter().cloned().collect();
    let assert_calls = std::mem::take(&mut analysis.assert_helper_calls);
    enqueue_assert_helper_calls(
        assert_calls,
        &module.full_name,
        &module.full_name,
        &module.imports,
        helpers,
        all_helpers,
        all_helpers_short,
        &visited,
        &mut queue,
        &mut analysis.unknowns,
    );
    let initial_cross = std::mem::take(&mut analysis.cross_module_calls);
    for (callee, resolved_key, span) in initial_cross {
        if let Some(target_key) = resolve_move_helper_key(
            &resolved_key,
            &module.full_name,
            all_helpers,
            all_helpers_short,
        ) {
            queue.push(target_key);
        } else {
            let reason = format!("cross-module call `{callee}` not resolved");
            if !analysis.unknowns.iter().any(|u| u.reason == reason) {
                analysis.unknowns.push(Unknown::at(reason, span));
            }
        }
    }
    for _step in 0..64 {
        let Some(hname) = queue.pop() else {
            break;
        };
        if !visited.insert(hname.clone()) {
            continue;
        }
        let resolved_hf: Option<(&str, &MoveFunc, &BTreeMap<String, String>)> = helpers
            .get(&hname)
            .map(|hf| (module.full_name.as_str(), hf, &module.imports))
            .or_else(|| {
                all_helpers
                    .get(&hname)
                    .map(|(hmod, hf, imps)| (hmod.as_str(), hf, imps))
            });
        if let Some((h_mod, hf, h_imports)) = resolved_hf {
            handler_spans.push(hf.span.clone());
            let mut h_signers = signer_params.clone();
            let mut h_ctx = ctx_params.clone();
            let mut h_accts = account_names.clone();
            for p in &hf.params {
                let b = base_move_type(&p.ty);
                if b == "signer" {
                    h_signers.insert(p.name.clone());
                } else if is_tx_context_type(&b) {
                    h_ctx.insert(p.name.clone());
                } else if !is_primitive_move_type(&b) {
                    h_accts.insert(p.name.clone());
                }
            }
            let mut h_res = analyze_move_body(
                &hf.span.file,
                &hf.body_lines,
                &h_signers,
                &h_ctx,
                &h_accts,
                h_imports,
                scanned_modules,
            );
            for next in &h_res.called_helpers {
                let next_key = if h_mod == module.full_name {
                    next.clone()
                } else {
                    format!("{h_mod}::{next}")
                };
                if !visited.contains(&next_key) {
                    queue.push(next_key);
                }
            }
            let nested_asserts = std::mem::take(&mut h_res.assert_helper_calls);
            enqueue_assert_helper_calls(
                nested_asserts,
                h_mod,
                &module.full_name,
                h_imports,
                helpers,
                all_helpers,
                all_helpers_short,
                &visited,
                &mut queue,
                &mut h_res.unknowns,
            );
            let nested_cross = std::mem::take(&mut h_res.cross_module_calls);
            for (callee, resolved_key, span) in nested_cross {
                if let Some(target_key) =
                    resolve_move_helper_key(&resolved_key, h_mod, all_helpers, all_helpers_short)
                {
                    if !visited.contains(&target_key) {
                        queue.push(target_key);
                    }
                } else {
                    let reason = format!("cross-module call `{callee}` not resolved");
                    if !h_res.unknowns.iter().any(|u| u.reason == reason)
                        && !analysis.unknowns.iter().any(|u| u.reason == reason)
                    {
                        h_res.unknowns.push(Unknown::at(reason, span));
                    }
                }
            }
            merge_move_analysis(&mut analysis, h_res);
        }
    }
    if !queue.is_empty() {
        analysis.unknowns.push(Unknown::at(
            "helper call traversal limit reached; remaining calls not resolved",
            func.span.clone(),
        ));
    }

    let cap_params: Vec<(String, String)> = func
        .params
        .iter()
        .filter_map(|p| {
            let b = base_move_type(&p.ty);
            if !func.type_params.contains(&b) && is_capability_type(&b) {
                Some((p.name.clone(), b))
            } else {
                None
            }
        })
        .collect();

    let mut accounts = Vec::new();
    let mut params = Vec::new();
    let mut primary_state_type: Option<String> = None;

    for p in &func.params {
        let base = base_move_type(&p.ty);
        let p_span = Span::new(&module.file, p.line, p.line);

        if is_tx_context_type(&base) {
            continue;
        }
        if base == "signer" {
            if !accounts.iter().any(|a: &AccountParam| a.name == p.name) {
                accounts.push(AccountParam {
                    name: p.name.clone(),
                    kind: AccountKind::Signer,
                    writable: false,
                    optional: false,
                    constraints: vec![Constraint::Signer],
                    span: p_span,
                });
            }
            continue;
        }
        if func.type_params.contains(&base) {
            params.push(Param {
                name: p.name.clone(),
                ty: p.ty.clone(),
                kind: ParamKind::Other,
            });
            continue;
        }
        if is_capability_type(&base) {
            if !accounts.iter().any(|a: &AccountParam| a.name == p.name) {
                accounts.push(AccountParam {
                    name: p.name.clone(),
                    kind: AccountKind::Signer,
                    writable: p.is_mut_ref,
                    optional: false,
                    constraints: vec![
                        Constraint::Signer,
                        Constraint::Other {
                            name: "capability".into(),
                            value: base,
                        },
                    ],
                    span: p_span,
                });
            }
            continue;
        }
        if is_sysvar_move_type(&base) {
            accounts.push(AccountParam {
                name: p.name.clone(),
                kind: AccountKind::Sysvar { ty: base },
                writable: p.is_mut_ref,
                optional: false,
                constraints: Vec::new(),
                span: p_span,
            });
            continue;
        }
        if is_token_move_type(&base) {
            let mut constraints = Vec::new();
            if p.is_mut_ref {
                constraints.push(Constraint::Mut);
            }
            if analysis.checked_accounts.contains(&p.name) {
                constraints.push(Constraint::Constraint {
                    expr: format!("checked({})", p.name),
                });
            }
            accounts.push(AccountParam {
                name: p.name.clone(),
                kind: AccountKind::TokenAccount {
                    ty: base,
                    owners: Vec::new(),
                    interface: false,
                },
                writable: p.is_mut_ref,
                optional: false,
                constraints,
                span: p_span,
            });
            continue;
        }
        if base == "address" {
            let mut constraints = Vec::new();
            if analysis.checked_accounts.contains(&p.name) {
                constraints.push(Constraint::Constraint {
                    expr: format!("checked({})", p.name),
                });
            }
            accounts.push(AccountParam {
                name: p.name.clone(),
                kind: AccountKind::UncheckedAccount,
                writable: false,
                optional: false,
                constraints,
                span: p_span,
            });
            continue;
        }
        if is_primitive_move_type(&base) {
            params.push(Param {
                name: p.name.clone(),
                ty: p.ty.clone(),
                kind: classify_move_param_kind(&base),
            });
            continue;
        }

        let writable = p.is_mut_ref;
        let qualified_ty =
            qualify_move_type(&p.ty, &base, module, multi_module, all_struct_modules);
        if primary_state_type.is_none() {
            primary_state_type = Some(qualified_ty.clone());
        }
        let mut constraints = Vec::new();
        if writable {
            constraints.push(Constraint::Mut);
        }
        if let Some(fields) = analysis.sender_auth_fields.get(&p.name) {
            for field in fields {
                constraints.push(Constraint::Constraint {
                    expr: format!("{}.{field} == tx_sender.key()", p.name),
                });
            }
        }
        if let Some(pairs) = analysis.signer_auth_fields.get(&p.name) {
            for (field, signer_name) in pairs {
                let expr = format!("{}.{field} == {signer_name}.key()", p.name);
                if !constraints
                    .iter()
                    .any(|c| matches!(c, Constraint::Constraint { expr: e } if e == &expr))
                {
                    constraints.push(Constraint::Constraint { expr });
                }
            }
        }
        for (cap_role, cap_ty) in &cap_params {
            let expr = format!("{}.capability == {cap_role}.key()", p.name);
            if !constraints
                .iter()
                .any(|c| matches!(c, Constraint::Constraint { expr: e } if e == &expr))
            {
                constraints.push(Constraint::Constraint { expr });
            }
            analysis.guards.push(Guard {
                kind: GuardKind::KeyEq,
                detail: format!("{cap_role} ({cap_ty}) authorizes {}", p.name),
                span: p_span.clone(),
            });
        }
        accounts.push(AccountParam {
            name: p.name.clone(),
            kind: AccountKind::Typed { ty: qualified_ty },
            writable,
            optional: false,
            constraints,
            span: p_span,
        });
    }

    let mut all_global_types: BTreeMap<String, (u32, bool)> = BTreeMap::new();
    for (ty, line) in &analysis.global_read_types {
        all_global_types.insert(ty.clone(), (*line, false));
    }
    for (ty, line) in &analysis.global_mut_types {
        all_global_types.insert(ty.clone(), (*line, true));
    }
    for (ty, (line, writable)) in all_global_types {
        if func.type_params.contains(&ty) {
            continue;
        }
        let acct_name = to_snake_case(&ty);
        if accounts.iter().any(|a| a.name == acct_name) {
            continue;
        }
        let qualified_ty = qualify_move_type(&ty, &ty, module, multi_module, all_struct_modules);
        if primary_state_type.is_none() {
            primary_state_type = Some(qualified_ty.clone());
        }
        let mut constraints = Vec::new();
        if writable {
            constraints.push(Constraint::Mut);
        }
        if let Some(fields) = analysis.sender_auth_fields.get(&acct_name) {
            for field in fields {
                constraints.push(Constraint::Constraint {
                    expr: format!("{acct_name}.{field} == tx_sender.key()"),
                });
            }
        }
        if let Some(pairs) = analysis.signer_auth_fields.get(&acct_name) {
            for (field, signer_name) in pairs {
                let expr = format!("{acct_name}.{field} == {signer_name}.key()");
                if !constraints
                    .iter()
                    .any(|c| matches!(c, Constraint::Constraint { expr: e } if e == &expr))
                {
                    constraints.push(Constraint::Constraint { expr });
                }
            }
        }
        if let Some(signer_name) = analysis.global_signer_binds.get(&ty) {
            constraints.push(Constraint::Constraint {
                expr: format!("{acct_name}.owner == {signer_name}.key()"),
            });
        }
        accounts.push(AccountParam {
            name: acct_name,
            kind: AccountKind::Typed { ty: qualified_ty },
            writable,
            optional: false,
            constraints,
            span: Span::new(&module.file, line, line),
        });
    }

    if analysis.sender_authorized && !accounts.iter().any(|a| a.name == "tx_sender") {
        accounts.push(AccountParam {
            name: "tx_sender".into(),
            kind: AccountKind::Signer,
            writable: false,
            optional: false,
            constraints: vec![Constraint::Signer],
            span: func.span.clone(),
        });
    }

    EntryPoint {
        checks: None,
        name: ep_name.to_string(),
        handler: format!("{}::{}", module.name, func.name),
        body_resolved: true,
        span: func.span.clone(),
        accounts_type: primary_state_type,
        params,
        accounts,
        writes: analysis.writes,
        reads: analysis.reads,
        sinks: analysis.sinks,
        arith: analysis.arith,
        guards: analysis.guards,
        uses_remaining_accounts: false,
        handler_spans,
        unknowns: analysis.unknowns,
    }
}

fn merge_move_analysis(dst: &mut MoveAnalysis, src: MoveAnalysis) {
    dst.unknowns.extend(src.unknowns);
    dst.guards.extend(src.guards);
    dst.writes.extend(src.writes);
    dst.reads.extend(src.reads);
    dst.sinks.extend(src.sinks);
    dst.arith.extend(src.arith);
    dst.sender_authorized |= src.sender_authorized;
    for (k, v) in src.sender_auth_fields {
        dst.sender_auth_fields.entry(k).or_default().extend(v);
    }
    for (k, v) in src.signer_auth_fields {
        dst.signer_auth_fields.entry(k).or_default().extend(v);
    }
    dst.checked_accounts.extend(src.checked_accounts);
    for (k, v) in src.global_mut_types {
        dst.global_mut_types.entry(k).or_insert(v);
    }
    for (k, v) in src.global_read_types {
        dst.global_read_types.entry(k).or_insert(v);
    }
    for (k, v) in src.global_signer_binds {
        dst.global_signer_binds.entry(k).or_insert(v);
    }
}

#[cfg(test)]
fn collect_statements(body_lines: &[(u32, String)]) -> Vec<(u32, u32, String)> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut start_line = 0u32;
    let mut end_line = 0u32;
    let mut paren_depth = 0usize;

    for (line_no, raw) in body_lines {
        let t = raw.trim();
        if t.is_empty() || t == "{" || t == "}" {
            if !buf.is_empty() && paren_depth == 0 {
                out.push((start_line, end_line, std::mem::take(&mut buf)));
            }
            continue;
        }
        if buf.is_empty() {
            start_line = *line_no;
        } else {
            buf.push(' ');
        }
        end_line = *line_no;
        buf.push_str(t);
        for ch in t.chars() {
            match ch {
                '(' => paren_depth += 1,
                ')' => paren_depth = paren_depth.saturating_sub(1),
                _ => {}
            }
        }
        if paren_depth == 0 && (t.ends_with(';') || t.ends_with('{') || t.ends_with('}')) {
            out.push((start_line, end_line, std::mem::take(&mut buf)));
        }
    }
    if !buf.is_empty() {
        out.push((start_line, end_line, buf));
    }
    out
}

#[derive(Debug)]
enum MoveStmt {
    If {
        cond: String,
        then_stmts: Vec<MoveStmt>,
        else_stmts: Vec<MoveStmt>,
        start_line: u32,
        end_line: u32,
    },
    Loop {
        body_stmts: Vec<MoveStmt>,
    },
    Plain {
        text: String,
        start_line: u32,
        end_line: u32,
    },
}

fn is_move_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn skip_move_ws_and_comments(src: &str, mut i: usize, end: usize) -> usize {
    let bytes = src.as_bytes();
    while i < end {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
        } else if i + 1 < end && b == b'/' && bytes[i + 1] == b'/' {
            i += 2;
            while i < end && bytes[i] != b'\n' {
                i += 1;
            }
        } else if i + 1 < end && b == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < end && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(end);
        } else {
            break;
        }
    }
    i
}

fn starts_with_move_kw(src: &str, pos: usize, end: usize, kw: &str) -> bool {
    let bytes = src.as_bytes();
    let kw_b = kw.as_bytes();
    if pos + kw_b.len() > end || &bytes[pos..pos + kw_b.len()] != kw_b {
        return false;
    }
    let after = pos + kw_b.len();
    after == end || !is_move_ident_byte(bytes[after])
}

fn find_move_matching(
    src: &str,
    open_pos: usize,
    end: usize,
    open: u8,
    close: u8,
) -> Option<usize> {
    let bytes = src.as_bytes();
    if open_pos >= end || bytes[open_pos] != open {
        return None;
    }
    let mut depth = 0usize;
    let mut i = open_pos;
    let mut in_str = false;
    while i < end {
        let b = bytes[i];
        if in_str {
            if b == b'\\' && i + 1 < end {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_str = true;
            i += 1;
            continue;
        }
        if i + 1 < end && b == b'/' && bytes[i + 1] == b'/' {
            i += 2;
            while i < end && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if i + 1 < end && b == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < end && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(end);
            continue;
        }
        if b == open {
            depth += 1;
        } else if b == close {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn scan_move_single_stmt(src: &str, start: usize, end: usize, stop_at_else: bool) -> usize {
    let bytes = src.as_bytes();
    let mut i = start;
    let mut depth = 0usize;
    let mut in_str = false;
    while i < end {
        let b = bytes[i];
        if in_str {
            if b == b'\\' && i + 1 < end {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_str = true;
            i += 1;
            continue;
        }
        if i + 1 < end && b == b'/' && bytes[i + 1] == b'/' {
            i += 2;
            while i < end && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if i + 1 < end && b == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < end && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(end);
            continue;
        }
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' => depth = depth.saturating_sub(1),
            b'}' => {
                if depth == 0 {
                    return i;
                }
                depth -= 1;
            }
            b';' if depth == 0 => return i + 1,
            _ if depth == 0 && stop_at_else && starts_with_move_kw(src, i, end, "else") => {
                return i;
            }
            _ => {}
        }
        i += 1;
    }
    end
}

fn line_at_byte(line_map: &[u32], idx: usize) -> u32 {
    if line_map.is_empty() {
        1
    } else {
        line_map[idx.min(line_map.len() - 1)]
    }
}

fn parse_move_if(
    src: &str,
    line_map: &[u32],
    start: usize,
    end: usize,
) -> Option<(MoveStmt, usize)> {
    let bytes = src.as_bytes();
    let start_line = line_at_byte(line_map, start);
    let lparen = skip_move_ws_and_comments(src, start + 2, end);
    if lparen >= end || bytes[lparen] != b'(' {
        return None;
    }
    let rparen = find_move_matching(src, lparen, end, b'(', b')')?;
    let cond = src[lparen + 1..rparen].trim().to_string();
    let then_start = skip_move_ws_and_comments(src, rparen + 1, end);
    let (then_stmts, mut cur) = if then_start < end && bytes[then_start] == b'{' {
        let rbrace = find_move_matching(src, then_start, end, b'{', b'}')?;
        let stmts = parse_move_stmts(src, line_map, then_start + 1, rbrace);
        (stmts, rbrace + 1)
    } else {
        let stmt_end = scan_move_single_stmt(src, then_start, end, true);
        let text = src[then_start..stmt_end].trim().to_string();
        let stmts = if text.is_empty() {
            Vec::new()
        } else {
            vec![MoveStmt::Plain {
                text,
                start_line: line_at_byte(line_map, then_start),
                end_line: line_at_byte(line_map, stmt_end.saturating_sub(1)),
            }]
        };
        (stmts, stmt_end)
    };

    let after_then = skip_move_ws_and_comments(src, cur, end);
    let else_stmts = if starts_with_move_kw(src, after_then, end, "else") {
        let else_start = skip_move_ws_and_comments(src, after_then + 4, end);
        if starts_with_move_kw(src, else_start, end, "if") {
            if let Some((nested, next_pos)) = parse_move_if(src, line_map, else_start, end) {
                cur = next_pos;
                vec![nested]
            } else {
                Vec::new()
            }
        } else if else_start < end && bytes[else_start] == b'{' {
            let rbrace = find_move_matching(src, else_start, end, b'{', b'}')?;
            cur = rbrace + 1;
            parse_move_stmts(src, line_map, else_start + 1, rbrace)
        } else {
            let stmt_end = scan_move_single_stmt(src, else_start, end, false);
            cur = stmt_end;
            let text = src[else_start..stmt_end].trim().to_string();
            if text.is_empty() {
                Vec::new()
            } else {
                vec![MoveStmt::Plain {
                    text,
                    start_line: line_at_byte(line_map, else_start),
                    end_line: line_at_byte(line_map, stmt_end.saturating_sub(1)),
                }]
            }
        }
    } else {
        Vec::new()
    };

    let next_non_ws = skip_move_ws_and_comments(src, cur, end);
    if next_non_ws < end && bytes[next_non_ws] == b';' {
        cur = next_non_ws + 1;
    }
    let end_line = line_at_byte(line_map, cur.saturating_sub(1));
    Some((
        MoveStmt::If {
            cond,
            then_stmts,
            else_stmts,
            start_line,
            end_line,
        },
        cur,
    ))
}

fn parse_move_stmts(src: &str, line_map: &[u32], start: usize, end: usize) -> Vec<MoveStmt> {
    let bytes = src.as_bytes();
    let mut out = Vec::new();
    let mut i = start;
    while i < end {
        i = skip_move_ws_and_comments(src, i, end);
        if i >= end {
            break;
        }
        if bytes[i] == b';' {
            i += 1;
            continue;
        }
        if starts_with_move_kw(src, i, end, "if")
            && let Some((stmt, next)) = parse_move_if(src, line_map, i, end)
        {
            out.push(stmt);
            i = next;
            continue;
        }
        if starts_with_move_kw(src, i, end, "while") {
            let lparen = skip_move_ws_and_comments(src, i + 5, end);
            if lparen < end
                && bytes[lparen] == b'('
                && let Some(rparen) = find_move_matching(src, lparen, end, b'(', b')')
            {
                let body_start = skip_move_ws_and_comments(src, rparen + 1, end);
                if body_start < end
                    && bytes[body_start] == b'{'
                    && let Some(rbrace) = find_move_matching(src, body_start, end, b'{', b'}')
                {
                    let body_stmts = parse_move_stmts(src, line_map, body_start + 1, rbrace);
                    let mut cur = rbrace + 1;
                    let nw = skip_move_ws_and_comments(src, cur, end);
                    if nw < end && bytes[nw] == b';' {
                        cur = nw + 1;
                    }
                    out.push(MoveStmt::Loop { body_stmts });
                    i = cur;
                    continue;
                }
            }
        }
        if starts_with_move_kw(src, i, end, "loop") {
            let body_start = skip_move_ws_and_comments(src, i + 4, end);
            if body_start < end
                && bytes[body_start] == b'{'
                && let Some(rbrace) = find_move_matching(src, body_start, end, b'{', b'}')
            {
                let body_stmts = parse_move_stmts(src, line_map, body_start + 1, rbrace);
                let mut cur = rbrace + 1;
                let nw = skip_move_ws_and_comments(src, cur, end);
                if nw < end && bytes[nw] == b';' {
                    cur = nw + 1;
                }
                out.push(MoveStmt::Loop { body_stmts });
                i = cur;
                continue;
            }
        }
        let stmt_end = scan_move_single_stmt(src, i, end, false);
        let text = src[i..stmt_end].trim().to_string();
        if !text.is_empty() && text != "{" && text != "}" {
            out.push(MoveStmt::Plain {
                text,
                start_line: line_at_byte(line_map, i),
                end_line: line_at_byte(line_map, stmt_end.saturating_sub(1)),
            });
        }
        i = stmt_end.max(i + 1);
    }
    out
}

fn parse_move_body_stmts(body_lines: &[(u32, String)]) -> Vec<MoveStmt> {
    let mut joined = String::new();
    let mut line_map: Vec<u32> = Vec::new();
    for (line_no, raw) in body_lines {
        for _ in 0..raw.len() {
            line_map.push(*line_no);
        }
        joined.push_str(raw);
        line_map.push(*line_no);
        joined.push('\n');
    }
    parse_move_stmts(&joined, &line_map, 0, joined.len())
}

fn is_abort_stmt(text: &str) -> bool {
    let t = text.trim().trim_end_matches(';').trim();
    t == "abort" || t.starts_with("abort ") || t.starts_with("abort(") || t.starts_with("abort\t")
}

fn extract_move_branch_expr(stmts: &[MoveStmt]) -> (BoolExpr, bool, String) {
    let mut exprs = Vec::new();
    let mut parts = Vec::new();
    let mut has_guard = false;
    for stmt in stmts {
        match stmt {
            MoveStmt::Plain { text, .. } => {
                if is_abort_stmt(text) {
                    return (BoolExpr::False, true, "abort".to_string());
                }
                if let Some(cond) = extract_assert_condition(text)
                    && !cond.is_empty()
                    && !guard_eval::has_conditional_expr(&cond, SyntaxStyle::CStyle)
                {
                    exprs.push(guard_eval::parse_bool_expr(&cond, SyntaxStyle::CStyle));
                    parts.push(cond);
                    has_guard = true;
                }
            }
            MoveStmt::If {
                cond,
                then_stmts,
                else_stmts,
                ..
            } => {
                let (nested_expr, nested_has, nested_sum) =
                    extract_move_if_expr(cond, then_stmts, else_stmts);
                if nested_has {
                    exprs.push(nested_expr);
                    parts.push(nested_sum);
                    has_guard = true;
                }
            }
            MoveStmt::Loop { .. } => {}
        }
    }
    (
        guard_eval::combine_and(exprs),
        has_guard,
        parts.join(" && "),
    )
}

fn extract_move_if_expr(
    cond: &str,
    then_stmts: &[MoveStmt],
    else_stmts: &[MoveStmt],
) -> (BoolExpr, bool, String) {
    if cond.is_empty() || guard_eval::has_conditional_expr(cond, SyntaxStyle::CStyle) {
        return (BoolExpr::True, false, String::new());
    }
    let cond_expr = guard_eval::parse_bool_expr(cond, SyntaxStyle::CStyle);
    let (then_expr, then_has, then_sum) = extract_move_branch_expr(then_stmts);
    let (else_expr, else_has, else_sum) = if else_stmts.is_empty() {
        (BoolExpr::True, false, String::new())
    } else {
        extract_move_branch_expr(else_stmts)
    };
    let has_any = then_has || else_has;
    let combined = guard_eval::branch_combine(cond_expr, then_expr, else_expr);
    let summary = if else_sum.is_empty() {
        if then_sum.is_empty() {
            format!("if ({cond})")
        } else {
            format!("if ({cond}) {{ {then_sum} }}")
        }
    } else {
        format!("if ({cond}) {{ {then_sum} }} else {{ {else_sum} }}")
    };
    (combined, has_any, summary)
}

fn parse_local_reassignment(stmt: &str) -> Option<(String, &str)> {
    let t = stmt.trim().trim_end_matches(';').trim();
    if t.starts_with("let ") || t.starts_with("if ") || t.starts_with("if(") {
        return None;
    }
    let (lhs, rhs) = t.split_once('=')?;
    if rhs.starts_with('=')
        || lhs.ends_with('!')
        || lhs.ends_with('<')
        || lhs.ends_with('>')
        || lhs.ends_with('+')
        || lhs.ends_with('-')
        || lhs.ends_with('*')
        || lhs.ends_with('/')
    {
        return None;
    }
    let var = lhs.trim();
    if is_valid_ident(var) {
        Some((var.to_string(), rhs.trim()))
    } else {
        None
    }
}

struct MoveWalkCtx<'a> {
    file: &'a str,
    signer_params: &'a BTreeSet<String>,
    ctx_params: &'a BTreeSet<String>,
    account_names: &'a BTreeSet<String>,
    imports: &'a BTreeMap<String, String>,
    scanned_modules: &'a BTreeSet<String>,
    sender_aliases: BTreeSet<String>,
    signer_addr_aliases: BTreeMap<String, String>,
    global_var_aliases: BTreeMap<String, String>,
    shadowed_addr_params: BTreeMap<String, String>,
    local_var_aliases: BTreeMap<String, String>,
    seen_early_return: bool,
    res: MoveAnalysis,
}

impl MoveWalkCtx<'_> {
    fn walk_stmts(&mut self, stmts: &[MoveStmt], in_cond: bool, suppress_guards: bool) {
        for stmt in stmts {
            let eff_in_cond = in_cond || self.seen_early_return;
            match stmt {
                MoveStmt::If {
                    cond,
                    then_stmts,
                    else_stmts,
                    start_line,
                    end_line,
                } => {
                    let span = Span::new(self.file, *start_line, *end_line);
                    let mut child_suppress = suppress_guards;
                    if !eff_in_cond && !suppress_guards {
                        let (combined, has_guard, summary) =
                            extract_move_if_expr(cond, then_stmts, else_stmts);
                        if has_guard {
                            let eval = guard_eval::evaluate_bool_expr(
                                &combined,
                                true,
                                &|s| {
                                    let clean = guard_eval::strip_outer_parens(s).trim();
                                    is_tx_sender_expr(clean, self.ctx_params)
                                        || self.sender_aliases.contains(clean)
                                },
                                &|s| {
                                    move_clause_has_sender(s, self.ctx_params, &self.sender_aliases)
                                },
                                &|s| {
                                    move_canon_term(
                                        s,
                                        self.ctx_params,
                                        &self.sender_aliases,
                                        &self.local_var_aliases,
                                    )
                                },
                            );
                            apply_move_guard_eval(
                                &eval,
                                None,
                                Some(&summary),
                                &span,
                                self.signer_params,
                                self.ctx_params,
                                self.account_names,
                                &self.sender_aliases,
                                &self.signer_addr_aliases,
                                &self.global_var_aliases,
                                &self.shadowed_addr_params,
                                &mut self.res,
                            );
                            child_suppress = true;
                        }
                    }
                    self.walk_stmts(then_stmts, true, child_suppress);
                    self.walk_stmts(else_stmts, true, child_suppress);
                }
                MoveStmt::Loop { body_stmts } => {
                    self.walk_stmts(body_stmts, true, suppress_guards);
                }
                MoveStmt::Plain {
                    text: stmt,
                    start_line,
                    end_line,
                } => {
                    let span = Span::new(self.file, *start_line, *end_line);
                    if eff_in_cond
                        && contains_ident(stmt, "return")
                        && !contains_ident(stmt, "abort")
                    {
                        self.seen_early_return = true;
                    }
                    if let Some((var_name, rhs)) = parse_let_binding(stmt) {
                        if is_tx_sender_expr(rhs, self.ctx_params) {
                            self.sender_aliases.insert(var_name.clone());
                            self.local_var_aliases.remove(&var_name);
                        } else {
                            self.sender_aliases.remove(&var_name);
                            self.local_var_aliases
                                .insert(var_name.clone(), rhs.trim().to_string());
                        }
                        if let Some(signer_name) =
                            extract_signer_address_of(rhs, self.signer_params)
                        {
                            self.signer_addr_aliases
                                .insert(var_name.clone(), signer_name);
                        }
                        if let Some((ty, is_mut, addr_arg)) = extract_borrow_global(rhs) {
                            let acct = to_snake_case(&ty);
                            self.global_var_aliases
                                .insert(var_name.clone(), acct.clone());
                            let addr_clean = addr_arg
                                .trim()
                                .trim_start_matches('&')
                                .trim_start_matches('*')
                                .trim();
                            if self.account_names.contains(addr_clean) {
                                self.shadowed_addr_params
                                    .insert(var_name.clone(), addr_clean.to_string());
                            }
                            if is_mut {
                                self.res
                                    .global_mut_types
                                    .entry(ty.clone())
                                    .or_insert(*start_line);
                                self.res.writes.push(StateRef {
                                    account: acct.clone(),
                                    field: "storage".into(),
                                    span: span.clone(),
                                });
                            } else {
                                self.res
                                    .global_read_types
                                    .entry(ty.clone())
                                    .or_insert(*start_line);
                                self.res.reads.push(StateRef {
                                    account: acct.clone(),
                                    field: "storage".into(),
                                    span: span.clone(),
                                });
                            }
                            if let Some(s) = resolve_signer_arg(
                                &addr_arg,
                                self.signer_params,
                                &self.signer_addr_aliases,
                            ) {
                                self.res.global_signer_binds.insert(ty, s);
                            }
                        }
                    } else if let Some((var_name, rhs)) = parse_local_reassignment(stmt) {
                        if is_tx_sender_expr(rhs, self.ctx_params) {
                            self.sender_aliases.insert(var_name.clone());
                            self.local_var_aliases.remove(&var_name);
                        } else {
                            self.sender_aliases.remove(&var_name);
                            self.signer_addr_aliases.remove(&var_name);
                            self.local_var_aliases
                                .insert(var_name, rhs.trim().to_string());
                        }
                    } else if let Some((ty, is_mut, addr_arg)) = extract_borrow_global(stmt) {
                        let acct = to_snake_case(&ty);
                        if is_mut {
                            self.res
                                .global_mut_types
                                .entry(ty.clone())
                                .or_insert(*start_line);
                            self.res.writes.push(StateRef {
                                account: acct,
                                field: "storage".into(),
                                span: span.clone(),
                            });
                        } else {
                            self.res
                                .global_read_types
                                .entry(ty.clone())
                                .or_insert(*start_line);
                            self.res.reads.push(StateRef {
                                account: acct,
                                field: "storage".into(),
                                span: span.clone(),
                            });
                        }
                        if let Some(s) = resolve_signer_arg(
                            &addr_arg,
                            self.signer_params,
                            &self.signer_addr_aliases,
                        ) {
                            self.res.global_signer_binds.insert(ty, s);
                        }
                    }

                    if let Some((ty, signer_opt)) = extract_move_to(stmt, self.signer_params) {
                        let acct = to_snake_case(&ty);
                        self.res
                            .global_mut_types
                            .entry(ty.clone())
                            .or_insert(*start_line);
                        self.res.writes.push(StateRef {
                            account: acct,
                            field: "move_to".into(),
                            span: span.clone(),
                        });
                        if let Some(s) = signer_opt {
                            self.res.global_signer_binds.insert(ty, s);
                        }
                    }
                    if let Some((ty, addr_arg)) = extract_move_from(stmt) {
                        let acct = to_snake_case(&ty);
                        self.res
                            .global_mut_types
                            .entry(ty.clone())
                            .or_insert(*start_line);
                        self.res.writes.push(StateRef {
                            account: acct,
                            field: "move_from".into(),
                            span: span.clone(),
                        });
                        if let Some(s) = resolve_signer_arg(
                            &addr_arg,
                            self.signer_params,
                            &self.signer_addr_aliases,
                        ) {
                            self.res.global_signer_binds.insert(ty, s);
                        }
                    }

                    if !suppress_guards {
                        if stmt.contains("assert!(") && assert_inside_move_closure(stmt) {
                            if !eff_in_cond
                                && is_direct_closure_precheck(stmt)
                                && let Some(cond) = extract_assert_condition(stmt)
                                && !cond_mentions_signer_or_sender(
                                    &cond,
                                    self.signer_params,
                                    self.ctx_params,
                                    &self.sender_aliases,
                                    &self.signer_addr_aliases,
                                )
                            {
                                self.res.guards.push(Guard {
                                    kind: GuardKind::Require,
                                    detail: cond,
                                    span: span.clone(),
                                });
                            } else {
                                self.res.unknowns.push(Unknown::at(
                                    "assert inside Move closure not analyzed as instruction guard",
                                    span.clone(),
                                ));
                            }
                        } else if stmt.contains("assert!(") && assert_is_post_state_in_branch(stmt)
                        {
                            self.res.unknowns.push(Unknown::at(
                                "conditional post-state assert not analyzed as instruction guard",
                                span.clone(),
                            ));
                        } else if let Some(cond) = extract_assert_condition(stmt) {
                            if eff_in_cond
                                || guard_eval::has_conditional_expr(&cond, SyntaxStyle::CStyle)
                            {
                                self.res.unknowns.push(Unknown::at(
                                    format!("conditional check: {cond}"),
                                    span.clone(),
                                ));
                            } else {
                                record_guard(
                                    &cond,
                                    false,
                                    &span,
                                    self.signer_params,
                                    self.ctx_params,
                                    self.account_names,
                                    &self.sender_aliases,
                                    &self.signer_addr_aliases,
                                    &self.global_var_aliases,
                                    &self.shadowed_addr_params,
                                    &self.local_var_aliases,
                                    &mut self.res,
                                );
                            }
                        } else if let Some(cond) = extract_if_abort_condition(stmt) {
                            if eff_in_cond
                                || guard_eval::has_conditional_expr(&cond, SyntaxStyle::CStyle)
                            {
                                self.res.unknowns.push(Unknown::at(
                                    format!("conditional check: if ({cond}) abort"),
                                    span.clone(),
                                ));
                            } else {
                                record_guard(
                                    &cond,
                                    true,
                                    &span,
                                    self.signer_params,
                                    self.ctx_params,
                                    self.account_names,
                                    &self.sender_aliases,
                                    &self.signer_addr_aliases,
                                    &self.global_var_aliases,
                                    &self.shadowed_addr_params,
                                    &self.local_var_aliases,
                                    &mut self.res,
                                );
                            }
                        }
                    }

                    let known = self.res.assert_helper_calls.len();
                    detect_assert_helper_calls(stmt, &span, &mut self.res);
                    if eff_in_cond {
                        for (name, _, at) in self.res.assert_helper_calls.split_off(known) {
                            self.res
                                .unknowns
                                .push(Unknown::at(format!("conditional check: {name}(..)"), at));
                        }
                    }

                    if let Some((obj, field)) = extract_field_write(stmt) {
                        let resolved_obj =
                            self.global_var_aliases.get(&obj).cloned().unwrap_or(obj);
                        if self.account_names.contains(&resolved_obj)
                            || self.global_var_aliases.values().any(|v| v == &resolved_obj)
                        {
                            self.res.writes.push(StateRef {
                                account: resolved_obj,
                                field,
                                span: span.clone(),
                            });
                        }
                    }

                    detect_move_sinks(stmt, &span, self.account_names, &mut self.res.sinks);

                    if stmt.contains(" / ") && !stmt.contains("//") {
                        self.res.arith.push(ArithSite {
                            kind: ArithKind::Div,
                            expr: stmt.clone(),
                            lhs: None,
                            operands: Vec::new(),
                            span: span.clone(),
                        });
                    }

                    if !eff_in_cond {
                        collect_local_calls(stmt, &mut self.res.called_helpers);
                        collect_cross_module_calls(
                            stmt,
                            &span,
                            self.imports,
                            self.scanned_modules,
                            &mut self.res.cross_module_calls,
                        );
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn analyze_move_body(
    file: &str,
    body_lines: &[(u32, String)],
    signer_params: &BTreeSet<String>,
    ctx_params: &BTreeSet<String>,
    account_names: &BTreeSet<String>,
    imports: &BTreeMap<String, String>,
    scanned_modules: &BTreeSet<String>,
) -> MoveAnalysis {
    let stmts = parse_move_body_stmts(body_lines);
    let mut ctx = MoveWalkCtx {
        file,
        signer_params,
        ctx_params,
        account_names,
        imports,
        scanned_modules,
        sender_aliases: BTreeSet::new(),
        signer_addr_aliases: BTreeMap::new(),
        global_var_aliases: BTreeMap::new(),
        shadowed_addr_params: BTreeMap::new(),
        local_var_aliases: BTreeMap::new(),
        seen_early_return: false,
        res: MoveAnalysis::default(),
    };
    ctx.walk_stmts(&stmts, false, false);
    ctx.res
}

fn parse_move_use_tree(prefix: &str, body: &str, imports: &mut BTreeMap<String, String>) {
    let body = body.trim();
    if body.is_empty() {
        return;
    }
    if let Some((head, group)) = body.split_once("::{") {
        let head = head.trim();
        let next_prefix = if prefix.is_empty() {
            head.to_string()
        } else {
            format!("{prefix}::{head}")
        };
        let inner = group.trim().strip_suffix('}').unwrap_or(group).trim();
        for item in split_top_level(inner, ',') {
            parse_move_use_tree(&next_prefix, &item, imports);
        }
        return;
    }

    let (path, alias) = if let Some((l, r)) = body.split_once(" as ") {
        (l.trim(), Some(r.trim()))
    } else {
        (body, None)
    };
    if path == "Self" {
        if prefix.contains("::") {
            let mod_short = prefix.rsplit("::").next().unwrap_or(prefix).trim();
            let local = alias.unwrap_or(mod_short);
            if is_valid_ident(local) {
                imports.insert(local.to_string(), prefix.to_string());
            }
        }
        return;
    }
    let full = if prefix.is_empty() {
        path.to_string()
    } else {
        format!("{prefix}::{path}")
    };
    let segs: Vec<&str> = full.split("::").map(str::trim).collect();
    if segs.len() == 2 && is_valid_ident(segs[1]) {
        let local = alias.unwrap_or(segs[1]);
        if is_valid_ident(local) {
            imports.insert(local.to_string(), format!("{}::{}", segs[0], segs[1]));
        }
    }
}

fn parse_move_use_line(line: &str, imports: &mut BTreeMap<String, String>) {
    let Some(rest) = line.strip_prefix("use ") else {
        return;
    };
    let body = rest.trim().trim_end_matches(';').trim();
    parse_move_use_tree("", body, imports);
}

fn is_known_std_module(full_mod: &str) -> bool {
    const STD_PREFIXES: &[&str] = &[
        "std::",
        "0x1::",
        "sui::",
        "0x2::",
        "aptos_std::",
        "aptos_framework::",
        "0x3::",
        "0x4::",
        "move_stdlib::",
        "aptos_token::",
        "aptos_token_objects::",
    ];
    STD_PREFIXES.iter().any(|p| full_mod.starts_with(p))
}

fn implicit_move_std_module(short_mod: &str) -> Option<&'static str> {
    match short_mod {
        "vector" => Some("std::vector"),
        "option" => Some("std::option"),
        "object" => Some("sui::object"),
        "tx_context" => Some("sui::tx_context"),
        "transfer" => Some("sui::transfer"),
        _ => None,
    }
}

fn collect_cross_module_calls(
    stmt: &str,
    span: &Span,
    imports: &BTreeMap<String, String>,
    scanned_modules: &BTreeSet<String>,
    calls: &mut Vec<(String, String, Span)>,
) {
    let bytes = stmt.as_bytes();
    let mut i = 0;
    while i + 2 < bytes.len() {
        if bytes[i] == b':' && bytes[i + 1] == b':' {
            let mut fend = i + 2;
            while fend < bytes.len() && (bytes[fend].is_ascii_alphanumeric() || bytes[fend] == b'_')
            {
                fend += 1;
            }
            let fn_name = &stmt[i + 2..fend];
            let mut after = fend;
            if after < bytes.len() && bytes[after] == b'<' {
                let mut depth = 0usize;
                while after < bytes.len() {
                    if bytes[after] == b'<' {
                        depth += 1;
                    } else if bytes[after] == b'>' {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            after += 1;
                            break;
                        }
                    }
                    after += 1;
                }
            }
            while after < bytes.len() && bytes[after].is_ascii_whitespace() {
                after += 1;
            }
            if !fn_name.is_empty() && after < bytes.len() && bytes[after] == b'(' {
                let mut mstart = i;
                while mstart > 0
                    && (bytes[mstart - 1].is_ascii_alphanumeric()
                        || bytes[mstart - 1] == b'_'
                        || bytes[mstart - 1] == b':')
                {
                    mstart -= 1;
                }
                let full_mod = stmt[mstart..i].trim_start_matches(':');
                if !full_mod.is_empty() {
                    let resolved = if full_mod.contains("::") {
                        full_mod
                    } else if let Some(imp) = imports.get(full_mod) {
                        imp.as_str()
                    } else if !scanned_modules.contains(full_mod)
                        && let Some(std_mod) = implicit_move_std_module(full_mod)
                    {
                        std_mod
                    } else {
                        full_mod
                    };
                    if !is_known_std_module(resolved) {
                        let callee = format!("{full_mod}::{fn_name}");
                        let resolved_key = format!("{resolved}::{fn_name}");
                        if !calls.iter().any(|(c, _, _)| c == &callee) {
                            calls.push((callee, resolved_key, span.clone()));
                        }
                    }
                }
            }
            i = fend;
            continue;
        }
        i += 1;
    }
}

#[cfg(test)]
fn collect_cross_module_unknowns(
    stmt: &str,
    span: &Span,
    imports: &BTreeMap<String, String>,
    unknowns: &mut Vec<Unknown>,
) {
    let mut calls = Vec::new();
    let empty_scanned = BTreeSet::new();
    collect_cross_module_calls(stmt, span, imports, &empty_scanned, &mut calls);
    for (callee, _, sp) in calls {
        let reason = format!("cross-module call `{callee}` not resolved");
        if !unknowns.iter().any(|u| u.reason == reason) {
            unknowns.push(Unknown::at(reason, sp));
        }
    }
}

fn parse_let_binding(stmt: &str) -> Option<(String, &str)> {
    let rest = stmt.trim().strip_prefix("let ")?.trim();
    let rest = rest.strip_prefix("mut ").unwrap_or(rest).trim();
    let (lhs, rhs) = rest.split_once('=')?;
    if rhs.starts_with('=') {
        return None;
    }
    let var = lhs.split(':').next()?.trim();
    if is_valid_ident(var) {
        Some((var.to_string(), rhs.trim().trim_end_matches(';').trim()))
    } else {
        None
    }
}

fn detect_assert_helper_calls(stmt: &str, span: &Span, res: &mut MoveAnalysis) {
    for (start, _) in stmt.match_indices("assert_") {
        let before = &stmt[..start];
        if before
            .as_bytes()
            .last()
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
        {
            continue;
        }
        let tail = &stmt[start..];
        let ident_len = tail
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        let after_ident = tail[ident_len..].trim_start();
        if !after_ident.starts_with('(') {
            continue;
        }
        let short_name = tail[..ident_len].to_string();
        let full_name = if let Some(prefix) = before.strip_suffix("::") {
            let mod_len = prefix
                .bytes()
                .rev()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b':')
                .count();
            let mod_str = prefix[prefix.len() - mod_len..].trim_start_matches(':');
            if !mod_str.is_empty() {
                format!("{mod_str}::{short_name}")
            } else {
                short_name.clone()
            }
        } else {
            short_name.clone()
        };
        res.assert_helper_calls
            .push((full_name, short_name, span.clone()));
    }
}

fn is_tx_sender_expr(expr: &str, ctx_params: &BTreeSet<String>) -> bool {
    let compact: String = expr.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.contains("tx_context::sender(") {
        return true;
    }
    for ctx in ctx_params {
        if compact.contains(&format!("{ctx}.sender()")) {
            return true;
        }
    }
    compact.contains("ctx.sender()")
}

fn extract_signer_address_of(expr: &str, signer_params: &BTreeSet<String>) -> Option<String> {
    let idx = expr.find("signer::address_of(")?;
    let after = &expr[idx + "signer::address_of(".len()..];
    let arg = after
        .split(')')
        .next()?
        .trim()
        .trim_start_matches('&')
        .trim();
    if signer_params.contains(arg) || is_valid_ident(arg) {
        Some(arg.to_string())
    } else {
        None
    }
}

fn resolve_signer_arg(
    arg: &str,
    signer_params: &BTreeSet<String>,
    signer_addr_aliases: &BTreeMap<String, String>,
) -> Option<String> {
    let cleaned = arg.trim().trim_start_matches('&').trim();
    if let Some(s) = extract_signer_address_of(cleaned, signer_params) {
        return Some(s);
    }
    if let Some(s) = signer_addr_aliases.get(cleaned) {
        return Some(s.clone());
    }
    if signer_params.contains(cleaned) {
        return Some(cleaned.to_string());
    }
    None
}

fn extract_borrow_global(expr: &str) -> Option<(String, bool, String)> {
    let (kw, is_mut) = if expr.contains("borrow_global_mut<") {
        ("borrow_global_mut<", true)
    } else if expr.contains("borrow_global<") {
        ("borrow_global<", false)
    } else {
        return None;
    };
    let start = expr.find(kw)? + kw.len();
    let rest = &expr[start..];
    let end_ty = rest.find('>')?;
    let ty = base_move_type(&rest[..end_ty]);
    let after_ty = &rest[end_ty + 1..];
    let addr_arg = after_ty
        .find('(')
        .and_then(|o| after_ty[o + 1..].split(')').next())
        .unwrap_or("")
        .trim()
        .to_string();
    if is_valid_ident(&ty) {
        Some((ty, is_mut, addr_arg))
    } else {
        None
    }
}

fn extract_move_to(
    stmt: &str,
    signer_params: &BTreeSet<String>,
) -> Option<(String, Option<String>)> {
    let idx = stmt.find("move_to")?;
    let after = stmt[idx + "move_to".len()..].trim_start();
    let ty_from_generic = if let Some(rest) = after.strip_prefix('<') {
        rest.find('>').map(|e| base_move_type(&rest[..e]))
    } else {
        None
    };
    let paren_start = after.find('(')?;
    let args_str = after[paren_start + 1..].split(')').next().unwrap_or("");
    let args = split_top_level(args_str, ',');
    let signer_opt = args
        .first()
        .map(|s| s.trim().trim_start_matches('&').trim())
        .filter(|s| signer_params.contains(*s))
        .map(ToString::to_string);
    let ty = ty_from_generic.or_else(|| {
        args.get(1).and_then(|val| {
            let candidate = val.trim().split('{').next()?.trim();
            let b = base_move_type(candidate);
            if b.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                Some(b)
            } else {
                None
            }
        })
    })?;
    Some((ty, signer_opt))
}

fn extract_move_from(stmt: &str) -> Option<(String, String)> {
    let idx = stmt.find("move_from<")?;
    let rest = &stmt[idx + "move_from<".len()..];
    let end_ty = rest.find('>')?;
    let ty = base_move_type(&rest[..end_ty]);
    let after_ty = &rest[end_ty + 1..];
    let addr_arg = after_ty
        .find('(')
        .and_then(|o| after_ty[o + 1..].split(')').next())
        .unwrap_or("")
        .trim()
        .to_string();
    if is_valid_ident(&ty) {
        Some((ty, addr_arg))
    } else {
        None
    }
}

fn assert_inside_move_closure(stmt: &str) -> bool {
    let Some(idx) = stmt.find("assert!(") else {
        return false;
    };
    stmt[..idx].split("||").any(|seg| {
        let Some((_, after)) = seg.split_once('|') else {
            return false;
        };
        let Some((params, _)) = after.split_once('|') else {
            return false;
        };
        !params.contains('{') && !params.contains(';')
    })
}

fn is_direct_closure_precheck(stmt: &str) -> bool {
    let Some(idx) = stmt.find("assert!(") else {
        return false;
    };
    let Some(last_pipe) = stmt[..idx].rfind('|') else {
        return false;
    };
    let between = stmt[last_pipe + 1..idx].trim();
    between.is_empty() || between == "{"
}

fn cond_mentions_signer_or_sender(
    cond: &str,
    signer_params: &BTreeSet<String>,
    ctx_params: &BTreeSet<String>,
    sender_aliases: &BTreeSet<String>,
    signer_addr_aliases: &BTreeMap<String, String>,
) -> bool {
    if is_tx_sender_expr(cond, ctx_params) || cond.contains("signer::address_of") {
        return true;
    }
    signer_params.iter().any(|s| contains_ident(cond, s))
        || sender_aliases.iter().any(|s| contains_ident(cond, s))
        || signer_addr_aliases.keys().any(|s| contains_ident(cond, s))
}

fn assert_is_post_state_in_branch(stmt: &str) -> bool {
    let trimmed = stmt.trim_start();
    if !trimmed.starts_with("if ") && !trimmed.starts_with("if(") {
        return false;
    }
    let Some(assert_idx) = trimmed.find("assert!(") else {
        return false;
    };
    let Some(brace_idx) = trimmed[..assert_idx].find('{') else {
        return false;
    };
    trimmed[brace_idx + 1..assert_idx].contains(';')
}

fn extract_assert_condition(stmt: &str) -> Option<String> {
    let idx = stmt.find("assert!(")?;
    let after = &stmt[idx + "assert!(".len()..];
    let mut depth = 1usize;
    let mut end = None;
    for (i, ch) in after.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    end = Some(i);
                    break;
                }
            }
            _ => {}
        }
    }
    let inner = &after[..end?];
    let parts = split_top_level(inner, ',');
    parts
        .first()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn extract_if_abort_condition(stmt: &str) -> Option<String> {
    let trimmed = stmt.trim();
    if !trimmed.starts_with("if ") && !trimmed.starts_with("if(") {
        return None;
    }
    if !trimmed.contains("abort") {
        return None;
    }
    let open = trimmed.find('(')?;
    let mut depth = 0usize;
    let mut close = None;
    for (i, ch) in trimmed[open..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    close = Some(open + i);
                    break;
                }
            }
            _ => {}
        }
    }
    let cond = trimmed[open + 1..close?].trim();
    if cond.is_empty() {
        None
    } else {
        Some(cond.to_string())
    }
}

fn move_clause_has_sender(
    clause: &str,
    ctx_params: &BTreeSet<String>,
    sender_aliases: &BTreeSet<String>,
) -> bool {
    if clause.contains("tx_context::sender") || clause.contains(".sender()") {
        return true;
    }
    if ctx_params
        .iter()
        .any(|c| clause.contains(&format!("{c}.sender(")))
    {
        return true;
    }
    sender_aliases.iter().any(|a| contains_ident(clause, a))
}

fn move_canon_term(
    expr: &str,
    ctx_params: &BTreeSet<String>,
    sender_aliases: &BTreeSet<String>,
    local_var_aliases: &BTreeMap<String, String>,
) -> String {
    let s = guard_eval::strip_outer_parens(expr);
    let compact: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if is_tx_sender_expr(&compact, ctx_params) || sender_aliases.contains(&compact) {
        "__sender__".to_string()
    } else if let Some(aliased) = local_var_aliases.get(&compact) {
        let ac: String = guard_eval::strip_outer_parens(aliased)
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        if is_tx_sender_expr(&ac, ctx_params) || sender_aliases.contains(&ac) {
            "__sender__".to_string()
        } else {
            ac
        }
    } else {
        compact
    }
}

#[allow(clippy::too_many_arguments)]
fn record_guard(
    cond: &str,
    inverted: bool,
    span: &Span,
    signer_params: &BTreeSet<String>,
    ctx_params: &BTreeSet<String>,
    account_names: &BTreeSet<String>,
    sender_aliases: &BTreeSet<String>,
    signer_addr_aliases: &BTreeMap<String, String>,
    global_var_aliases: &BTreeMap<String, String>,
    shadowed_addr_params: &BTreeMap<String, String>,
    local_var_aliases: &BTreeMap<String, String>,
    res: &mut MoveAnalysis,
) {
    let cond = guard_eval::strip_outer_parens(cond);
    if cond.is_empty() {
        return;
    }

    let eval = guard_eval::evaluate_guard(
        cond,
        SyntaxStyle::CStyle,
        !inverted,
        &|s| {
            let clean = guard_eval::strip_outer_parens(s).trim();
            is_tx_sender_expr(clean, ctx_params) || sender_aliases.contains(clean)
        },
        &|s| move_clause_has_sender(s, ctx_params, sender_aliases),
        &|s| move_canon_term(s, ctx_params, sender_aliases, local_var_aliases),
    );
    let fallback_guard = if inverted {
        format!("!({cond})")
    } else {
        cond.to_string()
    };
    apply_move_guard_eval(
        &eval,
        Some(&fallback_guard),
        None,
        span,
        signer_params,
        ctx_params,
        account_names,
        sender_aliases,
        signer_addr_aliases,
        global_var_aliases,
        shadowed_addr_params,
        res,
    );
}

#[allow(clippy::too_many_arguments)]
fn apply_move_guard_eval(
    eval: &GuardEvalResult,
    fallback_guard: Option<&str>,
    fallback_unknown: Option<&str>,
    span: &Span,
    signer_params: &BTreeSet<String>,
    ctx_params: &BTreeSet<String>,
    account_names: &BTreeSet<String>,
    sender_aliases: &BTreeSet<String>,
    signer_addr_aliases: &BTreeMap<String, String>,
    global_var_aliases: &BTreeMap<String, String>,
    shadowed_addr_params: &BTreeMap<String, String>,
    res: &mut MoveAnalysis,
) {
    if eval.authorizes_caller {
        res.sender_authorized = true;
    }

    let mut emitted_any = false;
    for atom in &eval.required {
        match atom {
            RequiredAtom::Cmp { lhs, rhs, eq } => {
                let lhs_raw = lhs.trim();
                let rhs_raw = rhs.trim();
                let is_eq = *eq;
                let lhs_is_sender =
                    is_tx_sender_expr(lhs_raw, ctx_params) || sender_aliases.contains(lhs_raw);
                let rhs_is_sender =
                    is_tx_sender_expr(rhs_raw, ctx_params) || sender_aliases.contains(rhs_raw);
                let lhs_signer = resolve_signer_arg(lhs_raw, signer_params, signer_addr_aliases);
                let rhs_signer = resolve_signer_arg(rhs_raw, signer_params, signer_addr_aliases);

                let mut normalized_detail = if is_eq {
                    format!("{lhs_raw} == {rhs_raw}")
                } else {
                    format!("{lhs_raw} != {rhs_raw}")
                };

                if is_eq && (lhs_is_sender || rhs_is_sender) {
                    let other = if lhs_is_sender { rhs_raw } else { lhs_raw };
                    if let Some((obj, field)) = split_field_access(other) {
                        if let Some(orig) = shadowed_addr_params.get(&obj) {
                            res.checked_accounts.insert(orig.clone());
                        }
                        let resolved_obj = global_var_aliases.get(&obj).cloned().unwrap_or(obj);
                        res.sender_auth_fields
                            .entry(resolved_obj.clone())
                            .or_default()
                            .insert(field.clone());
                        normalized_detail = format!("{resolved_obj}.{field} == tx_sender.key()");
                    } else if account_names.contains(other) {
                        res.checked_accounts.insert(other.to_string());
                        normalized_detail = format!("{other} == tx_sender.key()");
                    }
                } else if is_eq && (lhs_signer.is_some() || rhs_signer.is_some()) {
                    let (signer_name, other) = if let Some(s) = lhs_signer {
                        (s, rhs_raw)
                    } else {
                        (rhs_signer.unwrap(), lhs_raw)
                    };
                    if let Some((obj, field)) = split_field_access(other) {
                        if let Some(orig) = shadowed_addr_params.get(&obj) {
                            res.checked_accounts.insert(orig.clone());
                        }
                        let resolved_obj = global_var_aliases.get(&obj).cloned().unwrap_or(obj);
                        res.signer_auth_fields
                            .entry(resolved_obj.clone())
                            .or_default()
                            .push((field.clone(), signer_name.clone()));
                        normalized_detail =
                            format!("{resolved_obj}.{field} == {signer_name}.key()");
                    } else if account_names.contains(other) {
                        res.checked_accounts.insert(other.to_string());
                        normalized_detail = format!("{other} == {signer_name}.key()");
                    }
                } else {
                    for name in account_names {
                        if contains_ident(lhs_raw, name) || contains_ident(rhs_raw, name) {
                            res.checked_accounts.insert(name.clone());
                        }
                    }
                    for (var, orig) in shadowed_addr_params {
                        if contains_ident(lhs_raw, var) || contains_ident(rhs_raw, var) {
                            res.checked_accounts.insert(orig.clone());
                        }
                    }
                }

                res.guards.push(Guard {
                    kind: if is_eq {
                        GuardKind::KeyEq
                    } else {
                        GuardKind::KeyNeq
                    },
                    detail: normalized_detail,
                    span: span.clone(),
                });
                emitted_any = true;
            }
            RequiredAtom::Atom(s) => {
                for name in account_names {
                    if contains_ident(s, name) {
                        res.checked_accounts.insert(name.clone());
                    }
                }
                for (var, orig) in shadowed_addr_params {
                    if contains_ident(s, var) {
                        res.checked_accounts.insert(orig.clone());
                    }
                }
                res.guards.push(Guard {
                    kind: GuardKind::Require,
                    detail: s.clone(),
                    span: span.clone(),
                });
                emitted_any = true;
            }
            RequiredAtom::NotAtom(s) => {
                res.guards.push(Guard {
                    kind: GuardKind::Require,
                    detail: format!("!{s}"),
                    span: span.clone(),
                });
                emitted_any = true;
            }
        }
    }

    if let Some(unknown_sum) = fallback_unknown {
        if !emitted_any {
            res.unknowns.push(Unknown::at(
                format!("conditional check: {unknown_sum}"),
                span.clone(),
            ));
        }
    } else if (eval.has_leftover || !emitted_any)
        && let Some(detail) = fallback_guard
    {
        res.guards.push(Guard {
            kind: GuardKind::Require,
            detail: detail.to_string(),
            span: span.clone(),
        });
    }
}

fn split_field_access(expr: &str) -> Option<(String, String)> {
    let clean = expr
        .trim()
        .trim_start_matches('&')
        .trim_start_matches('*')
        .trim();
    let (obj, field) = clean.split_once('.')?;
    let obj = obj.trim();
    let field = field.split(['(', ' ', ';']).next()?.trim();
    if is_valid_ident(obj) && is_valid_ident(field) {
        Some((obj.to_string(), field.to_string()))
    } else {
        None
    }
}

fn extract_field_write(stmt: &str) -> Option<(String, String)> {
    let trimmed = stmt.trim();
    let (lhs, rhs) = trimmed.split_once('=')?;
    if rhs.starts_with('=') || lhs.ends_with('!') || lhs.ends_with('<') || lhs.ends_with('>') {
        return None;
    }
    let lhs_clean = lhs.trim().trim_end_matches(['+', '-', '*', '/']).trim();
    split_field_access(lhs_clean)
}

fn detect_move_sinks(
    stmt: &str,
    span: &Span,
    account_names: &BTreeSet<String>,
    sinks: &mut Vec<Sink>,
) {
    const VALUE_SINKS: &[(&str, SinkKind)] = &[
        ("transfer::public_transfer(", SinkKind::TokenTransfer),
        ("transfer::transfer(", SinkKind::TokenTransfer),
        ("coin::transfer(", SinkKind::TokenTransfer),
        ("coin::transfer<", SinkKind::TokenTransfer),
        ("coin::mint(", SinkKind::TokenTransfer),
        ("coin::mint<", SinkKind::TokenTransfer),
        ("coin::burn(", SinkKind::TokenTransfer),
        ("coin::burn<", SinkKind::TokenTransfer),
        ("coin::take(", SinkKind::TokenTransfer),
        ("coin::take<", SinkKind::TokenTransfer),
        ("coin::put(", SinkKind::TokenTransfer),
        ("coin::put<", SinkKind::TokenTransfer),
        ("coin::split(", SinkKind::TokenTransfer),
        ("coin::withdraw(", SinkKind::TokenTransfer),
        ("coin::withdraw<", SinkKind::TokenTransfer),
        ("coin::deposit(", SinkKind::TokenTransfer),
        ("coin::deposit<", SinkKind::TokenTransfer),
        ("balance::split(", SinkKind::TokenTransfer),
        ("balance::withdraw_all(", SinkKind::TokenTransfer),
        ("aptos_account::transfer(", SinkKind::TokenTransfer),
        ("aptos_account::transfer_coins(", SinkKind::TokenTransfer),
        ("aptos_account::transfer_coins<", SinkKind::TokenTransfer),
        ("primary_fungible_store::transfer(", SinkKind::TokenTransfer),
        ("primary_fungible_store::withdraw(", SinkKind::TokenTransfer),
        ("primary_fungible_store::deposit(", SinkKind::TokenTransfer),
        ("fungible_asset::transfer(", SinkKind::TokenTransfer),
        ("fungible_asset::mint(", SinkKind::TokenTransfer),
        ("fungible_asset::burn(", SinkKind::TokenTransfer),
        ("fungible_asset::withdraw(", SinkKind::TokenTransfer),
        ("transfer::freeze_object(", SinkKind::Invoke),
        ("transfer::public_freeze_object(", SinkKind::Invoke),
    ];

    for (pat, kind) in VALUE_SINKS {
        if stmt.contains(pat) {
            let target = pat.trim_end_matches(['(', '<']).to_string();
            let args: Vec<SinkArg> = account_names
                .iter()
                .filter(|a| contains_ident(stmt, a))
                .map(|a| SinkArg {
                    role: "arg".into(),
                    account: a.clone(),
                })
                .collect();
            sinks.push(Sink {
                kind: kind.clone(),
                target,
                authority_signer: None,
                uses_signer_seeds: false,
                span: span.clone(),
                args,
            });
            return;
        }
    }
}

fn collect_local_calls(stmt: &str, out: &mut BTreeSet<String>) {
    let bytes = stmt.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b != b'(' {
            continue;
        }
        let mut start = i;
        for rev in (0..i).rev() {
            let c = bytes[rev];
            if c.is_ascii_alphanumeric() || c == b'_' {
                start = rev;
            } else {
                break;
            }
        }
        if start == i {
            continue;
        }
        // Skip module-qualified calls like coin::transfer( or method calls .sender(
        if start > 0 && (bytes[start - 1] == b':' || bytes[start - 1] == b'.') {
            continue;
        }
        let name = &stmt[start..i];
        if !matches!(
            name,
            "assert" | "if" | "while" | "loop" | "return" | "abort" | "move_to" | "move_from"
        ) && is_valid_ident(name)
        {
            out.insert(name.to_string());
        }
    }
}

fn contains_ident(haystack: &str, ident: &str) -> bool {
    if ident.is_empty() {
        return false;
    }
    let bytes = haystack.as_bytes();
    let needle = ident.as_bytes();
    let nlen = needle.len();
    if nlen > bytes.len() {
        return false;
    }
    for i in 0..=(bytes.len() - nlen) {
        if &bytes[i..i + nlen] == needle {
            let before_ok =
                i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            let after_ok = i + nlen == bytes.len()
                || !(bytes[i + nlen].is_ascii_alphanumeric() || bytes[i + nlen] == b'_');
            if before_ok && after_ok {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map;

    const SUI_VAULT: &str = r#"
module demo::vault {
    use sui::coin::{Self, Coin};
    use sui::sui::SUI;
    use sui::transfer;
    use sui::tx_context::{Self, TxContext};

    public struct AdminCap has key, store {
        id: UID,
    }

    public struct Vault has key {
        id: UID,
        admin: address,
        balance: u64,
    }

    public entry fun set_admin(
        vault: &mut Vault,
        new_admin: address,
        ctx: &mut TxContext
    ) {
        assert!(
            tx_context::sender(ctx) == vault.admin,
            1001
        );
        vault.admin = new_admin;
    }

    public entry fun withdraw_with_cap(
        _cap: &AdminCap,
        vault: &mut Vault,
        coin: Coin<SUI>,
        recipient: address,
    ) {
        vault.balance = 0;
        transfer::public_transfer(coin, recipient);
    }

    public entry fun drain_unchecked(
        vault: &mut Vault,
        coin: Coin<SUI>,
        recipient: address,
    ) {
        vault.balance = 0;
        transfer::public_transfer(coin, recipient);
    }

    #[test]
    fun test_only_helper() {
        abort 0
    }
}
"#;

    const APTOS_VAULT: &str = r#"
module demo::aptos_vault {
    use std::signer;
    use aptos_framework::coin;

    struct Vault has key {
        admin: address,
        total: u64,
    }

    public entry fun set_total(
        account: &signer,
        vault_addr: address,
        amount: u64,
    ) acquires Vault {
        let vault = borrow_global_mut<Vault>(vault_addr);
        let caller = signer::address_of(account);
        assert!(vault.admin == caller, 1);
        vault.total = amount;
    }

    public entry fun unsafe_withdraw(
        vault_addr: address,
        to: address,
        amount: u64,
    ) acquires Vault {
        let vault = borrow_global_mut<Vault>(vault_addr);
        vault.total = 0;
        aptos_account::transfer(vault_addr, to, amount);
    }

    #[test_only]
    public entry fun mint_for_test(account: &signer) {
        let _ = signer::address_of(account);
    }
}
"#;

    #[test]
    fn detects_sui_and_aptos_dialects() {
        let sui_manifest = vec![(
            "Move.toml".to_string(),
            "[dependencies]\nSui = { git = \"https://github.com/MystenLabs/sui.git\" }\n"
                .to_string(),
        )];
        assert_eq!(
            detect_dialect(&sui_manifest, &[]),
            Some("sui-move".to_string())
        );

        let aptos_manifest = vec![(
            "Move.toml".to_string(),
            "[dependencies.AptosFramework]\ngit = \"https://github.com/aptos-labs/aptos-core.git\"\n"
                .to_string(),
        )];
        assert_eq!(
            detect_dialect(&aptos_manifest, &[]),
            Some("aptos-move".to_string())
        );

        let aptos_src = vec![("sources/v.move".to_string(), APTOS_VAULT.to_string())];
        assert_eq!(
            detect_dialect(&[], &aptos_src),
            Some("aptos-move".to_string())
        );
    }

    #[test]
    fn parses_sui_vault_with_multiline_assert_cap_and_no_signer() {
        let files = vec![("sources/vault.move".to_string(), SUI_VAULT.to_string())];
        let program = parse_files(&files, Some("sui-move".to_string()));
        assert_eq!(program.framework, Framework::Move);
        assert_eq!(program.state_types.len(), 2);
        let ep_names: Vec<&str> = program
            .entry_points
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(
            ep_names,
            vec!["set_admin", "withdraw_with_cap", "drain_unchecked"]
        );

        let m = map::build(&program);
        assert_eq!(m.framework, "move");

        let set_admin = m
            .instructions
            .iter()
            .find(|i| i.name == "set_admin")
            .unwrap();
        assert!(set_admin.no_signer.is_none());
        let vault_acct = set_admin
            .accounts
            .iter()
            .find(|a| a.name == "vault")
            .unwrap();
        assert!(!vault_acct.unbound);
        assert!(
            vault_acct.bound_to.iter().any(|b| b.account == "tx_sender"),
            "expected vault bound to tx_sender, got {:?}",
            vault_acct.bound_to
        );

        let with_cap = m
            .instructions
            .iter()
            .find(|i| i.name == "withdraw_with_cap")
            .unwrap();
        assert!(with_cap.no_signer.is_none());
        let cap_acct = with_cap.accounts.iter().find(|a| a.name == "_cap").unwrap();
        assert!(cap_acct.signer);

        let drain = m
            .instructions
            .iter()
            .find(|i| i.name == "drain_unchecked")
            .unwrap();
        assert!(drain.no_signer.is_some());
        assert!(drain.unbound_accounts.contains(&"recipient".to_string()));
        assert!(
            !m.minority_relations.is_empty(),
            "expected disagreement between set_admin and drain_unchecked on Vault"
        );
    }

    #[test]
    fn parses_aptos_vault_global_storage_and_skips_test_only() {
        let files = vec![("sources/aptos.move".to_string(), APTOS_VAULT.to_string())];
        let program = parse_files(&files, Some("aptos-move".to_string()));
        let ep_names: Vec<&str> = program
            .entry_points
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(ep_names, vec!["set_total", "unsafe_withdraw"]);

        let m = map::build(&program);
        let set_total = m
            .instructions
            .iter()
            .find(|i| i.name == "set_total")
            .unwrap();
        assert!(set_total.no_signer.is_none());
        let vault_acct = set_total
            .accounts
            .iter()
            .find(|a| a.name == "vault")
            .unwrap();
        assert!(vault_acct.writable);
        assert!(
            vault_acct.bound_to.iter().any(|b| b.account == "account"),
            "expected vault bound to account signer, got {:?}",
            vault_acct.bound_to
        );

        let unsafe_w = m
            .instructions
            .iter()
            .find(|i| i.name == "unsafe_withdraw")
            .unwrap();
        assert!(unsafe_w.no_signer.is_some());
        assert!(unsafe_w.unbound_accounts.contains(&"to".to_string()));
    }

    #[test]
    fn skips_test_only_module_and_if_abort_guards_work() {
        let src = r#"
#[test_only]
module demo::ignored {
    public entry fun never_seen() {}
}

module demo::guarded;
public struct Pool has key { id: UID, owner: address }
public entry fun update(pool: &mut Pool, ctx: &TxContext) {
    if (ctx.sender() != pool.owner) abort 42;
    pool.owner = ctx.sender();
}
"#;
        let files = vec![("sources\\guarded.move".to_string(), src.to_string())];
        let program = parse_files(&files, None);
        assert_eq!(program.files, vec!["sources/guarded.move"]);
        assert_eq!(program.entry_points.len(), 1);
        assert_eq!(program.entry_points[0].name, "update");
        assert_eq!(program.entry_points[0].span.file, "sources/guarded.move");
        let m = map::build(&program);
        let upd = &m.instructions[0];
        assert!(upd.no_signer.is_none());
        let pool = upd.accounts.iter().find(|a| a.name == "pool").unwrap();
        assert!(pool.bound_to.iter().any(|b| b.account == "tx_sender"));
    }

    #[test]
    fn refuses_deeply_nested_move_input_without_panicking() {
        let deep = format!(
            "module a::b {{ public entry fun f() {{ {} {} }} }}",
            "(".repeat(parse::MAX_NESTING + 10),
            ")".repeat(parse::MAX_NESTING + 10)
        );
        let program = parse_files(&[("sources/deep.move".into(), deep)], None);
        assert!(program.entry_points.is_empty());
        assert_eq!(program.unknowns.len(), 1);
    }
    #[test]
    fn resolves_package_helpers_skips_view_and_expected_failure_and_handles_comments() {
        let src = r#"
module demo::helpers {
    /* outer /* nested */ comment with { } and // */
    public struct Config has key {
        id: UID,
        admin: address,
        rate: u64,
    }

    #[view]
    public fun get_rate(cfg: &Config): u64 {
        cfg.rate
    }

    #[expected_failure(abort_code = 1)]
    public fun failing_test() {
        abort 1
    }

    public(package) fun check_and_share(cfg: &mut Config, ctx: &TxContext) {
        let sender = tx_context::sender(ctx);
        assert!(sender == cfg.admin, 9);
        let _x = cfg.rate / 2;
        transfer::share_object(cfg);
    }

    public entry fun configure(
        cfg: &mut Config,
        clock: &Clock,
        recipient: address,
        ctx: &mut TxContext,
    ) {
        let _tag = "hello { } // world";
        assert!(recipient == cfg.admin, 2);
        let _ = clock;
        check_and_share(cfg, ctx);
    }
}
"#;
        let program = parse_files(&[("sources/helpers.move".into(), src.into())], None);
        assert_eq!(program.entry_points.len(), 1);
        let ep = &program.entry_points[0];
        assert_eq!(ep.name, "configure");
        assert_eq!(ep.handler_spans.len(), 1);
        assert_eq!(ep.arith.len(), 1);
        assert_eq!(ep.sinks.len(), 0);

        let m = map::build(&program);
        let ins = &m.instructions[0];
        assert!(ins.no_signer.is_none());
        assert!(
            !ins.unbound_accounts.contains(&"clock".to_string()),
            "Clock sysvar must not be flagged unbound"
        );
        assert!(
            !ins.unbound_accounts.contains(&"recipient".to_string()),
            "checked recipient must not be flagged unbound"
        );
    }

    #[test]
    fn parses_move_to_move_from_and_multi_module_names() {
        let src = r#"
module demo::alpha {
    use std::signer;
    struct Receipt has key { owner: address }
    public entry fun init_receipt(acc: &signer) {
        move_to(acc, Receipt { owner: signer::address_of(acc) });
    }
}

module demo::beta {
    use std::signer;
    struct Receipt has key { owner: address }
    public entry fun destroy_receipt(acc: &signer) acquires Receipt {
        let Receipt { owner: _ } = move_from<Receipt>(signer::address_of(acc));
    }
}
"#;
        let program = parse_files(&[("sources/multi.move".into(), src.into())], None);
        let names: Vec<&str> = program
            .entry_points
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(names, vec!["alpha::init_receipt", "beta::destroy_receipt"]);
        for ep in &program.entry_points {
            assert!(
                ep.accounts
                    .iter()
                    .any(|a| a.name == "receipt" && a.writable)
            );
            assert!(ep.accounts.iter().any(|a| a.name == "acc" && a.is_signer()));
        }
    }

    #[test]
    fn detect_dialect_covers_all_manifest_and_source_markers_and_ties() {
        let m = |s: &str| vec![("Move.toml".to_string(), s.to_string())];
        let f = |s: &str| vec![("sources/a.move".to_string(), s.to_string())];

        assert_eq!(detect_dialect(&[], &[]).as_deref(), Some("move"));

        for pat in [
            "MystenLabs/sui",
            "sui-framework",
            "sui_framework",
            "Sui = { local = \".\" }",
            "Sui={ local = \".\" }",
        ] {
            assert_eq!(
                detect_dialect(&m(pat), &[]).as_deref(),
                Some("sui-move"),
                "manifest {pat}"
            );
        }
        assert_eq!(
            detect_dialect(&m("# Sui = { local = \".\" }"), &[]).as_deref(),
            Some("move")
        );

        for pat in [
            "AptosFramework",
            "AptosStdlib",
            "aptos-core",
            "aptos_framework",
        ] {
            assert_eq!(
                detect_dialect(&m(pat), &[]).as_deref(),
                Some("aptos-move"),
                "manifest {pat}"
            );
        }

        for pat in ["sui::object", "ctx: &mut TxContext", "tx_context::sender"] {
            assert_eq!(
                detect_dialect(&[], &f(pat)).as_deref(),
                Some("sui-move"),
                "src {pat}"
            );
        }

        for pat in [
            "aptos_framework::coin",
            "aptos_std::table",
            "signer::address_of(a)",
            "borrow_global_mut<V>(a)",
            "fun f(a: &signer)",
        ] {
            assert_eq!(
                detect_dialect(&[], &f(pat)).as_deref(),
                Some("aptos-move"),
                "src {pat}"
            );
        }

        // Tie (sui_score == aptos_score > 0) resolves to sui-move
        assert_eq!(
            detect_dialect(&[], &f("sui::object &signer")).as_deref(),
            Some("sui-move")
        );
        // Aptos wins when aptos_score > sui_score > 0
        assert_eq!(
            detect_dialect(&m("AptosFramework"), &f("sui::object")).as_deref(),
            Some("aptos-move")
        );
        // Sui wins when sui_score > aptos_score > 0
        assert_eq!(
            detect_dialect(&m("MystenLabs/sui"), &f("&signer")).as_deref(),
            Some("sui-move")
        );
    }

    #[test]
    fn strip_comments_handles_line_nested_block_and_escaped_strings() {
        let src = "let a = 1; // line comment\nlet b = /* outer /* inner */ still */ 2;\nlet c = /* multi\nline */ 3;\nlet s = \"hi \\\" // not comment\";\n";
        let out = strip_comments_preserving_lines(src);
        assert_eq!(out.lines().count(), src.lines().count());
        assert!(out.contains("let a = 1;"));
        assert!(!out.contains("line comment"));
        assert!(out.contains("let b = "));
        assert!(out.contains(" 2;"));
        assert!(!out.contains("still"));
        assert!(out.contains("let c = "));
        assert!(out.contains(" 3;"));
        assert!(out.contains("// not comment"));
    }

    #[test]
    fn attributes_brace_delta_and_ident_helpers() {
        assert!(is_test_attribute("#[test]"));
        assert!(is_test_attribute("#[test(a = @0x1)]"));
        assert!(is_test_attribute("#[test_only]"));
        assert!(is_test_attribute("#[expected_failure(abort_code = 1)]"));
        assert!(!is_test_attribute("#[allow(unused)]"));

        assert!(is_view_attribute("#[view]"));
        assert!(is_view_attribute("#[view] #[other]"));
        assert!(!is_view_attribute("#[test]"));

        assert_eq!(brace_delta("let s = \"a\\\"{}\"; { }"), (1, 1));
        assert_eq!(brace_delta("let s = \"{\";"), (0, 0));

        assert!(!is_valid_ident(""));
        assert!(!is_valid_ident("1abc"));
        assert!(!is_valid_ident("a-b"));
        assert!(is_valid_ident("_foo_1"));
    }

    #[test]
    fn capability_param_kind_snake_case_and_split_top_level() {
        assert!(!is_capability_type(""));
        assert!(!is_capability_type("u64"));
        assert!(!is_capability_type("TxContext"));
        assert!(!is_capability_type("Vault"));
        for cap in [
            "MintCap",
            "FreezeCapability",
            "OneTimeWitness",
            "RoleBadge",
            "Publisher",
            "AdminCapWrapper",
            "OwnerCapWrapper",
            "TreasuryCapWrapper",
            "UpgradeCapWrapper",
            "MintAuthority",
            "Admin",
            "Owner",
        ] {
            assert!(is_capability_type(cap), "expected cap for {cap}");
        }

        assert_eq!(classify_move_param_kind("u64"), ParamKind::Numeric);
        assert_eq!(classify_move_param_kind("address"), ParamKind::Identity);
        assert_eq!(classify_move_param_kind("ID"), ParamKind::Identity);
        assert_eq!(classify_move_param_kind("bool"), ParamKind::Other);

        assert_eq!(to_snake_case("VaultState"), "vault_state");
        assert_eq!(to_snake_case("aB"), "a_b");

        let parts = split_top_level("a: Map<K, V>, b: (u64, u64), c: [[u8, u8], u64]", ',');
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].trim(), "a: Map<K, V>");
        assert_eq!(parts[1].trim(), "b: (u64, u64)");
        assert_eq!(parts[2].trim(), "c: [[u8, u8], u64]");
    }

    #[test]
    fn parse_move_params_collect_statements_and_local_calls() {
        let sig = "public fun f(a: (u64, u64), b: &Vault, c: &mut Vault)";
        let params = parse_move_params(sig, &[(10, sig.to_string())], 1);
        assert_eq!(params.len(), 3);
        assert!(!params[0].is_mut_ref);
        assert!(!params[1].is_mut_ref);
        assert!(params[2].is_mut_ref);

        let body = vec![
            (1, "foo(".to_string()),
            (2, "".to_string()),
            (3, "  bar(1, 2);".to_string()),
            (4, ")".to_string()),
            (5, "{".to_string()),
            (6, "let x = 1;".to_string()),
            (7, "}".to_string()),
            (8, "tail_expr".to_string()),
        ];
        let stmts = collect_statements(&body);
        assert!(
            stmts
                .iter()
                .any(|(_, _, s)| s.contains("foo(") && s.contains("bar(1, 2)"))
        );
        assert!(stmts.iter().any(|(_, _, s)| s == "let x = 1;"));
        assert!(stmts.iter().any(|(_, _, s)| s == "tail_expr"));

        let mut calls = BTreeSet::new();
        collect_local_calls(
            "(foo) + helper_a() + mod::skip() + x.method() + 123()",
            &mut calls,
        );
        assert!(calls.contains("helper_a"));
        assert!(!calls.contains("skip"));
        assert!(!calls.contains("method"));
        assert!(!calls.contains("123"));

        assert!(contains_ident("foo + 1", "foo"));
        assert!(contains_ident("a + foo + b", "foo"));
        assert!(!contains_ident("xfoo", "foo"));
        assert!(!contains_ident("_foo", "foo"));
        assert!(!contains_ident("foox", "foo"));
        assert!(!contains_ident("foo_", "foo"));
    }

    #[test]
    fn extractors_field_writes_and_struct_function_edge_cases() {
        assert_eq!(
            extract_signer_address_of("signer::address_of(&admin)", &BTreeSet::new()).as_deref(),
            Some("admin")
        );
        assert_eq!(
            extract_borrow_global("let v = borrow_global_mut<Vault>(addr);"),
            Some(("Vault".to_string(), true, "addr".to_string()))
        );
        assert_eq!(
            extract_move_from("let v = move_from<Vault>(addr);"),
            Some(("Vault".to_string(), "addr".to_string()))
        );
        let mut signers = BTreeSet::new();
        signers.insert("admin".to_string());
        assert_eq!(
            extract_move_to("prefix; move_to<Vault>(admin, Vault {})", &signers),
            Some(("Vault".to_string(), Some("admin".to_string())))
        );

        assert_eq!(
            extract_if_abort_condition("if(a != b) abort 1;").as_deref(),
            Some("a != b")
        );
        assert_eq!(
            extract_if_abort_condition("if (x == y) { abort 2 }").as_deref(),
            Some("x == y")
        );
        assert_eq!(extract_if_abort_condition("if (x == y) { x = 1; }"), None);

        assert_eq!(split_field_access("123.field"), None);
        assert_eq!(split_field_access("obj.123"), None);
        assert_eq!(
            split_field_access("vault.owner"),
            Some(("vault".to_string(), "owner".to_string()))
        );

        assert_eq!(extract_field_write("let a.b = 1;"), None);
        assert_eq!(extract_field_write("assert!(a.b = 1);"), None);
        assert_eq!(extract_field_write("if (a.b = 1) {}"), None);
        assert_eq!(extract_field_write("a.b == 1"), None);
        assert_eq!(extract_field_write("a.b != 1"), None);
        assert_eq!(extract_field_write("a.b <= 1"), None);
        assert_eq!(extract_field_write("a.b >= 1"), None);
        assert_eq!(
            extract_field_write("a.b = 1;"),
            Some(("a".to_string(), "b".to_string()))
        );

        let src = r#"
#[test_only]
module demo::ignored {
    fun nested() { if (true) { } }
}

module demo::real {
    struct Empty has drop;
    struct Multi
    has key {
        public bal: u64,
        bad: ,
    }

    #[test(
        a = @0x1
    )]
    public fun skipped_test() {}

    #[view]
    const X: u64 = 1;

    native public fun ext_native();

    public(package) fun pkg_helper(v: &mut Multi, ctx: &TxContext) {
        let sender = tx_context::sender(ctx);
        assert!(v.bal == sender, 0);
        inner_helper(v);
    }

    fun inner_helper(v: &mut Multi) {
        v.bal = 1;
        pkg_helper_noop();
    }

    fun pkg_helper_noop() {}

    public fun init(ctx: &mut TxContext) {}

    public entry fun run_owned(v: Multi, ro: &Multi, ctx: &mut TxContext) {
        pkg_helper(&mut v, ctx);
    }

    public entry fun run_global(addr: address) acquires Multi {
        let g = borrow_global_mut<Multi>(addr);
        g.bal = 42;
    }
}

module demo::move2024;
public entry fun m24(v: &mut Multi) {
    v.bal = 7;
}
"#;
        let prog = parse_files(&[("sources/edge.move".into(), src.into())], None);
        assert!(
            prog.state_types
                .iter()
                .any(|s| s.name == "real::Empty" && s.span.start > 0)
        );
        let multi = prog
            .state_types
            .iter()
            .find(|s| s.name == "real::Multi")
            .unwrap();
        assert_eq!(multi.fields.len(), 1);
        assert_eq!(multi.fields[0].name, "bal");
        assert!(multi.span.end > multi.span.start);

        let ep_owned = prog
            .entry_points
            .iter()
            .find(|e| e.name.ends_with("run_owned"))
            .unwrap();
        assert!(
            ep_owned
                .accounts
                .iter()
                .any(|a| a.name == "v" && !a.writable)
        );
        assert!(
            ep_owned
                .accounts
                .iter()
                .any(|a| a.name == "ro" && !a.writable)
        );
        assert!(
            ep_owned
                .writes
                .iter()
                .any(|w| w.account == "v" && w.field == "bal")
        );

        let ep_global = prog
            .entry_points
            .iter()
            .find(|e| e.name.ends_with("run_global"))
            .unwrap();
        assert!(
            ep_global
                .writes
                .iter()
                .any(|w| w.account == "multi" && w.field == "bal")
        );

        assert!(prog.entry_points.iter().any(|e| e.name.ends_with("m24")));
        assert!(
            !prog
                .entry_points
                .iter()
                .any(|e| e.name.ends_with("skipped_test"))
        );
        assert!(!prog.entry_points.iter().any(|e| e.name.ends_with("init")));
        assert!(
            !prog
                .entry_points
                .iter()
                .any(|e| e.name.ends_with("pkg_helper"))
        );
    }

    #[test]
    fn residual_move_mutant_kills() {
        // strip_comments: escaped quote inside string followed by trailing comment
        let stripped = strip_comments_preserving_lines("let s = \"a\\\"bc\"; // trailing\n");
        assert!(stripped.contains("\"a\\\"bc\""));
        assert!(!stripped.contains("trailing"));

        // split_top_level: item AFTER nested [...] kills missing ']' arm
        let parts = split_top_level("c: [[u8, u8], u64], d: u64", ',');
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[1].trim(), "d: u64");

        // collect_statements: empty / '{' / '}' split pending buf, '}' terminates stmt, parens suppress ';'
        let stmts = collect_statements(&[
            (1, "a = 1".to_string()),
            (2, "".to_string()),
            (3, "b = 2".to_string()),
            (4, "{".to_string()),
            (5, "c = 3".to_string()),
            (6, "}".to_string()),
            (7, "if (x) { y }".to_string()),
            (8, "z = 4;".to_string()),
            (9, "call(".to_string()),
            (10, "arg;".to_string()),
            (11, ");".to_string()),
        ]);
        assert!(stmts.iter().any(|(_, _, s)| s == "a = 1"));
        assert!(stmts.iter().any(|(_, _, s)| s == "b = 2"));
        assert!(stmts.iter().any(|(_, _, s)| s == "c = 3"));
        assert!(stmts.iter().any(|(_, _, s)| s == "if (x) { y }"));
        assert!(stmts.iter().any(|(_, _, s)| s == "z = 4;"));
        assert!(stmts.iter().any(|(_, _, s)| s == "call( arg; );"));

        // parse_move_file: test_only module with nested block + public entry fn after it,
        // single-line test_only module (o == c) followed by real module,
        // #[view] before non-'}' item cleared before next entry fn,
        // struct exact span lines, single-line fn body, public(package) entry fn,
        // inline helper, multiline param default line, helper with distinct param names,
        // rhs sender alias authorization, and non-account primitive param excluded from sink args
        let src = r#"#[test_only]
module demo::skip_nested {
    fun nested() { if (true) { } }
    public entry fun should_be_skipped() {}
}
module demo::edge {
    struct ExactSpan {
        bal: u64,
    }

    #[view]
    const KEEP_CLEAR: u64 = 1;
    public entry fun not_view_entry(v: &mut ExactSpan) { v.bal = 9; }

    public(package) entry fun pkg_entry_hidden() {}
    inline fun inline_helper_hidden() {}

    fun distinct_helper(hs: &signer, hv: &mut ExactSpan, hctx: &TxContext) {
        let sender = tx_context::sender(hctx);
        assert!(hv.bal == sender, 0);
        assert!(signer::address_of(hs) == hv.bal, 1);
        hv.bal = 5;
    }

    public entry fun caller_with_split_param(
        v
            : &mut ExactSpan,
        amount: u64,
        ctx: &mut TxContext
    ) {
        distinct_helper(v, v, ctx);
        transfer::public_transfer(v, amount);
    }
}
"#;
        let prog = parse_files(&[("sources/res.move".into(), src.into())], None);
        assert!(
            !prog
                .entry_points
                .iter()
                .any(|e| e.name.contains("should_be_skipped"))
        );
        assert!(
            !prog
                .entry_points
                .iter()
                .any(|e| e.name.contains("pkg_entry_hidden"))
        );
        assert!(
            !prog
                .entry_points
                .iter()
                .any(|e| e.name.contains("inline_helper_hidden"))
        );

        let exact = prog
            .state_types
            .iter()
            .find(|s| s.name == "ExactSpan")
            .unwrap();
        assert_eq!(exact.span.start, 7);
        assert_eq!(exact.span.end, 9);

        let nv = prog
            .entry_points
            .iter()
            .find(|e| e.name.ends_with("not_view_entry"))
            .unwrap();
        assert!(
            nv.writes
                .iter()
                .any(|w| w.account == "v" && w.field == "bal")
        );

        let caller = prog
            .entry_points
            .iter()
            .find(|e| e.name.ends_with("caller_with_split_param"))
            .unwrap();
        let v_acct = caller.accounts.iter().find(|a| a.name == "v").unwrap();
        assert_eq!(v_acct.span.start, 25);
        assert!(
            caller
                .writes
                .iter()
                .any(|w| w.account == "hv" && w.field == "bal")
        );
        assert!(
            caller
                .accounts
                .iter()
                .any(|a| a.name == "tx_sender" && a.is_signer())
        );
        assert!(!caller.sinks[0].args.iter().any(|a| a.account == "amount"));

        // Empty test_only module followed by real module kills <= -> > in skip_until_depth
        let empty_test_mod = "#[test_only]\nmodule a::empty {\n}\nmodule a::after {\n    public entry fun ok() {}\n}\n";
        let prog_empty = parse_files(&[("sources/em.move".into(), empty_test_mod.into())], None);
        assert!(prog_empty.entry_points.iter().any(|e| e.name == "ok"));

        // Single-line test_only module (o == c) breaks out of file, killing > -> >=
        let single_line_test = "#[test_only]\nmodule a::t { public entry fun x() {} }\nmodule a::skip {}\nmodule a::third {\n    public entry fun z() {}\n}\n";
        let prog2 = parse_files(&[("sources/sl.move".into(), single_line_test.into())], None);
        assert!(prog2.entry_points.is_empty());
    }

    #[test]
    fn r11_move_precision_fixes() {
        let sui_src = r#"
module demo::sale {
    public struct Sale has key { id: UID, owner: address }
    public struct UD30x9 has copy, drop { v: u64 }
    public struct AdminCap has key { id: UID }

    public entry fun share_new(ctx: &mut TxContext) {
        let s = Sale { id: object::new(ctx), owner: tx_context::sender(ctx) };
        transfer::share_object(s);
        transfer::public_share_object(s);
    }

    public fun log10(x: UD30x9): u64 {
        x.v
    }

    public entry fun swap_to_sender(sale: &Sale, coin: Coin<SUI>, ctx: &mut TxContext) {
        let me = tx_context::sender(ctx);
        transfer::public_transfer(coin, me);
    }

    public entry fun admin_a(_cap: &AdminCap, sale: &mut Sale) {
        sale.owner = @0x1;
    }

    public entry fun admin_b(_admin_cap: &AdminCap, sale: &mut Sale) {
        sale.owner = @0x2;
    }

    public entry fun cancel_with_helper(delegator: address, ctx: &mut TxContext) {
        let sender = tx_context::sender(ctx);
        vault::assert_trader_is_authorized_for_account(sender, delegator);
    }
}
module demo::timelock {
    public struct Params has store { delay: u64 }
    public fun schedule_with<Params: store + drop>(p: Params) {
        let _ = p;
    }
}
module demo::vesting {
    public struct Params has store { start: u64 }
    public fun update(p: &mut Params, ctx: &mut TxContext) {
        assert!(tx_context::sender(ctx) == @0x1, 1);
        p.start = 1;
    }
}
"#;
        let prog = parse_files(&[("sources/sale.move".into(), sui_src.into())], None);
        let map = crate::map::build(&prog);

        // Fix 4: share_object / public_share_object not invoke sinks
        let share = map
            .instructions
            .iter()
            .find(|i| i.name == "sale::share_new")
            .unwrap();
        assert!(
            share.sinks.is_empty(),
            "share_object should not be a sink: {:?}",
            share.sinks
        );

        // Fix 7: by-value struct UD30x9 not writable / not Constraint::Mut
        let log10 = map
            .instructions
            .iter()
            .find(|i| i.name == "sale::log10")
            .unwrap();
        let x = log10.accounts.iter().find(|a| a.name == "x").unwrap();
        assert!(!x.writable, "by-value struct must not be writable");

        // 38.10: tx_context::sender(ctx) used only as transfer recipient must NOT suppress no_signer
        let swap = map
            .instructions
            .iter()
            .find(|i| i.name == "sale::swap_to_sender")
            .unwrap();
        assert!(
            swap.no_signer.is_some(),
            "tx_context::sender(ctx) outside an aborting check must flag no_signer"
        );

        // Fix 5: _cap vs _admin_cap normalized to admin_cap -> no false disagreement
        assert!(
            !map.disagreements
                .iter()
                .any(|d| d.state_type == "sale::Sale"),
            "identical AdminCap checks should not disagree: {:?}",
            map.disagreements
        );

        // Fix 8: generic type param Params skipped & state types qualified by module::Type
        assert!(
            !map.disagreements
                .iter()
                .any(|d| d.state_type.contains("Params")),
            "generic Params must not collide with vesting::Params: {:?}",
            map.disagreements
        );
        let sched = prog
            .entry_points
            .iter()
            .find(|e| e.name == "timelock::schedule_with")
            .unwrap();
        assert!(sched.accounts.is_empty());

        // 38.11: unresolved cross-module assert_* helper must NOT bind delegator and must emit Unknown
        let cancel = map
            .instructions
            .iter()
            .find(|i| i.name == "sale::cancel_with_helper")
            .unwrap();
        assert!(
            cancel.unbound_accounts.contains(&"delegator".to_string()),
            "unresolved assert_* helper must NOT bind delegator: {:?}",
            cancel.unbound_accounts
        );
        assert!(
            prog.all_unknowns().any(|u| u.reason.contains("assert_")),
            "unresolved assert_* helper must emit Unknown"
        );

        // Fix 5 (signer role) & Fix 9a (borrow_global shadowing) on Aptos Move
        let aptos_src = r#"
module demo::deployer {
    struct CodeRepo has key { owner: address }
    struct ResourceAccountAuthority has key { owner_address: address }

    public entry fun update_a(creator: &signer) acquires CodeRepo {
        let r = borrow_global_mut<CodeRepo>(signer::address_of(creator));
        r.owner = signer::address_of(creator);
    }

    public entry fun update_b(code_owner: &signer) acquires CodeRepo {
        let r = borrow_global_mut<CodeRepo>(signer::address_of(code_owner));
        r.owner = signer::address_of(code_owner);
    }

    public entry fun publish_to_resource_account(creator: &signer, resource_account: address) acquires ResourceAccountAuthority {
        let resource_account = borrow_global<ResourceAccountAuthority>(resource_account);
        assert!(resource_account.owner_address == signer::address_of(creator), 1);
    }
}
"#;
        let ap = parse_files(&[("sources/deployer.move".into(), aptos_src.into())], None);
        let am = crate::map::build(&ap);
        assert!(
            am.disagreements.is_empty(),
            "creator vs code_owner must normalize to signer: {:?}",
            am.disagreements
        );
        let pub_fn = am
            .instructions
            .iter()
            .find(|i| i.name == "publish_to_resource_account")
            .unwrap();
        assert!(
            !pub_fn
                .unbound_accounts
                .contains(&"resource_account".to_string()),
            "shadowed borrow_global param must be bound: {:?}",
            pub_fn.unbound_accounts
        );
    }

    #[test]
    fn move_r11_helper_mutants() {
        let span = Span::new("t.move", 1, 1);
        let mut res = MoveAnalysis::default();
        detect_assert_helper_calls(
            "foo_assert_skip(); debug::assert_logged (a); assert_owner(b); ::assert_bare(c); assert_not_call;",
            &span,
            &mut res,
        );
        let got: Vec<(String, String)> = res
            .assert_helper_calls
            .iter()
            .map(|(f, s, _)| (f.clone(), s.clone()))
            .collect();
        assert_eq!(
            got,
            vec![
                (
                    "debug::assert_logged".to_string(),
                    "assert_logged".to_string()
                ),
                ("assert_owner".to_string(), "assert_owner".to_string()),
                ("assert_bare".to_string(), "assert_bare".to_string()),
            ]
        );
        let tparams = parse_move_type_params(
            "public fun swap<CoinA: store, phantom CoinB>(x: CoinA)",
            "swap",
        );
        assert!(tparams.contains("CoinA"));
        assert!(tparams.contains("CoinB"));
        assert!(parse_move_type_params("public fun swap(x: u64)", "swap").is_empty());
        let nested_tparams =
            parse_move_type_params("public fun swap<CoinA: Box<u64>, CoinB>(x: CoinA)", "swap");
        assert!(nested_tparams.contains("CoinA"));
        assert!(nested_tparams.contains("CoinB"));

        let m = MoveModule {
            file: "sources/pool.move".into(),
            full_name: "vault".into(),
            name: "pool".into(),
            structs: vec![MoveStruct {
                name: "LocalPool".into(),
                fields: vec![],
                span: Span::new("sources/pool.move", 1, 1),
            }],
            functions: vec![],
            imports: BTreeMap::new(),
        };
        let mut all_s: BTreeMap<String, Vec<String>> = BTreeMap::new();
        all_s.insert("OtherVault".into(), vec!["vault".into()]);
        all_s.insert("Dup".into(), vec!["a".into(), "b".into()]);
        assert_eq!(
            qualify_move_type("&mut LocalPool", "LocalPool", &m, false, &all_s),
            "LocalPool"
        );
        assert_eq!(
            qualify_move_type("&mut LocalPool", "LocalPool", &m, true, &all_s),
            "pool::LocalPool"
        );
        assert_eq!(
            qualify_move_type("&mut ext::Pool<SUI>", "Pool", &m, true, &all_s),
            "ext::Pool"
        );
        assert_eq!(
            qualify_move_type("&OtherVault", "OtherVault", &m, true, &all_s),
            "vault::OtherVault"
        );
        assert_eq!(
            qualify_move_type("&Dup", "Dup", &m, true, &all_s),
            "pool::Dup"
        );
        assert_eq!(
            qualify_move_type("&mut 0x1::OtherVault", "OtherVault", &m, true, &all_s),
            "vault::OtherVault"
        );
    }

    #[test]
    fn pr39_mutant_coverage() {
        let mut imports = BTreeMap::new();
        parse_move_use_line("use 0x1::coin::{Self, Coin};", &mut imports);
        assert_eq!(imports.get("coin").map(String::as_str), Some("0x1::coin"));
        assert!(!imports.contains_key("Coin"));

        parse_move_use_line("use demo::math::{Self as m, helper};", &mut imports);
        assert_eq!(imports.get("m").map(String::as_str), Some("demo::math"));
        assert!(!imports.contains_key("helper"));

        parse_move_use_line(
            "use 0x1::{table as t, 123bad as bad1, okmod as 123bad};",
            &mut imports,
        );
        assert_eq!(imports.get("t").map(String::as_str), Some("0x1::table"));
        assert!(!imports.contains_key("bad1"));
        assert!(!imports.contains_key("123bad"));

        let sp = Span::new("sources/m.move", 1, 1);
        let mut u = Vec::new();
        collect_cross_module_unknowns("foo::", &sp, &imports, &mut u);
        assert!(u.is_empty());

        collect_cross_module_unknowns("a::f()", &sp, &imports, &mut u);
        assert_eq!(u.len(), 1);
        assert!(u[0].reason.contains("a::f"), "{u:?}");

        u.clear();
        collect_cross_module_unknowns("a::f", &sp, &imports, &mut u);
        assert!(u.is_empty());

        collect_cross_module_unknowns("demo::math::weird  (1)", &sp, &imports, &mut u);
        assert_eq!(u.len(), 1);
        assert!(u[0].reason.contains("demo::math::weird"), "{u:?}");

        u.clear();
        collect_cross_module_unknowns("demo::math::weird   ", &sp, &imports, &mut u);
        assert!(u.is_empty());
    }

    #[test]
    fn next_round_move_mutant_coverage() {
        assert!(assert_inside_move_closure(
            "vector::for_each(xs, |x| { assert!(x > 0, 1); });"
        ));
        assert!(!assert_inside_move_closure("assert!(a || b, 1);"));
        assert!(!assert_inside_move_closure(
            "if (a | b > 0) { x; } assert!(c, 1);"
        ));
        assert!(!assert_inside_move_closure(
            "let x = a | b; let y = c | d; assert!(x == y, 1);"
        ));
        assert!(!assert_inside_move_closure("assert!(x > 0, 1);"));

        assert!(assert_is_post_state_in_branch(
            "if (!ok) { add(x); assert!(ok, 1); }"
        ));
        assert!(assert_is_post_state_in_branch(
            "if(ok) { step(); assert!(ok, 1); }"
        ));
        assert!(!assert_is_post_state_in_branch(
            "if (ok) { assert!(ok, 1); }"
        ));
        assert!(!assert_is_post_state_in_branch(
            "let x = 1; assert!(x == 1, 1);"
        ));

        assert_eq!(
            implicit_move_std_module("tx_context"),
            Some("sui::tx_context")
        );
        assert_eq!(implicit_move_std_module("transfer"), Some("sui::transfer"));
        assert_eq!(implicit_move_std_module("other"), None);

        let mod_a = r#"
module demo::a {
    use demo::b;
    public entry fun run() {
        b::step();
    }
}
"#;
        let mod_b = r#"
module demo::b {
    use demo::a;
    public fun step() {
        ext::missing_fn();
        ext::missing_fn();
        a::run();
    }
}
"#;
        let p = parse_files(
            &[
                ("sources/a.move".into(), mod_a.into()),
                ("sources/b.move".into(), mod_b.into()),
            ],
            Some("sui".into()),
        );
        let run_ep = p
            .entry_points
            .iter()
            .find(|e| e.name.ends_with("run"))
            .unwrap();
        let ext_cnt = run_ep
            .unknowns
            .iter()
            .filter(|u| u.reason.contains("ext::missing_fn"))
            .count();
        assert_eq!(ext_cnt, 1, "{:?}", run_ep.unknowns);
    }

    #[test]
    fn next_round_review_move_mutant_kills() {
        let src_a = r#"
module demo::vault {
    public entry fun run(x: u64) {
        assert_local(x);
        assert_missing(x);
        assert_missing(x);
        ext::unknown_fn(x);
        call_helper(x);
    }

    fun assert_local(x: u64) {
        assert!(x > 0, 1);
    }

    fun call_helper(x: u64) {
        ext::unknown_fn(x);
        ext::unknown_fn(x);
        sub_local(x);
    }

    fun sub_local(x: u64) {
        assert!(x < 100, 2);
    }
}
"#;
        let prog = parse_files(
            &[("sources/vault.move".into(), src_a.into())],
            Some("sui".into()),
        );
        let ep = prog
            .entry_points
            .iter()
            .find(|e| e.name.ends_with("run"))
            .expect("run");
        assert!(
            ep.guards.iter().any(|g| g.detail.contains("x > 0")),
            "{:?}",
            ep.guards
        );
        assert!(
            ep.guards.iter().any(|g| g.detail.contains("x < 100")),
            "{:?}",
            ep.guards
        );
        let missing_cnt = ep
            .unknowns
            .iter()
            .filter(|u| u.reason.contains("assert_missing"))
            .count();
        assert_eq!(missing_cnt, 1, "{:?}", ep.unknowns);
        let ext_cnt = ep
            .unknowns
            .iter()
            .filter(|u| u.reason.contains("ext::unknown_fn"))
            .count();
        assert_eq!(ext_cnt, 1, "{:?}", ep.unknowns);

        let all_helpers = BTreeMap::new();
        let mut short_map = BTreeMap::new();
        short_map.insert("m::f".to_string(), "pkg::m::f".to_string());
        assert_eq!(
            resolve_move_helper_key("m::f", "other::x", &all_helpers, &short_map),
            Some("pkg::m::f".to_string())
        );
        assert_eq!(
            resolve_move_helper_key("other_pkg::m::f", "other::x", &all_helpers, &short_map),
            None
        );
    }
}
