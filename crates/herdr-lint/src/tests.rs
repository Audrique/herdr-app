use super::*;

#[test]
fn the_checker_follows_nested_imports_and_inactive_targets() {
    let source = r#"
        #[cfg(windows)]
        use crate::{mods as host, workspace::settings};
        mod inner { use self::super::super::r#keys::Key; }
        fn message() { format!("{}", crate::bench::count()); }
        type Core = crate::core::Core;
        const EXAMPLE: &str = "crate::window::AppWindow";
        #[cfg(test)] mod tests { use crate::terminal::*; }
    "#;
    assert_eq!(
        imports::modules(source, 1).unwrap(),
        BTreeSet::from(["bench", "core", "keys", "mods", "workspace"].map(String::from))
    );
}

#[test]
fn desktop_peers_and_lower_layers_cannot_depend_on_their_callers() {
    let mut targets = BTreeSet::from(["core", "mods", "terminal", "window"].map(String::from));
    desktop(Path::new("terminal/mod.rs"), &mut targets);
    assert_eq!(
        targets,
        BTreeSet::from(["mods", "window"].map(String::from))
    );
    desktop(Path::new("cli/mod.rs"), &mut targets);
    assert_eq!(targets, BTreeSet::from(["window".into()]));
}

#[test]
fn only_native_views_can_replay_script_descriptions() {
    let imports = BTreeSet::from(["materialize", "quickjs"].map(String::from));
    let blocked = |file: &str| {
        let mut targets = imports.clone();
        shell(Path::new(file), &mut targets);
        targets
    };
    assert_eq!(blocked("view/spec/mod.rs"), imports);
    assert_eq!(
        blocked("quickjs/views/render.rs"),
        BTreeSet::from(["materialize".into()])
    );
    assert!(blocked("view/mod.rs").is_empty());
}

#[test]
fn layout_edits_are_independent_of_workspace_state_and_persistence() {
    let source = "use crate::{layout::Node, Model, mirror::View, layout_sync::State};";
    let check = |file: &str| {
        let mut targets = imports::modules(source, 2).unwrap();
        model(Path::new(file), &mut targets);
        targets.into_iter().collect::<Vec<_>>()
    };
    assert_eq!(check("layout/edit.rs"), ["Model", "layout_sync", "mirror"]);
    assert_eq!(check("panes/mod.rs"), ["layout_sync", "mirror"]);
    assert!(check("mirror.rs").is_empty());
}

#[test]
fn the_host_and_application_inputs_do_not_reach_into_the_current_vm() {
    let source = "use crate::{runtime::scope, quickjs::ShellRuntime, view::ScriptView, host::policy::Policy};";
    for file in [
        "host/modules/mod.rs",
        "application/manifest/mod.rs",
        "application/mount/mod.rs",
    ] {
        let mut targets = imports::modules(source, 2).unwrap();
        shell(Path::new(file), &mut targets);
        if file.starts_with("application/mount") {
            assert!(targets.is_empty());
        } else {
            assert_eq!(
                targets,
                BTreeSet::from(["runtime", "quickjs", "view"].map(String::from))
            );
        }
    }
}
