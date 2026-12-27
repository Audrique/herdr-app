use crate::window::tests::*;

/// A mod posts and withdraws its own notifications; the same tag replaces.
/// A click comes back to the mod that posted it, also one from before the
/// mod loaded (a click that started Herdr), and never to another mod.
#[gpui::test]
fn mods_post_system_notifications(cx: &mut gpui::TestAppContext) {
    use gpui::SystemNotificationResponse;
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let click = |tag: &str| SystemNotificationResponse {
        tag: tag.to_owned().into(),
        action_id: None,
    };
    let main_js = r#"
import { View, div } from "gpui-kit";
import { systemNotify, withdrawSystemNotification, nextSystemNotificationClick, props, shared, setShared } from "herdr";
export default class extends View {
  init(_props, cx) {
    if (!props()?.listens) return;
    systemNotify({ tag: "t1", title: "Claude finished" });
    systemNotify({ tag: "t1", title: "Claude needs you", body: "approve Bash: make" });
    systemNotify({ tag: "t2", title: "Codex finished" });
    withdrawSystemNotification("t2");
    cx.spawn(async () => {
      for (;;) {
        const { tag } = await nextSystemNotificationClick();
        setShared("clicks", [...(shared("clicks") ?? []), tag]);
      }
    });
  }
  render() { return div(); }
}
"#;
    cx.update(|cx| {
        cx.set_app_identity("dev.herdr.test", "Herdr");
        crate::window::follow_notification_clicks(cx);
    });
    // Clicked in Notification Center while Herdr wasn't running.
    cx.simulate_system_notification_response(click("herdr-mod/notes/t0"));
    cx.simulate_system_notification_response(click("herdr-mod/other/x"));
    let (view, cx) = open_window(
        cx,
        "notes",
        main_js,
        json!({ "id": "notes", "type": "block", "content": { "mod": "notes" } }),
    );
    cx.run_until_parked();
    let clicks = || crate::mods::shared("clicks").unwrap_or(json!([]));
    assert_eq!(clicks(), json!([]));
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.open_overlay(
                "listener".into(),
                json!({"kind": "window", "mod": "notes", "props": {"listens": true}}),
                window,
                cx,
            );
        })
    });
    cx.run_until_parked();
    assert_eq!(
        clicks(),
        json!(["t0"]),
        "only the listening copy takes the held click"
    );

    let delivered: Vec<(String, String, String)> = cx
        .delivered_system_notifications()
        .iter()
        .map(|n| (n.tag.to_string(), n.title.to_string(), n.body.to_string()))
        .collect();
    assert_eq!(
        delivered,
        [(
            "herdr-mod/notes/t1".to_owned(),
            "Claude needs you".to_owned(),
            "approve Bash: make".to_owned()
        )],
        "the same tag replaces, a withdrawn one goes"
    );
    assert!(
        cx.dismissed_system_notifications()
            .iter()
            .any(|t| t.as_ref() == "herdr-mod/notes/t2")
    );

    cx.simulate_system_notification_response(click("herdr-mod/notes/t1"));
    cx.run_until_parked();
    assert_eq!(clicks(), json!(["t0", "t1"]));

    // Settings' test button posts with its own tag; a click on it reaches no mod.
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.run("app.test_notification", serde_json::Value::Null, window, cx)
        })
    });
    assert_eq!(
        cx.shown_system_notifications()
            .last()
            .map(|n| n.tag.to_string()),
        Some("herdr-test".into())
    );
    cx.simulate_system_notification_response(click("herdr-test"));
    cx.run_until_parked();
    assert_eq!(clicks(), json!(["t0", "t1"]));

    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            let note = json!({"kind": "toast", "notification": {
                "title": "Saved", "action": {"name": "app.settings", "args": {"section": "alerts"}},
            }});
            this.open_overlay("in-app".into(), note.clone(), window, cx);
            assert!(this.overlays.iter().any(|o| o.id == "in-app"));
            this.person.notifications = crate::workspace::settings::NotificationDelivery::System;
            this.open_overlay("system".into(), note, window, cx);
            assert!(!this.overlays.iter().any(|o| o.id == "system"));
        })
    });
    let sent = cx.shown_system_notifications().last().unwrap().clone();
    assert_eq!(sent.title.as_ref(), "Saved");
    cx.simulate_system_notification_response(click(&sent.tag));
    assert!(cx.dismissed_system_notifications().contains(&sent.tag));
    cx.update(|_, cx| assert!(view.read(cx).overlays.iter().any(|o| o.id == "settings")));
}

/// No mod root wakes for toasts it doesn't have: the clock starts with a
/// toast and stops once the last one has left.
#[gpui::test]
fn the_toast_clock_runs_only_while_a_toast_is_up(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_window(
        cx,
        "probe",
        "import { View, div } from \"gpui-kit\";\nexport default class P extends View { render() { return div(); } }",
        json!({ "id": "probe", "type": "block", "content": { "mod": "probe" } }),
    );
    cx.run_until_parked();
    let roots: Vec<_> = view.update(cx, |this, _| {
        this.copies
            .values()
            .filter_map(|c| c.root().cloned())
            .collect()
    });
    assert!(!roots.is_empty(), "no mod loaded");
    let running = |cx: &mut gpui::VisualTestContext| {
        roots
            .iter()
            .filter(|r| r.read_with(cx, |r, _| r.toast_clock_running()))
            .count()
    };
    assert_eq!(running(cx), 0, "no toasts, no clock");
    let root = roots[0].clone();
    cx.update(|window, cx| {
        root.update(cx, |r, cx| {
            r.push_toast(herdr_shell::ToastRequest::new("Saved"), window, cx)
        })
    });
    assert_eq!(
        running(cx),
        1,
        "a toast starts its root's clock, and only its"
    );
    cx.executor()
        .advance_clock(herdr_shell::ToastRequest::DEFAULT_TIMEOUT / 2);
    cx.run_until_parked();
    assert_eq!(
        (running(cx), root.read_with(cx, |r, _| r.toast_count())),
        (1, 1),
        "still up, still ticking"
    );
    cx.executor()
        .advance_clock(herdr_shell::ToastRequest::DEFAULT_TIMEOUT * 2);
    cx.run_until_parked();
    assert_eq!(
        root.read_with(cx, |r, _| r.toast_count()),
        0,
        "the toast timed out and left"
    );
    assert_eq!(running(cx), 0, "and the clock stopped with it");
}

#[gpui::test]
fn a_layout_s_toast_mod_gets_every_notification(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let forward = r#"import { View, div } from "gpui-kit";
import { props, closeOverlay, shared, setShared } from "herdr";

export default class SystemToast extends View {
  render() {
    const p = props();
    // A real one would exec("notify-send", [p.title, p.body]) here.
    setShared("toast-test.seen", [...(shared("toast-test.seen") ?? []), `${p.title}: ${p.body}`]);
    closeOverlay(p.overlay);
    return div();
  }
}
"#;
    let layout = json!({ "id": "root", "type": "row", "toast": "system-toast", "children": [] });
    let (view, cx) = open_window(cx, "system-toast", forward, layout);
    let notify = |cx: &mut gpui::VisualTestContext| {
        view.update_in(cx, |this, window, cx| {
                this.sync_folders(window, cx);
                let note = json!({ "kind": "toast", "notification": { "title": "Build finished", "body": "All green", "level": "success" } });
                let id = crate::mods::new_overlay_id();
                this.open_overlay(id.clone(), note, window, cx);
                (id.clone(), this.copies[&format!("overlay:{id}")].inst.name.clone())
            })
    };
    // Herdr's own notes ("Your edits are in …") may show up too.
    let shown = |id: &str, cx: &mut gpui::VisualTestContext| {
        cx.run_until_parked();
        view.update(cx, |this, _| this.overlays.iter().any(|o| o.id == id))
    };

    let (id, name) = notify(cx);
    assert_eq!(name, "system-toast");
    assert!(!shown(&id, cx), "the layout's mod closed the notification");
    let seen = crate::mods::shared("toast-test.seen").unwrap_or_default();
    assert!(
        seen.as_array()
            .unwrap()
            .contains(&json!("Build finished: All green")),
        "the mod got the notification's props: {seen}"
    );

    view.update(cx, |this, _| this.chrome.toast = Some("no-such-mod".into()));
    let (id, name) = notify(cx);
    assert_eq!(name, "toast");
    assert!(
        shown(&id, cx),
        "an unknown mod falls back to the shipped toast, which stays"
    );
}

#[gpui::test]
fn overlapping_toasts_and_dialogs_route_input_in_opening_order(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let fixture = r#"import { View, div } from "gpui-kit";
import { closeOverlay, props } from "herdr";
export default class Fixture extends View {
  render() {
    return div().id("fixture").size_full().on_click(() => closeOverlay(props().overlay));
  }
}
"#;
    let layout = json!({ "id": "root", "type": "row", "toast": "layer-fixture", "children": [] });
    let (view, cx) = open_window(cx, "layer-fixture", fixture, layout);
    let position = cx.update(|window, _| {
        let viewport = window.viewport_size();
        gpui::point(
            viewport.width - gpui::px(100.0),
            viewport.height - gpui::px(64.0),
        )
    });

    let dialog = json!({ "kind": "dialog", "mod": "layer-fixture", "width": 150, "height": 100 });
    for (order, expected) in [
        (["toast", "dialog"], "toast"),
        (["dialog", "toast"], "dialog"),
    ] {
        view.update_in(cx, |this, window, cx| {
            for kind in order {
                let spec = match kind {
                    "toast" => json!({ "kind": "toast", "notification": { "title": "Saved" } }),
                    _ => dialog.clone(),
                };
                this.open_overlay(kind.into(), spec, window, cx);
            }
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.draw(cx).clear(cx);
        });
        cx.simulate_mouse_move(position, None, gpui::Modifiers::default());
        cx.simulate_click(position, gpui::Modifiers::default());
        cx.run_until_parked();
        view.update_in(cx, |this, window, cx| {
            let left: Vec<_> = this
                .overlays
                .iter()
                .filter(|o| order.contains(&o.id.as_str()))
                .map(|o| o.id.as_str())
                .collect();
            assert_eq!(left, [expected], "the click goes to the later overlay");
            this.close_overlay(expected, window, cx);
        });
    }

    view.update_in(cx, |this, window, cx| {
        this.open_overlay("dialog".into(), dialog, window, cx);
        let note = json!({ "kind": "toast", "height": 94, "notification": { "title": "Saved" } });
        for index in 0..16 {
            this.open_overlay(format!("toast-{index}"), note.clone(), window, cx);
        }
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.simulate_event(gpui::ScrollEvent {
        position,
        delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.0), gpui::px(-120.0))),
        ..Default::default()
    });
    let scroll_y = view.update(cx, |this, _| this.toast_scroll.offset().y);
    assert_eq!(
        scroll_y,
        gpui::px(-120.0),
        "the visible card scrolls the stack over the dialog"
    );
}
