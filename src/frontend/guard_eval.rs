use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SyntaxStyle {
    CStyle,
    PythonStyle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BoolExpr {
    True,
    False,
    And(Vec<BoolExpr>),
    Or(Vec<BoolExpr>),
    Not(Box<BoolExpr>),
    Cmp { lhs: String, rhs: String, eq: bool },
    Atom(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RequiredAtom {
    Cmp { lhs: String, rhs: String, eq: bool },
    Atom(String),
    NotAtom(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GuardEvalResult {
    pub required: Vec<RequiredAtom>,
    pub authorizes_caller: bool,
    pub has_leftover: bool,
}

fn unquoted_mask(bytes: &[u8]) -> Vec<bool> {
    let mut mask = vec![false; bytes.len()];
    let mut in_quote: Option<u8> = None;
    let mut escaped = false;
    for (i, &b) in bytes.iter().enumerate() {
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                in_quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            in_quote = Some(b);
        } else {
            mask[i] = true;
        }
    }
    mask
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn contains_keyword(s: &str, kw: &str) -> bool {
    let bytes = s.as_bytes();
    let kw_b = kw.as_bytes();
    let mask = unquoted_mask(bytes);
    for i in 0..bytes.len() {
        if !mask[i] || !bytes[i..].starts_with(kw_b) {
            continue;
        }
        let left_ok = i == 0 || !is_ident_byte(bytes[i - 1]);
        let right = i + kw_b.len();
        let right_ok = right == bytes.len() || !is_ident_byte(bytes[right]);
        if left_ok && right_ok {
            return true;
        }
    }
    false
}

pub(crate) fn has_conditional_expr(input: &str, style: SyntaxStyle) -> bool {
    if contains_keyword(input, "if") && contains_keyword(input, "else") {
        return true;
    }
    if style == SyntaxStyle::CStyle {
        let bytes = input.as_bytes();
        let mask = unquoted_mask(bytes);
        let mut has_q = false;
        for (i, &b) in bytes.iter().enumerate() {
            if !mask[i] {
                continue;
            }
            if b == b'?' {
                has_q = true;
            } else if b == b':' && has_q {
                let is_double = bytes[i - 1] == b':' || bytes.get(i + 1) == Some(&b':');
                if !is_double {
                    return true;
                }
            }
        }
    }
    false
}

pub(crate) fn strip_outer_parens(mut s: &str) -> &str {
    loop {
        s = s.trim();
        let bytes = s.as_bytes();
        if bytes.len() < 2 || bytes[0] != b'(' || bytes[bytes.len() - 1] != b')' {
            return s;
        }
        let mask = unquoted_mask(bytes);
        let mut depth = 0usize;
        let mut wraps_all = true;
        for (i, &b) in bytes.iter().enumerate() {
            if !mask[i] {
                continue;
            }
            if b == b'(' {
                depth += 1;
            } else if b == b')' {
                depth = depth.saturating_sub(1);
                if depth == 0 && i + 1 < bytes.len() {
                    wraps_all = false;
                    break;
                }
            }
        }
        if wraps_all {
            s = &s[1..s.len() - 1];
        } else {
            return s;
        }
    }
}

fn split_top_level<'a>(s: &'a str, op: &str, word_bounded: bool) -> Vec<&'a str> {
    let bytes = s.as_bytes();
    let op_b = op.as_bytes();
    let mask = unquoted_mask(bytes);
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if !mask[i] {
            i += 1;
            continue;
        }
        match bytes[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ if depth == 0 && bytes[i..].starts_with(op_b) => {
                let ok = if word_bounded {
                    let left_ok = i > 0 && !is_ident_byte(bytes[i - 1]);
                    let right = i + op_b.len();
                    let right_ok = right < bytes.len() && !is_ident_byte(bytes[right]);
                    left_ok && right_ok
                } else {
                    true
                };
                if ok {
                    parts.push(s[start..i].trim());
                    i += op_b.len();
                    start = i;
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }
    if parts.is_empty() {
        return vec![s];
    }
    parts.push(s[start..].trim());
    parts
}

fn find_top_level_eq_cmp(s: &str) -> Option<(usize, bool)> {
    let bytes = s.as_bytes();
    let mask = unquoted_mask(bytes);
    let mut depth = 0usize;
    for i in 0..bytes.len().saturating_sub(1) {
        if !mask[i] {
            continue;
        }
        match bytes[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b'=' if depth == 0 && bytes[i + 1] == b'=' => {
                let prev_eq = i > 0 && bytes[i - 1] == b'=';
                let next_eq = i + 2 < bytes.len() && bytes[i + 2] == b'=';
                if !prev_eq && !next_eq {
                    return Some((i, true));
                }
            }
            b'!' if depth == 0 && bytes[i + 1] == b'=' => {
                let next_eq = i + 2 < bytes.len() && bytes[i + 2] == b'=';
                if !next_eq {
                    return Some((i, false));
                }
            }
            _ => {}
        }
    }
    None
}

fn strip_python_not_prefix(s: &str) -> Option<&str> {
    let rest = s.strip_prefix("not")?;
    let first = rest.as_bytes().first().copied()?;
    if first.is_ascii_whitespace() || first == b'(' {
        Some(rest.trim())
    } else {
        None
    }
}

pub(crate) fn parse_bool_expr(input: &str, style: SyntaxStyle) -> BoolExpr {
    let s = strip_outer_parens(input);
    if s.is_empty() {
        return BoolExpr::Atom(String::new());
    }

    let or_parts = match style {
        SyntaxStyle::CStyle => split_top_level(s, "||", false),
        SyntaxStyle::PythonStyle => split_top_level(s, "or", true),
    };
    if or_parts.len() > 1 {
        return BoolExpr::Or(
            or_parts
                .into_iter()
                .map(|p| parse_bool_expr(p, style))
                .collect(),
        );
    }

    let and_parts = match style {
        SyntaxStyle::CStyle => split_top_level(s, "&&", false),
        SyntaxStyle::PythonStyle => split_top_level(s, "and", true),
    };
    if and_parts.len() > 1 {
        return BoolExpr::And(
            and_parts
                .into_iter()
                .map(|p| parse_bool_expr(p, style))
                .collect(),
        );
    }

    if style == SyntaxStyle::PythonStyle
        && let Some(rest) = strip_python_not_prefix(s)
        && !rest.is_empty()
    {
        return BoolExpr::Not(Box::new(parse_bool_expr(rest, style)));
    }

    if let Some((idx, eq)) = find_top_level_eq_cmp(s) {
        let lhs = strip_outer_parens(s[..idx].trim()).to_string();
        let rhs = strip_outer_parens(s[idx + 2..].trim()).to_string();
        return BoolExpr::Cmp { lhs, rhs, eq };
    }

    if style == SyntaxStyle::CStyle
        && let Some(rest) = s.strip_prefix('!')
        && !rest.starts_with('=')
    {
        let rest = rest.trim();
        if !rest.is_empty() {
            return BoolExpr::Not(Box::new(parse_bool_expr(rest, style)));
        }
    }

    BoolExpr::Atom(s.to_string())
}

fn simplify_and(xs: Vec<BoolExpr>) -> BoolExpr {
    let mut flat = Vec::new();
    for x in xs {
        match x {
            BoolExpr::False => return BoolExpr::False,
            BoolExpr::True => {}
            BoolExpr::And(inner) => flat.extend(inner),
            other => flat.push(other),
        }
    }
    match flat.len() {
        0 => BoolExpr::True,
        1 => flat.into_iter().next().unwrap(),
        _ => BoolExpr::And(flat),
    }
}

fn simplify_or(xs: Vec<BoolExpr>) -> BoolExpr {
    let mut flat = Vec::new();
    for x in xs {
        match x {
            BoolExpr::True => return BoolExpr::True,
            BoolExpr::False => {}
            BoolExpr::Or(inner) => flat.extend(inner),
            other => flat.push(other),
        }
    }
    match flat.len() {
        0 => BoolExpr::False,
        1 => flat.into_iter().next().unwrap(),
        _ => BoolExpr::Or(flat),
    }
}

pub(crate) fn combine_and(exprs: Vec<BoolExpr>) -> BoolExpr {
    simplify_and(exprs)
}

pub(crate) fn branch_combine(cond: BoolExpr, then_expr: BoolExpr, else_expr: BoolExpr) -> BoolExpr {
    BoolExpr::Or(vec![
        BoolExpr::And(vec![cond.clone(), then_expr]),
        BoolExpr::And(vec![BoolExpr::Not(Box::new(cond)), else_expr]),
    ])
}

pub(crate) fn to_nnf(expr: &BoolExpr, want_true: bool) -> BoolExpr {
    match expr {
        BoolExpr::True => {
            if want_true {
                BoolExpr::True
            } else {
                BoolExpr::False
            }
        }
        BoolExpr::False => {
            if want_true {
                BoolExpr::False
            } else {
                BoolExpr::True
            }
        }
        BoolExpr::Not(inner) => to_nnf(inner, !want_true),
        BoolExpr::And(xs) => {
            if want_true {
                simplify_and(xs.iter().map(|x| to_nnf(x, true)).collect())
            } else {
                simplify_or(xs.iter().map(|x| to_nnf(x, false)).collect())
            }
        }
        BoolExpr::Or(xs) => {
            if want_true {
                simplify_or(xs.iter().map(|x| to_nnf(x, true)).collect())
            } else {
                simplify_and(xs.iter().map(|x| to_nnf(x, false)).collect())
            }
        }
        BoolExpr::Cmp { lhs, rhs, eq } => BoolExpr::Cmp {
            lhs: lhs.clone(),
            rhs: rhs.clone(),
            eq: if want_true { *eq } else { !*eq },
        },
        BoolExpr::Atom(s) => {
            if want_true {
                BoolExpr::Atom(s.clone())
            } else {
                BoolExpr::Not(Box::new(BoolExpr::Atom(s.clone())))
            }
        }
    }
}

fn atom_key(atom: &RequiredAtom, canon: &dyn Fn(&str) -> String) -> String {
    match atom {
        RequiredAtom::Cmp { lhs, rhs, eq } => {
            let l = canon(lhs);
            let r = canon(rhs);
            let op = if *eq { "==" } else { "!=" };
            if l <= r {
                format!("{l}{op}{r}")
            } else {
                format!("{r}{op}{l}")
            }
        }
        RequiredAtom::Atom(s) => canon(s),
        RequiredAtom::NotAtom(s) => format!("!{}", canon(s)),
    }
}

pub(crate) fn is_self_comparison(lhs: &str, rhs: &str, canon: &dyn Fn(&str) -> String) -> bool {
    let l = canon(lhs);
    let r = canon(rhs);
    !l.is_empty() && l == r
}

fn required_atoms_nnf(nnf: &BoolExpr, canon: &dyn Fn(&str) -> String) -> Vec<RequiredAtom> {
    match nnf {
        BoolExpr::True | BoolExpr::False => Vec::new(),
        BoolExpr::Cmp { lhs, rhs, eq } => {
            if is_self_comparison(lhs, rhs, canon) {
                Vec::new()
            } else {
                vec![RequiredAtom::Cmp {
                    lhs: lhs.clone(),
                    rhs: rhs.clone(),
                    eq: *eq,
                }]
            }
        }
        BoolExpr::Atom(s) => {
            if s.is_empty() {
                Vec::new()
            } else {
                vec![RequiredAtom::Atom(s.clone())]
            }
        }
        BoolExpr::Not(inner) => match inner.as_ref() {
            BoolExpr::Atom(s) if !s.is_empty() => vec![RequiredAtom::NotAtom(s.clone())],
            _ => Vec::new(),
        },
        BoolExpr::And(xs) => {
            let mut out = Vec::new();
            let mut seen = BTreeSet::new();
            for x in xs {
                for a in required_atoms_nnf(x, canon) {
                    let k = atom_key(&a, canon);
                    if seen.insert(k) {
                        out.push(a);
                    }
                }
            }
            out
        }
        BoolExpr::Or(xs) => {
            if xs.is_empty() {
                return Vec::new();
            }
            let first = required_atoms_nnf(&xs[0], canon);
            if first.is_empty() {
                return Vec::new();
            }
            let rest_sets: Vec<BTreeSet<String>> = xs[1..]
                .iter()
                .map(|x| {
                    required_atoms_nnf(x, canon)
                        .into_iter()
                        .map(|a| atom_key(&a, canon))
                        .collect()
                })
                .collect();
            let mut out = Vec::new();
            let mut seen = BTreeSet::new();
            for a in first {
                let k = atom_key(&a, canon);
                if rest_sets.iter().all(|s| s.contains(&k)) && seen.insert(k) {
                    out.push(a);
                }
            }
            out
        }
    }
}

fn nnf_authorizes_caller(
    nnf: &BoolExpr,
    is_exact_sender: &dyn Fn(&str) -> bool,
    mentions_sender: &dyn Fn(&str) -> bool,
    canon: &dyn Fn(&str) -> String,
) -> bool {
    match nnf {
        BoolExpr::True => false,
        BoolExpr::False => true,
        BoolExpr::And(xs) => xs
            .iter()
            .any(|x| nnf_authorizes_caller(x, is_exact_sender, mentions_sender, canon)),
        BoolExpr::Or(xs) => {
            !xs.is_empty()
                && xs
                    .iter()
                    .all(|x| nnf_authorizes_caller(x, is_exact_sender, mentions_sender, canon))
        }
        BoolExpr::Cmp { lhs, rhs, eq: true } => {
            if is_self_comparison(lhs, rhs, canon) {
                return false;
            }
            mentions_sender(lhs) || mentions_sender(rhs)
        }
        BoolExpr::Cmp {
            lhs,
            rhs,
            eq: false,
        } => {
            if is_self_comparison(lhs, rhs, canon) {
                return false;
            }
            if is_exact_sender(lhs) || is_exact_sender(rhs) {
                return false;
            }
            mentions_sender(lhs) || mentions_sender(rhs)
        }
        BoolExpr::Atom(s) => mentions_sender(s),
        BoolExpr::Not(_) => false,
    }
}

fn contains_or(nnf: &BoolExpr) -> bool {
    match nnf {
        BoolExpr::Or(_) => true,
        BoolExpr::And(xs) => xs.iter().any(contains_or),
        _ => false,
    }
}

pub(crate) fn evaluate_bool_expr(
    expr: &BoolExpr,
    want_true: bool,
    is_exact_sender: &dyn Fn(&str) -> bool,
    mentions_sender: &dyn Fn(&str) -> bool,
    canon: &dyn Fn(&str) -> String,
) -> GuardEvalResult {
    let nnf = to_nnf(expr, want_true);
    let required = required_atoms_nnf(&nnf, canon);
    let authorizes_caller = nnf_authorizes_caller(&nnf, is_exact_sender, mentions_sender, canon);
    let has_leftover = contains_or(&nnf);
    GuardEvalResult {
        required,
        authorizes_caller,
        has_leftover,
    }
}

pub(crate) fn evaluate_guard(
    input: &str,
    style: SyntaxStyle,
    want_true: bool,
    is_exact_sender: &dyn Fn(&str) -> bool,
    mentions_sender: &dyn Fn(&str) -> bool,
    canon: &dyn Fn(&str) -> String,
) -> GuardEvalResult {
    let parsed = parse_bool_expr(input, style);
    evaluate_bool_expr(&parsed, want_true, is_exact_sender, mentions_sender, canon)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_s(s: &str) -> bool {
        let c = strip_outer_parens(s).trim();
        c == "msg.sender" || c == "s"
    }

    fn mentions_s(s: &str) -> bool {
        s.contains("msg.sender") || s == "s" || s.contains("s ") || s.contains(" s")
    }

    fn canon(s: &str) -> String {
        let c: String = strip_outer_parens(s)
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        if c == "msg.sender" || c == "s" {
            "__sender__".to_string()
        } else {
            c
        }
    }

    #[test]
    fn conditional_expr_detection() {
        assert!(has_conditional_expr("a ? b : c", SyntaxStyle::CStyle));
        assert!(!has_conditional_expr("a ? foo::bar", SyntaxStyle::CStyle));
        assert!(!has_conditional_expr("a == b", SyntaxStyle::CStyle));
        assert!(!has_conditional_expr("if a { b }", SyntaxStyle::CStyle));
        assert!(!has_conditional_expr("a else b", SyntaxStyle::CStyle));
        assert!(has_conditional_expr(r#""a" ? b : c"#, SyntaxStyle::CStyle));
        assert!(!has_conditional_expr(r#""a ? b : c""#, SyntaxStyle::CStyle));
        assert!(!has_conditional_expr(
            "\"a \\\" ? b : c \\\"\"",
            SyntaxStyle::CStyle
        ));
        assert!(has_conditional_expr(
            "if a { b } else { c }",
            SyntaxStyle::CStyle
        ));
        assert!(!has_conditional_expr(
            "if_flag && else_flag",
            SyntaxStyle::CStyle
        ));
        assert!(has_conditional_expr(
            "x if cond else y",
            SyntaxStyle::PythonStyle
        ));
        assert!(!has_conditional_expr("x == y", SyntaxStyle::PythonStyle));
        assert!(!has_conditional_expr(
            "'x if cond else y'",
            SyntaxStyle::PythonStyle
        ));
    }

    #[test]
    fn strip_parens_and_parse_precedence() {
        assert_eq!(strip_outer_parens("((a == b))"), "a == b");
        assert_eq!(strip_outer_parens("(a) && (b)"), "(a) && (b)");
        assert_eq!(strip_outer_parens(r#"(")")"#), r#"")""#);
        let e1 = parse_bool_expr("!(s != owner && open)", SyntaxStyle::CStyle);
        let r1 = evaluate_guard(
            "!(s != owner && open)",
            SyntaxStyle::CStyle,
            true,
            &is_s,
            &mentions_s,
            &canon,
        );
        assert!(!r1.authorizes_caller);
        assert!(r1.has_leftover);
        assert!(matches!(e1, BoolExpr::Not(_)));

        let r2 = evaluate_guard(
            "!(s != owner || open)",
            SyntaxStyle::CStyle,
            true,
            &is_s,
            &mentions_s,
            &canon,
        );
        assert!(r2.authorizes_caller);
        assert!(!r2.has_leftover);
        assert_eq!(r2.required.len(), 2);

        let r3 = evaluate_guard(
            "(owner == s && open) || (s == owner && !open)",
            SyntaxStyle::CStyle,
            true,
            &is_s,
            &mentions_s,
            &canon,
        );
        assert!(r3.authorizes_caller);
        assert!(r3.has_leftover);
        assert_eq!(r3.required.len(), 1);
        assert!(matches!(r3.required[0], RequiredAtom::Cmp { eq: true, .. }));
    }

    #[test]
    fn self_comparison_and_python_style() {
        let r_self = evaluate_guard(
            "msg.sender == s",
            SyntaxStyle::CStyle,
            true,
            &is_s,
            &mentions_s,
            &canon,
        );
        assert!(!r_self.authorizes_caller);
        assert!(r_self.required.is_empty());

        let r_neq_self = evaluate_guard(
            "s != s",
            SyntaxStyle::CStyle,
            true,
            &is_s,
            &mentions_s,
            &canon,
        );
        assert!(!r_neq_self.authorizes_caller);
        assert!(r_neq_self.required.is_empty());

        let r_py = evaluate_guard(
            "not (msg.sender != self.owner or self.paused)",
            SyntaxStyle::PythonStyle,
            true,
            &is_s,
            &mentions_s,
            &canon,
        );
        assert!(r_py.authorizes_caller);
        assert_eq!(r_py.required.len(), 2);

        let r_py_neg = evaluate_guard(
            "msg.sender != self.owner and not self.is_open",
            SyntaxStyle::PythonStyle,
            false,
            &is_s,
            &mentions_s,
            &canon,
        );
        assert!(!r_py_neg.authorizes_caller);
        assert!(r_py_neg.has_leftover);
    }

    #[test]
    fn demorgan_and_mapping_neq() {
        let r_map = evaluate_guard(
            "roles[msg.sender] != 0",
            SyntaxStyle::CStyle,
            true,
            &is_s,
            &mentions_s,
            &canon,
        );
        assert!(r_map.authorizes_caller);
        assert_eq!(r_map.required.len(), 1);

        let r_excl = evaluate_guard(
            "msg.sender != owner || msg.sender != admin",
            SyntaxStyle::CStyle,
            true,
            &is_s,
            &mentions_s,
            &canon,
        );
        assert!(!r_excl.authorizes_caller);
        assert!(r_excl.required.is_empty());

        let r_both = evaluate_guard(
            "msg.sender == owner || msg.sender == admin",
            SyntaxStyle::CStyle,
            true,
            &is_s,
            &mentions_s,
            &canon,
        );
        assert!(r_both.authorizes_caller);
        assert!(r_both.required.is_empty());

        let r_double = evaluate_guard(
            "!!(msg.sender == owner && x > 0)",
            SyntaxStyle::CStyle,
            true,
            &is_s,
            &mentions_s,
            &canon,
        );
        assert!(r_double.authorizes_caller);
        assert_eq!(r_double.required.len(), 2);

        let r_empty = evaluate_guard("", SyntaxStyle::CStyle, true, &is_s, &mentions_s, &canon);
        assert!(!r_empty.authorizes_caller);
        assert!(r_empty.required.is_empty());
    }

    #[test]
    fn branch_combine_and_bool_constants() {
        assert_eq!(to_nnf(&BoolExpr::True, true), BoolExpr::True);
        assert_eq!(to_nnf(&BoolExpr::True, false), BoolExpr::False);
        assert_eq!(to_nnf(&BoolExpr::False, true), BoolExpr::False);
        assert_eq!(to_nnf(&BoolExpr::False, false), BoolExpr::True);
        assert_eq!(combine_and(vec![]), BoolExpr::True);
        assert_eq!(
            combine_and(vec![BoolExpr::Atom("a".into())]),
            BoolExpr::Atom("a".into())
        );
        assert_eq!(
            combine_and(vec![BoolExpr::True, BoolExpr::False]),
            BoolExpr::False
        );

        let c_neq = parse_bool_expr("msg.sender != owner", SyntaxStyle::CStyle);
        let p_admin = parse_bool_expr("msg.sender == admin", SyntaxStyle::CStyle);
        let b1 = branch_combine(c_neq.clone(), p_admin.clone(), BoolExpr::True);
        let e1 = evaluate_bool_expr(&b1, true, &is_s, &mentions_s, &canon);
        assert!(e1.authorizes_caller);
        assert!(e1.required.is_empty());
        assert!(e1.has_leftover);

        let c_open = parse_bool_expr("open", SyntaxStyle::CStyle);
        let p_owner = parse_bool_expr("msg.sender == owner", SyntaxStyle::CStyle);
        let b2 = branch_combine(c_open.clone(), p_owner.clone(), p_admin);
        let e2 = evaluate_bool_expr(&b2, true, &is_s, &mentions_s, &canon);
        assert!(e2.authorizes_caller);
        assert!(e2.required.is_empty());

        let b3 = branch_combine(c_open.clone(), p_owner.clone(), p_owner.clone());
        let e3 = evaluate_bool_expr(&b3, true, &is_s, &mentions_s, &canon);
        assert!(e3.authorizes_caller);
        assert_eq!(e3.required.len(), 1);

        let b4 = branch_combine(p_owner, BoolExpr::True, BoolExpr::False);
        let e4 = evaluate_bool_expr(&b4, true, &is_s, &mentions_s, &canon);
        assert!(e4.authorizes_caller);
        assert_eq!(e4.required.len(), 1);
        assert!(!e4.has_leftover);

        let e_true = evaluate_bool_expr(&BoolExpr::True, true, &is_s, &mentions_s, &canon);
        assert!(!e_true.authorizes_caller);
        assert!(e_true.required.is_empty());
        let e_false = evaluate_bool_expr(&BoolExpr::False, true, &is_s, &mentions_s, &canon);
        assert!(e_false.authorizes_caller);
        assert!(e_false.required.is_empty());
    }
}
