use crate::window::tests::*;

#[gpui::test]
fn link_runtimes_and_the_live_view_share_one_store(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    use std::{cell::RefCell, rc::Rc, time::Duration};

    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_window(
        cx,
        "viewer",
        r#"
        import { View, div } from "gpui-kit";
        export default class Viewer extends View {
            init(_, cx) {
                localStorage.setItem("view", "ready");
                cx.spawn(async (cx) => {
                    await cx.sleep(300);
                    const values = [localStorage.getItem("fast"), localStorage.getItem("slow")];
                    localStorage.setItem("view", values.join(" "));
                    await localStorage.flush();
                });
            }
            render() { return div(); }
        }
    "#,
        json!({ "id": "mod", "type": "block", "content": { "mod": "viewer" } }),
    );
    let home = crate::workspace::app_dir();
    let folder = home.join("mods/viewer").canonicalize().unwrap();
    #[cfg(windows)]
    assert!(folder.to_string_lossy().starts_with(r"\\?\"));
    std::fs::write(folder.join("link.js"), r#"
        let calls = 0;
        export async function handleLink({ key, delay, link }) {
            if (++calls !== 1) throw new Error("reused a handler runtime");
            if (link === "hang") await __sleep(60000);
            if (localStorage.getItem("view") !== "ready") throw new Error("missing live view storage");
            if (delay) await __sleep(delay);
            localStorage.setItem(key, key);
            await localStorage.flush();
            return "handled";
        }
    "#).unwrap();

    let completed = Rc::new(RefCell::new(Vec::new()));
    let start = |key, delay, cx: &mut gpui::VisualTestContext| {
        let call = view.update_in(cx, |this, window, cx| {
            crate::mods::handle_link(
                &this.host,
                "viewer",
                &folder,
                &json!({ "key": key, "delay": delay }),
                window,
                cx,
            )
        });
        let completed = completed.clone();
        cx.spawn(move |_| async move {
            assert_eq!(call.await.unwrap(), "handled");
            completed.borrow_mut().push(key);
        })
        .detach();
        cx.run_until_parked();
    };
    start("slow", 100, cx);
    assert!(completed.borrow().is_empty());
    start("fast", 0, cx);
    assert_eq!(*completed.borrow(), ["fast"]);

    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
    assert_eq!(*completed.borrow(), ["fast", "slow"]);
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    let store: serde_json::Value =
        serde_json::from_slice(&std::fs::read(home.join("data/viewer/store.json")).unwrap())
            .unwrap();
    assert_eq!(
        store,
        json!({ "view": "fast slow", "fast": "fast", "slow": "slow" })
    );

    view.update_in(cx, |this, window, cx| {
        let click = crate::terminal::links::Click {
            handlers: vec![("viewer".into(), json!("hang"))],
            native: None,
        };
        this.handle_link("mod", "t1", &click, window, cx);
    });
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(29));
    cx.run_until_parked();
    view.update(cx, |this, _| {
        assert_eq!(this.links.tasks.len(), 1, "{:?}", this.links.errors);
    });
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    view.update(cx, |this, _| {
        assert!(this.links.tasks.is_empty());
        assert!(this.links.errors["viewer"].contains("did not answer within 30 seconds"));
    });
}

#[gpui::test]
fn link_enrollment_retries_after_an_external_layout_edit(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let layout = json!({ "id": "root", "type": "row", "children": [] });
    let (view, cx) = open_window(cx, "example", "", layout.clone());
    let home = crate::workspace::app_dir();
    let path = home.join("layouts/test.json");
    let folder = home.join("mods/example");
    std::fs::write(folder.join("link.js"), "export function handleLink() {}").unwrap();
    std::fs::write(
        folder.join("mod.json"),
        r#"{"place":"none","link_handlers":[{"kind":"file","pattern":"\\.png$"}]}"#,
    )
    .unwrap();
    let mut external = layout;
    external["gap"] = json!(8);
    std::fs::write(&path, external.to_string()).unwrap();

    view.update_in(cx, |this, window, cx| {
        this.sync_folders(window, cx);
        assert!(this.chrome.link_handlers.is_empty());
        assert!(!this.seen.contains("links:example"));
    });
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        external.to_string()
    );
    let seen = home.join("seen.json");
    assert!(
        !std::fs::read_to_string(&seen)
            .unwrap_or_default()
            .contains("links:example")
    );

    // The same loaded layout would save now, but an ordinary sync must not retry.
    let original = json!({ "id": "root", "type": "row", "children": [] });
    std::fs::write(&path, original.to_string()).unwrap();
    view.update_in(cx, |this, window, cx| this.sync_views(window, cx));
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        original.to_string()
    );

    // Installing a different handler gets a first attempt without retrying the first.
    let new_handler = home.join("mods/new-link");
    std::fs::create_dir(&new_handler).unwrap();
    std::fs::copy(folder.join("link.js"), new_handler.join("link.js")).unwrap();
    std::fs::copy(folder.join("mod.json"), new_handler.join("mod.json")).unwrap();
    view.update_in(cx, |this, window, cx| {
        this.sync_folders(window, cx);
        this.sync_views(window, cx);
        assert!(this.seen.contains("links:new-link"));
        assert!(!this.seen.contains("links:example"));
    });
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["link_handlers"], json!(["new-link"]));

    std::fs::write(&path, external.to_string()).unwrap();
    view.update_in(cx, |this, window, cx| this.check_layout_file(window, cx));
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["gap"], 8);
    assert_eq!(saved["link_handlers"], json!(["example"]));
    assert!(
        std::fs::read_to_string(&seen)
            .unwrap()
            .contains("links:example")
    );

    // Even with an unwritable seen marker, a removal must stick in this session.
    std::fs::remove_file(&seen).unwrap();
    std::fs::create_dir(&seen).unwrap();
    let other = home.join("mods/other");
    std::fs::create_dir(&other).unwrap();
    std::fs::copy(folder.join("link.js"), other.join("link.js")).unwrap();
    std::fs::copy(folder.join("mod.json"), other.join("mod.json")).unwrap();
    view.update_in(cx, |this, window, cx| {
        this.sync_folders(window, cx);
        assert!(this.seen.contains("links:other"));
    });
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["link_handlers"], json!(["example", "other"]));
    std::fs::write(&path, external.to_string()).unwrap();
    view.update_in(cx, |this, window, cx| this.check_layout_file(window, cx));
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        external.to_string()
    );
}

#[gpui::test]
fn new_link_rules_enroll_after_the_layout_is_repaired(cx: &mut gpui::TestAppContext) {
    if !in_private_process(&[]) {
        return;
    }
    let layout = serde_json::json!({ "id": "root", "type": "row", "children": [] });
    let (view, cx) = open_window(cx, "existing", "", layout.clone());
    let home = crate::workspace::app_dir();
    let path = home.join("layouts/test.json");
    std::fs::write(&path, "{").unwrap();
    let folder = home.join("mods/existing");
    std::fs::write(
        folder.join("link.js"),
        r#"export function handleLink() { return "handled"; }"#,
    )
    .unwrap();
    std::fs::write(
        folder.join("mod.json"),
        r#"{"place":"none","link_handlers":[{"kind":"url","pattern":"^https://example.com/"}]}"#,
    )
    .unwrap();

    view.update_in(cx, |this, window, cx| {
        this.check_layout_file(window, cx);
        this.sync_folders(window, cx);
        assert!(this.chrome.link_handlers.is_empty());
        assert!(!this.seen.contains("links:existing"));
    });

    std::fs::write(&path, layout.to_string()).unwrap();
    view.update_in(cx, |this, window, cx| {
        this.check_layout_file(window, cx);
        this.sync_folders(window, cx);
    });
    let saved: crate::layout::Node =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(saved.link_handlers, ["existing"]);
}
