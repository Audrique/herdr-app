use crate::window::tests::*;

#[gpui::test]
fn focused_selection_follows_the_terminal_receiving_commands(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !in_private_process(&[]) {
        return;
    }
    let probe = r#"import { View, div } from "gpui-kit";
import { focused, setShared } from "herdr";
export default class Probe extends View {
  render() {
    const value = focused();
    const text = JSON.stringify(value);
    if (text !== this.last) {
      this.last = text;
      setShared("probe.focused", value);
    }
    return div();
  }
}
"#;
    let (view, cx) = open_window(
        cx,
        "selection-probe",
        probe,
        json!({
            "id": "root", "type": "row", "children": [
                {"id": "main", "type": "block", "content": {"tab": "active"}},
                {"id": "agent", "type": "block", "content": {"agent": "focused"}},
                {"id": "probe", "type": "block", "content": {"mod": "selection-probe"}}
            ],
            "floating": [{"id": "float", "content": {"terminal": "t2"}}]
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
            for address in ["t1", "t2", "t3"] {
                this.inventory
                    .live
                    .insert(address.into(), json!({"address": address}));
            }
            this.agent = Some("t3".into());
            this.sync_views(window, cx);
        })
    });
    cx.run_until_parked();
    for (slot, col) in [("pa", 1), ("float:float", 2), ("agent", 3)] {
        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.terms[slot].focus.focus(window, cx);
                let result = this.run_as(
                    "terminal.select",
                    json!({"at": {"row": 0, "col": col}}),
                    false,
                    window,
                    cx,
                );
                assert!(result.get("error").is_none(), "{result}");
                assert_eq!(
                    this.focused_terminal(window, cx).unwrap().address,
                    this.terms[slot].address
                );
            })
        });
        cx.run_until_parked();
        let focused = crate::mods::shared("probe.focused").unwrap();
        assert_eq!(
            focused["terminal"], "t1",
            "logical identity stays with the model pane"
        );
        assert_eq!(
            focused["selection"]["end"],
            json!({"row": 0, "col": col}),
            "{slot}: {focused}"
        );
    }
    // Moving the keyboard alone must publish the destination's existing selection.
    for (slot, col) in [("float:float", 2), ("pa", 1), ("agent", 3)] {
        cx.update(|window, cx| {
            view.update(cx, |this, cx| this.terms[slot].focus.focus(window, cx))
        });
        cx.run_until_parked();
        let focused = crate::mods::shared("probe.focused").unwrap();
        assert_eq!(
            focused["selection"]["end"],
            json!({"row": 0, "col": col}),
            "{slot}: {focused}"
        );
    }
    view.update_in(cx, |this, window, cx| {
        let shown = |app: &crate::window::AppWindow| {
            app.visible_addresses()
                .into_iter()
                .collect::<std::collections::BTreeSet<_>>()
        };
        this.inventory
            .live
            .insert("t4".into(), json!({"address":"t4"}));
        this.swapped.insert("pa".into(), "t4".into());
        this.sync_views(window, cx);
        assert!(
            this.terms.contains_key("pa"),
            "swapping retains the original view"
        );
        assert_eq!(shown(this), ["t2", "t3", "t4"].map(String::from).into());

        // The agent block can still display the covered pane's original terminal.
        this.agent = Some("t1".into());
        this.sync_views(window, cx);
        assert!(this.agent_view("agent", "t1").is_some());
        assert!(
            !this.terms.contains_key("agent"),
            "the block reuses the original pane"
        );
        assert_eq!(shown(this), ["t1", "t2", "t4"].map(String::from).into());
    });
}
