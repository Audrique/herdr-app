//! A named import at the crate root exposes its module to every descendant.
use std::collections::{BTreeMap, BTreeSet};
use syn::{Ident, Item, UseTree, ext::IdentExt as _};

pub(super) fn each(tree: &UseTree, mut visit: impl FnMut(&[&Ident], Option<&Ident>)) {
    fn walk<'a>(
        tree: &'a UseTree,
        prefix: &mut Vec<&'a Ident>,
        visit: &mut impl FnMut(&[&Ident], Option<&Ident>),
    ) {
        let (ident, binding) = match tree {
            UseTree::Group(group) => {
                for item in &group.items {
                    walk(item, prefix, visit);
                }
                return;
            }
            UseTree::Path(path) => {
                prefix.push(&path.ident);
                walk(&path.tree, prefix, visit);
                prefix.pop();
                return;
            }
            UseTree::Glob(_) => return visit(prefix, None),
            UseTree::Name(name) if name.ident == "self" => {
                return visit(prefix, prefix.last().copied());
            }
            UseTree::Name(name) => (&name.ident, &name.ident),
            UseTree::Rename(name) => (&name.ident, &name.rename),
        };
        prefix.push(ident);
        visit(prefix, Some(binding));
        prefix.pop();
    }
    walk(tree, &mut Vec::new(), &mut visit);
}

// Keep every owner when different platform branches use the same local name.
#[derive(Default)]
pub(super) struct Root(BTreeMap<String, BTreeSet<String>>);

impl Root {
    pub fn parse(source: &str) -> syn::Result<Self> {
        let syntax = syn::parse_file(source)?;
        let mut root = Self::default();
        for item in &syntax.items {
            let Item::Use(import) = item else { continue };
            each(&import.tree, |path, binding| {
                let Some(binding) = binding else { return };
                let Some(owner) = path.iter().copied().find(|&i| i != "self" && i != "crate")
                else {
                    return;
                };
                if binding != "_" && binding != owner {
                    root.0
                        .entry(binding.unraw().to_string())
                        .or_default()
                        .insert(owner.unraw().to_string());
                }
            });
        }
        Ok(root)
    }

    pub fn resolve(&self, mut names: BTreeSet<String>) -> BTreeSet<String> {
        let mut owners = BTreeSet::new();
        let mut expanded = BTreeSet::new();
        while let Some(name) = names.pop_first() {
            if let Some(modules) = self.0.get(&name) {
                if expanded.insert(name) {
                    names.extend(modules.iter().cloned());
                }
            } else {
                owners.insert(name);
            }
        }
        owners
    }
}
