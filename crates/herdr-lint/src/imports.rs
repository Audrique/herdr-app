//! Inspect rooted imports and qualified names in every target, including inactive cfg branches.
use std::{collections::BTreeSet, path::Path};
use syn::{
    Ident, ItemMod,
    ext::IdentExt as _,
    visit::{self, Visit},
};

pub(super) fn inspect<'a>(source: &str, file: &'a Path) -> syn::Result<Imports<'a>> {
    let syntax = syn::parse_file(source)?;
    let mut imports = Imports {
        depth: file.components().count() - usize::from(file.ends_with("mod.rs")),
        owner: super::owner(file),
        ..Default::default()
    };
    imports.visit_file(&syntax);
    Ok(imports)
}

#[derive(Default)]
pub(super) struct Imports<'a> {
    depth: usize,
    owner: &'a str,
    pub root: BTreeSet<String>,
    pub siblings: BTreeSet<String>,
    pub thread_local: bool,
    pub locked_statics: BTreeSet<String>,
}

impl Imports<'_> {
    // Follow only paths rooted at the crate, including super:: chains.
    fn segment(&mut self, depth: usize, ident: &Ident) -> Option<usize> {
        if depth == 0 {
            self.root.insert(if ident == "self" {
                "*".into()
            } else {
                ident.unraw().to_string()
            });
            // Continue one level inside our own top-level module.
            (ident.unraw() == self.owner).then_some(1)
        } else if ident == "self" {
            Some(depth)
        } else if ident == "crate" {
            Some(0)
        } else if ident == "super" {
            Some(depth - 1)
        } else {
            if depth == 1 {
                self.siblings.insert(ident.unraw().to_string());
            }
            None
        }
    }

    fn follow<'a>(&mut self, segments: impl IntoIterator<Item = &'a Ident>) -> Option<usize> {
        segments
            .into_iter()
            .try_fold(self.depth, |depth, segment| self.segment(depth, segment))
    }

    fn wildcard(&mut self, depth: usize) {
        match depth {
            0 => {
                self.root.insert("*".into());
            }
            1 => {
                self.siblings.insert("*".into());
            }
            _ => {}
        }
    }
}

impl<'ast> Visit<'ast> for Imports<'_> {
    fn visit_item_mod(&mut self, item: &'ast ItemMod) {
        if item
            .attrs
            .iter()
            .any(|a| a.path().is_ident("cfg") && a.parse_args::<Ident>().is_ok_and(|i| i == "test"))
        {
            return;
        }
        self.depth += 1;
        visit::visit_item_mod(self, item);
        self.depth -= 1;
    }

    fn visit_item_static(&mut self, item: &'ast syn::ItemStatic) {
        if let syn::Type::Path(ty) = item.ty.as_ref()
            && ty.path.segments.last().is_some_and(|p| {
                matches!(
                    p.ident.unraw().to_string().as_str(),
                    "RwLock" | "Mutex" | "OnceLock" | "LazyLock"
                )
            })
        {
            self.locked_statics.insert(item.ident.unraw().to_string());
        }
        visit::visit_item_static(self, item);
    }

    fn visit_item_use(&mut self, import: &'ast syn::ItemUse) {
        super::bindings::each(&import.tree, |path, _| {
            if let Some(depth) = self.follow(path.iter().copied()) {
                self.wildcard(depth);
            }
        });
    }

    // Common calls such as format! and vec! take expression lists. Custom
    // macro grammars and generated code need compiler support to resolve.
    fn visit_macro(&mut self, invocation: &'ast syn::Macro) {
        use syn::{Expr, Token, punctuated::Punctuated};
        self.thread_local |= invocation
            .path
            .segments
            .last()
            .is_some_and(|p| p.ident.unraw() == "thread_local");
        visit::visit_macro(self, invocation);
        if let Ok(args) =
            invocation.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated)
        {
            for arg in &args {
                self.visit_expr(arg);
            }
        }
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        self.follow(path.segments.iter().map(|segment| &segment.ident));
        visit::visit_path(self, path);
    }
}
