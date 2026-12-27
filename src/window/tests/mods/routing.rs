use crate::window::tests::*;
use gpui::{Entity, VisualTestContext};
use serde_json::{Value, json};

fn inbox(
    cx: &mut TestAppContext,
    name: &str,
) -> (Entity<crate::window::AppWindow>, VisualTestContext) {
    let script = r#"import { View, div } from "gpui-kit";
import { props, nextCommand, setShared, layout, openOverlay } from "herdr";
export default class Inbox extends View {
  init(_, cx) {
    const key = props()?.key;
    if (!key) return;
    if (key === "second.left") {
      setShared("overlay.id", openOverlay({kind:"window",mod:"inbox"}));
    }
    cx.spawn(async () => setShared(key, [await nextCommand(),layout().id]));
  }
  render() { return div(); }
}"#;
    let layout = json!({"id":name,"type":"row","children":[
        {"id":"left","type":"block","content":{"mod":"inbox","props":{"key":format!("{name}.left")}}},
        {"id":"right","type":"block","content":{"mod":"inbox","props":{"key":format!("{name}.right")}}},
        {"id":"hidden","type":"block","hidden":true,"content":{"mod":"inbox","props":{"key":format!("{name}.hidden")}}}
    ]});
    let (view, visual) = open_window(cx, "inbox", script, layout);
    visual.run_until_parked();
    (view, visual.clone())
}

#[gpui::test]
fn commands_reach_only_the_shown_copies_of_the_invoking_window(cx: &mut TestAppContext) {
    if !in_private_process(&[]) {
        return;
    }
    let a = inbox(cx, "first");
    let b = inbox(cx, "second");
    for ((view, mut visual), name) in [(a, "first"), (b, "second")] {
        let reply = visual.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.run_as(&format!("inbox.go-{name}"), Value::Null, false, window, cx)
            })
        });
        assert_eq!(reply, json!({"ok":true}));
        visual.run_until_parked();
        if name == "first" {
            assert_eq!(crate::mods::shared("second.left"), None);
        }
        for side in ["left", "right"] {
            assert_eq!(
                crate::mods::shared(&format!("{name}.{side}")),
                Some(json!([format!("go-{name}"), name]))
            );
        }
        assert_eq!(crate::mods::shared(&format!("{name}.hidden")), None);
    }
}

#[gpui::test]
fn requests_open_overlays_in_the_originating_window(cx: &mut TestAppContext) {
    if !in_private_process(&[]) {
        return;
    }
    let (a, _) = inbox(cx, "first");
    let (b, _) = inbox(cx, "second");
    let id = crate::mods::shared("overlay.id").unwrap();
    let owns_overlay = |view: &Entity<crate::window::AppWindow>, cx: &mut TestAppContext| {
        view.update(cx, |this, _| this.overlays.iter().any(|o| id == o.id))
    };
    assert_eq!((owns_overlay(&a, cx), owns_overlay(&b, cx)), (false, true));
}
