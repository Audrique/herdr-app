//! Inspect rooted imports and qualified names in every target, including inactive cfg branches.
use std::collections::BTreeSet;
use syn::{
    Ident, ItemMod, UseTree,
    ext::IdentExt as _,
    visit::{self, Visit},
};

pub(super) fn inspect<'a>(source: &str, depth: usize, owner: &'a str) -> syn::Result<Imports<'a>> {
    let syntax = syn::parse_file(source)?;
    let mut imports = Imports {
        depth,
        owner,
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

    fn imports(&mut self, depth: usize, tree: &UseTree) {
        match tree {
            UseTree::Group(group) => {
                for item in &group.items {
                    self.imports(depth, item);
                }
            }
            UseTree::Path(path) => {
                if let Some(depth) = self.segment(depth, &path.ident) {
                    self.imports(depth, &path.tree);
                }
            }
            UseTree::Name(name) => {
                if let Some(depth) = self.segment(depth, &name.ident) {
                    self.wildcard(depth);
                }
            }
            UseTree::Rename(name) => {
                if let Some(depth) = self.segment(depth, &name.ident) {
                    self.wildcard(depth);
                }
            }
            UseTree::Glob(_) => self.wildcard(depth),
        }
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
        self.imports(self.depth, &import.tree);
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
        let mut depth = self.depth;
        for segment in &path.segments {
            let Some(next) = self.segment(depth, &segment.ident) else {
                break;
            };
            depth = next;
        }
        visit::visit_path(self, path);
    }
}
