use crate::ScriptView;
use crate::tests::window::{blank_window, draw_view, isolated_runtime, snapshot_text};
use gpui::{TestAppContext, VisualTestContext};

/// A nested view is a retained invalidation boundary, not an inline rendering
/// helper. Initial props, parent-driven updates and child callbacks all reach
/// the child instance, while the parent's published description stays put.
#[gpui::test]
fn nested_view_updates_and_callbacks_rebuild_only_the_child(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { v_flex, Checkbox, InputState } from "gpui-base";

class Child extends View {
  init(props) {
    this.label = "pending";
    this.clicks = 0;
    Promise.resolve().then(() => {
      this.label = props.label;
      this.input = InputState.new({ value: "owned by child" });
    });
  }

  update(props) {
    Promise.resolve().then(() => { this.label = props.label; });
  }

  render(cx) {
    return Checkbox.new("child")
      .w(300)
      .h(40)
      .on_change((_checked, cx) => {
        const expected = this.clicks === 0 ? "before" : "after";
        if (this.label !== expected) return;
        this.clicks += 1;
        cx.notify();
      })
      .child(`${this.label}:${this.clicks}`);
  }
}

export default class Parent extends View {
  init(_props, cx) {
    this.renders = 0;
    this.child = cx.new(Child, { label: "before" });
  }

  render(cx) {
    this.renders += 1;
    return v_flex()
      .w(300)
      .h(80)
      .child(
        Checkbox.new("update-child")
          .w(300)
          .h(40)
          .on_change(() => this.child.set_props({ label: "after" }))
          .child(`parent renders:${this.renders}`),
      )
      .child(
        Checkbox.new("refresh-parent")
          .on_change((_checked, cx) => cx.notify()),
      )
      .child(this.child);
  }
}
"#;
    let view_type = runtime
        .load_source("nested-view-isolation.js", source)
        .expect("load");
    let mut context = blank_window(cx);
    let parent = context
        .update(|window, cx| runtime.instantiate_view(&view_type, window, cx))
        .expect("instantiate parent");

    draw_view(&mut context, &parent);
    assert_eq!(runtime.metrics().read().script_renders(), 2);
    let parent_tree = |context: &mut VisualTestContext| snapshot_text(context, &parent);
    assert!(parent_tree(&mut context).contains("parent renders:1"));
    let child = context.update(|_, cx| {
        let snapshot = parent.read(cx).snapshot().expect("parent snapshot");
        (0..snapshot.len() as u32)
            .filter_map(|id| snapshot.arena().node(id))
            .find_map(|node| match node.component() {
                Some(crate::view::spec::Component::ChildView(child)) => Some(child.view().clone()),
                _ => None,
            })
            .expect("retained child entity")
    });
    let change_callback =
        |context: &mut VisualTestContext, view: &gpui::Entity<ScriptView>, target: &str| {
            context.update(|_, cx| {
                let snapshot = view.read(cx).snapshot().expect("view snapshot");
                (0..snapshot.len() as u32)
                    .filter_map(|id| snapshot.arena().node(id))
                    .find(|node| {
                        matches!(
                            node.component(),
                            Some(crate::view::spec::Component::Checkbox(id)) if id == target
                        )
                    })
                    .and_then(|node| {
                        node.ops().iter().find_map(|op| match op {
                            crate::view::spec::SpecOp::Callback("on_change", id) => Some(*id),
                            _ => None,
                        })
                    })
                    .expect("on_change callback")
            })
        };

    // Initial props reached `init`: the child only notifies when its label is
    // the expected initial value.
    let callback = change_callback(&mut context, &child, "child");
    context.update(|window, cx| runtime.dispatch_change(callback, true, window, cx));
    draw_view(&mut context, &parent);
    assert_eq!(runtime.metrics().read().script_renders(), 3);
    assert!(parent_tree(&mut context).contains("parent renders:1"));

    // `set_props` refreshes the child once and does not rebuild the parent.
    let callback = change_callback(&mut context, &parent, "update-child");
    context.update(|window, cx| runtime.dispatch_change(callback, true, window, cx));
    draw_view(&mut context, &parent);
    assert_eq!(runtime.metrics().read().script_renders(), 4);
    assert!(parent_tree(&mut context).contains("parent renders:1"));

    // Replacing the parent snapshot does not retire the child's current
    // callback generation: the callback belongs to the child entity.
    let child_callback = change_callback(&mut context, &child, "child");
    let callback = change_callback(&mut context, &parent, "refresh-parent");
    context.update(|window, cx| runtime.dispatch_change(callback, true, window, cx));
    draw_view(&mut context, &parent);
    assert_eq!(runtime.metrics().read().script_renders(), 5);
    assert!(parent_tree(&mut context).contains("parent renders:2"));

    // The child callback only notifies after observing the updated props and
    // remains live across that parent snapshot replacement.
    context.update(|window, cx| runtime.dispatch_change(child_callback, true, window, cx));
    draw_view(&mut context, &parent);
    assert_eq!(runtime.metrics().read().script_renders(), 6);
    assert!(parent_tree(&mut context).contains("parent renders:2"));
}
