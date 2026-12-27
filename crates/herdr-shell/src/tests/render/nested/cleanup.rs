use crate::ScriptView;
use crate::tests::window::{blank_window, draw_view, isolated_runtime, snapshot_text};
use gpui::{TestAppContext, VisualTestContext};

/// A generic `with_js` nested inside child construction must not recursively
/// consume the operations that follow that construction. The first update is
/// ordered after its create, and each grandchild remains owned by the child
/// whose init requested it.
#[gpui::test]
fn nested_view_operations_from_one_job_are_fifo_and_keep_descendant_ownership(
    cx: &mut TestAppContext,
) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { v_flex, Checkbox } from "gpui-base";

class Grandchild extends View {
  render() { return "grandchild"; }
}

class Child extends View {
  init(props, cx) {
    this.label = props.label;
    this.grandchild = cx.new(Grandchild);
  }
  update(props) { this.label = props.label; }
  render() {
    return v_flex().child(this.label).child(this.grandchild);
  }
}

export default class Parent extends View {
  init(_props, cx) {
    this.first = cx.new(Child, { label: "first" });
    this.first.set_props({ label: "updated" });
    this.second = cx.new(Child, { label: "second" });
  }
  render(cx) {
    return v_flex()
      .child(Checkbox.new("release-first").on_change(() => this.first.release()))
      .child(this.first)
      .child(this.second);
  }
}
"#;
    let view_type = runtime
        .load_source("nested-view-fifo.js", source)
        .expect("load");
    let mut context = blank_window(cx);
    let parent = context
        .update(|window, cx| runtime.instantiate_view(&view_type, window, cx))
        .expect("the queued creates and update must apply in source order");

    draw_view(&mut context, &parent);
    let children = context.update(|_, cx| {
        let snapshot = parent.read(cx).snapshot().expect("parent snapshot");
        (0..snapshot.len() as u32)
            .filter_map(|id| snapshot.arena().node(id))
            .filter_map(|node| match node.component() {
                Some(crate::view::spec::Component::ChildView(child)) => Some(child.view().clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    });
    assert_eq!(children.len(), 2);
    let trees = context.update(|_, cx| {
        children
            .iter()
            .map(|child| {
                child
                    .read(cx)
                    .snapshot()
                    .map(crate::RenderSnapshot::debug_tree)
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
    });
    assert!(trees[0].contains("updated"), "first child: {}", trees[0]);
    assert!(trees[1].contains("second"), "second child: {}", trees[1]);
    assert_eq!(
        runtime.entities().len(),
        4,
        "two children and their two owned grandchildren must be retained"
    );

    let release = context.update(|_, cx| {
        let snapshot = parent.read(cx).snapshot().expect("parent snapshot");
        (0..snapshot.len() as u32)
            .filter_map(|id| snapshot.arena().node(id))
            .find(|node| {
                matches!(
                    node.component(),
                    Some(crate::view::spec::Component::Checkbox(id)) if id == "release-first"
                )
            })
            .and_then(|node| {
                node.ops().iter().find_map(|op| match op {
                    crate::view::spec::SpecOp::Callback("on_change", id) => Some(*id),
                    _ => None,
                })
            })
            .expect("release callback")
    });
    context.update(|window, cx| runtime.dispatch_change(release, true, window, cx));
    assert_eq!(
        runtime.entities().len(),
        2,
        "releasing the first child must release its grandchild, not its sibling subtree"
    );
    assert!(context.update(|_, cx| children[0].read(cx).snapshot().is_none()));
    assert!(context.update(|_, cx| children[1].read(cx).snapshot().is_some()));
}

/// A release requested by the caller's promise wave while its queued create is
/// becoming a real entity must be ordered after that create, not report a
/// spurious miss and leave the child live.
#[gpui::test]
fn a_release_during_nested_view_creation_retires_the_candidate(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
class Child extends View { render() { return "child"; } }
export default class Parent extends View {
  init(_props, cx) {
    this.released = false;
    this.child = cx.new(Child);
    Promise.resolve().then(() => { this.released = this.child.release(); });
  }
  render(cx) { return `released:${this.released}`; }
}
"#;
    let view_type = runtime
        .load_source("nested-view-in-flight-release.js", source)
        .expect("load");
    let mut context = blank_window(cx);
    let parent = context
        .update(|window, cx| runtime.instantiate_view(&view_type, window, cx))
        .expect("instantiate parent");

    draw_view(&mut context, &parent);
    let tree = snapshot_text(&mut context, &parent);
    assert!(tree.contains("released:true"), "{tree}");
    assert!(runtime.entities().is_empty(), "the candidate remained live");
}

/// A throwing update runs against an isolated instance and a retained-work
/// checkpoint. Neither object fields nor entities/tasks created by its causal
/// wave may become part of the live child.
#[gpui::test]
fn failed_nested_update_rolls_back_script_fields_entities_and_tasks(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { v_flex, Checkbox, InputState } from "gpui-base";

class Child extends View {
  init() {
    this.callback = () => {};
    this.callback.label = "callable-good";
    this.state = { label: "good", clicks: 0 };
  }
  update(props) {
    this.state.label = props.label;
    this.state.partial = "must disappear";
    this.callback.label = "callable-bad";
    this.input = InputState.new({ value: "must roll back" });
    this.tick = cx.timer.every(60_000, () => {});
    Promise.resolve().then(() => {
      this.later = InputState.new({ value: "causal rollback" });
    });
    throw new Error("reject update");
  }
  render(cx) {
    return Checkbox.new("child-after-failure")
      .on_change((_checked, cx) => { this.state.clicks += 1; cx.notify(); })
      .child(`${this.state.label}:${this.state.clicks}:${this.state.partial ?? "clean"}:${this.callback.label}`);
  }
}

export default class Parent extends View {
  init(_props, cx) { this.child = cx.new(Child); }
  render(cx) {
    return v_flex()
      .child(Checkbox.new("fail-update").on_change(() => {
        this.child.set_props({ label: "half committed" });
      }))
      .child(this.child);
  }
}
"#;
    let view_type = runtime
        .load_source("nested-update-rollback.js", source)
        .expect("load");
    let mut context = blank_window(cx);
    let parent = context
        .update(|window, cx| runtime.instantiate_view(&view_type, window, cx))
        .expect("instantiate parent");
    draw_view(&mut context, &parent);
    let child = context.update(|_, cx| {
        let snapshot = parent.read(cx).snapshot().expect("parent snapshot");
        (0..snapshot.len() as u32)
            .filter_map(|id| snapshot.arena().node(id))
            .find_map(|node| match node.component() {
                Some(crate::view::spec::Component::ChildView(child)) => Some(child.view().clone()),
                _ => None,
            })
            .expect("child")
    });
    let change =
        |context: &mut VisualTestContext, view: &gpui::Entity<ScriptView>, target: &str| {
            context.update(|_, cx| {
                let snapshot = view.read(cx).snapshot().expect("snapshot");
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
                    .expect("change callback")
            })
        };
    let retained_before = runtime.entities().len();
    let aliases_before = runtime.nested_view_alias_count();
    let tasks_before = crate::quickjs::task_count();
    let fail = change(&mut context, &parent, "fail-update");
    context.update(|window, cx| runtime.dispatch_change(fail, true, window, cx));
    assert_eq!(runtime.entities().len(), retained_before);
    assert_eq!(runtime.nested_view_alias_count(), aliases_before);
    assert_eq!(crate::quickjs::task_count(), tasks_before);

    // Force a fresh child build through its pre-update callback. If `update`
    // touched the live object this would expose "half committed" here.
    let refresh = change(&mut context, &child, "child-after-failure");
    context.update(|window, cx| runtime.dispatch_change(refresh, true, window, cx));
    draw_view(&mut context, &parent);
    let tree = snapshot_text(&mut context, &child);
    assert!(
        tree.contains("good:1:clean:callable-good"),
        "failed update leaked into child: {tree}"
    );
}
