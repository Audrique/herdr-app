//! Inspect rooted imports and qualified names in every target, including inactive cfg branches.
use std::collections::BTreeSet;
use syn::{
    Ident, ItemMod, UseTree,
    ext::IdentExt as _,
    visit::{self, Visit},
};

pub(super) fn modules(source: &str, depth: usize) -> syn::Result<BTreeSet<String>> {
    let syntax = syn::parse_file(source)?;
    let mut imports = Imports {
        depth,
        ..Default::default()
    };
    imports.visit_file(&syntax);
    Ok(imports.modules)
}

#[derive(Default)]
struct Imports {
    depth: usize,
    modules: BTreeSet<String>,
}

impl Imports {
    // Follow only paths rooted at the crate, including super:: chains.
    fn segment(&mut self, depth: usize, ident: &Ident) -> Option<usize> {
        if depth == 0 {
            self.modules.insert(if ident == "self" {
                "*".into()
            } else {
                ident.unraw().to_string()
            });
            None
        } else if ident == "self" {
            Some(depth)
        } else if ident == "crate" {
            Some(0)
        } else if ident == "super" {
            Some(depth - 1)
        } else {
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
                self.segment(depth, &name.ident);
            }
            UseTree::Rename(name) => {
                if self.segment(depth, &name.ident) == Some(0) {
                    self.modules.insert("*".into());
                }
            }
            UseTree::Glob(_) if depth == 0 => {
                self.modules.insert("*".into());
            }
            UseTree::Glob(_) => {}
        }
    }
}

impl<'ast> Visit<'ast> for Imports {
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

    fn visit_item_use(&mut self, import: &'ast syn::ItemUse) {
        self.imports(self.depth, &import.tree);
    }

    // Common calls such as format! and vec! take expression lists. Custom
    // macro grammars and generated code need compiler support to resolve.
    fn visit_macro(&mut self, invocation: &'ast syn::Macro) {
        use syn::{Expr, Token, punctuated::Punctuated};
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
