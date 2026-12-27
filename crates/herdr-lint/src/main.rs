//! Keep this check independent of both native builds. Run it from the workspace root.
mod bindings;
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

fn desktop_boundaries(file: &Path, imports: &imports::Imports<'_>, errors: &mut Vec<String>) {
    let module = file.with_extension("");
    let reads = module.starts_with("mods/snapshots");
    if (reads || module.starts_with("mods/host") || module.starts_with("keys"))
        && imports.thread_local
    {
        errors.push(format!(
            "{} -> inject the owning app, window or copy state instead of declaring thread_local!",
            file.display()
        ));
    }
    if module.starts_with("keys") {
        for name in &imports.locked_statics {
            errors.push(format!(
                "{} -> store {name} with the app or window that owns its shortcuts",
                file.display()
            ));
        }
    }
    for name in &imports.siblings {
        let target = name.as_str();
        let reason = if reads
            && matches!(
                target,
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
            "snapshot readers cannot own or queue window effects"
        } else if (module.starts_with("keys/bindings") && !matches!(target, "bindings" | "Listing"))
            || (module.starts_with("keys/client")
                && !matches!(target, "client" | "bindings" | "Listing"))
        {
            "keep shortcut parsing independent of installation, combine maps in keys/mod.rs"
        } else {
            continue;
        };
        errors.push(format!(
            "{} -> {}::{name} ({reason})",
            file.display(),
            owner(file)
        ));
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
    let module = file.with_extension("");
    let spec = module.starts_with("view/spec");
    let mounting = module.starts_with("application/mount");
    let paints = owner == "materialize" || mounting || (owner == "view" && !spec);
    let inputs = owner == "host" || (owner == "application" && !mounting);
    let description = owner == "components" || spec;
    targets.retain(|target| match target.as_str() {
        "materialize" => !paints,
        "quickjs" | "typings" => inputs || description,
        "runtime" | "view" => inputs,
        "application" => description || owner == "host",
        _ => false,
    });
}

type Violations = fn(&Path, &mut BTreeSet<String>);

fn check(
    root: &Path,
    directory: &Path,
    bindings: &bindings::Root,
    violations: Violations,
    errors: &mut Vec<String>,
) {
    for entry in fs::read_dir(directory).unwrap_or_else(|e| panic!("{}: {e}", directory.display()))
    {
        let entry = entry.unwrap();
        let path = entry.path();
        let kind = entry.file_type().unwrap();
        if path.file_stem().is_some_and(|s| s == "tests") {
            continue;
        }
        if kind.is_dir() {
            check(root, &path, bindings, violations, errors);
            continue;
        }
        if !kind.is_file() || path.extension().is_none_or(|ext| ext != "rs") {
            continue;
        }

        let file = path.strip_prefix(root).unwrap();
        if file == Path::new("main.rs") || file == Path::new("lib.rs") {
            continue;
        }
        let source = fs::read_to_string(&path).unwrap();
        let references =
            imports::inspect(&source, file).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        if root == Path::new("src") {
            desktop_boundaries(file, &references, errors);
        }
        let mut modules = bindings.resolve(references.root);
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
    for (entry, violations) in [
        ("src/main.rs", desktop as Violations),
        ("crates/herdr-model/src/lib.rs", model),
        ("crates/herdr-shell/src/lib.rs", shell),
    ] {
        let root = Path::new(entry).parent().unwrap();
        let bindings = bindings::Root::parse(&fs::read_to_string(entry).unwrap())
            .unwrap_or_else(|e| panic!("{entry}: {e}"));
        check(root, root, &bindings, violations, &mut errors);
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
