use crate::tests::render::RootedScriptView;
use crate::tests::window::{blank_window, draw_view, isolated_runtime, snapshot_text};
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};
use std::ops::Deref;
use std::rc::Rc;

#[gpui::test]
fn a_released_nested_view_cannot_be_mounted_again(cx: &mut TestAppContext) {
    let message = nested_view_build_error(
        cx,
        "released-nested-view.js",
        r#"
import { div, View } from "gpui-kit";
class Child extends View { render() { return "child"; } }
export default class Parent extends View {
  init(_props, cx) {
    this.child = cx.new(Child);
    if (!this.child.release()) throw new Error("the live child was not released");
  }
  render() { return this.child; }
}
"#,
    );
    assert!(message.contains("released"), "unexpected error: {message}");
}

#[gpui::test]
fn a_nested_view_handle_can_only_be_mounted_once_per_snapshot(cx: &mut TestAppContext) {
    let message = nested_view_build_error(
        cx,
        "duplicate-nested-view.js",
        r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";
class Child extends View { render() { return "child"; } }
export default class Parent extends View {
  init(_props, cx) { this.child = cx.new(Child); }
  render(cx) {
    return v_flex().child(this.child).child(this.child);
  }
}
"#,
    );
    assert!(
        message.contains("once") && message.contains("snapshot"),
        "unexpected error: {message}"
    );
}

#[gpui::test]
fn nested_view_creation_rejects_constructible_non_view_functions(cx: &mut TestAppContext) {
    let message = nested_view_build_error(
        cx,
        "nested-view-class-contract.js",
        r#"
import { div, View } from "gpui-kit";
function ConstructibleButNotAView() {}
export default class Parent extends View {
  render(cx) {
    cx.new(ConstructibleButNotAView);
    return "parent";
  }
}
"#,
    );
    assert!(
        message.contains("expects a View subclass"),
        "unexpected class validation error: {message}"
    );
}

/// Constructor/init failures cannot be drained re-entrantly into the native
/// call, so the explicit synchronous API contract reports them from the
/// enclosing host entry. The failed public create still rolls back everything
/// it retained before that error reached Rust.
#[gpui::test]
fn public_nested_constructor_failure_reaches_the_host_boundary_and_rolls_back(
    cx: &mut TestAppContext,
) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { InputState } from "gpui-base";
class Child extends View {
  // `init` is where a view is handed a context, so it is where a view that
  // allocates can allocate. A `constructor` has none, which is the point of
  // this fixture: the rollback still has to reach what it made.
  init(_props, cx) {
    this.input = InputState.new({ value: "constructor allocation" });
    this.tick = cx.timer.every(60_000, () => {});
    throw new Error("child constructor rejected");
  }
  render() { return "unreachable"; }
}
export default class Parent extends View {
  init(_props, cx) { this.child = cx.new(Child); }
  render(cx) { return "parent"; }
}
"#;
    let tasks = crate::quickjs::task_count();
    let view_type = runtime
        .load_source("nested-public-constructor-failure.js", source)
        .expect("load");
    let mut context = blank_window(cx);
    let error = context
        .update(|window, cx| runtime.instantiate_view(&view_type, window, cx))
        .expect_err("the enclosing host entry must report constructor failure");
    assert!(
        error.to_string().contains("child constructor rejected"),
        "{error}"
    );
    assert!(runtime.entities().is_empty());
    assert_eq!(runtime.nested_view_alias_count(), 0);
    assert_eq!(crate::quickjs::task_count(), tasks);
}

#[gpui::test]
fn nested_view_creation_updates_and_release_are_rejected_during_render(cx: &mut TestAppContext) {
    let creation = nested_view_build_error(
        cx,
        "nested-view-created-in-render.js",
        r#"
import { div, View } from "gpui-kit";
class Child extends View { render(cx) { return "child"; } }
export default class Parent extends View {
  render(cx) {
    cx.new(Child);
    return "parent";
  }
}
"#,
    );
    assert!(
        creation.contains("cx.new") && creation.contains("during render"),
        "unexpected creation error: {creation}"
    );

    let update = nested_view_build_error(
        cx,
        "nested-view-updated-in-render.js",
        r#"
import { div, View } from "gpui-kit";
class Child extends View { render() { return "child"; } }
export default class Parent extends View {
  init(_props, cx) { this.child = cx.new(Child); }
  render() {
    this.child.set_props({ value: 2 });
    return "parent";
  }
}
"#,
    );
    assert!(
        update.contains("set_props") && update.contains("during render"),
        "unexpected update error: {update}"
    );

    let release = nested_view_build_error(
        cx,
        "nested-view-released-in-render.js",
        r#"
import { div, View } from "gpui-kit";
class Child extends View { render() { return "child"; } }
export default class Parent extends View {
  init(_props, cx) { this.child = cx.new(Child); }
  render(cx) {
    this.child.release();
    return "parent";
  }
}
"#,
    );
    assert!(
        release.contains("release") && release.contains("during render"),
        "unexpected release error: {release}"
    );
}

/// Layout callbacks can catch their own API errors. Publishing the messages in
/// the next parent snapshot proves the call failed at the JavaScript call site
/// and that the diagnostic names layout rather than the broader render path.
#[gpui::test]
fn nested_view_creation_updates_and_release_name_the_layout_phase(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { v_flex, v_virtual_list, Button } from "gpui-base";
class Child extends View { render() { return "child"; } }
export default class Parent extends View {
  init(_props, cx) {
    this.child = cx.new(Child);
    this.errors = [];
  }
  render(cx) {
    return v_flex()
      .w(300)
      .h(80)
      .child(Button.new("publish").h(40).on_click((_event, cx) => cx.notify()).child(this.errors.join(" | ")))
      .child(v_virtual_list("rows", 1, 40, (index) => String(index), (_range, cx) => {
        this.errors = [];
        // The renderer's own `cx`, not the render pass's: the outer one names a
        // call the nested layout scope has already replaced.
        try { cx.new(Child); } catch (error) { this.errors.push(String(error)); }
        try { this.child.set_props({ value: 2 }); } catch (error) { this.errors.push(String(error)); }
        try { this.child.release(); } catch (error) { this.errors.push(String(error)); }
        return ["row"];
      }));
  }
}
"#;
    let view_type = runtime
        .load_source("nested-view-layout-phase.js", source)
        .expect("load");
    let runtime_for_view = Rc::clone(&runtime);
    let window = cx.add_window(move |window, cx| {
        let parent = runtime_for_view
            .instantiate_view(&view_type, window, cx)
            .expect("instantiate parent");
        RootedScriptView(parent)
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    context.update(|window, cx| window.draw(cx).clear(cx));
    let parent = window
        .root(&mut context)
        .expect("parent view")
        .read_with(&context, |root, _| root.0.clone());
    context.simulate_click(point(px(20.), px(20.)), Modifiers::default());
    context.run_until_parked();
    context.update(|window, cx| window.draw(cx).clear(cx));

    let tree = snapshot_text(&mut context, &parent);
    assert!(tree.contains("cx.new"), "creation error missing: {tree}");
    assert!(tree.contains("set_props"), "update error missing: {tree}");
    assert!(tree.contains("release"), "release error missing: {tree}");
    assert!(tree.matches("during layout").count() >= 3, "{tree}");
}

fn nested_view_build_error(cx: &mut TestAppContext, name: &str, source: &str) -> String {
    let runtime = isolated_runtime(cx);
    let view_type = runtime.load_source(name, source).expect("load");
    let mut context = blank_window(cx);
    let parent = context
        .update(|window, cx| runtime.instantiate_view(&view_type, window, cx))
        .expect("instantiate parent");
    draw_view(&mut context, &parent);
    context.update(|_, cx| {
        parent
            .read(cx)
            .build_error()
            .expect("the nested-view call must fail where it was written")
            .to_owned()
    })
}
