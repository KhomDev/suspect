use std::collections::{BTreeMap, BTreeSet};

use crate::ir::{
    AccountKind, AccountParam, ArithKind, ArithSite, Constraint, EntryPoint, Framework, Guard,
    GuardKind, Param, ParamKind, Program, Sink, SinkArg, SinkKind, StateField, StateRef, StateType,
    Unknown,
};
use crate::span::Span;

#[derive(Debug, Clone)]
struct VyParam {
    name: String,
    ty: String,
    line: u32,
}

#[derive(Debug, Clone)]
struct VyFunc {
    name: String,
    decorators: Vec<(String, u32)>,
    params: Vec<VyParam>,
    span: Span,
    body_lines: Vec<(u32, String)>,
}

#[derive(Debug, Clone)]
struct VyContract {
    name: String,
    file: String,
    span: Span,
    state_vars: Vec<(String, String, u32)>,
    immutables: BTreeSet<String>,
    functions: Vec<VyFunc>,
}

#[derive(Debug, Clone, Default)]
struct VyAnalysis {
    guards: Vec<Guard>,
    writes: Vec<StateRef>,
    reads: Vec<StateRef>,
    sinks: Vec<Sink>,
    arith: Vec<ArithSite>,
    caller_authorized: bool,
    caller_auth_fields: BTreeSet<String>,
    checked_params: BTreeSet<String>,
    called_helpers: BTreeSet<String>,
    unknowns: Vec<Unknown>,
}

pub fn parse_files(files: &[(String, String)], variant: Option<String>) -> Program {
    let mut program = Program::empty(Framework::Vyper);
    program.framework_variant = variant;

    let mut scanned_modules: BTreeSet<String> = BTreeSet::new();
    for (path, _) in files {
        let norm = path.replace('\\', "/");
        let no_ext = norm
            .strip_suffix(".vy")
            .or_else(|| norm.strip_suffix(".vyi"))
            .unwrap_or(&norm);
        if let Some(stem) = no_ext.rsplit('/').next()
            && !stem.is_empty()
        {
            scanned_modules.insert(stem.to_string());
        }
        let dotted = no_ext.replace('/', ".");
        if !dotted.is_empty() {
            scanned_modules.insert(dotted);
        }
    }

    let mut contracts = Vec::new();
    for (path, src) in files {
        program.files.push(path.clone());
        program.loc += src.lines().count();
        program.sources.push((path.clone(), src.clone()));
        let (contract, file_unknowns) = parse_vyper_file(path, src, &scanned_modules);
        program.unknowns.extend(file_unknowns);
        contracts.push(contract);
    }

    let multi_contract = contracts.len() > 1;

    for c in &contracts {
        if !c.state_vars.is_empty() {
            program.state_types.push(StateType {
                name: c.name.clone(),
                span: c.span.clone(),
                fields: c
                    .state_vars
                    .iter()
                    .map(|(name, ty, _)| StateField {
                        name: name.clone(),
                        ty: ty.clone(),
                    })
                    .collect(),
            });
        }

        let state_names: BTreeSet<String> =
            c.state_vars.iter().map(|(n, _, _)| n.clone()).collect();
        let mut helpers: BTreeMap<String, VyFunc> = BTreeMap::new();
        for f in &c.functions {
            if has_decorator(f, "internal") {
                helpers.insert(f.name.clone(), f.clone());
            }
        }

        for f in &c.functions {
            if !is_entry_func(f) {
                continue;
            }
            let ep_name = if multi_contract {
                format!("{}::{}", c.name, f.name)
            } else {
                f.name.clone()
            };
            let ep = build_entry_point(&ep_name, c, f, &state_names, &helpers);
            program.entry_points.push(ep);
        }
    }

    if program.entry_points.is_empty() && !files.is_empty() && program.unknowns.is_empty() {
        program.unknowns.push(Unknown::new(
            "no Vyper entry points found in scanned source files",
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

fn contract_name_from_path(path: &str) -> String {
    let fname = path.rsplit('/').next().unwrap_or(path);
    let stem = fname.strip_suffix(".vy").unwrap_or(fname);
    if stem.is_empty() {
        "VyperContract".to_string()
    } else {
        let mut chars = stem.chars();
        match chars.next() {
            Some(c) if c.is_ascii_lowercase() => {
                format!("{}{}", c.to_ascii_uppercase(), chars.as_str())
            }
            _ => stem.to_string(),
        }
    }
}

fn has_decorator(f: &VyFunc, name: &str) -> bool {
    f.decorators.iter().any(|(d, _)| {
        let base = d.split('(').next().unwrap_or(d).trim();
        base == name
    })
}

fn is_ellipsis_stub(f: &VyFunc) -> bool {
    f.body_lines.is_empty() || f.body_lines.iter().all(|(_, l)| l.trim() == "...")
}

fn is_entry_func(f: &VyFunc) -> bool {
    if f.name == "__init__" || has_decorator(f, "deploy") {
        return false;
    }
    if has_decorator(f, "view") || has_decorator(f, "pure") {
        return false;
    }
    if is_ellipsis_stub(f) {
        return false;
    }
    has_decorator(f, "external") || f.name == "__default__"
}

fn build_entry_point(
    ep_name: &str,
    contract: &VyContract,
    func: &VyFunc,
    state_names: &BTreeSet<String>,
    helpers: &BTreeMap<String, VyFunc>,
) -> EntryPoint {
    let param_names: BTreeSet<String> = func.params.iter().map(|p| p.name.clone()).collect();
    let mut analysis = analyze_lines(
        &contract.file,
        &func.body_lines,
        state_names,
        &contract.immutables,
        &param_names,
    );

    let mut handler_spans = Vec::new();
    let mut has_nonreentrant = false;

    for (dec, line) in &func.decorators {
        let base = dec.split('(').next().unwrap_or(dec).trim();
        if base == "nonreentrant" {
            has_nonreentrant = true;
            analysis.guards.push(Guard {
                kind: GuardKind::Other,
                detail: format!("@{dec} (self)"),
                span: Span::new(&contract.file, *line, *line),
            });
        }
    }

    let mut visited = BTreeSet::new();
    let mut queue: Vec<String> = analysis.called_helpers.iter().cloned().collect();
    while let Some(hname) = queue.pop() {
        if !visited.insert(hname.clone()) {
            continue;
        }
        if let Some(hf) = helpers.get(&hname) {
            handler_spans.push(hf.span.clone());
            let h_res = analyze_lines(
                &hf.span.file,
                &hf.body_lines,
                state_names,
                &contract.immutables,
                &param_names,
            );
            for next in &h_res.called_helpers {
                if !visited.contains(next) {
                    queue.push(next.clone());
                }
            }
            merge_analysis(&mut analysis, h_res);
        } else {
            analysis.unknowns.push(Unknown::at(
                format!("unresolved internal call `self.{hname}`"),
                func.span.clone(),
            ));
        }
    }

    let mut accounts = Vec::new();

    let mut self_constraints = Vec::new();
    if !analysis.writes.is_empty() {
        self_constraints.push(Constraint::Mut);
    }
    for field in &analysis.caller_auth_fields {
        self_constraints.push(Constraint::Constraint {
            expr: format!("self.{field} == msg_sender.key()"),
        });
    }
    if has_nonreentrant {
        self_constraints.push(Constraint::Constraint {
            expr: "nonreentrant(self)".into(),
        });
    }
    accounts.push(AccountParam {
        name: "self".into(),
        kind: AccountKind::Typed {
            ty: contract.name.clone(),
        },
        writable: !analysis.writes.is_empty(),
        optional: false,
        constraints: self_constraints,
        span: func.span.clone(),
    });

    if analysis.caller_authorized {
        accounts.push(AccountParam {
            name: "msg_sender".into(),
            kind: AccountKind::Signer,
            writable: false,
            optional: false,
            constraints: vec![Constraint::Signer],
            span: func.span.clone(),
        });
    }

    let mut params = Vec::new();
    for p in &func.params {
        let p_span = Span::new(&contract.file, p.line, p.line);
        if is_address_like_vy_type(&p.ty) {
            let mut constraints = Vec::new();
            if analysis.checked_params.contains(&p.name) {
                constraints.push(Constraint::Constraint {
                    expr: format!("checked({})", p.name),
                });
            }
            accounts.push(AccountParam {
                name: p.name.clone(),
                kind: if p.ty.trim() == "address" {
                    AccountKind::UncheckedAccount
                } else {
                    AccountKind::Other { ty: p.ty.clone() }
                },
                writable: false,
                optional: false,
                constraints,
                span: p_span,
            });
        } else {
            params.push(Param {
                name: p.name.clone(),
                ty: p.ty.clone(),
                kind: classify_vy_param_kind(&p.ty),
            });
        }
    }

    EntryPoint {
        name: ep_name.to_string(),
        handler: format!("{}::{}", contract.name, func.name),
        body_resolved: true,
        span: func.span.clone(),
        accounts_type: Some(contract.name.clone()),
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

fn merge_analysis(dst: &mut VyAnalysis, src: VyAnalysis) {
    dst.guards.extend(src.guards);
    dst.writes.extend(src.writes);
    dst.reads.extend(src.reads);
    dst.sinks.extend(src.sinks);
    dst.arith.extend(src.arith);
    dst.caller_authorized |= src.caller_authorized;
    dst.caller_auth_fields.extend(src.caller_auth_fields);
    dst.checked_params.extend(src.checked_params);
    dst.unknowns.extend(src.unknowns);
}

fn is_address_like_vy_type(ty: &str) -> bool {
    let t = ty.trim();
    if t == "address" {
        return true;
    }
    if t.starts_with("uint")
        || t.starts_with("int")
        || t.starts_with("bytes")
        || t.starts_with("Bytes")
        || t.starts_with("String")
        || t.starts_with("DynArray")
        || t == "bool"
        || t == "decimal"
    {
        return false;
    }
    t.chars().next().is_some_and(|c| c.is_ascii_uppercase())
}

fn classify_vy_param_kind(ty: &str) -> ParamKind {
    let t = ty.trim();
    if t.starts_with("uint") || t.starts_with("int") || t == "decimal" {
        ParamKind::Numeric
    } else if t == "address" || t == "bytes32" {
        ParamKind::Identity
    } else {
        ParamKind::Other
    }
}

fn strip_comment(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && (in_single || in_double) {
            i += 2;
            continue;
        }
        if b == b'\'' && !in_double {
            in_single = !in_single;
        } else if b == b'"' && !in_single {
            in_double = !in_double;
        } else if b == b'#' && !in_single && !in_double {
            return line[..i].to_string();
        }
        i += 1;
    }
    line.to_string()
}

fn indent_of(line: &str) -> usize {
    line.bytes()
        .take_while(|b| *b == b' ' || *b == b'\t')
        .map(|b| if b == b'\t' { 4 } else { 1 })
        .sum()
}

fn vy_import_resolved_in_scan(stmt: &str, scanned_modules: &BTreeSet<String>) -> bool {
    if let Some(rest) = stmt.strip_prefix("uses:") {
        let targets: Vec<&str> = rest
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        return !targets.is_empty() && targets.iter().all(|t| scanned_modules.contains(*t));
    }
    if let Some(rest) = stmt.strip_prefix("import ") {
        let targets: Vec<&str> = rest
            .split(',')
            .map(|part| part.split(" as ").next().unwrap_or(part).trim())
            .filter(|s| !s.is_empty())
            .collect();
        return !targets.is_empty()
            && targets.iter().all(|t| {
                let clean = t.trim_start_matches('.');
                let last = clean.rsplit('.').next().unwrap_or(clean);
                scanned_modules.contains(clean) || scanned_modules.contains(last)
            });
    }
    if let Some(rest) = stmt.strip_prefix("from ")
        && let Some((pkg_raw, items_raw)) = rest.split_once(" import ")
    {
        let pkg = pkg_raw.trim().trim_start_matches('.');
        if !pkg.is_empty() && scanned_modules.contains(pkg) {
            return true;
        }
        let items: Vec<&str> = items_raw
            .trim()
            .trim_start_matches('(')
            .trim_end_matches(')')
            .split(',')
            .map(|part| part.split(" as ").next().unwrap_or(part).trim())
            .filter(|s| !s.is_empty())
            .collect();
        return !items.is_empty()
            && items.iter().all(|item| {
                let qualified = if pkg.is_empty() {
                    (*item).to_string()
                } else {
                    format!("{pkg}.{item}")
                };
                scanned_modules.contains(&qualified)
                    || (pkg.is_empty() && scanned_modules.contains(*item))
            });
    }
    false
}

fn parse_vyper_file(
    file: &str,
    src: &str,
    scanned_modules: &BTreeSet<String>,
) -> (VyContract, Vec<Unknown>) {
    let mut unknowns = Vec::new();
    let raw_lines: Vec<&str> = src.lines().collect();
    let total_lines = raw_lines.len().max(1) as u32;
    let name = contract_name_from_path(file);

    let mut state_vars = Vec::new();
    let mut immutables = BTreeSet::new();
    let mut functions = Vec::new();
    let mut pending_decorators: Vec<(String, u32)> = Vec::new();

    let mut i = 0usize;
    let mut in_triple: Option<&str> = None;

    while i < raw_lines.len() {
        let line_no = (i + 1) as u32;
        let raw = raw_lines[i];

        if let Some(delim) = in_triple {
            if raw.contains(delim) {
                in_triple = None;
            }
            i += 1;
            continue;
        }

        let cleaned = strip_comment(raw);
        let trimmed = cleaned.trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        if let Some(delim) = starts_unclosed_triple_quote(trimmed) {
            in_triple = Some(delim);
            i += 1;
            continue;
        }

        let indent = indent_of(&cleaned);
        if indent > 0 {
            i += 1;
            continue;
        }

        if trimmed.starts_with("import ")
            || (trimmed.starts_with("from ") && trimmed.contains(" import "))
            || trimmed.starts_with("uses:")
        {
            if !vy_import_resolved_in_scan(trimmed, scanned_modules) {
                unknowns.push(Unknown::at(
                    format!("imported Vyper module not resolved: {trimmed}"),
                    Span::new(file, line_no, line_no),
                ));
            }
            i += 1;
            continue;
        }

        if let Some(dec) = trimmed.strip_prefix('@') {
            pending_decorators.push((dec.trim().to_string(), line_no));
            i += 1;
            continue;
        }

        if trimmed.starts_with("interface ")
            || trimmed.starts_with("struct ")
            || trimmed.starts_with("event ")
            || trimmed.starts_with("flag ")
            || trimmed.starts_with("enum ")
        {
            pending_decorators.clear();
            i += 1;
            while i < raw_lines.len() {
                let c = strip_comment(raw_lines[i]);
                if c.trim().is_empty() {
                    i += 1;
                    continue;
                }
                if indent_of(&c) == 0 {
                    break;
                }
                i += 1;
            }
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix("def ") {
            let decorators = std::mem::take(&mut pending_decorators);
            let start_line = decorators.first().map(|(_, l)| *l).unwrap_or(line_no);
            let mut sig = rest.to_string();
            let mut sig_end_idx = i;
            while !sig.trim_end().ends_with(':')
                && !sig.trim_end().ends_with(": ...")
                && sig_end_idx + 1 < raw_lines.len()
            {
                sig_end_idx += 1;
                sig.push(' ');
                sig.push_str(strip_comment(raw_lines[sig_end_idx]).trim());
            }

            let (fn_name, params) = parse_def_signature(&sig, line_no);

            let mut body_lines = Vec::new();
            let mut end_line = (sig_end_idx + 1) as u32;
            let mut j = sig_end_idx + 1;
            let mut body_triple: Option<&str> = None;
            while j < raw_lines.len() {
                let ln = (j + 1) as u32;
                let line_raw = raw_lines[j];
                if let Some(delim) = body_triple {
                    if line_raw.contains(delim) {
                        body_triple = None;
                    }
                    end_line = ln;
                    j += 1;
                    continue;
                }
                let c = strip_comment(line_raw);
                let tr = c.trim();
                if tr.is_empty() {
                    j += 1;
                    continue;
                }
                if indent_of(&c) == 0 {
                    break;
                }
                if let Some(delim) = starts_unclosed_triple_quote(tr) {
                    body_triple = Some(delim);
                    end_line = ln;
                    j += 1;
                    continue;
                }
                body_lines.push((ln, c));
                end_line = ln;
                j += 1;
            }

            if !fn_name.is_empty() {
                functions.push(VyFunc {
                    name: fn_name,
                    decorators,
                    params,
                    span: Span::new(file, start_line, end_line),
                    body_lines,
                });
            }
            i = j;
            continue;
        }

        pending_decorators.clear();
        if let Some((var_name, var_ty, is_imm)) = parse_vy_state_var(trimmed) {
            if is_imm {
                immutables.insert(var_name.clone());
            }
            state_vars.push((var_name, var_ty, line_no));
        }

        i += 1;
    }

    (
        VyContract {
            name,
            file: file.to_string(),
            span: Span::new(file, 1, total_lines),
            state_vars,
            immutables,
            functions,
        },
        unknowns,
    )
}

fn starts_unclosed_triple_quote(s: &str) -> Option<&'static str> {
    for delim in ["\"\"\"", "'''"] {
        if let Some(pos) = s.find(delim) {
            let after = &s[pos + 3..];
            if !after.contains(delim) {
                return Some(delim);
            }
        }
    }
    None
}

fn parse_vy_state_var(line: &str) -> Option<(String, String, bool)> {
    if line.starts_with("from ")
        || line.starts_with("import ")
        || line.starts_with("implements:")
        || line.starts_with("uses:")
        || line.starts_with("initializes:")
        || line.starts_with("exports:")
        || line.starts_with("#")
    {
        return None;
    }
    let colon = line.find(':')?;
    let name = line[..colon].trim();
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }
    let rhs = line[colon + 1..].trim();
    let ty_part = rhs.split('=').next().unwrap_or(rhs).trim();
    if ty_part.is_empty() {
        return None;
    }
    let is_imm = ty_part.starts_with("immutable(") || ty_part.starts_with("constant(");
    Some((name.to_string(), ty_part.to_string(), is_imm))
}

fn parse_def_signature(sig: &str, line: u32) -> (String, Vec<VyParam>) {
    let Some(open) = sig.find('(') else {
        return (String::new(), Vec::new());
    };
    let name = sig[..open].trim().to_string();
    let rest = &sig[open + 1..];
    let mut depth = 1usize;
    let mut close_idx = None;
    for (idx, ch) in rest.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    close_idx = Some(idx);
                    break;
                }
            }
            _ => {}
        }
    }
    let params_str = match close_idx {
        Some(c) => &rest[..c],
        None => rest,
    };

    let mut params = Vec::new();
    for piece in split_top_level(params_str, ',') {
        let p = piece.trim();
        if p.is_empty() {
            continue;
        }
        let before_eq = p.split('=').next().unwrap_or(p).trim();
        if let Some(colon) = before_eq.find(':') {
            let pname = before_eq[..colon].trim();
            let pty = before_eq[colon + 1..].trim();
            if !pname.is_empty() && !pty.is_empty() {
                params.push(VyParam {
                    name: pname.to_string(),
                    ty: pty.to_string(),
                    line,
                });
            }
        }
    }
    (name, params)
}

fn split_top_level(s: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut depth = 0usize;
    for (idx, ch) in s.char_indices() {
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            c if c == sep && depth == 0 => {
                out.push(&s[start..idx]);
                start = idx + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

fn parse_vy_local_assign(trimmed: &str) -> Option<(&str, &str, bool)> {
    let bytes = trimmed.as_bytes();
    let mut depth = 0usize;
    let mut eq_idx = None;
    let mut is_compound = false;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b'=' if depth == 0 => {
                let next_eq = bytes.get(i + 1) == Some(&b'=');
                let prev = i.checked_sub(1).and_then(|p| bytes.get(p).copied());
                let prev_cmp = matches!(prev, Some(b'!' | b'<' | b'>' | b'='));
                if !next_eq && !prev_cmp {
                    is_compound = matches!(
                        prev,
                        Some(b'+' | b'-' | b'*' | b'/' | b'%' | b'&' | b'|' | b'^')
                    );
                    eq_idx = Some(i);
                    break;
                }
            }
            _ => {}
        }
    }
    let idx = eq_idx?;
    let lhs_end = if is_compound { idx - 1 } else { idx };
    let lhs_raw = trimmed[..lhs_end].trim();
    let var = lhs_raw.split(':').next()?.trim();
    if var.is_empty() || !var.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }
    let rhs = trimmed[idx + 1..].trim();
    Some((var, rhs, is_compound))
}

fn analyze_lines(
    file: &str,
    lines: &[(u32, String)],
    state_names: &BTreeSet<String>,
    immutables: &BTreeSet<String>,
    param_names: &BTreeSet<String>,
) -> VyAnalysis {
    let mut res = VyAnalysis::default();
    let base_indent = lines
        .iter()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(_, l)| indent_of(l))
        .min()
        .unwrap_or(0);
    let mut local_aliases: BTreeMap<String, String> = BTreeMap::new();

    for (idx, (line_no, raw)) in lines.iter().enumerate() {
        let trimmed = raw.trim();
        let span = Span::new(file, *line_no, *line_no);

        if trimmed.starts_with("assert ") {
            let (joined, end_line) = join_multiline_stmt(lines, idx);
            let rest = joined.trim().strip_prefix("assert ").unwrap_or("");
            let cond = split_top_level(rest, ',')
                .into_iter()
                .next()
                .unwrap_or(rest)
                .trim();
            record_vy_guard(
                cond,
                Span::new(file, *line_no, end_line),
                state_names,
                immutables,
                param_names,
                &local_aliases,
                &mut res,
            );
        } else if let Some(rest) = trimmed.strip_prefix("if ") {
            let has_inline_raise = rest.contains("raise");
            let next_is_raise = lines.get(idx + 1).is_some_and(|(_, next_raw)| {
                indent_of(next_raw) > indent_of(raw) && next_raw.trim().starts_with("raise")
            });
            if has_inline_raise || next_is_raise {
                let cond = rest.split(':').next().unwrap_or(rest).trim();
                record_vy_negated_guard(
                    cond,
                    span.clone(),
                    state_names,
                    immutables,
                    param_names,
                    &local_aliases,
                    &mut res,
                );
            }
        } else if let Some((var, rhs, is_compound)) = parse_vy_local_assign(trimmed) {
            let rhs_clean = rhs.split('#').next().unwrap_or(rhs).trim();
            if !is_compound && indent_of(raw) == base_indent {
                if let Some(field) = rhs_clean.strip_prefix("self.")
                    && state_names.contains(field)
                {
                    local_aliases.insert(var.to_string(), field.to_string());
                } else if immutables.contains(rhs_clean) {
                    local_aliases.insert(var.to_string(), rhs_clean.to_string());
                } else {
                    local_aliases.remove(var);
                }
            } else {
                local_aliases.remove(var);
            }
        }

        detect_vy_sinks(trimmed, span.clone(), param_names, &mut res);
        detect_vy_self_access(trimmed, span.clone(), state_names, &mut res);
        detect_vy_helper_calls(trimmed, &mut res);
        detect_vy_arith(trimmed, span, &mut res);
    }

    res
}

fn bracket_balance(s: &str) -> i32 {
    let mut depth = 0i32;
    let mut in_quote: Option<char> = None;
    let mut prev_escape = false;
    for ch in s.chars() {
        if let Some(q) = in_quote {
            if prev_escape {
                prev_escape = false;
            } else if ch == '\\' {
                prev_escape = true;
            } else if ch == q {
                in_quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => in_quote = Some(ch),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
    }
    depth
}

fn join_multiline_stmt(lines: &[(u32, String)], start_idx: usize) -> (String, u32) {
    let (start_line, first) = &lines[start_idx];
    let mut joined = first.trim().to_string();
    let mut depth = bracket_balance(&joined);
    let mut end_line = *start_line;
    for (ln, next_raw) in lines.iter().skip(start_idx + 1) {
        if depth <= 0 {
            break;
        }
        let part = next_raw.trim();
        if !part.is_empty() {
            joined.push(' ');
            joined.push_str(part);
            depth += bracket_balance(part);
            end_line = *ln;
        }
    }
    (joined, end_line)
}

fn split_vy_top_level_kw<'a>(s: &'a str, kw: &str) -> Vec<&'a str> {
    let mut parts = Vec::new();
    let bytes = s.as_bytes();
    let kw_bytes = kw.as_bytes();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ if depth == 0 && bytes[i..].starts_with(kw_bytes) => {
                let left_ok = i > 0 && bytes[i - 1].is_ascii_whitespace();
                let right_idx = i + kw_bytes.len();
                let right_ok = right_idx < bytes.len() && bytes[right_idx].is_ascii_whitespace();
                if left_ok && right_ok {
                    parts.push(s[start..i].trim());
                    start = right_idx;
                    i = right_idx;
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(s[start..].trim());
    parts
}

fn strip_vy_outer_parens(mut s: &str) -> &str {
    loop {
        let t = s.trim();
        if !(t.starts_with('(') && t.ends_with(')')) {
            return t;
        }
        let mut depth = 0usize;
        let mut wraps_all = true;
        for (idx, b) in t.bytes().enumerate() {
            match b {
                b'(' => depth += 1,
                b')' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 && idx + 1 < t.len() {
                        wraps_all = false;
                        break;
                    }
                }
                _ => {}
            }
        }
        if wraps_all {
            s = &t[1..t.len() - 1];
        } else {
            return t;
        }
    }
}

fn vy_direct_sender_field(
    clause: &str,
    state_names: &BTreeSet<String>,
    immutables: &BTreeSet<String>,
    local_aliases: &BTreeMap<String, String>,
) -> Option<String> {
    if let Some((lhs, rhs)) = clause.split_once("==") {
        let l = lhs.trim();
        let r = rhs.trim();
        let other = if l == "msg_sender" {
            Some(r)
        } else if r == "msg_sender" {
            Some(l)
        } else {
            None
        };
        if let Some(target) = other {
            if let Some(field) = target.strip_prefix("self.")
                && state_names.contains(field)
            {
                return Some(field.to_string());
            }
            if immutables.contains(target) {
                return Some(target.to_string());
            }
            if let Some(aliased) = local_aliases.get(target) {
                return Some(aliased.clone());
            }
        }
    }
    for sv in state_names {
        let prefix = format!("self.{sv}[");
        if let Some(idx) = clause.find(&prefix)
            && clause[idx + prefix.len()..].contains("msg_sender")
        {
            return Some(sv.clone());
        }
    }
    None
}

fn strip_vy_not_prefix(s: &str) -> Option<&str> {
    let rest = s.strip_prefix("not ")?.trim();
    if rest.is_empty() {
        return None;
    }
    if find_vy_top_level_cmp(rest).is_some() {
        return None;
    }
    Some(rest)
}

fn find_vy_top_level_cmp(s: &str) -> Option<(usize, usize, &'static str)> {
    let bytes = s.as_bytes();
    let mut depth = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => {
                if bytes[i..].starts_with(b"!=") {
                    return Some((i, 2, "=="));
                }
                if bytes[i..].starts_with(b"==") {
                    return Some((i, 2, "!="));
                }
                if bytes[i..].starts_with(b"<=") {
                    return Some((i, 2, ">"));
                }
                if bytes[i..].starts_with(b">=") {
                    return Some((i, 2, "<"));
                }
                if bytes[i] == b'<' {
                    return Some((i, 1, ">="));
                }
                if bytes[i] == b'>' {
                    return Some((i, 1, "<="));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn invert_vy_top_level_cmp(s: &str) -> Option<String> {
    let (idx, len, inv) = find_vy_top_level_cmp(s)?;
    let lhs = s[..idx].trim();
    let rhs = s[idx + len..].trim();
    Some(format!("{lhs} {inv} {rhs}"))
}

fn is_vy_direct_sender_neq(clause: &str) -> bool {
    if let Some((idx, len, _)) = find_vy_top_level_cmp(clause)
        && &clause[idx..idx + len] == "!="
    {
        let l = strip_vy_outer_parens(clause[..idx].trim());
        let r = strip_vy_outer_parens(clause[idx + len..].trim());
        return l == "msg_sender" || r == "msg_sender";
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn record_vy_negated_guard(
    cond: &str,
    span: Span,
    state_names: &BTreeSet<String>,
    immutables: &BTreeSet<String>,
    param_names: &BTreeSet<String>,
    local_aliases: &BTreeMap<String, String>,
    res: &mut VyAnalysis,
) {
    let cond = strip_vy_outer_parens(cond);
    if cond.is_empty() {
        return;
    }

    let or_clauses = split_vy_top_level_kw(cond, "or");
    if or_clauses.len() > 1 {
        for cl in or_clauses {
            record_vy_negated_guard(
                cl,
                span.clone(),
                state_names,
                immutables,
                param_names,
                local_aliases,
                res,
            );
        }
        return;
    }

    let and_clauses = split_vy_top_level_kw(cond, "and");
    if and_clauses.len() > 1 {
        let normalized = cond.replace("msg.sender", "msg_sender");
        if and_clauses
            .iter()
            .all(|cl| cl.contains("msg.sender") || cl.contains("msg_sender"))
        {
            res.caller_authorized = true;
        }
        res.guards.push(Guard {
            kind: GuardKind::Require,
            detail: format!("not ({normalized})"),
            span,
        });
        return;
    }

    if let Some(rest) = strip_vy_not_prefix(cond) {
        record_vy_guard(
            rest,
            span,
            state_names,
            immutables,
            param_names,
            local_aliases,
            res,
        );
        return;
    }

    if let Some(inverted) = invert_vy_top_level_cmp(cond) {
        record_vy_guard(
            &inverted,
            span,
            state_names,
            immutables,
            param_names,
            local_aliases,
            res,
        );
        return;
    }

    let normalized = cond.replace("msg.sender", "msg_sender");
    res.guards.push(Guard {
        kind: GuardKind::Require,
        detail: format!("not {normalized}"),
        span,
    });
}

#[allow(clippy::too_many_arguments)]
fn record_vy_guard(
    cond: &str,
    span: Span,
    state_names: &BTreeSet<String>,
    immutables: &BTreeSet<String>,
    param_names: &BTreeSet<String>,
    local_aliases: &BTreeMap<String, String>,
    res: &mut VyAnalysis,
) {
    let cond = strip_vy_outer_parens(cond);
    if cond.is_empty() {
        return;
    }

    let and_clauses = split_vy_top_level_kw(cond, "and");
    if and_clauses.len() > 1 {
        for cl in and_clauses {
            record_vy_guard(
                cl,
                span.clone(),
                state_names,
                immutables,
                param_names,
                local_aliases,
                res,
            );
        }
        return;
    }

    if is_bare_vy_external_call(cond) {
        let reason = format!(
            "external call assertion `{}` not resolved",
            redact_vy_external_call_args(cond)
        );
        if !res.unknowns.iter().any(|u| u.reason == reason) {
            res.unknowns.push(Unknown::at(reason, span));
        }
        return;
    }

    let sanitized = redact_vy_external_call_args(cond);
    let normalized = sanitized.replace("msg.sender", "msg_sender");
    let or_clauses = split_vy_top_level_kw(&normalized, "or");
    if or_clauses.len() > 1 {
        if or_clauses.iter().all(|cl| cl.contains("msg_sender")) {
            res.caller_authorized = true;
        }
        res.guards.push(Guard {
            kind: GuardKind::Require,
            detail: normalized,
            span,
        });
        return;
    }

    if let Some(rest) = strip_vy_not_prefix(cond) {
        record_vy_negated_guard(
            rest,
            span,
            state_names,
            immutables,
            param_names,
            local_aliases,
            res,
        );
        return;
    }

    for p in param_names {
        if contains_ident(&normalized, p) {
            res.checked_params.insert(p.clone());
        }
    }

    let caller_enforced =
        normalized.contains("msg_sender") && !is_vy_direct_sender_neq(&normalized);
    if caller_enforced {
        res.caller_authorized = true;
        if let Some(field) =
            vy_direct_sender_field(&normalized, state_names, immutables, local_aliases)
        {
            res.caller_auth_fields.insert(field);
        }
        res.guards.push(Guard {
            kind: GuardKind::Signer,
            detail: normalized,
            span,
        });
    } else {
        let kind = if normalized.contains("==") {
            GuardKind::KeyEq
        } else if normalized.contains("!=") {
            GuardKind::KeyNeq
        } else {
            GuardKind::Require
        };
        res.guards.push(Guard {
            kind,
            detail: normalized,
            span,
        });
    }
}

fn has_top_level_vy_comparison(expr: &str) -> bool {
    let bytes = expr.as_bytes();
    let mut depth = 0i32;
    let mut in_quote: Option<u8> = None;
    let mut prev_escape = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if prev_escape {
                prev_escape = false;
            } else if b == b'\\' {
                prev_escape = true;
            } else if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' | b'\'' => in_quote = Some(b),
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = (depth - 1).max(0),
            b'=' if depth == 0 && bytes.get(i + 1) == Some(&b'=') => return true,
            b'!' if depth == 0 && bytes.get(i + 1) == Some(&b'=') => return true,
            b'<' | b'>' if depth == 0 => return true,
            _ if depth == 0 && bytes[i..].starts_with(b"in") => {
                let prev_ok =
                    i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
                let next_ok = i + 2 >= bytes.len()
                    || !(bytes[i + 2].is_ascii_alphanumeric() || bytes[i + 2] == b'_');
                if prev_ok && next_ok {
                    return true;
                }
            }
            _ => {}
        }
        i += 1;
    }
    false
}

fn is_bare_vy_external_call(cond: &str) -> bool {
    let trimmed = cond.trim();
    let body = trimmed
        .strip_prefix("not ")
        .map(str::trim_start)
        .unwrap_or(trimmed);
    let is_ext = body.starts_with("extcall ") || body.starts_with("staticcall ");
    is_ext && !has_top_level_vy_comparison(body)
}

fn redact_vy_external_call_args(expr: &str) -> String {
    if !expr.contains("extcall ") && !expr.contains("staticcall ") {
        return expr.to_string();
    }
    let bytes = expr.as_bytes();
    let mut out = String::with_capacity(expr.len());
    let mut i = 0;
    while i < bytes.len() {
        let prev_ok = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
        let kw = if prev_ok && expr[i..].starts_with("extcall ") {
            Some("extcall ")
        } else if prev_ok && expr[i..].starts_with("staticcall ") {
            Some("staticcall ")
        } else {
            None
        };
        if let Some(kw) = kw {
            out.push_str(kw);
            i += kw.len();
            while i < bytes.len() {
                let b = bytes[i];
                if b == b'(' {
                    let mut depth = 1i32;
                    let mut in_quote: Option<u8> = None;
                    let mut prev_escape = false;
                    i += 1;
                    while i < bytes.len() && depth > 0 {
                        let cb = bytes[i];
                        if let Some(q) = in_quote {
                            if prev_escape {
                                prev_escape = false;
                            } else if cb == b'\\' {
                                prev_escape = true;
                            } else if cb == q {
                                in_quote = None;
                            }
                        } else if cb == b'"' || cb == b'\'' {
                            in_quote = Some(cb);
                        } else if cb == b'(' {
                            depth += 1;
                        } else if cb == b')' {
                            depth -= 1;
                        }
                        i += 1;
                    }
                    out.push_str("(...)");
                } else if (b.is_ascii_alphanumeric() || b == b'_') || b == b'.' {
                    let start = i;
                    while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_')
                    {
                        i += 1;
                    }
                    if i > start {
                        let tok = &expr[start..i];
                        if matches!(tok, "in" | "not" | "and" | "or") {
                            i = start;
                            break;
                        }
                        out.push_str(tok);
                    } else {
                        out.push('.');
                        i += 1;
                    }
                } else if b == b' ' || b == b'\t' {
                    out.push(b as char);
                    i += 1;
                } else {
                    break;
                }
            }
        } else {
            let ch = expr[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn detect_vy_sinks(line: &str, span: Span, param_names: &BTreeSet<String>, res: &mut VyAnalysis) {
    if line.contains("raw_call(")
        && !line.contains("is_static_call=True")
        && !line.contains("is_static_call = True")
    {
        let kind =
            if line.contains("is_delegate_call=True") || line.contains("is_delegate_call = True") {
                SinkKind::Other {
                    name: "delegatecall".into(),
                }
            } else if line.contains("value=") || line.contains("value =") {
                SinkKind::CallValue
            } else {
                SinkKind::Invoke
            };
        res.sinks.push(Sink {
            kind,
            target: "raw_call".into(),
            authority_signer: None,
            uses_signer_seeds: false,
            span: span.clone(),
            args: first_call_arg(line, "raw_call(", param_names),
        });
        res.unknowns.push(Unknown::at(
            "low-level `raw_call` target/effects not resolved",
            span.clone(),
        ));
    }

    if line.contains("extcall ") {
        res.unknowns.push(Unknown::at(
            "external interface call effects not resolved",
            span.clone(),
        ));
    }

    if line.contains("unsafe_add(")
        || line.contains("unsafe_sub(")
        || line.contains("unsafe_mul(")
        || line.contains("unsafe_div(")
    {
        res.unknowns.push(Unknown::at(
            "unchecked `unsafe_*` arithmetic not fully analyzed",
            span.clone(),
        ));
    }

    if contains_ident(line, "send") && line.contains("send(") {
        res.sinks.push(Sink {
            kind: SinkKind::CallValue,
            target: "send".into(),
            authority_signer: None,
            uses_signer_seeds: false,
            span: span.clone(),
            args: first_call_arg(line, "send(", param_names),
        });
    }

    if line.contains("selfdestruct(") {
        res.sinks.push(Sink {
            kind: SinkKind::Other {
                name: "selfdestruct".into(),
            },
            target: "selfdestruct".into(),
            authority_signer: None,
            uses_signer_seeds: false,
            span: span.clone(),
            args: first_call_arg(line, "selfdestruct(", param_names),
        });
    }

    for create_fn in [
        "create_minimal_proxy_to(",
        "create_copy_of(",
        "create_from_blueprint(",
    ] {
        if line.contains(create_fn) {
            res.sinks.push(Sink {
                kind: SinkKind::Other {
                    name: "create".into(),
                },
                target: create_fn.trim_end_matches('(').to_string(),
                authority_signer: None,
                uses_signer_seeds: false,
                span: span.clone(),
                args: Vec::new(),
            });
        }
    }

    if line.contains("extcall ") {
        let kind = if line.contains(".transfer(") || line.contains(".transferFrom(") {
            SinkKind::Erc20Transfer
        } else {
            SinkKind::Invoke
        };
        res.sinks.push(Sink {
            kind,
            target: "extcall".into(),
            authority_signer: None,
            uses_signer_seeds: false,
            span: span.clone(),
            args: Vec::new(),
        });
    } else if line.contains("staticcall ") {
        res.unknowns.push(Unknown {
            reason: format!("external staticcall not analyzed: {}", line.trim()),
            span: Some(span.clone()),
        });
    } else if line.contains(".transfer(") || line.contains(".transferFrom(") {
        res.sinks.push(Sink {
            kind: SinkKind::Erc20Transfer,
            target: "erc20.transfer".into(),
            authority_signer: None,
            uses_signer_seeds: false,
            span,
            args: Vec::new(),
        });
    }
}

fn first_call_arg(line: &str, prefix: &str, param_names: &BTreeSet<String>) -> Vec<SinkArg> {
    let Some(pos) = line.find(prefix) else {
        return Vec::new();
    };
    let after = &line[pos + prefix.len()..];
    let first = after.split([',', ')']).next().unwrap_or("").trim();
    if param_names.contains(first) {
        vec![SinkArg {
            role: "target".into(),
            account: first.to_string(),
        }]
    } else {
        Vec::new()
    }
}

fn detect_vy_self_access(
    line: &str,
    span: Span,
    state_names: &BTreeSet<String>,
    res: &mut VyAnalysis,
) {
    if let Some(lhs) = assignment_lhs(line)
        && let Some(rest) = lhs.strip_prefix("self.")
    {
        let field: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if !field.is_empty() && (state_names.is_empty() || state_names.contains(&field)) {
            res.writes.push(StateRef {
                account: "self".into(),
                field: field.clone(),
                span: span.clone(),
            });
            if lhs.contains("[msg.sender]") {
                res.caller_authorized = true;
                res.guards.push(Guard {
                    kind: GuardKind::KeyEq,
                    detail: format!("self.{field}[msg_sender] scoped mutation"),
                    span: span.clone(),
                });
            }
        }
    }

    let mut search = line;
    while let Some(pos) = search.find("self.") {
        let after = &search[pos + 5..];
        let field: String = after
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        let flen = field.len();
        let next_ch = after[flen..].chars().next();
        if !field.is_empty() && next_ch != Some('(') && state_names.contains(&field) {
            res.reads.push(StateRef {
                account: "self".into(),
                field,
                span: span.clone(),
            });
        }
        search = &after[flen..];
    }
}

fn assignment_lhs(line: &str) -> Option<&str> {
    let bytes = line.as_bytes();
    let mut depth = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b'=' if depth == 0 => {
                let prev = if i > 0 { bytes[i - 1] } else { 0 };
                let next = if i + 1 < bytes.len() { bytes[i + 1] } else { 0 };
                if next == b'=' || prev == b'!' || prev == b'<' || prev == b'>' || prev == b'=' {
                    i += 2;
                    continue;
                }
                let lhs_end = if matches!(prev, b'+' | b'-' | b'*' | b'/' | b'%') {
                    i - 1
                } else {
                    i
                };
                return Some(line[..lhs_end].trim());
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn detect_vy_helper_calls(line: &str, res: &mut VyAnalysis) {
    let mut search = line;
    while let Some(pos) = search.find("self.") {
        let after = &search[pos + 5..];
        let name: String = after
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        let nlen = name.len();
        if !name.is_empty() && after[nlen..].starts_with('(') {
            res.called_helpers.insert(name);
        }
        search = &after[nlen..];
    }
}

fn detect_vy_arith(line: &str, span: Span, res: &mut VyAnalysis) {
    if line.contains(" // ") || line.contains(" / ") {
        res.arith.push(ArithSite {
            kind: ArithKind::Div,
            expr: line.to_string(),
            lhs: None,
            operands: Vec::new(),
            span,
        });
    }
}

fn contains_ident(text: &str, ident: &str) -> bool {
    let bytes = text.as_bytes();
    let needle = ident.as_bytes();
    if needle.is_empty() || bytes.len() < needle.len() {
        return false;
    }
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut i = 0usize;
    while i + needle.len() <= bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            let before_ok = i == 0 || !is_word(bytes[i - 1]);
            let after = i + needle.len();
            let after_ok = after == bytes.len() || !is_word(bytes[after]);
            if before_ok && after_ok {
                return true;
            }
        }
        i += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const VAULT_VY: &str = r#"
# pragma version ^0.4.0

owner: public(address)
balances: public(HashMap[address, uint256])

@deploy
def __init__():
    self.owner = msg.sender

@internal
def _check_owner():
    assert msg.sender == self.owner, "not owner"

@external
@payable
def deposit():
    self.balances[msg.sender] += msg.value

@external
@nonreentrant
def withdraw(to: address, amount: uint256):
    self._check_owner()
    assert to != empty(address), "zero"
    self.balances[to] -= amount
    raw_call(to, b"", value=amount)

@external
def drain(recipient: address):
    self.balances[recipient] = 0
    send(recipient, self.balance)
"#;

    #[test]
    fn parses_vyper_vault_guards_sinks_nonreentrant_and_disagreement() {
        let p = parse_files(
            &[("src/Vault.vy".into(), VAULT_VY.into())],
            Some("moccasin".into()),
        );
        assert_eq!(p.framework, Framework::Vyper);
        assert_eq!(p.framework_variant.as_deref(), Some("moccasin"));
        assert_eq!(p.state_types.len(), 1);
        assert_eq!(p.state_types[0].name, "Vault");
        assert_eq!(p.entry_points.len(), 3);

        let map = crate::map::build(&p);
        let withdraw = map
            .instructions
            .iter()
            .find(|i| i.name == "withdraw")
            .unwrap();
        assert!(withdraw.no_signer.is_none());
        assert!(withdraw.sinks.contains(&"call-value".to_string()));
        let to = withdraw.accounts.iter().find(|a| a.name == "to").unwrap();
        assert!(!to.unbound);

        let drain = map.instructions.iter().find(|i| i.name == "drain").unwrap();
        assert!(drain.no_signer.is_some());
        let recipient = drain
            .accounts
            .iter()
            .find(|a| a.name == "recipient")
            .unwrap();
        assert!(recipient.unbound);
        assert!(
            !map.disagreements.is_empty(),
            "withdraw checks owner via helper while drain mutates Vault without owner check"
        );
    }

    #[test]
    fn malformed_vyper_never_panics() {
        for bad in [
            "",
            "@external
def (",
            "def f(x: ):
    assert",
            "\"\"\"unterminated",
            "owner:",
        ] {
            let _ = parse_files(&[("bad.vy".into(), bad.into())], None);
        }
    }

    #[test]
    fn vyper_helper_functions_cover_types_comments_indent_and_blocks() {
        assert_eq!(contract_name_from_path("src/my_vault.vy"), "My_vault");
        assert_eq!(contract_name_from_path("src/Vault.vy"), "Vault");
        assert_eq!(contract_name_from_path("src/123.vy"), "123");

        assert!(is_address_like_vy_type("address"));
        assert!(is_address_like_vy_type("IERC20"));
        assert!(!is_address_like_vy_type("uint256"));
        assert!(!is_address_like_vy_type("int128"));
        assert!(!is_address_like_vy_type("bytes32"));
        assert!(!is_address_like_vy_type("Bytes[64]"));
        assert!(!is_address_like_vy_type("String[32]"));
        assert!(!is_address_like_vy_type("DynArray[address, 4]"));
        assert!(!is_address_like_vy_type("bool"));
        assert!(!is_address_like_vy_type("decimal"));
        assert!(!is_address_like_vy_type("lower_ty"));

        assert_eq!(classify_vy_param_kind("uint256"), ParamKind::Numeric);
        assert_eq!(classify_vy_param_kind("int128"), ParamKind::Numeric);
        assert_eq!(classify_vy_param_kind("decimal"), ParamKind::Numeric);
        assert_eq!(classify_vy_param_kind("address"), ParamKind::Identity);
        assert_eq!(classify_vy_param_kind("bytes32"), ParamKind::Identity);
        assert_eq!(classify_vy_param_kind("bool"), ParamKind::Other);

        assert_eq!(strip_comment("x = 1 # trailing"), "x = 1 ");
        assert_eq!(strip_comment("x = \"a#b\" # c"), "x = \"a#b\" ");
        assert_eq!(strip_comment("x = 'a#b' # c"), "x = 'a#b' ");
        assert_eq!(strip_comment("x = \"a\\\"#b\" # c"), "x = \"a\\\"#b\" ");
        assert_eq!(strip_comment("x = 'a\\\'#b' # c"), "x = 'a\\\'#b' ");
        assert_eq!(strip_comment("plain"), "plain");
        assert_eq!(strip_comment(""), "");

        assert_eq!(indent_of("  x"), 2);
        assert_eq!(indent_of("\tx"), 4);
        assert_eq!(indent_of("\t  x"), 6);
        assert_eq!(indent_of("x"), 0);

        assert_eq!(starts_unclosed_triple_quote("\"\"\"open"), Some("\"\"\""));
        assert_eq!(starts_unclosed_triple_quote("'''open"), Some("'''"));
        assert_eq!(starts_unclosed_triple_quote("\"\"\"closed\"\"\""), None);
        assert_eq!(starts_unclosed_triple_quote("plain"), None);

        assert_eq!(
            split_top_level("a: uint256, b: HashMap[address, uint256], c: address", ',').len(),
            3
        );
        assert!(contains_ident("self.owner == msg.sender", "owner"));
        assert!(!contains_ident("self.owner_id == msg.sender", "owner"));
        assert_eq!(assignment_lhs("self.total = 1"), Some("self.total"));
        assert_eq!(assignment_lhs("self.total += 1"), Some("self.total"));
        assert_eq!(assignment_lhs("self.total == 1"), None);
        assert_eq!(assignment_lhs("assert x != 1"), None);
    }

    #[test]
    fn vyper_parser_handles_blocks_multiline_defs_triple_quotes_and_arith() {
        let src = concat!(
            "\"\"\"\n",
            "top level block\n",
            "\"\"\"\n",
            "\n",
            "    indented_ignored = 1\n",
            "interface IFoo:\n",
            "    def bar(): nonpayable\n",
            "\n",
            "    def baz(): view\n",
            "struct Pair:\n",
            "    a: uint256\n",
            "event Moved:\n",
            "    who: address\n",
            "flag Role:\n",
            "    ADMIN\n",
            "enum Mode:\n",
            "    OPEN\n",
            "OWNER: public(immutable(address))\n",
            "total: public(uint256)\n",
            "balances: public(HashMap[address, uint256])\n",
            "@external\n",
            "@payable\n",
            "def multi_line(\n",
            "    to: address,\n",
            "    amount: uint256,\n",
            ") -> uint256:\n",
            "    \"\"\"\n",
            "    body note\n",
            "    \"\"\"\n",
            "    assert msg.sender == OWNER, \"unauth\"\n",
            "    q: uint256 = (amount // 10) * 9\n",
            "    self.total += q\n",
            "    self.balances[to] = self.balances[to] + q\n",
            "    send(to, q)\n",
            "    return q\n",
            "@external\n",
            "def __default__():\n",
            "    self.total += msg.value\n",
        );
        let p = parse_files(
            &[("src/multi.vy".to_string(), src.to_string())],
            Some("moccasin".to_string()),
        );
        assert_eq!(p.entry_points.len(), 2);
        let ml = p
            .entry_points
            .iter()
            .find(|e| e.name == "multi_line")
            .unwrap();
        assert!(!ml.guards.is_empty());
        assert!(!ml.sinks.is_empty());
        assert!(!ml.writes.is_empty());
        assert!(!ml.arith.is_empty());
        assert!(p.entry_points.iter().any(|e| e.name == "__default__"));
    }

    #[test]
    fn vyper_kills_parse_files_and_entry_point_mutants() {
        let a = concat!(
            "owner: public(address)\n",
            "count: public(uint256)\n",
            "@deploy\n",
            "def init_deploy():\n",
            "    self.owner = msg.sender\n",
            "@external\n",
            "def __init__():\n",
            "    self.owner = msg.sender\n",
            "@external\n",
            "@view\n",
            "def get_count() -> uint256:\n",
            "    return self.count\n",
            "@external\n",
            "@pure\n",
            "def add_one(x: uint256) -> uint256:\n",
            "    return x + 1\n",
            "@internal\n",
            "def _step2():\n",
            "    self.count += 1\n",
            "@internal\n",
            "def _step1():\n",
            "    self._step2()\n",
            "@external\n",
            "def bump(to: address, tok: IERC20):\n",
            "    self._step1()\n",
            "@external\n",
            "def read_only_ext():\n",
            "    x: uint256 = self.count\n",
            "@external\n",
            "@nonreentrant\n",
            "def guarded_send(to: address):\n",
            "    send(to, 1)\n",
        );
        let b = concat!(
            "val: public(uint256)\n",
            "@external\n",
            "def set_val(v: uint256):\n",
            "    self.val = v\n",
        );
        let p_single = parse_files(&[("src/alpha.vy".into(), a.into())], None);
        assert_eq!(p_single.loc, a.lines().count());
        assert_eq!(p_single.entry_points.len(), 3);
        let bump = p_single
            .entry_points
            .iter()
            .find(|e| e.name == "bump")
            .unwrap();
        assert!(!bump.writes.is_empty());
        assert!(
            bump.accounts
                .iter()
                .any(|ac| ac.name == "self" && ac.constraints.contains(&Constraint::Mut))
        );
        assert!(
            !bump
                .guards
                .iter()
                .any(|g| g.detail.contains("nonreentrant"))
        );
        let to_acc = bump.accounts.iter().find(|ac| ac.name == "to").unwrap();
        assert_eq!(to_acc.kind, AccountKind::UncheckedAccount);
        let tok_acc = bump.accounts.iter().find(|ac| ac.name == "tok").unwrap();
        assert_eq!(
            tok_acc.kind,
            AccountKind::Other {
                ty: "IERC20".into()
            }
        );

        let ro = p_single
            .entry_points
            .iter()
            .find(|e| e.name == "read_only_ext")
            .unwrap();
        assert!(ro.writes.is_empty());
        let ro_self = ro.accounts.iter().find(|ac| ac.name == "self").unwrap();
        assert!(!ro_self.constraints.contains(&Constraint::Mut));

        let gs = p_single
            .entry_points
            .iter()
            .find(|e| e.name == "guarded_send")
            .unwrap();
        assert!(gs.guards.iter().any(|g| g.detail.contains("nonreentrant")));
        assert_eq!(gs.sinks[0].args.len(), 1);
        assert_eq!(gs.sinks[0].args[0].account, "to");

        let p_multi = parse_files(
            &[
                ("src/alpha.vy".into(), a.into()),
                ("src/beta.vy".into(), b.into()),
            ],
            None,
        );
        assert_eq!(p_multi.loc, a.lines().count() + b.lines().count());
        assert!(p_multi.entry_points.iter().any(|e| e.name == "Alpha::bump"));
        assert!(
            p_multi
                .entry_points
                .iter()
                .any(|e| e.name == "Beta::set_val")
        );
    }

    #[test]
    fn vyper_kills_helper_and_parser_mutants() {
        assert!(is_address_like_vy_type("address"));
        assert!(is_address_like_vy_type("IERC20"));
        assert!(!is_address_like_vy_type("uint256"));
        assert!(!is_address_like_vy_type("int128"));
        assert!(!is_address_like_vy_type("bytes32"));
        assert!(!is_address_like_vy_type("Bytes[32]"));
        assert!(!is_address_like_vy_type("String[64]"));
        assert!(!is_address_like_vy_type("DynArray[uint256, 10]"));
        assert!(!is_address_like_vy_type("bool"));
        assert!(!is_address_like_vy_type("decimal"));
        assert!(!is_address_like_vy_type("lower"));

        assert_eq!(strip_comment("\"\\\"\" # tail").trim(), "\"\\\"\"");

        assert!(parse_vy_state_var("from x import y: uint256").is_none());
        assert!(parse_vy_state_var("import x: uint256").is_none());
        assert!(parse_vy_state_var("implements: IERC20").is_none());
        assert!(parse_vy_state_var("uses: ownable").is_none());
        assert!(parse_vy_state_var("initializes: ownable").is_none());
        assert!(parse_vy_state_var("exports: ownable.__interface__").is_none());
        assert!(parse_vy_state_var("# comment: uint256").is_none());
        assert!(parse_vy_state_var(": uint256").is_none());
        assert!(parse_vy_state_var("bad-name: uint256").is_none());
        assert!(parse_vy_state_var("x: ").is_none());
        let (n1, t1, imm1) = parse_vy_state_var("MAX_FEE: constant(uint256) = 100").unwrap();
        assert_eq!(n1, "MAX_FEE");
        assert_eq!(t1, "constant(uint256)");
        assert!(imm1);
        let (n2, t2, imm2) = parse_vy_state_var("OWNER: immutable(address)").unwrap();
        assert_eq!(n2, "OWNER");
        assert_eq!(t2, "immutable(address)");
        assert!(imm2);
        let (n3, t3, imm3) = parse_vy_state_var("my_var: public(uint256)").unwrap();
        assert_eq!(n3, "my_var");
        assert_eq!(t3, "public(uint256)");
        assert!(!imm3);

        let (fname, params) = parse_def_signature(
            "foo(a: uint256 = bar(1, 2), : uint256, b: , c: address):",
            5,
        );
        assert_eq!(fname, "foo");
        assert_eq!(params.len(), 2);
        assert_eq!(params[0].name, "a");
        assert_eq!(params[1].name, "c");

        assert_eq!(split_top_level("a,b(1,2),c", ','), vec!["a", "b(1,2)", "c"]);

        let src = concat!(
            "interface IFoo:\n",
            "    x: uint256\n",
            "\n",
            "    y: uint256\n",
            "struct Pair:\n",
            "    s_a: uint256\n",
            "event Moved:\n",
            "    e_a: address\n",
            "flag Role:\n",
            "    ADMIN\n",
            "enum Mode:\n",
            "    OPEN\n",
            "    indented_var: uint256\n",
            "owner: public(address)\n",
            "my_val: public(uint256)\n",
            "@external\n",
            "def act(to: address, tok: address):\n",
            "    \"\"\"\n",
            "    doc\n",
            "    \"\"\"\n",
            "    if msg.sender != self.owner: raise \"no\"\n",
            "    if to == empty(address):\n",
            "        raise \"zero\"\n",
            "    if self.my_val > 0:\n",
            "        self.my_val = 1\n",
            "    raw_call(to, b\"\", is_delegate_call = True)\n",
            "    mysend(to, 1)\n",
            "    extcall IERC20(tok).transferFrom(msg.sender, to, 1)\n",
            "    IERC20(tok).transferFrom(msg.sender, to, 2)\n",
            "    self._noop()\n",
            "    z: uint256 = self.unknown_field + self.my_val\n",
            "    self.my_val = z\n",
        );
        let (c, _) = parse_vyper_file("src/test.vy", src, &BTreeSet::new());
        let var_names: Vec<&str> = c.state_vars.iter().map(|(n, _, _)| n.as_str()).collect();
        assert_eq!(var_names, vec!["owner", "my_val"]);
        let act = c.functions.iter().find(|f| f.name == "act").unwrap();
        assert_eq!(act.span.start, 16);
        assert_eq!(act.span.end, 32);

        let p = parse_files(&[("src/test.vy".into(), src.into())], None);
        let ep = p.entry_points.iter().find(|e| e.name == "act").unwrap();
        assert_eq!(ep.guards.len(), 2);
        assert_eq!(ep.guards[0].span.start, 21);
        assert_eq!(ep.guards[1].span.start, 22);
        assert!(ep.sinks.iter().any(|s| s.kind
            == SinkKind::Other {
                name: "delegatecall".into()
            }
            && s.args.len() == 1));
        assert!(!ep.sinks.iter().any(|s| s.target == "send"));
        let erc20_sinks: Vec<_> = ep
            .sinks
            .iter()
            .filter(|s| s.kind == SinkKind::Erc20Transfer)
            .collect();
        assert_eq!(erc20_sinks.len(), 2);
        assert!(ep.reads.iter().any(|r| r.field == "my_val"));
        assert!(
            !ep.reads
                .iter()
                .any(|r| r.field == "_noop" || r.field == "unknown_field")
        );

        let mut res_empty = VyAnalysis::default();
        let empty_states = BTreeSet::new();
        detect_vy_self_access(
            "self.any_var = 1",
            Span::new("t.vy", 1, 1),
            &empty_states,
            &mut res_empty,
        );
        assert_eq!(res_empty.writes.len(), 1);
        let mut res_nonempty = VyAnalysis::default();
        let mut some_states = BTreeSet::new();
        some_states.insert("known".to_string());
        detect_vy_self_access(
            "self.other = 1",
            Span::new("t.vy", 1, 1),
            &some_states,
            &mut res_nonempty,
        );
        assert!(res_nonempty.writes.is_empty());
        let top_indent_src =
            "    top_indented: uint256\nreal_var: uint256\n@external\ndef empty_ep():\n";
        let (c_ti, _) = parse_vyper_file("src/ti.vy", top_indent_src, &BTreeSet::new());
        assert_eq!(c_ti.state_vars.len(), 1);
        assert_eq!(c_ti.state_vars[0].0, "real_var");
        let empty_ep = c_ti
            .functions
            .iter()
            .find(|f| f.name == "empty_ep")
            .unwrap();
        assert_eq!(empty_ep.span.end, 4);

        let same_indent_src = concat!(
            "my_val: public(uint256)\n",
            "@external\n",
            "def same_ind():\n",
            "    if self.my_val > 0: self.my_val = 1\n",
            "    raise \"after\"\n",
        );
        let p_si = parse_files(&[("src/si.vy".into(), same_indent_src.into())], None);
        assert!(p_si.entry_points[0].guards.is_empty());

        let mut res_dot = VyAnalysis::default();
        detect_vy_self_access(
            "self. = 1",
            Span::new("t.vy", 1, 1),
            &empty_states,
            &mut res_dot,
        );
        assert!(res_dot.writes.is_empty());
        assert!(res_dot.reads.is_empty());
    }

    #[test]
    fn vyper_assignment_lhs_and_ident_boundaries_kill_residual_mutants() {
        assert_eq!(assignment_lhs("f(a = 1)"), None);
        assert_eq!(assignment_lhs("x[a = 1]"), None);
        assert_eq!(assignment_lhs("g({a = 1})"), None);
        assert_eq!(assignment_lhs("f(a = 1) + b = 2"), Some("f(a = 1) + b"));
        assert_eq!(assignment_lhs("="), Some(""));
        assert_eq!(assignment_lhs("= 1"), Some(""));
        assert_eq!(assignment_lhs("x ="), Some("x"));
        assert_eq!(assignment_lhs("x =="), None);
        assert_eq!(assignment_lhs("x !="), None);
        assert_eq!(assignment_lhs("x <="), None);
        assert_eq!(assignment_lhs("x >="), None);
        assert_eq!(assignment_lhs("x -= 1"), Some("x"));
        assert_eq!(assignment_lhs("x == 1"), None);
        assert_eq!(assignment_lhs("== 1"), None);
        assert_eq!(assignment_lhs("=="), None);
        assert_eq!(assignment_lhs("x<=1"), None);

        let mut res = VyAnalysis::default();
        detect_vy_helper_calls("self.foo()", &mut res);
        detect_vy_helper_calls("self.bar", &mut res);
        detect_vy_helper_calls("self.(", &mut res);
        detect_vy_helper_calls("self.baz (x)", &mut res);
        let helpers: Vec<&str> = res.called_helpers.iter().map(String::as_str).collect();
        assert_eq!(helpers, vec!["foo"]);

        assert!(!contains_ident("abc", ""));
        assert!(!contains_ident("", ""));
        assert!(contains_ident("owner", "owner"));
        assert!(contains_ident("x owner y", "owner"));
        assert!(!contains_ident("own", "owner"));
        assert!(!contains_ident("owner2", "owner"));
    }

    #[test]
    fn r11_ellipsis_stubs_staticcall_and_multiline_assert() {
        let iface = r#"
@external
def transferFrom(_from: address, _to: address, _tokenId: uint256):
    ...

@external
def approve(approved: address, tokenId: uint256): ...
"#;
        let concrete = r#"
vault: public(address)
revoker: public(address)

@external
def initialize(token: address, yield_recipient: address):
    bal: uint256 = staticcall IERC20(token).balanceOf(self)
    raw_call(token, b"", is_static_call=True)
    assert yield_recipient not in [
        empty(address),
        self,
        self.vault,
        self.revoker
    ], "bad recipient"
    self.vault = token
"#;
        let prog = parse_files(
            &[
                ("contracts/IERC721.vy".into(), iface.into()),
                ("contracts/Escrow.vy".into(), concrete.into()),
            ],
            None,
        );
        let map = crate::map::build(&prog);
        assert_eq!(map.instructions.len(), 1);
        let init = &map.instructions[0];
        assert_eq!(init.name, "Escrow::initialize");
        assert!(
            init.sinks.is_empty(),
            "staticcall should not emit sink: {:?}",
            init.sinks
        );
        assert!(init.no_signer.is_none());
        let yr = init
            .accounts
            .iter()
            .find(|a| a.name == "yield_recipient")
            .unwrap();
        assert!(
            !init
                .unbound_accounts
                .contains(&"yield_recipient".to_string()),
            "multiline assert should bind yield_recipient: {yr:?}"
        );
        assert!(prog.entry_points[0].guards.iter().any(|g| {
            g.detail.contains("yield_recipient")
                && g.detail.contains("self.vault")
                && g.detail.contains("self.revoker")
        }));
        assert_eq!(bracket_balance(r#"assert x not in ["(", ']']"#), 0);
    }

    #[test]
    fn vyper_multiline_and_bracket_balance_mutants() {
        assert_eq!(bracket_balance("assert (a == \"(ok)\""), 1);
        assert_eq!(bracket_balance("assert (a == '(ok)'"), 1);
        assert_eq!(bracket_balance("assert [a, {b: 1}]"), 0);
        assert_eq!(bracket_balance("a)"), -1);

        let lines = vec![
            (1, "x = 1".to_string()),
            (2, "y = 2".to_string()),
            (3, "assert (".to_string()),
            (4, "    ".to_string()),
            (5, "    a == (1 + 2)".to_string()),
            (6, "    and b == 3".to_string()),
            (7, ")".to_string()),
            (8, "z = 4".to_string()),
        ];
        let (joined, end_ln) = join_multiline_stmt(&lines, 2);
        assert_eq!(joined, "assert ( a == (1 + 2) and b == 3 )");
        assert_eq!(end_ln, 7);
        let (single, single_ln) = join_multiline_stmt(&lines, 0);
        assert_eq!(single, "x = 1");
        assert_eq!(single_ln, 1);
        assert_eq!(bracket_balance(r#"assert x > 0, "unbalanced (""#), 0);
        assert_eq!(bracket_balance("assert x > 0, 'unbalanced ('"), 0);
    }

    #[test]
    fn pr39_mutant_coverage() {
        let empty_prog = parse_files(&[], None);
        assert!(empty_prog.entry_points.is_empty());
        assert!(empty_prog.unknowns.is_empty());

        let non_import_src = "from_addr: public(address)\nnote: constant(String[32]) = \" import \"\n@external\ndef ping():\n    \"\"\"\n    multi-line\n    docstring\n    \"\"\"\n    pass\n";
        let p = parse_files(&[("v.vy".into(), non_import_src.into())], None);
        assert!(
            !p.unknowns
                .iter()
                .any(|u| u.reason.contains("imported Vyper module")),
            "{:?}",
            p.unknowns
        );

        assert_eq!(split_vy_top_level_kw("a and b", "and"), vec!["a", "b"]);
        assert_eq!(
            split_vy_top_level_kw("(a and b) or c", "and"),
            vec!["(a and b) or c"]
        );
        assert_eq!(
            split_vy_top_level_kw("x[a or b] or c", "or"),
            vec!["x[a or b]", "c"]
        );
        assert_eq!(
            split_vy_top_level_kw("((a) and b) and c", "and"),
            vec!["((a) and b)", "c"]
        );
        assert_eq!(
            split_vy_top_level_kw("android and band", "and"),
            vec!["android", "band"]
        );
        assert_eq!(split_vy_top_level_kw("and b", "and"), vec!["and b"]);
        assert_eq!(split_vy_top_level_kw("a and", "and"), vec!["a and"]);
        assert_eq!(split_vy_top_level_kw("", "and"), vec![""]);

        assert_eq!(strip_vy_outer_parens("(a == b)"), "a == b");
        assert_eq!(strip_vy_outer_parens("((a == b))"), "a == b");
        assert_eq!(strip_vy_outer_parens("(a) and (b)"), "(a) and (b)");
        assert_eq!(strip_vy_outer_parens("((a) and (b))"), "(a) and (b)");
        assert_eq!(strip_vy_outer_parens("a == b"), "a == b");

        let mut states = BTreeSet::new();
        states.insert("owner".to_string());
        states.insert("balances".to_string());
        let imm = BTreeSet::new();
        assert_eq!(
            vy_direct_sender_field("msg_sender == self.owner", &states, &imm, &BTreeMap::new())
                .as_deref(),
            Some("owner")
        );
        assert_eq!(
            vy_direct_sender_field("self.owner == msg_sender", &states, &imm, &BTreeMap::new())
                .as_deref(),
            Some("owner")
        );
        assert_eq!(
            vy_direct_sender_field("self.owner == other", &states, &imm, &BTreeMap::new()),
            None
        );
        assert_eq!(
            vy_direct_sender_field(
                "x and self.balances[msg_sender] > 0",
                &states,
                &imm,
                &BTreeMap::new()
            )
            .as_deref(),
            Some("balances")
        );

        let params = BTreeSet::new();
        let sp = Span::new("v.vy", 1, 1);
        let mut r_and = VyAnalysis::default();
        record_vy_guard(
            "a == b and msg.sender == self.owner",
            sp.clone(),
            &states,
            &imm,
            &params,
            &BTreeMap::new(),
            &mut r_and,
        );
        assert!(r_and.caller_authorized);
        assert!(r_and.caller_auth_fields.contains("owner"));
        assert_eq!(r_and.guards.len(), 2);

        let mut r_or = VyAnalysis::default();
        record_vy_guard(
            "msg.sender == self.owner or self.paused",
            sp.clone(),
            &states,
            &imm,
            &params,
            &BTreeMap::new(),
            &mut r_or,
        );
        assert!(!r_or.caller_authorized);
        assert!(r_or.caller_auth_fields.is_empty());

        let mut r_sinks = VyAnalysis::default();
        detect_vy_sinks("staticcall ext.foo()", sp.clone(), &params, &mut r_sinks);
        assert_eq!(r_sinks.unknowns.len(), 1);
        r_sinks.unknowns.clear();
        detect_vy_sinks("x = unsafe_mul(a, b)", sp.clone(), &params, &mut r_sinks);
        assert_eq!(r_sinks.unknowns.len(), 1);
        r_sinks.unknowns.clear();
        detect_vy_sinks("x = unsafe_div(a, b)", sp, &params, &mut r_sinks);
        assert_eq!(r_sinks.unknowns.len(), 1);
    }

    #[test]
    fn next_round_vyper_mutant_coverage() {
        let mut mods = BTreeSet::new();
        mods.insert("math".to_string());
        mods.insert("contracts.math".to_string());

        assert!(vy_import_resolved_in_scan("uses: math", &mods));
        assert!(!vy_import_resolved_in_scan("uses: ", &mods));
        assert!(!vy_import_resolved_in_scan("uses: math, missing", &mods));
        assert!(vy_import_resolved_in_scan("import math as m", &mods));
        assert!(vy_import_resolved_in_scan("import .math", &mods));
        assert!(vy_import_resolved_in_scan("import contracts.math", &mods));
        assert!(!vy_import_resolved_in_scan("import missing", &mods));
        assert!(vy_import_resolved_in_scan(
            "from math import add_one",
            &mods
        ));
        assert!(vy_import_resolved_in_scan(
            "from contracts import math",
            &mods
        ));
        assert!(vy_import_resolved_in_scan("from . import math", &mods));
        assert!(!vy_import_resolved_in_scan(
            "from external.pkg import Missing",
            &mods
        ));
        assert!(!vy_import_resolved_in_scan(
            "from external.pkg import ",
            &mods
        ));

        assert!(!has_top_level_vy_comparison("extcall foo(a == b)"));
        assert!(!has_top_level_vy_comparison("extcall foo(\"a == b\")"));
        assert!(!has_top_level_vy_comparison("extcall foo('a != b')"));
        assert!(!has_top_level_vy_comparison("extcall foo(\"a\\\" == b\")"));
        assert!(has_top_level_vy_comparison("staticcall foo() == 1"));
        assert!(has_top_level_vy_comparison("staticcall foo() != 1"));
        assert!(has_top_level_vy_comparison("staticcall foo() > 0"));
        assert!(has_top_level_vy_comparison("staticcall foo() < 0"));
        assert!(has_top_level_vy_comparison("staticcall foo() in [1, 2]"));
        assert!(!has_top_level_vy_comparison("extcall foo_in()"));
        assert!(!has_top_level_vy_comparison("extcall in_foo()"));

        assert!(is_bare_vy_external_call("extcall foo(a)"));
        assert!(is_bare_vy_external_call("staticcall foo(a)"));
        assert!(is_bare_vy_external_call("not extcall foo(a)"));
        assert!(!is_bare_vy_external_call("staticcall foo(a) == True"));
        assert!(!is_bare_vy_external_call("a == b"));

        assert_eq!(redact_vy_external_call_args("a == b"), "a == b");
        assert_eq!(
            redact_vy_external_call_args("my_extcall (a)"),
            "my_extcall (a)"
        );
        assert_eq!(
            redact_vy_external_call_args("staticcall IFoo(a).bar(b, c) == True"),
            "staticcall IFoo(...).bar(...) == True"
        );
        assert_eq!(
            redact_vy_external_call_args("extcall f(\"a(b)\", (c)) in xs"),
            "extcall f(...) in xs"
        );
        assert_eq!(
            redact_vy_external_call_args("staticcall f(a)\t== 1"),
            "staticcall f(...)\t== 1"
        );
    }
}
