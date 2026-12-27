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
        imports::inspect(source, Path::new("window/mod.rs"))
            .unwrap()
            .root,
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
        let mut targets = imports::inspect(source, Path::new(file)).unwrap().root;
        model(Path::new(file), &mut targets);
        targets.into_iter().collect::<Vec<_>>()
    };
    assert_eq!(check("layout/edit.rs"), ["Model", "layout_sync", "mirror"]);
    assert_eq!(check("panes/mod.rs"), ["layout_sync", "mirror"]);
    assert!(check("mirror.rs").is_empty());
}

#[test]
fn the_host_and_application_inputs_do_not_reach_into_the_current_vm() {
    let bindings = bindings::Root::parse(
        r#"
        pub use crate::quickjs::ShellRuntime as Vm;
        pub use self::view::{ScriptView, root::{self}};
        pub use root::ShellRoot;
        use runtime::scope;
        #[cfg(windows)] pub use quickjs::windows::Runner;
        #[cfg(unix)] pub use runtime::jobs::Runner;
    "#,
    )
    .unwrap();
    let source = "use crate::{scope, Vm, ScriptView, ShellRoot, host::policy::Policy};";
    assert_eq!(
        bindings.resolve(BTreeSet::from(["Runner".into(), "ShellRoot".into()])),
        BTreeSet::from(["quickjs".into(), "runtime".into(), "view".into()])
    );
    for file in [
        "host/modules/mod.rs",
        "application/manifest/mod.rs",
        "application/mount/mod.rs",
        "application/mount.rs",
    ] {
        let imports = imports::inspect(source, Path::new(file)).unwrap();
        let mut targets = bindings.resolve(imports.root);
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

fn check(file: &str, source: &str) -> Vec<String> {
    let path = Path::new(file);
    let imports = imports::inspect(source, path).unwrap();
    let mut errors = vec![];
    desktop_boundaries(path, &imports, &mut errors);
    errors
}

#[test]
fn shortcut_parsers_never_reach_up_to_installation_or_own_process_state() {
    for file in ["keys/bindings/mod.rs", "keys/bindings.rs"] {
        assert_eq!(check(file, "use super::client::Client;").len(), 1);
    }
    assert_eq!(
        check(
            "keys/client/mod.rs",
            "use super::{widgets::Widgets, bindings::Binding};"
        )
        .len(),
        1
    );
    assert_eq!(
        check(
            "keys/source.rs",
            "static CURRENT: std::sync::RwLock<usize> = std::sync::RwLock::new(0);"
        )
        .len(),
        1
    );
    assert!(
        check(
            "keys/mod.rs",
            "use self::{widgets::compile,client::Client};"
        )
        .is_empty()
    );
}

#[test]
fn mount_state_is_injected_and_snapshot_readers_are_independent_of_window_effects() {
    let globals = "std::thread_local! { static CURRENT: u64 = 1; }";
    assert_eq!(check("mods/host/commands.rs", globals).len(), 1);
    let source = r#"
        use super::{shared_store, host as live};
        use crate::mods::{WindowHost as App, Request};
        fn changed() { super::set_shared("event", true); }
        #[cfg(test)] mod tests {thread_local!{ static SAMPLE:u64=3; }}
    "#;
    for file in ["mods/snapshots/mod.rs", "mods/snapshots.rs"] {
        assert_eq!(check(file, source).len(), 4);
    }
    assert!(check("mods/host/mod.rs", source).is_empty());
    assert_eq!(
        check("mods/snapshots/panes.rs", "use crate::mods;").len(),
        1
    );
    assert!(check("mods/snapshots/panes.rs", "use super::super::shared_store;").is_empty());
}
