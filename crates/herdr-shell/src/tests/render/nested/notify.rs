use super::{change_callback, mounted_child};
use crate::tests::render::draw_once;
use crate::tests::window::{draw_view, isolated_runtime, snapshot_text};
use gpui::TestAppContext;

#[gpui::test]
fn targeted_notify_accepts_a_child_created_in_the_same_init(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View } from "gpui-kit";

class Child extends View {
  init(props) { this.shared = props.shared; }
  render() { return `child:${this.shared.label}`; }
}

export default class Parent extends View {
  init(_props, cx) {
    this.shared = { label: "before" };
    this.child = cx.new(Child, { shared: this.shared });
    this.shared.label = "after";
    cx.notify(this.child);
  }
  render() { return this.child; }
}
"#;
    let view_type = runtime
        .load_source("targeted-notify-during-init.js", source)
        .expect("load");
    let (parent, mut context) = draw_once(cx, &runtime, &view_type);
    let child = mounted_child(&mut context, &parent);
    let child_tree = snapshot_text(&mut context, &child);
    assert!(child_tree.contains("child:after"), "{child_tree}");
}

#[gpui::test]
fn targeted_notify_rebuilds_the_child_without_running_update(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View } from "gpui-kit";
import { v_flex, Checkbox } from "gpui-base";

class Child extends View {
  init(props) {
    this.shared = props.shared;
    this.renders = 0;
    this.updates = 0;
  }
  update() { this.updates += 1; }
  render() {
    this.renders += 1;
    return `child:${this.shared.label}:renders=${this.renders}:updates=${this.updates}`;
  }
}

export default class Parent extends View {
  init(_props, cx) {
    this.renders = 0;
    this.shared = { label: "before" };
    this.child = cx.new(Child, { shared: this.shared });
  }
  render() {
    this.renders += 1;
    return v_flex()
      .child(
        Checkbox.new("notify-child")
          .on_change((_checked, cx) => {
            this.shared.label = "after";
            cx.notify(this.child);
            cx.notify(this.child);
          })
          .child(`parent renders:${this.renders}`),
      )
      .child(this.child);
  }
}
"#;
    let view_type = runtime
        .load_source("targeted-notify.js", source)
        .expect("load");
    let (parent, mut context) = draw_once(cx, &runtime, &view_type);
    let child = mounted_child(&mut context, &parent);
    let callback = change_callback(&mut context, &parent, "notify-child");
    let before = runtime.metrics().read();

    context.update(|window, cx| runtime.dispatch_change(callback, true, window, cx));
    draw_view(&mut context, &parent);

    let delta = runtime.metrics().read().since(&before);
    assert_eq!(delta.script_renders(), 1, "two notifications coalesce");
    let parent_tree = snapshot_text(&mut context, &parent);
    assert!(parent_tree.contains("parent renders:1"), "{parent_tree}");
    let child_tree = snapshot_text(&mut context, &child);
    assert!(
        child_tree.contains("child:after:renders=2:updates=0"),
        "{child_tree}"
    );
}

#[gpui::test]
fn targeted_notify_rejects_malformed_and_released_entities(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View } from "gpui-kit";
import { v_flex, Checkbox } from "gpui-base";

class Child extends View { render() { return "child"; } }

export default class Parent extends View {
  init(_props, cx) {
    this.child = cx.new(Child);
    this.showChild = true;
    this.error = "none";
  }
  render() {
    return v_flex()
      .child(Checkbox.new("malformed").on_change((_checked, cx) => {
        try { cx.notify({}); }
        catch (error) { this.error = error.message; cx.notify(); }
      }))
      .child(Checkbox.new("released").on_change((_checked, cx) => {
        this.showChild = false;
        this.child.release();
        try { cx.notify(this.child); }
        catch (error) { this.error = error.message; cx.notify(); }
      }))
      .child(this.error)
      .children(this.showChild ? [this.child] : []);
  }
}
"#;
    let view_type = runtime
        .load_source("targeted-notify-errors.js", source)
        .expect("load");
    let (parent, mut context) = draw_once(cx, &runtime, &view_type);

    let malformed = change_callback(&mut context, &parent, "malformed");
    context.update(|window, cx| runtime.dispatch_change(malformed, true, window, cx));
    draw_view(&mut context, &parent);
    assert!(snapshot_text(&mut context, &parent).contains("expects an Entity"));

    let released = change_callback(&mut context, &parent, "released");
    context.update(|window, cx| runtime.dispatch_change(released, true, window, cx));
    draw_view(&mut context, &parent);
    let released_tree = snapshot_text(&mut context, &parent);
    assert!(
        released_tree.contains("expects a live Entity"),
        "{released_tree}"
    );
}
