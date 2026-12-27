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
