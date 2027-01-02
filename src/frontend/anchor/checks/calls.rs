use super::*;

const ITERATOR: &str = "Iterator";
const CPI_CONTEXT: &str = "CpiContext";
const CHOSEN_BY: &str = "chosen by";
const ONLY_WHEN_PRESENT: &str = "only when the value is present";

fn iterator(item: Val) -> Val {
    Val::Struct {
        name: ITERATOR.to_string(),
        fields: BTreeMap::from([("item".to_string(), item)]),
    }
}

fn number_of(recv: &Val, blended: &Val, name: &str) -> Val {
    let number = Val::Opaque {
        text: blended.text(),
        mentions: mentions(recv),
        carries: Names::new(),
        may_need_a_signature: false,
        is_read_as_a_type: false,
    };
    let can_fail = matches!(name, "add_lamports" | "sub_lamports") || name.starts_with("try_");
    if can_fail {
        Val::fallible(number)
    } else {
        number
    }
}

fn only_those(items: Val, cond: Cond) -> Val {
    match items {
        Val::Struct { name, mut fields } => {
            fields.insert(CHOSEN_BY.to_string(), Val::Bool(cond));
            Val::Struct { name, fields }
        }
        other => other,
    }
}

fn choice(val: &Val) -> Option<&Cond> {
    match val {
        Val::Struct { fields, .. } => match fields.get(CHOSEN_BY) {
            Some(Val::Bool(cond)) => Some(cond),
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn iterated(val: &Val) -> Option<&Val> {
    match val {
        Val::Struct { name, fields } if name == ITERATOR => fields.get("item"),
        _ => None,
    }
}

fn is_cpi_context(val: &Val) -> bool {
    matches!(val, Val::Struct { name, .. } if name == CPI_CONTEXT)
}

fn generic_argument(path: &syn::Path) -> Option<String> {
    path.segments.iter().rev().find_map(|segment| {
        let syn::PathArguments::AngleBracketed(args) = &segment.arguments else {
            return None;
        };
        args.args.iter().find_map(|arg| match arg {
            syn::GenericArgument::Type(ty) => Some(super::super::type_name(ty)),
            _ => None,
        })
    })
}

fn is_deserializer(name: &str) -> bool {
    matches!(
        name,
        "unpack"
            | "unpack_unchecked"
            | "unpack_from_slice"
            | "try_deserialize"
            | "try_deserialize_unchecked"
            | "try_from_slice"
            | "try_from_slice_unchecked"
            | "deserialize"
            | "deserialize_reader"
            | "from_bytes"
            | "from_bytes_mut"
            | "try_from_bytes"
            | "try_from_bytes_mut"
            | "from_slice"
            | "try_from"
            | "try_from_unchecked"
            | "from_account_info"
            | "from_account_info_unchecked"
            | "from_account_view"
            | "safe_deserialize"
    )
}

fn is_inherent_to_accounts(name: &str) -> bool {
    matches!(
        name,
        "load"
            | "load_mut"
            | "load_init"
            | "key"
            | "to_account_info"
            | "to_account_infos"
            | "to_account_metas"
            | "as_ref"
            | "clone"
            | "reload"
            | "exit"
            | "close"
            | "set_inner"
            | "into_inner"
            | "try_borrow_data"
            | "try_borrow_mut_data"
            | "try_borrow_lamports"
            | "try_borrow_mut_lamports"
            | "lamports"
            | "data_len"
            | "data_is_empty"
    )
}

fn views_the_same_data(owner: Option<&str>, name: &str) -> bool {
    matches!(
        (owner, name),
        (Some("Ref" | "RefMut"), "map" | "clone")
            | (_, "cast_ref" | "cast_mut" | "cast_slice" | "cast_slice_mut")
    )
}

fn is_constructor(name: &str) -> bool {
    matches!(
        name,
        "new"
            | "default"
            | "from"
            | "into"
            | "get"
            | "from_str"
            | "with_capacity"
            | "new_from_array"
            | "new_unique"
            | "from_le_bytes"
            | "from_be_bytes"
            | "from_num"
            | "try_into"
            | "min"
            | "max"
            | "clone"
            | "to_string"
            | "new_readonly"
            | "minimum_balance"
    )
}

impl<'a> Machine<'_, 'a> {
    pub(super) fn call(
        &mut self,
        node: &syn::ExprCall,
        path: &mut Path,
        frame: &mut Frame,
    ) -> Option<Val> {
        let span = self.span(node, frame);
        let Expr::Path(func) = peel(&node.func) else {
            let callee = self.eval(&node.func, path, frame)?;
            let args = self.arguments(&node.args, path, frame)?;
            if let Val::Closure(at) = settled(callee) {
                return self.apply(at, args, path, frame);
            }
            self.note_values(
                format!("the call `{}` was not resolved", tokens_text(node)),
                span,
                &args,
            );
            let refs: Vec<&Val> = args.iter().collect();
            return Some(self.blend(tokens_text(node), &refs));
        };
        let mut segments = path_segments(&func.path);
        if let Some(q) = &func.qself {
            let name = segments.pop().unwrap_or_default();
            segments = vec![super::super::type_name(&q.ty), name];
        }
        if segments[0] == "Self"
            && let Some(ty) = &frame.impl_ty
        {
            segments[0] = ty.clone();
        }
        if let [only] = segments.as_slice()
            && let Some(Val::Closure(at)) = path.vars.get(only)
        {
            let at = *at;
            let args = self.arguments(&node.args, path, frame)?;
            return self.apply(at, args, path, frame);
        }
        let args = self.arguments(&node.args, path, frame)?;
        let name = segments.last().cloned().unwrap_or_default();
        let first = || args.first().cloned().unwrap_or(Val::Items(Vec::new()));
        match name.as_str() {
            "Ok" | "Some" => return Some(Val::success(first())),
            "Err" => return Some(Val::Failure),
            _ => {}
        }
        let full = self.resolver.imported_path(&segments, &frame.module);
        let owner = full.len().checked_sub(2).map(|at| full[at].clone());
        if name == "try_accounts" {
            let built = owner.as_deref().unwrap_or("of an unknown name");
            self.note(
                format!(
                    "it builds the accounts struct `{built}` itself; the checks that struct declares are not listed here"
                ),
                span.clone(),
                Names::new(),
                true,
            );
        }
        if let Some(owner) = &owner
            && is_type_name(owner)
        {
            if name == "new"
                && matches!(
                    owner.as_str(),
                    "Box" | "Rc" | "Arc" | "RefCell" | "Cell" | "Some"
                )
            {
                return Some(first());
            }
            if owner == CPI_CONTEXT && matches!(name.as_str(), "new" | "new_with_signer") {
                return Some(cpi_context(args, name == "new_with_signer"));
            }
            if owner == "Context" && name == "new" && args.len() >= 2 {
                return Some(Val::Struct {
                    name: owner.clone(),
                    fields: BTreeMap::from([
                        ("program_id".to_string(), args[0].clone()),
                        ("accounts".to_string(), args[1].clone()),
                    ]),
                });
            }
            if let Some(def) = self.resolver.method(owner, &name, &frame.file) {
                return self.enter(def, args, path, frame, &span);
            }
        }
        if let Some(address) = self.derived_address(&name, &args) {
            return Some(address);
        }
        if is_deserializer(&name)
            && let Some(val) = self.deserialized(&func.path, owner.as_deref(), &args, &span, frame)
        {
            return Some(val);
        }
        if views_the_same_data(owner.as_deref(), &name)
            && let Some(viewed) = args.first().cloned()
            && (matches!(owner.as_deref(), Some("Ref" | "RefMut"))
                || matches!(inner_value(&viewed), Val::Bytes { .. }))
        {
            return match args.get(1) {
                Some(Val::Closure(at)) => self.apply(*at, vec![viewed], path, frame),
                _ => Some(viewed),
            };
        }
        if name == "next_account_info"
            && let Some(item) = args.first().and_then(iterated)
        {
            return Some(Val::fallible(item.clone()));
        }
        if self.is_cpi(&name, &args) {
            return Some(self.cpi(&full, args, path, &span, frame));
        }
        if let Some(def) = self.resolver.function(
            &segments,
            frame.ctx_type.as_deref(),
            &frame.module,
            &frame.file,
            frame.key,
        ) {
            return self.enter(def, args, path, frame, &span);
        }
        if is_type_name(&name) {
            let fields = args
                .into_iter()
                .enumerate()
                .map(|(i, val)| (i.to_string(), val))
                .collect();
            return Some(Val::Struct { name, fields });
        }
        let refs: Vec<&Val> = args.iter().collect();
        let text = format!(
            "{}({})",
            segments.join("::"),
            args.iter().map(Val::text).collect::<Vec<_>>().join(", ")
        );
        let val = self.blend(text, &refs);
        let on_a_primitive = owner
            .as_deref()
            .is_some_and(|ty| is_key_type(Some(ty)) == Some(false));
        let harmless = is_constructor(&name)
            || on_a_primitive
            || matches!(name.as_str(), "drop" | "size_of" | "msg" | "sol_log")
            || full
                .first()
                .is_some_and(|root| matches!(root.as_str(), "std" | "core" | "alloc"))
            || full.iter().any(|s| {
                matches!(
                    s.as_str(),
                    "instruction" | "system_instruction" | "hash" | "keccak"
                )
            });
        if !harmless {
            self.note_values(
                self.resolver
                    .why_not_entered(&format!("`{}`", segments.join("::")), &name),
                span,
                &args,
            );
        }
        Some(val)
    }

    fn arguments(
        &mut self,
        args: &syn::punctuated::Punctuated<Expr, syn::Token![,]>,
        path: &mut Path,
        frame: &mut Frame,
    ) -> Option<Vec<Val>> {
        let mut out = Vec::new();
        for arg in args {
            out.push(self.eval(arg, path, frame)?);
        }
        Some(out)
    }

    fn derived_address(&self, name: &str, args: &[Val]) -> Option<Val> {
        let seeds = |val: &Val| match val {
            Val::Items(items) => clip(format!(
                "PDA of seeds [{}]",
                items.iter().map(Val::text).collect::<Vec<_>>().join(", ")
            )),
            other => format!("PDA of seeds {}", other.text()),
        };
        let accounts = |vals: &[Val]| vals.iter().flat_map(mentions).collect::<Names>();
        let of_program = |seeds: String| clip(seeds + &super::deriving_program(args.get(1)));
        match name {
            "find_program_address" | "try_find_program_address" | "derive_program_address" => {
                let first = args.first()?;
                let address = Val::Derived {
                    text: of_program(seeds(first)),
                    accounts: accounts(&args[..args.len().min(2)]),
                };
                let pair = Val::Items(vec![address, Val::opaque("bump")]);
                Some(if name.starts_with("try") {
                    Val::fallible(pair)
                } else {
                    pair
                })
            }
            "create_program_address" => Some(Val::fallible(Val::Derived {
                text: of_program(seeds(args.first()?)),
                accounts: accounts(&args[..args.len().min(2)]),
            })),
            "create_with_seed" => Some(Val::fallible(Val::Derived {
                text: format!(
                    "address derived from {}",
                    args.iter().map(Val::text).collect::<Vec<_>>().join(", ")
                ),
                accounts: accounts(args),
            })),
            "get_associated_token_address" | "get_associated_token_address_with_program_id" => {
                Some(Val::Derived {
                    text: clip(format!(
                        "associated token address of {}",
                        args.iter().map(Val::text).collect::<Vec<_>>().join(", ")
                    )),
                    accounts: accounts(args),
                })
            }
            _ => None,
        }
    }

    fn deserialized(
        &mut self,
        func: &syn::Path,
        owner: Option<&str>,
        args: &[Val],
        span: &Span,
        frame: &Frame,
    ) -> Option<Val> {
        let wrapper = matches!(
            owner,
            Some("Account" | "AccountLoader" | "InterfaceAccount" | "Program" | "Interface")
        );
        let account = args.iter().find_map(|arg| match inner_value(arg) {
            Val::Bytes { account, .. } => Some((account.clone(), false)),
            Val::Account { name, .. } => Some((name.clone(), true)),
            _ => None,
        });
        let Some((account, whole)) = account else {
            let undeclared = args.iter().map(inner_value).find(
                |arg| matches!(arg, Val::Opaque { text, .. } if super::holds_an_undeclared_account(text)),
            );
            return undeclared
                .filter(|_| wrapper)
                .map(|account| Val::fallible(account.clone().read_as_a_type(true)));
        };
        let generic = generic_argument(func);
        let ty = if wrapper {
            generic
        } else {
            owner.map(str::to_string).or(generic)
        };
        let mut when_ok = Facts::new();
        if whole
            && matches!(
                owner,
                Some("Account" | "AccountLoader" | "InterfaceAccount")
            )
            && !func
                .segments
                .last()
                .is_some_and(|s| s.ident.to_string().contains("unchecked"))
        {
            let fact = Fact::Property {
                account: account.clone(),
                kind: CheckKind::Type,
                text: format!(
                    "owned by the expected program, and deserialises as `{}`",
                    ty.as_deref().unwrap_or("its type")
                ),
            };
            when_ok.insert(fact, self.info(span.clone(), frame));
        }
        Some(Val::Success {
            value: Box::new(Val::Data {
                account,
                path: String::new(),
                ty,
            }),
            when_ok,
            certain: false,
            asked: None,
        })
        .map(|val| {
            let name = func.segments.last().map(|s| s.ident.to_string());
            if matches!(name.as_deref(), Some("from_bytes" | "from_bytes_mut")) {
                settled(val)
            } else {
                val
            }
        })
    }

    fn is_cpi(&self, name: &str, args: &[Val]) -> bool {
        matches!(
            name,
            "invoke"
                | "invoke_signed"
                | "invoke_unchecked"
                | "invoke_signed_unchecked"
                | "invoke_with_bounds"
        ) || args.iter().any(is_cpi_context)
    }

    fn cpi(
        &mut self,
        full: &[String],
        args: Vec<Val>,
        path: &mut Path,
        span: &Span,
        frame: &Frame,
    ) -> Val {
        let callee = full[full.len().saturating_sub(2)..].join("::");
        for account in args.iter().flat_map(|a| self.carries(a)).collect::<Names>() {
            self.passed_to.insert(PassedTo {
                account,
                callee: callee.clone(),
                span: span.clone(),
            });
        }
        let handed_over = accounts_handed_over(&args);
        self.calls
            .entry(span.clone())
            .and_modify(|earlier| {
                *earlier = earlier
                    .take()
                    .zip(handed_over.clone())
                    .map(|(a, b)| [a, b].concat());
            })
            .or_insert(handed_over);
        if let Some(Val::Struct { fields, .. }) = args.iter().find(|a| is_cpi_context(a))
            && let Some(Val::Struct {
                fields: accounts, ..
            }) = fields.get("accounts")
        {
            let signed_by_program = fields.contains_key("signer");
            for fact in callee_facts(full, accounts, signed_by_program) {
                let mut info = self.info(span.clone(), frame);
                info.at = EnforcedAt::CpiCallee;
                add(&mut path.facts, fact, info);
            }
        }
        Val::fallible(Val::opaque(format!("{callee}(..)")))
    }

    fn method_definition(&self, recv: &Val, name: &str, frame: &Frame) -> Option<(&'a FnDef, Val)> {
        let file = &frame.file;
        let find = |ty: &str| self.resolver.method(ty, name, file);
        let mut types: Vec<String> = Vec::new();
        match recv {
            Val::Accounts { prefix, ty } => {
                if let Some(def) = find(ty) {
                    return Some((def, recv.clone()));
                }
                let target = self.deref_target(ty, frame)?;
                let prefix = format!("{prefix}{target}.");
                let ty = self.nested.get(&prefix)?.clone();
                let inner = Val::Accounts { prefix, ty };
                return self.method_definition(&inner, name, frame);
            }
            Val::Account { name: account, raw } => {
                let param = self.accounts.get(account)?;
                let info = Val::Account {
                    name: account.clone(),
                    raw: true,
                };
                let wrapper = match param.kind {
                    _ if *raw => "AccountInfo",
                    AccountKind::Typed { .. } | AccountKind::TokenAccount { .. } => "Account",
                    AccountKind::Loader { .. } => "AccountLoader",
                    AccountKind::InterfaceAccount { .. } => "InterfaceAccount",
                    AccountKind::Signer => "Signer",
                    AccountKind::UncheckedAccount => "UncheckedAccount",
                    AccountKind::Program { .. } => "Program",
                    AccountKind::Interface { .. } => "Interface",
                    AccountKind::Sysvar { .. } => "Sysvar",
                    AccountKind::SystemAccount => "SystemAccount",
                    AccountKind::AccountInfo | AccountKind::Other { .. } => "AccountInfo",
                };
                if !*raw && let Some(def) = self.state_type(account).and_then(|ty| find(&ty)) {
                    return Some((def, recv.clone()));
                }
                if is_inherent_to_accounts(name) {
                    return None;
                }
                if let Some(def) = find(wrapper) {
                    return Some((def, recv.clone()));
                }
                if is_raw_kind(&param.kind)
                    && let Some(def) = find("AccountInfo")
                {
                    return Some((def, info));
                }
                if param.optional {
                    types.push("Option".to_string());
                }
            }
            Val::Data { ty: Some(ty), .. } => types.push(resolve_ty_string(ty)),
            Val::Key(_) | Val::Owner(_) | Val::Derived { .. } => types.push("Pubkey".to_string()),
            Val::Struct { name, .. } => types.push(name.clone()),
            Val::Success { .. } => types.push("Option".to_string()),
            _ => return None,
        }
        types.push("T".to_string());
        types
            .iter()
            .find_map(|ty| find(ty))
            .map(|def| (def, recv.clone()))
    }

    pub(super) fn method_call(
        &mut self,
        node: &syn::ExprMethodCall,
        path: &mut Path,
        frame: &mut Frame,
    ) -> Option<Val> {
        let name = node.method.to_string();
        let span = self.span(node, frame);
        let recv = self.eval(&node.receiver, path, frame)?;
        let args = self.arguments(&node.args, path, frame)?;
        if iterated(&recv).is_none()
            && !is_cpi_context(&recv)
            && let Some((def, me)) = self.method_definition(&recv, &name, frame)
        {
            let mut all = vec![me];
            all.extend(args);
            return self.enter(def, all, path, frame, &span);
        }
        if matches!(name.as_str(), "into" | "try_into")
            && let Some(turbofish) = &node.turbofish
            && !super::turbofish_preserves_key(turbofish)
            && super::key_type_of(inner_value(&recv)) == Some(true)
        {
            return Some(self.blend(format!("{}.{name}()", recv.text()), &[&recv]));
        }
        self.known_method(recv, &name, args, path, frame, span)
    }

    fn refused(&self, cond: &Cond, span: &Span, frame: &Frame) -> Option<Facts> {
        let asked = cond.yes.clone().unwrap_or_default();
        Some(super::refusal(
            &cond.text,
            &asked,
            self.info(span.clone(), frame),
        ))
    }

    fn closure_of(args: &[Val]) -> Option<usize> {
        args.iter().find_map(|a| match a {
            Val::Closure(at) => Some(*at),
            _ => None,
        })
    }

    fn known_method(
        &mut self,
        recv: Val,
        name: &str,
        args: Vec<Val>,
        path: &mut Path,
        frame: &mut Frame,
        span: Span,
    ) -> Option<Val> {
        let first = args.first().cloned();
        let blended = |me: &Self| {
            let mut refs = vec![&recv];
            refs.extend(args.iter());
            let list = args.iter().map(Val::text).collect::<Vec<_>>().join(", ");
            me.blend(format!("{}.{name}({list})", recv.text()), &refs)
        };
        match name {
            "to_account_info" | "as_account_info" | "to_unchecked_account" => {
                return Some(match recv {
                    Val::Account { name, .. } => Val::Account { name, raw: true },
                    Val::Data { account, path, .. } if path.is_empty() => Val::Account {
                        name: account,
                        raw: true,
                    },
                    other => other.read_as_a_type(false),
                });
            }
            "into" | "try_into" => return Some(recv.read_as_a_type(true)),
            "as_ref" | "as_mut" | "clone" | "cloned" | "copied" | "to_owned" | "borrow"
            | "borrow_mut" | "deref" | "deref_mut" | "by_ref" | "into_inner" | "as_deref"
            | "as_deref_mut" | "to_bytes" | "as_slice" | "as_mut_slice" | "to_vec" | "as_bytes"
            | "get_mut_ref" | "as_array" | "as_key_ref" => {
                return Some(recv);
            }
            "key" | "address" | "to_pubkey" => {
                return Some(match recv {
                    Val::Account { name, .. } => Val::Key(name),
                    Val::Data { account, path, .. } if path.is_empty() => Val::Key(account),
                    Val::Success {
                        value,
                        when_ok,
                        certain,
                        ..
                    } => Val::Success {
                        value: Box::new(self.known_method(*value, name, args, path, frame, span)?),
                        when_ok,
                        certain,
                        asked: None,
                    },
                    Val::Opaque { .. } => blended(self),
                    other => other,
                });
            }
            "load" | "load_mut" | "load_init" => {
                return Some(Val::fallible(match &recv {
                    Val::Account { name, .. } => Val::Data {
                        account: name.clone(),
                        path: String::new(),
                        ty: self.state_type(name),
                    },
                    _ => recv,
                }));
            }
            "try_borrow_data" | "try_borrow_mut_data" | "try_borrow" | "try_borrow_mut" => {
                return Some(Val::fallible(match recv {
                    Val::Account { name, .. } => bytes_of(&name),
                    other => other,
                }));
            }
            "borrow_data" | "borrow_mut_data" | "data" if matches!(recv, Val::Account { .. }) => {
                return Some(bytes_of(&recv.text()));
            }
            "try_borrow_lamports"
            | "try_borrow_mut_lamports"
            | "borrow_lamports"
            | "borrow_mut_lamports"
            | "lamports"
            | "get_lamports"
            | "add_lamports"
            | "sub_lamports"
            | "data_len"
            | "data_is_empty"
            | "is_writable"
            | "executable" => {
                return Some(number_of(&recv, &blended(self), name));
            }
            "len" | "is_empty" if matches!(inner_value(&recv), Val::Bytes { .. }) => {
                return Some(number_of(&recv, &blended(self), name));
            }
            "is_signer" => {
                if let Val::Account { name, .. } = &recv {
                    let val = self.signer_value(name, frame);
                    return Some(self.stamped(val, &span, frame));
                }
            }
            "signer_key" => {
                if let Val::Account { name, .. } = &recv {
                    let fact = Fact::Signer(name.clone());
                    return Some(Val::Success {
                        value: Box::new(Val::Key(name.clone())),
                        when_ok: Facts::from([(fact, self.info(span, frame))]),
                        certain: false,
                        asked: None,
                    });
                }
            }
            "owner" => {
                if let Val::Account { name, .. } = &recv {
                    return Some(Val::Owner(name.clone()));
                }
            }
            "is_some" | "is_ok" | "is_none" | "is_err" => {
                let asks = match name {
                    "is_none" => "is_some",
                    "is_err" => "is_ok",
                    same => same,
                };
                let text = match &recv {
                    Val::Success {
                        asked: Some(question),
                        ..
                    } => question.clone(),
                    _ => clip(format!("{}.{asks}()", recv.text())),
                };
                let cond = match recv {
                    Val::Success {
                        when_ok, certain, ..
                    } => {
                        let info = self.info(span, frame);
                        Cond {
                            no: (!certain).then(|| super::refusal(&text, &when_ok, info)),
                            yes: Some(when_ok),
                            text,
                        }
                    }
                    Val::Failure => Cond {
                        yes: None,
                        no: Some(Facts::new()),
                        text,
                    },
                    other => {
                        let fact = |text: String| Fact::Holds {
                            text,
                            mentions: mentions(&other),
                            carries: super::hidden_in(&other),
                            may_need_a_signature: super::hides_a_signature(&other),
                        };
                        let info = self.info(span, frame);
                        Cond {
                            yes: Some(Facts::from([(fact(text.clone()), info.clone())])),
                            no: Some(Facts::from([(fact(format!("!{text}")), info)])),
                            text,
                        }
                    }
                };
                return Some(Val::Bool(if matches!(name, "is_none" | "is_err") {
                    cond.negated()
                } else {
                    cond
                }));
            }
            "unwrap" | "expect" | "unwrap_unchecked" => {
                return self.unwrap_or_fail(recv, path, frame, false);
            }
            "ok_or" | "ok_or_else" | "map_err" | "context" | "with_context" | "ok"
            | "with_account_name" | "with_source" | "inspect_err" | "transpose" => {
                return Some(match recv {
                    Val::Success { .. } | Val::Failure => recv,
                    other => Val::fallible(other),
                });
            }
            "flatten" => {
                if let Val::Success {
                    value,
                    when_ok,
                    certain,
                    ..
                } = recv
                {
                    return Some(wrap(*value, when_ok, certain));
                }
            }
            "then" | "then_some" => {
                let cond = self.truth(recv, &span, frame);
                let Some(facts) = cond.yes else {
                    return Some(Val::Failure);
                };
                let value = match first {
                    Some(Val::Closure(at)) => {
                        let mut inside = path.clone();
                        self.apply(at, Vec::new(), &mut inside, frame)?
                    }
                    Some(val) => val,
                    None => Val::Items(Vec::new()),
                };
                return Some(Val::Success {
                    value: Box::new(value),
                    when_ok: facts,
                    certain: false,
                    asked: None,
                });
            }
            "eq" | "ne" if args.len() == 1 => {
                let other = first.unwrap_or(Val::Failure);
                let cond = self.compare(recv, other, false, &span, frame);
                return Some(Val::Bool(if name == "ne" { cond.negated() } else { cond }));
            }
            "contains" if args.len() == 1 => {
                let wanted = first.unwrap_or(Val::Failure);
                return Some(Val::Bool(match &recv {
                    Val::Items(items) if !items.is_empty() => {
                        let mut all = items
                            .iter()
                            .map(|item| {
                                self.compare(wanted.clone(), item.clone(), false, &span, frame)
                            })
                            .collect::<Vec<_>>()
                            .into_iter();
                        let start = all.next()?;
                        all.fold(start, Cond::or)
                    }
                    _ => {
                        let item = self.element(&recv);
                        let mut cond = self.compare(wanted, item, false, &span, frame);
                        cond.text = clip(format!("any({})", cond.text));
                        cond.no = self.refused(&cond, &span, frame);
                        cond
                    }
                }));
            }
            "iter" | "into_iter" | "iter_mut" | "drain" | "values" | "chunks" | "chunks_exact"
            | "windows" => {
                return Some(match &recv {
                    Val::Items(_) => recv,
                    _ if iterated(&recv).is_some() => recv,
                    _ => iterator(self.element(&recv)),
                });
            }
            "set_inner" => {
                if let (Val::Account { name, .. }, Some(val)) = (&recv, first) {
                    self.write(name.clone(), String::new(), val, path);
                    return Some(Val::Items(Vec::new()));
                }
            }
            "reload" => {
                if let Val::Account { name, .. } = &recv {
                    path.store.retain(|(account, _), _| account != name);
                    path.version = self.next_version();
                }
                return Some(Val::fallible(Val::Items(Vec::new())));
            }
            "with_signer" if is_cpi_context(&recv) => {
                return Some(with_field(recv, "signer", first));
            }
            "with_remaining_accounts" if is_cpi_context(&recv) => {
                return Some(with_field(recv, "remaining_accounts", first));
            }
            "invoke" | "invoke_signed" | "invoke_unchecked" | "invoke_signed_unchecked" => {
                let mut all = vec![recv];
                all.extend(args);
                let callee = vec![all[0].text(), name.to_string()];
                return Some(self.cpi(&callee, all, path, &span, frame));
            }
            _ => {}
        }
        if let Some(done) = self.higher_order(&recv, name, &args, path, frame, &span) {
            return done;
        }
        let val = blended(self);
        if super::super::method_is_safe(name)
            || matches!(
                name,
                "unwrap_or"
                    | "to_account_infos"
                    | "to_account_metas"
                    | "exit"
                    | "close"
                    | "minimum_balance"
                    | "serialize"
                    | "try_serialize"
                    | "pack"
                    | "is_exempt"
                    | "pow"
                    | "abs"
                    | "div_ceil"
                    | "min"
                    | "max"
                    | "clamp"
                    | "ln"
                    | "sqrt"
                    | "abs_diff"
                    | "swap"
                    | "fill"
                    | "copy_from_slice"
                    | "extend_from_slice"
                    | "as_ptr"
                    | "resize"
                    | "realloc"
                    | "assign"
                    | "take"
                    | "replace"
                    | "invalidate"
                    | "unsigned_abs"
                    | "signum"
                    | "rem_euclid"
                    | "leading_zeros"
                    | "log2"
                    | "append"
                    | "truncate"
                    | "clear"
                    | "last_mut"
                    | "first_mut"
                    | "split_at"
                    | "split_at_mut"
                    | "trim"
                    | "chars"
                    | "bytes"
                    | "bump"
                    | "wrapping_mul"
            )
        {
            return Some(val);
        }
        let mut all = vec![recv];
        all.extend(args);
        self.note_values(
            self.resolver
                .why_not_entered(&format!("method `{name}`"), name),
            span,
            &all,
        );
        Some(val)
    }

    pub(super) fn stamped(&self, val: Val, span: &Span, frame: &Frame) -> Val {
        let Val::Bool(mut cond) = val else { return val };
        for facts in [&mut cond.yes, &mut cond.no].into_iter().flatten() {
            for info in facts.values_mut() {
                *info = self.info(span.clone(), frame);
            }
        }
        Val::Bool(cond)
    }

    fn answer(
        &mut self,
        closure: usize,
        arg: Val,
        path: &mut Path,
        frame: &Frame,
        span: &Span,
    ) -> Cond {
        let mut inside = path.clone();
        match self.apply(closure, vec![arg], &mut inside, frame) {
            Some(val) => self.truth(val, span, frame),
            None => Cond::unknown("a closure that does not return".to_string()),
        }
    }

    fn higher_order(
        &mut self,
        recv: &Val,
        name: &str,
        args: &[Val],
        path: &mut Path,
        frame: &mut Frame,
        span: &Span,
    ) -> Option<Option<Val>> {
        let closure = Self::closure_of(args);
        let first = args.first().cloned();
        let item = iterated(recv).cloned();
        if let Val::Items(items) = recv
            && let Some(at) = closure
        {
            match name {
                "any" | "all" => {
                    let mut out = Cond::constant(name == "all");
                    for item in items.clone() {
                        let cond = self.answer(at, item, path, frame, span);
                        out = if name == "all" {
                            out.and(cond)
                        } else {
                            out.or(cond)
                        };
                    }
                    return Some(Some(Val::Bool(out)));
                }
                "map" => {
                    let mut out = Vec::new();
                    for item in items.clone() {
                        match self.apply(at, vec![item], path, frame) {
                            Some(val) => out.push(val),
                            None => return Some(None),
                        }
                    }
                    return Some(Some(Val::Items(out)));
                }
                "for_each" | "try_for_each" => {
                    for item in items.clone() {
                        let val = self.apply(at, vec![item], path, frame)?;
                        self.unwrap_or_fail(val, path, frame, true)?;
                    }
                    return Some(Some(Val::success(Val::Items(Vec::new()))));
                }
                _ => {}
            }
        }
        if let Some(item) = item {
            let chosen = choice(recv).cloned();
            let holds = chosen.as_ref().and_then(|cond| cond.yes.clone());
            let holds = holds.unwrap_or_default();
            let result = match (name, closure) {
                ("next" | "last" | "nth" | "peek" | "min" | "max", _) => Val::Success {
                    value: Box::new(item),
                    when_ok: holds,
                    certain: false,
                    asked: None,
                },
                ("filter", Some(at)) => {
                    let cond = self.answer(at, item.clone(), path, frame, span);
                    let cond = match chosen.clone() {
                        Some(earlier) => earlier.and(cond),
                        None => cond,
                    };
                    only_those(iterator(item), cond)
                }
                ("any", Some(at)) => {
                    let mut cond = self.answer(at, item, path, frame, span);
                    cond.yes = cond
                        .yes
                        .map(|facts| super::super::value::both(facts, holds));
                    cond.text = clip(format!("any({})", cond.text));
                    cond.no = self.refused(&cond, span, frame);
                    Val::Bool(cond)
                }
                ("all", Some(at)) => {
                    let mut cond = self.answer(at, item, path, frame, span);
                    cond.yes = cond
                        .yes
                        .map(|facts| under(facts, super::FOR_EVERY_ELEMENT, span));
                    cond.text = clip(format!("all({})", cond.text));
                    cond.no = self.refused(&cond, span, frame);
                    Val::Bool(cond)
                }
                ("find" | "position" | "rposition", Some(at)) => {
                    let cond = self.answer(at, item.clone(), path, frame, span);
                    let asked = Some(clip(format!("any({})", cond.text)));
                    Val::Success {
                        value: Box::new(if name == "find" {
                            item
                        } else {
                            Val::opaque("a position")
                        }),
                        when_ok: super::super::value::both(cond.yes.unwrap_or_default(), holds),
                        certain: false,
                        asked,
                    }
                }
                ("map", Some(at)) => {
                    let mut inside = path.clone();
                    match self.apply(at, vec![item.clone()], &mut inside, frame) {
                        Some(val) => iterator(val),
                        None => iterator(item),
                    }
                }
                ("for_each" | "try_for_each" | "filter_map" | "flat_map" | "fold", Some(at)) => {
                    let mut inside = path.clone();
                    let val = self.apply(at, vec![item.clone()], &mut inside, frame);
                    let mut new = inside.facts;
                    if let Some(Val::Success { when_ok, .. }) = val {
                        new = super::super::value::both(new, when_ok);
                    }
                    for (fact, info) in under(new, super::IN_A_LOOP, span) {
                        add(&mut path.facts, fact, info);
                    }
                    Val::fallible(iterator(item))
                }
                ("enumerate", _) => iterator(Val::Items(vec![Val::opaque("an index"), item])),
                ("zip", _) => {
                    let other = first
                        .as_ref()
                        .map_or_else(|| Val::opaque("an element"), |v| self.element(v));
                    iterator(Val::Items(vec![item, other]))
                }
                (
                    "rev" | "skip" | "take" | "peekable" | "step_by" | "chain" | "fuse"
                    | "skip_while" | "take_while",
                    _,
                ) => iterator(item),
                _ => {
                    let asked = Val::Bool(chosen.clone().unwrap_or(Cond::constant(true)));
                    let decided_by = Choice::made_by(super::facts_inside(&asked).into_iter());
                    let val = self.blend(format!("{}.{name}(..)", item.text()), &[&item]);
                    super::chosen_by(val, &decided_by)
                }
            };
            return Some(Some(match (choice(&result), chosen) {
                (None, Some(cond)) => only_those(result, cond),
                _ => result,
            }));
        }
        match (name, closure) {
            ("map", Some(at)) => Some(match recv.clone() {
                Val::Failure => Some(Val::Failure),
                Val::Success {
                    value,
                    when_ok,
                    certain,
                    ..
                } => {
                    let mut inside = path.clone();
                    self.apply(at, vec![*value], &mut inside, frame)
                        .map(|val| Val::Success {
                            value: Box::new(val),
                            when_ok,
                            certain,
                            asked: None,
                        })
                }
                other => self.apply(at, vec![other], path, frame),
            }),
            ("and_then", Some(at)) => Some(match recv.clone() {
                Val::Failure => Some(Val::Failure),
                Val::Success {
                    value,
                    when_ok,
                    certain,
                    ..
                } => {
                    let mut inside = path.clone();
                    self.apply(at, vec![*value], &mut inside, frame)
                        .map(|val| wrap(val, when_ok, certain))
                }
                other => self.apply(at, vec![other], path, frame),
            }),
            ("is_some_and" | "is_ok_and" | "map_or" | "is_none_or", Some(at)) => {
                let (absent_passes, absent_fails) = match name {
                    "map_or" => match first {
                        Some(Val::Bool(cond)) => (cond.yes.is_some(), cond.no.is_some()),
                        _ => {
                            let mut inside = path.clone();
                            let val =
                                self.apply(at, vec![settled(recv.clone())], &mut inside, frame)?;
                            return Some(Some(
                                self.join_vals("", vec![val, first.unwrap_or(Val::Failure)]),
                            ));
                        }
                    },
                    "is_none_or" => (true, false),
                    _ => (false, true),
                };
                let (value, given) = match recv.clone() {
                    Val::Success { value, when_ok, .. } => (*value, when_ok),
                    other => (other, Facts::new()),
                };
                let mut cond = self.answer(at, value, path, frame, span);
                if absent_passes {
                    let facts = cond.yes.unwrap_or_default();
                    cond.yes = Some(under(facts, ONLY_WHEN_PRESENT, span));
                } else {
                    cond.yes = cond.yes.map(|f| super::super::value::both(f, given));
                }
                if absent_fails {
                    cond.no = Some(Facts::new());
                }
                let when_absent = match (name, args) {
                    ("map_or", [default, ..]) => format!("{}, ", default.text()),
                    _ => String::new(),
                };
                let asked = format!("{}.{name}({when_absent}{})", recv.text(), cond.text);
                cond.text = clip(asked);
                Some(Some(Val::Bool(cond)))
            }
            ("unwrap_or_else", Some(at)) => {
                let mut inside = path.clone();
                let other = self.apply(at, vec![Val::opaque("an error")], &mut inside, frame);
                Some(Some(match (recv.clone(), other) {
                    (Val::Success { value, .. }, Some(other)) => {
                        self.join_vals("", vec![*value, other])
                    }
                    (_, Some(other)) => self.join_vals("", vec![recv.clone(), other]),
                    (val, None) => settled(val),
                }))
            }
            ("unwrap_or" | "unwrap_or_default", _) => {
                let other = first.unwrap_or_else(|| Val::opaque("the default value"));
                if let Val::Success { value, when_ok, .. } = recv
                    && let Val::Bool(answer) = &**value
                    && as_constant(&other) == Some(false)
                {
                    let yes = answer.yes.clone();
                    let mut cond = Cond {
                        yes: yes.map(|facts| super::super::value::both(facts, when_ok.clone())),
                        no: None,
                        text: clip(format!("any({})", answer.text)),
                    };
                    cond.no = self.refused(&cond, span, frame);
                    return Some(Some(Val::Bool(cond)));
                }
                Some(Some(match recv.clone() {
                    Val::Success { value, .. } => self.join_vals("", vec![*value, other]),
                    Val::Failure => other,
                    val => self.join_vals("", vec![val, other]),
                }))
            }
            ("or" | "or_else", _) => Some(Some(Val::fallible(settled(
                self.blend(format!("{}.{name}(..)", recv.text()), &[recv]),
            )))),
            ("first" | "last" | "get" | "get_mut" | "pop" | "next", _) => {
                let val = match (recv, &first) {
                    (Val::Items(items), None) => match name {
                        "first" => items.first().cloned(),
                        _ => items.last().cloned(),
                    }
                    .unwrap_or_else(|| self.element(recv)),
                    (Val::Bytes { .. }, at) => {
                        let at = at.as_ref().map_or(String::new(), Val::text);
                        part_of_bytes(recv, &format!(".{name}({at})"))
                    }
                    _ => self.element(recv),
                };
                Some(Some(Val::fallible(val)))
            }
            ("binary_search", None) => {
                let wanted = first?;
                let item = self.element(recv);
                let cond = self.compare(wanted, item, false, span, frame);
                Some(Some(Val::Success {
                    value: Box::new(Val::opaque("a position")),
                    when_ok: cond.yes.unwrap_or_default(),
                    certain: false,
                    asked: Some(clip(format!("any({})", cond.text))),
                }))
            }
            _ => None,
        }
    }
}

fn wrap(val: Val, when_ok: Facts, certain: bool) -> Val {
    match val {
        Val::Success {
            value,
            when_ok: inner,
            certain: sure,
            ..
        } => Val::Success {
            value,
            when_ok: super::super::value::both(when_ok, inner),
            certain: certain && sure,
            asked: None,
        },
        Val::Failure => Val::Failure,
        other => Val::Success {
            value: Box::new(other),
            when_ok,
            certain: false,
            asked: None,
        },
    }
}

fn cpi_context(args: Vec<Val>, signed: bool) -> Val {
    let names = ["program", "accounts", "signer"];
    let fields = names
        .iter()
        .zip(args)
        .filter(|(name, _)| signed || **name != "signer")
        .map(|(name, val)| (name.to_string(), val))
        .collect();
    Val::Struct {
        name: CPI_CONTEXT.to_string(),
        fields,
    }
}

fn with_field(val: Val, field: &str, value: Option<Val>) -> Val {
    let Val::Struct { name, mut fields } = val else {
        return val;
    };
    fields.insert(
        field.to_string(),
        value.unwrap_or_else(|| Val::opaque(field)),
    );
    Val::Struct { name, fields }
}

fn accounts_handed_over(args: &[Val]) -> super::HandedOver {
    let Some(Val::Struct { fields, .. }) = args.iter().find(|a| is_cpi_context(a)) else {
        return None;
    };
    let Some(Val::Struct {
        fields: accounts, ..
    }) = fields.get("accounts")
    else {
        return None;
    };
    let mut names: Vec<String> = accounts
        .values()
        .map(|val| match val {
            Val::Account { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect::<Option<_>>()?;
    if let Some(rest) = fields.get("remaining_accounts") {
        (rest.text() == super::ALL_REMAINING_ACCOUNTS).then_some(())?;
        names.push(super::EACH_REMAINING_ACCOUNT.to_string());
    }
    Some(names)
}

fn callee_facts(
    full: &[String],
    accounts: &BTreeMap<String, Val>,
    signed_by_program: bool,
) -> Vec<Fact> {
    let Some(name) = full.last() else {
        return Vec::new();
    };
    let has = |names: &[&str]| full.iter().any(|s| names.contains(&s.as_str()));
    let program = if has(&["token", "token_interface", "token_2022", "spl_token"]) {
        "spl_token"
    } else if has(&["system_program"]) {
        "system"
    } else {
        return Vec::new();
    };
    let callee = format!("{program}::{name}");
    let Some(contract) = crate::cpi_contracts::table()
        .contracts
        .iter()
        .find(|c| c.callee == callee || c.also.contains(&callee))
    else {
        return Vec::new();
    };
    let account_for = |role: &String| -> Option<String> {
        accounts.iter().find_map(|(field, val)| {
            (crate::cpi_contracts::role_of(contract, field) == *role)
                .then(|| match inner_value(val) {
                    Val::Account { name, .. } => Some(name.clone()),
                    _ => None,
                })
                .flatten()
        })
    };
    let mut out = Vec::new();
    for validation in &contract.validates {
        let named: Option<Vec<String>> = validation.between.iter().map(account_for).collect();
        let Some(named) = named else { continue };
        let signer = (!signed_by_program && validation.text.contains("signed"))
            .then(|| named.first().cloned())
            .flatten();
        if validation.kind == "relation" || validation.kind == "signer" && signer.is_some() {
            out.push(Fact::Callee {
                callee: contract.callee.clone(),
                text: validation.text.clone(),
                accounts: named.into_iter().collect(),
                signer,
            });
        }
    }
    out
}
