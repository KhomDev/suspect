use std::collections::BTreeSet;

use proc_macro2::{TokenStream, TokenTree};
use syn::spanned::Spanned;
use syn::{Attribute, Item, ItemMacro, ItemMod};

use super::{has_attr_path, span_of};
use crate::frontend::syntax::macro_name;
use crate::ir::Unknown;

const NAMES_IN_A_PROGRAM: [&str; 4] = ["program", "Accounts", "Context", "account"];

pub(super) struct Files {
    read: BTreeSet<String>,
}

struct Place<'a> {
    file: &'a str,
    inline_modules: Vec<String>,
    in_program: bool,
}

impl Files {
    pub(super) fn new(files: &[(String, String)]) -> Self {
        Files {
            read: files.iter().map(|(path, _)| with_slashes(path)).collect(),
        }
    }

    pub(super) fn not_read_from(&self, file: &str, items: &[Item]) -> Vec<Unknown> {
        let mut out = Vec::new();
        let place = Place {
            file,
            inline_modules: Vec::new(),
            in_program: false,
        };
        self.collect(items, &place, &mut out);
        out
    }

    fn collect(&self, items: &[Item], place: &Place, out: &mut Vec<Unknown>) {
        for item in items {
            match item {
                Item::Mod(module) if is_for_tests(&module.attrs) => {}
                Item::Mod(module) => match &module.content {
                    Some((_, inside)) => {
                        let mut inline_modules = place.inline_modules.clone();
                        inline_modules.push(module.ident.to_string());
                        let inner = Place {
                            file: place.file,
                            inline_modules,
                            in_program: place.in_program || has_attr_path(&module.attrs, "program"),
                        };
                        self.collect(inside, &inner, out);
                    }
                    None if self.has_the_file_of(module, place) => {}
                    None => out.push(Unknown::at(
                        format!("the file of module `{}` was not found", module.ident),
                        span_of(place.file, module.span(), module.span()),
                    )),
                },
                Item::Macro(call) if may_declare_a_program(call, place) => {
                    out.push(Unknown::at(
                        format!(
                            "macro `{}!` is not expanded; it may declare instructions or accounts",
                            macro_name(&call.mac)
                        ),
                        span_of(place.file, call.span(), call.span()),
                    ));
                }
                _ => {}
            }
        }
    }

    fn has_the_file_of(&self, module: &ItemMod, place: &Place) -> bool {
        if has_attr_path(&module.attrs, "path") {
            return true;
        }
        let file = with_slashes(place.file);
        let (folder, name) = file.rsplit_once('/').unwrap_or(("", &file));
        let own_folder = name.strip_suffix(".rs").unwrap_or(name);
        [None, Some(own_folder)].into_iter().any(|own| {
            let mut parts: Vec<&str> = Vec::new();
            parts.extend((!folder.is_empty()).then_some(folder));
            parts.extend(own);
            parts.extend(place.inline_modules.iter().map(String::as_str));
            let module = module.ident.to_string();
            parts.push(module.trim_start_matches("r#"));
            let stem = parts.join("/");
            self.read.contains(&format!("{stem}.rs"))
                || self.read.contains(&format!("{stem}/mod.rs"))
        })
    }
}

fn may_declare_a_program(call: &ItemMacro, place: &Place) -> bool {
    let is_a_definition = call.ident.is_some();
    let names_the_program = macro_name(&call.mac) == "declare_id";
    !is_a_definition
        && !names_the_program
        && (place.in_program || names_a_part_of_a_program(call.mac.tokens.clone()))
}

fn names_a_part_of_a_program(tokens: TokenStream) -> bool {
    tokens.into_iter().any(|token| match token {
        TokenTree::Group(group) => names_a_part_of_a_program(group.stream()),
        TokenTree::Ident(name) => NAMES_IN_A_PROGRAM.iter().any(|part| name == part),
        TokenTree::Punct(_) | TokenTree::Literal(_) => false,
    })
}

fn is_for_tests(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("cfg")
            && attr
                .parse_args::<syn::Path>()
                .is_ok_and(|setting| setting.is_ident("test"))
    })
}

fn with_slashes(path: &str) -> String {
    path.replace('\\', "/")
}
