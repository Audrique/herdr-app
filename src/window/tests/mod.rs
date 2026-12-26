mod assets;
mod input;
mod layout;
mod mods;
mod terminals;

// Window tests need their own mod request channel and app home. Run this
// same test in a child so moving it cannot silently select an empty filter.
fn in_private_process(env: &[(&str, &str)]) -> bool {
    let thread = std::thread::current();
    let test = thread.name().expect("named test thread");
    assert!(
        test.starts_with("window::tests::"),
        "unexpected test thread {test}"
    );
    if std::env::var("HERDR_TEST_WINDOW").as_deref() == Ok(test) {
        return true;
    }
    let scratch = crate::test_home();
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture", "--test-threads=1"])
        .env("HERDR_APP_HOME", scratch.path())
        .env("HERDR_TEST_WINDOW", test)
        .envs(env.iter().copied())
        .output()
        .unwrap();
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success() && log.contains("1 passed"), "{log}");
    false
}

#[test]
fn wsl_reconnect_wait_shows_status_after_three_failures_and_caps_backoff() {
    use std::time::Duration;
    assert_eq!(
        super::startup::reconnect_wait(Some("Ubuntu"), 0),
        (Duration::from_secs(1), None)
    );
    assert_eq!(
        super::startup::reconnect_wait(Some("Ubuntu"), 2),
        (Duration::from_secs(3), None)
    );
    assert_eq!(
        super::startup::reconnect_wait(Some("Ubuntu"), 3),
        (
            Duration::from_secs(4),
            Some("Waiting for WSL (Ubuntu)…".into())
        )
    );
    assert_eq!(
        super::startup::reconnect_wait(Some("Ubuntu"), u32::MAX).0,
        Duration::from_secs(5)
    );
    assert_eq!(
        super::startup::reconnect_wait(None, 100),
        (Duration::from_secs(1), None)
    );
}

use gpui::prelude::*;

use gpui::{Context, IntoElement, Render, TestAppContext, Window, div, point, px, size};

// Keep the frame and fallback toast. Installing every shipped mod here lets
// the real sidebar start hc on PATH even though this window's Core is offline.
fn open_window<'a>(
    cx: &'a mut gpui::TestAppContext,
    mod_name: &str,
    main_js: &str,
    layout: serde_json::Value,
) -> (
    gpui::Entity<super::AppWindow>,
    &'a mut gpui::VisualTestContext,
) {
    use serde_json::json;
    let home = crate::workspace::app_dir();
    crate::workspace::write_mod_files(
        &crate::workspace::frame_dir(),
        crate::workspace::FRAME_MODS,
        "",
    )
    .unwrap();
    crate::workspace::write_mod_files(
        &crate::workspace::mods_dir(),
        crate::workspace::DEFAULT_MODS,
        "toast/",
    )
    .unwrap();
    let folder = home.join("mods").join(mod_name);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("mod.json"), r#"{ "place": "none" }"#).unwrap();
    std::fs::write(folder.join("main.js"), main_js).unwrap();
    std::fs::create_dir_all(home.join("layouts")).unwrap();
    std::fs::write(home.join("layouts/test.json"), layout.to_string()).unwrap();
    cx.update(crate::mods::init);
    let requests = crate::mods::install_policy();
    crate::mods::set_shared("layout".into(), json!("test"));
    crate::mods::set_shared("frame.welcomed".into(), json!("test"));
    let (view, cx) = cx.add_window_view(|window, cx| {
        super::AppWindow::with_file_events(
            crate::core::offline(),
            requests,
            Some(crate::workspace::watch::FileEvents::for_test(home.clone())),
            "test",
            window,
            cx,
        )
    });
    assert_eq!(view.update(cx, |this, _| this.layout_name.clone()), "test");
    (view, cx)
}

// Reload hand-authored test fixtures without exposing a layout switch
// through the app or running arbitrary mods from a retired layout.
fn show_fixture(
    this: &mut super::AppWindow,
    name: &str,
    window: &mut gpui::Window,
    cx: &mut gpui::Context<super::AppWindow>,
) {
    this.save_layout_changes();
    if this.layout_name != name {
        this.drop_layout_copies(window, cx);
    }
    this.load_layout(name);
    this.apply_look(window, cx);
    this.focused_pane = None;
    this.agent_focused = None;
    this.sync_views(window, cx);
    this.open_kept_windows(window, cx);
}

/// A mod whose every version keeps `mib` MiB alive at module scope, in
/// 1 MiB strings so no single allocation is large.
fn heavy_mod(version: usize, mib: usize) -> String {
    format!(
        "import {{ View, div }} from \"gpui-kit\";\n\
        const kept = Array.from({{ length: {mib} }}, (_, i) => \"{version}-\".padEnd(1 << 20, String(i)));\n\
        export default class Heavy extends View {{ render() {{ return div().child(String(kept.length)); }} }}\n"
    )
}

/// Saves `heavy`'s main.js as `version` and lets the window apply it, then
/// returns the mounted copies and their errors.
fn edit_heavy(
    view: &gpui::Entity<super::AppWindow>,
    version: usize,
    mib: usize,
    cx: &mut gpui::VisualTestContext,
) -> (usize, Vec<String>) {
    std::fs::write(
        crate::workspace::app_dir().join("mods/heavy/main.js"),
        heavy_mod(version, mib),
    )
    .unwrap();
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.files_changed(vec!["mods/heavy/main.js".into()], window, cx)
        })
    });
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    view.update(cx, |this, _| {
        (
            this.copies.values().filter(|c| c.root.is_some()).count(),
            this.copies
                .values()
                .filter_map(|c| c.error.clone())
                .collect(),
        )
    })
}

fn open_heavy(
    cx: &mut gpui::TestAppContext,
    mib: usize,
) -> (gpui::Entity<super::AppWindow>, &mut gpui::VisualTestContext) {
    let (view, cx) = open_window(
        cx,
        "heavy",
        &heavy_mod(0, mib),
        serde_json::json!({ "id": "heavy", "type": "block", "content": { "mod": "heavy" } }),
    );
    cx.run_until_parked();
    assert_eq!(
        view.update(cx, |this, _| this
            .copies
            .values()
            .filter(|c| c.root.is_some())
            .count()),
        1,
        "the mod loads"
    );
    (view, cx)
}
