use crate::window::tests::*;

#[gpui::test]
fn mods_see_the_window_lose_and_regain_focus(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let probe = r#"import { View, div } from "gpui-kit";
import { window, shared, setShared } from "herdr";

export default class Probe extends View {
  render() {
    const active = window().active;
    if (active !== this.last) {
      this.last = active;
      setShared("probe.seen", [...(shared("probe.seen") ?? []), active]);
    }
    return div();
  }
}
"#;
    let layout = json!({ "id": "root", "type": "row", "children": [
            { "id": "probe", "type": "block", "content": { "mod": "active-probe" } }
        ] });
    let (_view, cx) = open_window(cx, "active-probe", probe, layout);
    // What the probe saw last, after the focus poll (every 400 ms) had its turn.
    let seen = |cx: &mut gpui::VisualTestContext| {
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        crate::mods::shared("probe.seen").and_then(|v| v.as_array()?.last().cloned())
    };
    for _ in 0..2 {
        cx.update(|window, _| window.activate_window());
        assert_eq!(
            seen(cx),
            Some(json!(true)),
            "focused: {:?}",
            crate::mods::shared("probe.seen")
        );
        cx.deactivate_window();
        assert_eq!(
            seen(cx),
            Some(json!(false)),
            "blurred: {:?}",
            crate::mods::shared("probe.seen")
        );
    }
}

#[gpui::test]
fn mods_see_the_window_hide_and_show_without_a_frame(cx: &mut gpui::TestAppContext) {
    use gpui::WindowVisibility::{Hidden, Visible};
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let probe = r#"import { View, div } from "gpui-kit";
import { window, setShared } from "herdr";

export default class Probe extends View {
  init(_props, cx) {
    cx.timer.every(100, () => setShared("probe.visible", window()?.visible ?? null));
  }
  render() {
    return div();
  }
}
"#;
    let layout = json!({ "id": "root", "type": "row", "children": [
            { "id": "probe", "type": "block", "content": { "mod": "visible-probe" } }
        ] });
    let (_view, cx) = open_window(cx, "visible-probe", probe, layout);
    let seen = |cx: &mut gpui::VisualTestContext| {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(300));
        cx.run_until_parked();
        crate::mods::shared("probe.visible")
    };
    assert_eq!(seen(cx), Some(json!(true)), "a shown window is visible");
    for _ in 0..2 {
        cx.simulate_visibility_change(Hidden);
        assert_eq!(seen(cx), Some(json!(false)), "hidden");
        cx.simulate_visibility_change(Visible);
        assert_eq!(seen(cx), Some(json!(true)), "shown again");
    }
}

#[gpui::test]
fn terminal_rows_reads_the_current_view_without_reacting_to_output(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let probe = r#"import { View, div } from "gpui-kit";
import { nextCommand, setShared, terminalRows } from "herdr";

export default class Probe extends View {
  init(_, cx) {
    cx.spawn(async () => {
      for (;;) {
        const command = await nextCommand();
        if (command === "read") {
          setShared("probe.rows", terminalRows("t1", 0, 1));
        } else if (command === "validate") {
          const rejected = [[-1, 1], [0.5, 1], [0, -1], [0, 0.5]].map(([from, count]) => {
            try { terminalRows("t1", from, count); } catch (_) { return true; }
            return false;
          });
          setShared("probe.rejected", rejected);
        } else if (command === "remember") {
          this.before = this.renders;
        } else if (command === "compare") {
          setShared("probe.stable", this.before > 0 && this.renders === this.before);
        }
      }
    });
  }
  render() {
    this.renders = (this.renders ?? 0) + 1;
    terminalRows("t1", 0, 1);
    return div();
  }
}
"#;
    let (view, cx) = open_window(
        cx,
        "row-probe",
        probe,
        json!({
            "id": "root", "type": "row", "children": [
                {"id": "main", "type": "block", "content": {"tab": "active"}},
                {"id": "probe", "type": "block", "content": {"mod": "row-probe"}}
            ],
            "floating": [{"id": "float", "content": {"terminal": "t1"}}]
        }),
    );
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.model.add_space(
                "s1",
                "one",
                "",
                crate::model::Tab::new("a", "a", "pa", "t1"),
            );
            this.model
                .add_tab("s1", crate::model::Tab::new("b", "b", "pb", "t2"));
            this.model.select_tab("a");
            for address in ["t1", "t2"] {
                this.seed_terminal(json!({"address": address}));
            }
            this.sync_views(window, cx);
        })
    });
    cx.run_until_parked();
    let (pane, float) = view.update(cx, |this, _| {
        (
            this.terms["pa"].view.clone(),
            this.terms["float:float"].view.clone(),
        )
    });
    cx.update(|window, cx| {
        pane.update(cx, |term, cx| {
            term.ingest_test_output(format!("界{}", "\r\nhistory".repeat(60)).as_bytes(), cx);
            term.focus_handle().focus(window, cx);
        });
        float.update(cx, |term, cx| term.ingest_test_output(b"float", cx));
        view.update(cx, |this, cx| {
            this.scroll_terminal(&json!({"terminal": "t1", "to": "top"}), window, cx)
                .unwrap()
        });
    });
    cx.run_until_parked();

    let command = |cx: &mut gpui::VisualTestContext, command| {
        assert!(view.update(cx, |this, _| this.send_mod_command("row-probe", command)));
        cx.run_until_parked();
    };
    let read = |cx: &mut gpui::VisualTestContext| {
        command(cx, "read");
        crate::mods::shared("probe.rows").unwrap()
    };
    let rows = read(cx);
    assert_eq!(
        rows["rows"][0]["cells"][0],
        json!({"text": "界", "wide": true})
    );
    assert_eq!(rows["rows"][0]["wrapped"], false);
    assert!(rows["total"].as_u64().unwrap() >= 61);
    command(cx, "validate");
    assert_eq!(
        crate::mods::shared("probe.rejected"),
        Some(json!([true, true, true, true]))
    );

    let from_bottom = pane.update(cx, |term, _| term.scroll_metrics().unwrap().from_bottom);
    command(cx, "remember");
    pane.update(cx, |term, cx| term.ingest_test_output(b"\r\nmore", cx));
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(40));
    cx.run_until_parked();
    assert!(pane.update(cx, |term, _| term.scroll_metrics().unwrap().from_bottom) > from_bottom);
    command(cx, "compare");
    assert_eq!(
        crate::mods::shared("probe.stable"),
        Some(json!(true)),
        "output repainted the terminal without refreshing a row reader"
    );

    cx.update(|window, cx| float.update(cx, |term, cx| term.focus_handle().focus(window, cx)));
    cx.run_until_parked();
    assert_eq!(
        read(cx)["rows"][0]["cells"][0]["text"],
        "f",
        "prefer the view with keyboard focus"
    );
    cx.update(|window, cx| view.update(cx, |this, cx| this.focus.focus(window, cx)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        for term in [&pane, &float] {
            assert!(term.read(cx).on_screen_this_frame());
            assert!(!term.read(cx).owns_keyboard_focus(window, cx));
        }
    });
    assert_eq!(
        read(cx)["rows"][0]["cells"][0]["text"],
        "界",
        "prefer the owning pane when both views are equally visible"
    );
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.model.select_tab("b");
            this.sync_views(window, cx);
            this.terms["pb"].focus.focus(window, cx);
        })
    });
    cx.run_until_parked();
    assert_eq!(
        read(cx)["rows"][0]["cells"][0]["text"],
        "f",
        "prefer the visible view to the hidden owning pane"
    );

    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.chrome.floating.clear();
            this.sync_views(window, cx);
        })
    });
    cx.run_until_parked();
    assert_eq!(read(cx)["rows"][0]["cells"][0]["text"], "界");
    cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.model.remove_tab("a");
            this.sync_views(window, cx);
        })
    });
    cx.run_until_parked();
    assert_eq!(read(cx), serde_json::Value::Null);
    drop((pane, float)); // Detached views still exist when the mod receives null.
}

#[gpui::test]
fn mods_set_the_window_title(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let probe = r#"import { View, div } from "gpui-kit";
import { setWindowTitle, shared } from "herdr";

export default class Probe extends View {
  render() {
    const title = shared("probe.title");
    if (title !== undefined) setWindowTitle(title);
    return div();
  }
}
"#;
    let layout = json!({ "id": "root", "type": "row", "children": [
            { "id": "probe", "type": "block", "content": { "mod": "title-probe" } }
        ] });
    let (_view, cx) = open_window(cx, "title-probe", probe, layout);
    let title = |value, cx: &mut gpui::VisualTestContext| {
        crate::mods::set_shared("probe.title".into(), value);
        cx.run_until_parked();
        cx.window_title()
    };
    assert_eq!(title(json!("acorn"), cx).as_deref(), Some("acorn"));
    assert_eq!(title(json!(null), cx).as_deref(), Some("Herdr"));
}

#[gpui::test]
fn the_agent_list_and_workspace_agree_about_split_and_hidden_tabs(cx: &mut gpui::TestAppContext) {
    use crate::{layout::Axis, model::Tab};
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_window(
        cx,
        "activity-probe",
        r#"
        import { View, div } from "gpui-kit";
        import { spaces, agents, panes, focused, nextCommand, setShared } from "herdr";
        export default class Probe extends View {
            init(_, cx) {
                cx.spawn(async () => {
                    await nextCommand();
                    setShared("probe.workspace", {
                        spaces: spaces(), agents: agents(), panes: panes(), focused: focused(),
                    });
                });
            }
            render() { return div(); }
        }
    "#,
        json!({"id":"root","type":"row","children":[
            {"id":"content","type":"block","content":{"tab":"active"},"movable":false},
            {"id":"probe","type":"block","content":{"mod":"activity-probe"}}
        ]}),
    );
    view.update_in(cx, |this, window, cx| {
        this.model.add_space("s", "work", "/work", Tab::new("one", "", "p1", "t1"));
        this.model.split("p1", Axis::Row, "p2", "t2");
        this.model.tab_mut("one").unwrap().root.find_mut("p1").unwrap().movable = Some(true);
        this.model.add_tab_unselected("s", Tab::new("two", "docs", "p3", "t3"));
        this.terminals_listed(json!({"terminals":[
            {"address":"t2","state":"live","status":{"app":"claude","state":"error"},"labels":{"herdr.pinned":"yes"}},
            {"address":"t3","state":"live","status":"idle","turn":3,"labels":{"herdr.seen":"2"}},
            {"address":"t1","state":"live","status":{"app":"codex","state":"working"},"status_ms":12}
        ]}), window, cx);
        this.sync_views(window, cx);
    });
    cx.run_until_parked();
    assert!(view.update(cx, |this, _| {
        this.send_mod_command("activity-probe", "read")
    }));
    cx.run_until_parked();
    let state = crate::mods::shared("probe.workspace").unwrap();
    let space = &state["spaces"][0];
    let agents = &state["agents"];
    let panes = &state["panes"];
    assert_eq!(space["status"], "blocked");
    assert_eq!(space["tabs"][0]["status"], "blocked");
    assert!(space["tabs"][0]["working_since"].is_u64());
    assert_eq!(space["tabs"][0]["panes"], 2);
    // Equal-time changes use the Core listing order t2, t3, t1, independent of pane order.
    assert_eq!(
        [0, 1, 2].map(|i| agents[i]["seq"].as_u64().unwrap()),
        [3, 1, 2]
    );
    assert_eq!(agents[0]["tab_name"], "1");
    assert_eq!(agents[0]["since"], 12);
    assert_eq!(agents[1]["pinned"], true);
    assert_eq!(state["focused"]["pane"], "p2");
    assert_eq!(panes[0]["movable"], true);
    assert_eq!(panes[1]["movable"], false);
    assert_eq!(space["tabs"][1]["status"], "done");
    assert_eq!(agents[2]["tab_name"], "docs");
    for i in 0..3 {
        for key in ["focused", "pane", "status", "app", "program", "title"] {
            assert_eq!(panes[i][key], agents[i][key], "{key} for pane {i}");
        }
    }
}
