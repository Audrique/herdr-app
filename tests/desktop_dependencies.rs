//! Check Desktop imports even in platform code the current compiler skips.
use std::{collections::BTreeSet, fs, path::Path};
use syn::{
    Ident, ItemMod, UseTree,
    visit::{self, Visit},
};

// Peers have no dependency on each other. Main assembles the app.
const LAYERS: &[&[&str]] = &[
    &["commands", "platform", "bench"],
    &["workspace"],
    &["core", "keys"],
    &["terminal"],
    &["mods"],
    &["cli", "window"],
    &["main"],
];

fn level(name: &str) -> Option<usize> {
    LAYERS.iter().position(|layer| layer.contains(&name))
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
                ident.to_string()
            });
            None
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

fn check(path: &Path, errors: &mut Vec<String>) {
    if path.file_stem().is_some_and(|s| s == "tests") {
        return;
    }
    if path.is_dir() {
        for entry in fs::read_dir(path).unwrap() {
            check(&entry.unwrap().path(), errors);
        }
        return;
    }
    if path.extension().is_none_or(|ext| ext != "rs") {
        return;
    }
    let file = path.strip_prefix("src").unwrap();
    let owner = file
        .iter()
        .next()
        .unwrap()
        .to_str()
        .unwrap()
        .trim_end_matches(".rs");
    let layer = level(owner).unwrap_or_else(|| panic!("assign {owner} a Desktop dependency layer"));
    if owner == "main" {
        return;
    }
    let source = fs::read_to_string(path).unwrap();
    let syntax = syn::parse_file(&source).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut imports = Imports {
        depth: file.components().count() - usize::from(file.ends_with("mod.rs")),
        ..Default::default()
    };
    imports.visit_file(&syntax);
    for dependency in imports.modules {
        if dependency == "*"
            || (dependency != owner && level(&dependency).is_some_and(|to| to >= layer))
        {
            errors.push(format!("{} -> {dependency}", path.display()));
        }
    }
}

#[test]
fn desktop_dependencies_point_inward() {
    let mut errors = Vec::new();
    check(Path::new("src"), &mut errors);
    errors.sort();
    assert!(
        errors.is_empty(),
        "Pass the required data or callback from the caller.\n{}",
        errors.join("\n")
    );
}

#[test]
fn the_checker_follows_nested_imports_and_inactive_targets() {
    let source = r#"
        #[cfg(windows)]
        use crate::{mods as host, workspace::settings};
        mod inner { use super::super::keys::Key; }
        type Core = crate::core::Core;
        const EXAMPLE: &str = "crate::window::AppWindow";
        #[cfg(test)] mod tests { use crate::terminal::*; }
    "#;
    let mut imports = Imports {
        depth: 1,
        ..Default::default()
    };
    imports.visit_file(&syn::parse_file(source).unwrap());
    assert_eq!(
        imports.modules,
        BTreeSet::from(["core", "keys", "mods", "workspace"].map(String::from))
    );
}
