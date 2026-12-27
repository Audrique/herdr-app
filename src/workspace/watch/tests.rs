use super::*;

#[gpui::test]
fn each_window_owns_and_releases_its_home_watcher(cx: &mut gpui::TestAppContext) {
    let home = crate::test_home();
    let other = crate::test_home();
    let first = FileEvents::start(home.path(), cx.background_executor.clone()).unwrap();
    let revision = first.revision_provider();
    let second = FileEvents::start(other.path(), cx.background_executor.clone())
        .expect("independent window");
    let receiver = first.changes.clone();
    drop(first);
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(20));
    cx.run_until_parked();
    assert!(receiver.is_closed());
    assert!(!second.changes.is_closed());
    assert_eq!(revision(&other.path().join("mods/example")), None);
}

#[test]
fn source_revisions_survive_closed_copies_and_rescan_invalidates_all() {
    let events = FileEvents::for_test(PathBuf::from("/home/probe"));
    let revision = events.revision_provider();
    let first = Path::new("/home/probe/mods/one");
    let other = Path::new("/home/probe/mods/other");
    assert_eq!(revision(first), Some(0));
    assert_eq!(revision(other), Some(0));
    events
        .revisions
        .lock()
        .unwrap()
        .changed(vec!["mods/one/main.js".into()], false);
    assert_eq!(revision(first), Some(1));
    assert_eq!(revision(other), Some(0));
    // No copy registration is needed for a root edited while closed.
    events
        .revisions
        .lock()
        .unwrap()
        .changed(vec!["mods/closed/main.js".into()], false);
    assert_eq!(revision(Path::new("/home/probe/mods/closed")), Some(2));
    assert_eq!(events.take_changes().len(), 2);
    assert!(!events.revisions.lock().unwrap().changed(Vec::new(), true));
    assert!(revision(first).unwrap() > 2);
    assert!(revision(other).unwrap() > 2);
    assert!(
        events.take_changes().is_empty(),
        "a rescan must not request mod hot reloads"
    );
    assert_eq!(revision(Path::new("/outside")), None);
}

#[test]
fn unattributed_events_revalidate_code_without_reloading_mods() {
    let base = Path::new("/home/probe");
    let mut paths = vec![
        base.to_path_buf(),
        base.join("mods"),
        base.parent().unwrap().to_path_buf(),
    ];
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        paths.push(
            base.join("mods")
                .join(std::ffi::OsString::from_vec(vec![0xff])),
        );
    }
    let mut events: Vec<notify::Result<notify::Event>> = paths
        .into_iter()
        .map(|path| Ok(notify::Event::new(notify::EventKind::Any).add_path(path)))
        .collect();
    events.push(Err(notify::Error::generic("missed events")));
    events.push(Ok(
        notify::Event::new(notify::EventKind::Any).set_flag(notify::event::Flag::Rescan)
    ));
    for event in events {
        let mut revisions = Revisions::default();
        revisions.roots.insert("mods/one".into(), 0);
        revisions.roots.insert("mods/two".into(), 0);
        let (changed, rescan) = changes(base, event);
        revisions.changed(changed.clone(), rescan);
        assert!(revisions.all > 0);
        assert!(!changed.contains(&PathBuf::from("mods/one")));
        assert!(!changed.contains(&PathBuf::from("mods/two")));
    }
}

#[test]
fn rescan_keeps_real_edits_without_reloading_other_mods() {
    let base = Path::new("/home/probe");
    let mut revisions = Revisions::default();
    revisions.roots.insert("mods/one".into(), 0);
    revisions.roots.insert("mods/two".into(), 0);
    let event = notify::Event::new(notify::EventKind::Any)
        .set_flag(notify::event::Flag::Rescan)
        .add_path(base.join("mods/one/main.js"));
    let (changed, rescan) = changes(base, Ok(event));
    revisions.changed(changed.clone(), rescan);
    assert_eq!(changed, vec![PathBuf::from("mods/one/main.js")]);
    assert!(revisions.all > 0);
    assert!(revisions.roots[Path::new("mods/one")] > revisions.all);
    assert!(!revisions.roots.contains_key(Path::new("mods/two")));
}

#[test]
fn revision_provider_does_not_keep_receiver_alive_and_recovers_poison() {
    let (tx, changes) = async_channel::unbounded();
    let events = FileEvents {
        changes,
        root: PathBuf::from("/home/probe"),
        revisions: Default::default(),
        _watcher: None,
    };
    let revision = events.revision_provider();
    let state = events.revisions.clone();
    drop(events);
    assert!(tx.is_closed());
    assert!(
        std::panic::catch_unwind(|| {
            let _lock = state.lock().unwrap();
            panic!("poison revision state");
        })
        .is_err()
    );
    assert_eq!(revision(Path::new("/home/probe/mods/one")), Some(0));
}

#[gpui::test]
fn native_notifications_reach_a_waiting_test_receiver(cx: &mut gpui::TestAppContext) {
    let (tx, rx) = async_channel::unbounded();
    let pending = test_notifications(tx, cx.background_executor.clone());
    let result = std::sync::Arc::new(std::sync::Mutex::new(None));
    let received = result.clone();
    cx.background_executor
        .spawn(async move {
            *received.lock().unwrap() = rx.recv().await.ok();
        })
        .detach();
    cx.run_until_parked();

    std::thread::spawn(move || pending.send(()).unwrap())
        .join()
        .unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(10));
    cx.run_until_parked();
    assert_eq!(*result.lock().unwrap(), Some(()));
}

#[test]
fn only_what_people_edit_counts() {
    assert!(watched(Path::new("settings.json")));
    assert!(watched(Path::new("keybindings.toml")));
    assert!(!watched(Path::new("keybindings.toml/extra")));
    assert!(watched(Path::new("keybindings.json")));
    assert!(!watched(Path::new("keybindings.json/extra")));
    assert!(watched(Path::new("mods/sheet-side/main.js")));
    assert!(watched(Path::new("layouts/main.json")));
    assert!(!watched(Path::new("view.json")));
    assert!(!watched(Path::new("shared.json")));
    assert!(!watched(Path::new("data/x")));
    assert_eq!(
        mod_of(Path::new("mods/sheet-side/main.js")).as_deref(),
        Some("sheet-side")
    );
}

#[test]
fn files_the_runtime_or_an_editor_writes_into_a_mod_do_not_reload_it() {
    assert!(watched(Path::new("mods/probe")));
    assert!(watched(Path::new("mods/probe/ui.js")));
    assert!(watched(Path::new("mods/probe/target/output.js")));
    assert!(watched(Path::new("mods/probe/lib/jsconfig.json")));
    assert!(!watched(Path::new("mods/probe/jsconfig.json")));
    assert!(!watched(Path::new("mods/probe/gpui-kit.d.ts")));
    assert!(!watched(Path::new("mods/probe/.main.js.swp")));
    assert!(!watched(Path::new("mods/probe/.vscode/settings.json")));
    assert!(!watched(Path::new("mods/probe/main.js~")));
    assert!(!watched(Path::new("mods/probe/lib/gpui-kit.d.ts")));
    assert!(!watched(Path::new("mods/probe/node_modules/x/index.js")));
    assert!(!watched(Path::new("mods/probe/.git/HEAD")));
    assert!(watched(Path::new("mods/probe/mod.json")));
    assert_eq!(mod_of(Path::new("layouts/main.json")), None);
}

#[test]
fn one_wake_per_burst_preserves_each_revision_and_each_distinct_path() {
    let events = FileEvents::for_test("/home".into());
    let current = events.revision_provider();
    let change = || {
        events
            .revisions
            .lock()
            .unwrap()
            .changed(vec!["mods/a/main.js".into(), "keys.json".into()], false)
    };
    assert!(change());
    let first = current(Path::new("/home/mods/a")).unwrap();
    assert!(!change());
    assert!(current(Path::new("/home/mods/a")).unwrap() > first);
    assert_eq!(
        events.take_changes(),
        vec![PathBuf::from("keys.json"), PathBuf::from("mods/a/main.js")]
    );
    assert!(change());
}
