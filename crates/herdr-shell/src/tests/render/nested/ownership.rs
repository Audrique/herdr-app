use crate::ScriptView;
use crate::host::policy::Policy;
use crate::tests::window::{blank_window, draw_view, isolated_runtime, snapshot_text};
use gpui::{TestAppContext, VisualTestContext};
use std::rc::Rc;

/// Native retained-view tokens remain authority-bearing even when two
/// independently authorized applications intentionally share one runtime.
#[gpui::test]
fn nested_view_tokens_reject_foreign_application_mount_update_and_release(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let temp = crate::tests::TempTree::new("nested-token-provenance");
    let root = temp.path();
    let victim_dir = root.join("victim");
    let attacker_dir = root.join("attacker");
    std::fs::create_dir_all(&victim_dir).expect("victim directory");
    std::fs::create_dir_all(&attacker_dir).expect("attacker directory");
    std::fs::write(
        victim_dir.join("main.js"),
        r#"import { div, View } from "gpui-kit";
class Child extends View {
  init(props) { this.label = props.label; }
  update(props) { this.label = props.label; }
  render() { return this.label; }
}
export default class Victim extends View {
  init(_props, cx) { this.child = cx.new(Child, { label: "victim-intact" }); }
  render() { return this.child; }
}"#,
    )
    .expect("victim source");
    std::fs::write(
        attacker_dir.join("main.js"),
        r#"import { div, View } from "gpui-kit";
export default class Attacker extends View {
  init() {
    this.results = [];
    try { globalThis.__view_set_props(0, { label: "stolen" }); this.results.push("updated"); }
    catch (_) { this.results.push("update-refused"); }
    try { globalThis.__view_release(0); this.results.push("released"); }
    catch (_) { this.results.push("release-refused"); }
  }
  render(cx) {
    try { globalThis.__child_view(0); this.results.push("mounted"); }
    catch (_) { this.results.push("mount-refused"); }
    return this.results.join(",");
  }
}"#,
    )
    .expect("attacker source");

    let victim_type = runtime
        .load_app(&victim_dir, "main.js")
        .expect("load victim");
    let attacker_type = runtime
        .load_app(&attacker_dir, "main.js")
        .expect("load attacker");
    let victim_policy = Rc::new(Policy::default());
    let attacker_policy = Rc::new(Policy::default());
    let mut context = blank_window(cx);
    let victim = context
        .update(|window, cx| {
            runtime.instantiate_view_with_policy(&victim_type, victim_policy.clone(), window, cx)
        })
        .expect("instantiate victim");
    draw_view(&mut context, &victim);
    let victim_child = context.update(|_, cx| {
        let snapshot = victim.read(cx).snapshot().expect("victim snapshot");
        (0..snapshot.len() as u32)
            .filter_map(|id| snapshot.arena().node(id))
            .find_map(|node| match node.component() {
                Some(crate::view::spec::Component::ChildView(child)) => Some(child.view().clone()),
                _ => None,
            })
            .expect("victim child")
    });
    let attacker = context
        .update(|window, cx| {
            runtime.instantiate_view_with_policy(
                &attacker_type,
                attacker_policy.clone(),
                window,
                cx,
            )
        })
        .expect("foreign operations must be synchronously catchable");
    draw_view(&mut context, &attacker);
    let tree = |view: &gpui::Entity<ScriptView>, context: &mut VisualTestContext| {
        snapshot_text(context, view)
    };
    assert!(tree(&victim_child, &mut context).contains("victim-intact"));
    let attacker_tree = tree(&attacker, &mut context);
    assert!(attacker_tree.contains("update-refused"), "{attacker_tree}");
    assert!(attacker_tree.contains("release-refused"), "{attacker_tree}");
    assert!(attacker_tree.contains("mount-refused"), "{attacker_tree}");
}

/// The public release method is the complete subtree teardown boundary: typed
/// records, opaque aliases, tasks, callbacks and frame-retained snapshots all
/// retire together while the parent stays mounted.
#[gpui::test]
fn public_nested_release_retires_descendants_callbacks_tasks_snapshots_and_aliases(
    cx: &mut TestAppContext,
) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { v_flex, Checkbox, InputState } from "gpui-base";
class Grandchild extends View {
  init(_props, cx) {
    this.input = InputState.new({ value: "grandchild" });
    this.tick = cx.timer.every(60_000, () => {});
  }
  render() { return Checkbox.new("grandchild-event").on_change(() => {}).child("grandchild"); }
}
class Child extends View {
  init(_props, cx) {
    this.input = InputState.new({ value: "child" });
    this.tick = cx.timer.every(60_000, () => {});
    this.grandchild = cx.new(Grandchild);
  }
  render() {
    return v_flex()
      .child(Checkbox.new("child-event").on_change(() => {}).child("child"))
      .child(this.grandchild);
  }
}
export default class Parent extends View {
  init(_props, cx) { this.child = cx.new(Child); }
  render(cx) {
    return v_flex()
      .child(Checkbox.new("release-subtree").on_change(() => this.child.release()))
      .child(this.child);
  }
}
"#;
    let baseline_tasks = crate::quickjs::task_count();
    let view_type = runtime
        .load_source("nested-public-release-cleanup.js", source)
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
    let grandchild = context.update(|_, cx| {
        let snapshot = child.read(cx).snapshot().expect("child snapshot");
        (0..snapshot.len() as u32)
            .filter_map(|id| snapshot.arena().node(id))
            .find_map(|node| match node.component() {
                Some(crate::view::spec::Component::ChildView(child)) => Some(child.view().clone()),
                _ => None,
            })
            .expect("grandchild")
    });
    assert_eq!(runtime.entities().len(), 4);
    assert_eq!(runtime.nested_view_alias_count(), 2);
    assert_eq!(crate::quickjs::task_count(), baseline_tasks + 2);
    assert_eq!(runtime.live_callbacks(), 3);

    let release = context.update(|_, cx| {
        let snapshot = parent.read(cx).snapshot().expect("parent snapshot");
        (0..snapshot.len() as u32)
            .filter_map(|id| snapshot.arena().node(id))
            .find(|node| {
                matches!(
                    node.component(),
                    Some(crate::view::spec::Component::Checkbox(id)) if id == "release-subtree"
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

    assert!(runtime.entities().is_empty());
    assert_eq!(runtime.nested_view_alias_count(), 0);
    assert_eq!(crate::quickjs::task_count(), baseline_tasks);
    assert_eq!(
        runtime.live_callbacks(),
        1,
        "only the still-mounted parent's release callback may remain live"
    );
    assert!(context.update(|_, cx| child.read(cx).snapshot().is_none()));
    assert!(context.update(|_, cx| grandchild.read(cx).snapshot().is_none()));
}

/// Child rendering uses the same transactional snapshot publication as a root:
/// a failed replacement build records the error but leaves the last good child
/// description mounted, without rebuilding the parent.
#[gpui::test]
fn child_render_failure_preserves_its_previous_good_snapshot(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { v_flex, Checkbox } from "gpui-base";
class Child extends View {
  init() { this.fail = false; }
  render(cx) {
    if (this.fail) throw new Error("child render rejected");
    return Checkbox.new("break-child")
      .on_change((_checked, cx) => { this.fail = true; cx.notify(); })
      .child("last good child");
  }
}
export default class Parent extends View {
  init(_props, cx) { this.renders = 0; this.child = cx.new(Child); }
  render(cx) {
    this.renders += 1;
    return v_flex().child(`parent:${this.renders}`).child(this.child);
  }
}
"#;
    let view_type = runtime
        .load_source("nested-child-render-failure.js", source)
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
    let previous = context.update(|_, cx| {
        child
            .read(cx)
            .snapshot()
            .expect("good child snapshot")
            .debug_tree()
    });
    let callback = context.update(|_, cx| {
        let snapshot = child.read(cx).snapshot().expect("child snapshot");
        (0..snapshot.len() as u32)
            .filter_map(|id| snapshot.arena().node(id))
            .find_map(|node| {
                node.ops().iter().find_map(|op| match op {
                    crate::view::spec::SpecOp::Callback("on_change", id) => Some(*id),
                    _ => None,
                })
            })
            .expect("child callback")
    });
    context.update(|window, cx| runtime.dispatch_change(callback, true, window, cx));
    draw_view(&mut context, &parent);

    context.update(|_, cx| {
        let child = child.read(cx);
        assert_eq!(
            child.snapshot().map(crate::RenderSnapshot::debug_tree),
            Some(previous)
        );
        assert!(
            child
                .build_error()
                .is_some_and(|error| error.contains("child render rejected"))
        );
        let parent = parent.read(cx);
        let tree = parent
            .snapshot()
            .map(crate::RenderSnapshot::debug_tree)
            .unwrap_or_default();
        assert!(tree.contains("parent:1"), "parent rebuilt: {tree}");
    });
}
