//! Keep this check independent of both native builds. Run it from the workspace root.
mod imports;
#[cfg(test)]
mod tests;

use std::{collections::BTreeSet, fs, path::Path, process::ExitCode};

// Peers have no dependency on each other. Main assembles the app.
const DESKTOP: &[&[&str]] = &[
    &["commands", "platform", "bench"],
    &["workspace"],
    &["core", "keys"],
    &["terminal"],
    &["mods"],
    &["cli", "window"],
    &["main"],
];

fn level(name: &str) -> Option<usize> {
    DESKTOP.iter().position(|layer| layer.contains(&name))
}

fn owner(file: &Path) -> &str {
    file.iter()
        .next()
        .unwrap()
        .to_str()
        .unwrap()
        .trim_end_matches(".rs")
}

fn desktop(file: &Path, targets: &mut BTreeSet<String>) {
    let owner = owner(file);
    let here = level(owner)
        .unwrap_or_else(|| panic!("assign {} a Desktop dependency layer", file.display()));
    targets.retain(|target| target != owner && level(target).is_some_and(|to| to >= here));
}

fn mod_boundaries(file: &Path, imports: &imports::Imports<'_>, errors: &mut Vec<String>) {
    let reads = file.starts_with("mods/snapshots");
    if (reads || file.starts_with("mods/host")) && imports.thread_local {
        errors.push(format!(
            "{} -> pass window or copy state at mount instead of declaring thread_local!",
            file.display()
        ));
    }
    if reads {
        for name in &imports.siblings {
            if matches!(
                name.as_str(),
                "host"
                    | "WindowHost"
                    | "CopyHandle"
                    | "requests"
                    | "Request"
                    | "WindowRequests"
                    | "request_channel"
                    | "set_shared"
                    | "*"
            ) {
                errors.push(format!(
                    "{} -> mods::{name} (snapshot readers cannot own or queue window effects)",
                    file.display()
                ));
            }
        }
    }
}

fn model(file: &Path, targets: &mut BTreeSet<String>) {
    match owner(file) {
        // Tree editing and layout reconciliation consume only the layout vocabulary.
        "layout" | "layout_sync" => targets.retain(|name| name != "layout" && name != owner(file)),
        // Restoring or publishing a document belongs to the caller of a model operation.
        "panes" | "activity" => {
            targets.retain(|name| matches!(name.as_str(), "mirror" | "layout_sync"))
        }
        _ => targets.clear(),
    }
}

fn shell(file: &Path, targets: &mut BTreeSet<String>) {
    let owner = owner(file);
    let spec = file.starts_with("view/spec") || file == Path::new("view/spec.rs");
    let mounting = file.starts_with("application/mount");
    let paints = owner == "materialize" || mounting || (owner == "view" && !spec);
    let inputs = owner == "host" || (owner == "application" && !mounting);
    let description = owner == "components" || spec;
    targets.retain(|target| match target.as_str() {
        "materialize" => !paints,
        "quickjs" | "ShellRuntime" | "typings" => inputs || description,
        "runtime" | "view" | "ScriptView" | "with_current" | "with_current_app" => inputs,
        "application" => description || owner == "host",
        _ => false,
    });
}

type Violations = fn(&Path, &mut BTreeSet<String>);

fn check(root: &Path, directory: &Path, violations: Violations, errors: &mut Vec<String>) {
    for entry in fs::read_dir(directory).unwrap_or_else(|e| panic!("{}: {e}", directory.display()))
    {
        let entry = entry.unwrap();
        let path = entry.path();
        let kind = entry.file_type().unwrap();
        if path.file_stem().is_some_and(|s| s == "tests") {
            continue;
        }
        if kind.is_dir() {
            check(root, &path, violations, errors);
            continue;
        }
        if !kind.is_file() || path.extension().is_none_or(|ext| ext != "rs") {
            continue;
        }

        let file = path.strip_prefix(root).unwrap();
        if file == Path::new("main.rs") || file == Path::new("lib.rs") {
            continue;
        }
        let depth = file.components().count() - usize::from(file.ends_with("mod.rs"));
        let source = fs::read_to_string(&path).unwrap();
        let references = imports::inspect(&source, depth, owner(file))
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        if root == Path::new("src") {
            mod_boundaries(file, &references, errors);
        }
        let mut modules = references.root;
        if modules.contains("*") {
            errors.push(format!("{} -> ambiguous crate root import", path.display()));
        }
        violations(file, &mut modules);
        for target in modules {
            errors.push(format!("{} -> {target}", path.display()));
        }
    }
}

fn main() -> ExitCode {
    let mut errors = Vec::new();
    for (root, violations) in [
        ("src", desktop as Violations),
        ("crates/herdr-model/src", model),
        ("crates/herdr-shell/src", shell),
    ] {
        let root = Path::new(root);
        check(root, root, violations, &mut errors);
    }
    if errors.is_empty() {
        return ExitCode::SUCCESS;
    }
    errors.sort();
    eprintln!(
        "Pass the required data or callback from the caller.\n{}",
        errors.join("\n")
    );
    ExitCode::FAILURE
}
