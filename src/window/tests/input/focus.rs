use crate::window::tests::*;

#[gpui::test]
fn modals_return_to_a_visible_inline_input_but_not_a_hidden_copy(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let (view, cx) = open_window(
        cx,
        "draft",
        r#"import { View, div } from "gpui-kit";
import { Input, InputState } from "gpui-base";
import { setShared } from "herdr";
export default class Draft extends View {
  init() {
    this.field = InputState.new({});
    this.field.on("change", () => setShared("probe.draft", this.field.value()));
  }
  render() { return div().size_full().child(Input.new(this.field).size_full()); }
}"#,
        json!({"id":"root", "type":"row", "children":[
            {"id":"term", "type":"block", "content":{"terminal":"t1"}},
            {"id":"draft", "type":"block", "content":{"mod":"draft"}}
        ]}),
    );
    let draw = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.run_until_parked();
    };
    draw(cx);
    let at = view.update(cx, |this, _| this.bounds.borrow()["draft"].center());
    cx.simulate_click(at, Default::default());
    cx.simulate_keystrokes("a");
    assert_eq!(crate::mods::shared("probe.draft"), Some(json!("a")));
    for hide in [false, true] {
        for id in ["dialog", "popup"] {
            view.update_in(cx, |this, window, cx| {
                this.open_overlay(
                    id.into(),
                    json!({"kind":id,"layout":{"type":"row","children":[]}}),
                    window,
                    cx,
                );
            });
            draw(cx);
        }
        if hide {
            view.update_in(cx, |this, window, cx| {
                this.run("layout.hide", json!({"id":"draft"}), window, cx);
            });
            draw(cx);
        }
        for id in ["popup", "dialog"] {
            view.update_in(cx, |this, window, cx| this.close_overlay(id, window, cx));
            draw(cx);
        }
        if hide {
            view.update_in(cx, |this, window, _| {
                assert!(this.copies.contains_key("draft"));
                assert!(this.focus.is_focused(window));
            });
        } else {
            cx.simulate_keystrokes("b");
            assert_eq!(crate::mods::shared("probe.draft"), Some(json!("ab")));
        }
    }
}

#[gpui::test]
fn text_blur_gives_the_keyboard_back_to_the_terminal(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let probe = r#"import { View, div } from "gpui-kit";
import { Input, InputState } from "gpui-base";
import { nextCommand, setShared } from "herdr";

export default class Probe extends View {
  init(_, cx) {
    this.field = InputState.new({ value: "search" });
    this.field.on("focus", () => setShared("probe.focused", true));
    this.field.on("blur", () => setShared("probe.blurred", this.field.value()));
    cx.spawn(async () => {
      for (;;) {
        if (await nextCommand() === "focus") this.field.focus();
      }
    });
  }
  render() {
    return div().size_full()
      .on_key_down((event, cx) => {
        if (event.key === "escape") {
          this.field.blur();
          cx.stop_propagation();
        }
      })
      .child(Input.new(this.field));
  }
}
"#;
    let (view, cx) = open_window(
        cx,
        "probe",
        probe,
        json!({
            "id": "root", "type": "row", "children": [
                { "id": "main", "type": "block", "content": { "tab": "active" } },
                { "id": "probe", "type": "block", "content": { "mod": "probe" } }
            ]
        }),
    );
    cx.update(|window, cx| {
        window.activate_window();
        view.update(cx, |this, cx| {
            this.model.add_space(
                "s1",
                "one",
                "",
                crate::model::Tab::new("a", "a", "pa", "t1"),
            );
            this.inventory
                .live
                .insert("t1".into(), json!({ "address": "t1" }));
            this.sync_views(window, cx);
        });
    });
    let settle = |cx: &mut gpui::VisualTestContext| {
        for _ in 0..3 {
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
    };
    settle(cx);
    cx.update(|window, cx| view.update(cx, |this, cx| this.focus_block("probe", window, cx)));
    settle(cx);
    assert_eq!(crate::mods::shared("probe.focused"), Some(json!(true)));

    cx.simulate_keystrokes("escape");
    settle(cx);

    assert_eq!(crate::mods::shared("probe.blurred"), Some(json!("search")));
    cx.update(|window, cx| {
        let this = view.read(cx);
        assert!(this.terms["pa"].focus.is_focused(window));
    });
}

#[test]
fn composition_focus_only_uses_visible_terminal_blocks() {
    let chrome: crate::layout::Node = serde_json::from_value(serde_json::json!({
        "id": "composition", "type": "row", "children": [
            { "id": "left", "type": "block", "content": {"terminal": "t1"} },
            { "id": "right", "type": "block", "content": {"terminal": "other/t2"} },
            { "id": "hidden", "type": "block", "hidden": true, "content": {"terminal": "t3"} },
            { "id": "tabs", "type": "block", "content": {"tab": "active"} }
        ]
    }))
    .unwrap();
    assert_eq!(
        crate::window::input::terminal_block(&chrome, Some("left")).and_then(|n| n.terminal()),
        Some("t1")
    );
    assert_eq!(
        crate::window::input::terminal_block(&chrome, Some("right")).and_then(|n| n.terminal()),
        Some("other/t2")
    );
    for id in [
        None,
        Some("hidden"),
        Some("tabs"),
        Some("source-pane"),
        Some("overlay:term"),
    ] {
        assert!(crate::window::input::terminal_block(&chrome, id).is_none());
    }
}
