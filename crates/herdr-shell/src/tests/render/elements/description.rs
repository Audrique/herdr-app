use crate::ScriptView;
use crate::tests::render::{
    COUNTER, ENTRY, render_error, render_spec, script_object, script_window,
};
use crate::tests::window::{draw_view, isolated_runtime};
use gpui::{AppContext as _, TestAppContext};

#[gpui::test]
fn a_script_view_produces_an_element_description(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);

    let view_type = runtime.load_source(ENTRY, COUNTER).expect("load");

    let tree = render_spec(cx, &runtime, &view_type).expect("render");

    assert!(tree.starts_with("v_flex"), "unexpected root: {tree}");
    assert!(tree.contains("text \"Count: 0\""), "missing label: {tree}");
    assert!(
        tree.contains("Button \"increment\""),
        "missing button: {tree}"
    );
    assert!(tree.contains(":on_click(fn)"), "missing handler: {tree}");
}

#[gpui::test]
fn element_map_returns_the_transform_result(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";

export default class MappedElement extends View {
  render(cx) {
    return div().map((root) =>
      root.id("mapped-root").child(div().map(() => "mapped child"))
    );
  }
}
"#;
    let view_type = runtime
        .load_source("mapped-element.js", source)
        .expect("load");
    let tree = render_spec(cx, &runtime, &view_type).expect("render");

    assert!(tree.contains("mapped-root"), "missing mapped root: {tree}");
    assert!(
        tree.contains("text \"mapped child\""),
        "missing mapped result: {tree}"
    );
}

#[gpui::test]
fn a_full_color_image_survives_script_render_and_materialize(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View, image } from "gpui-kit";
export default class BrandImage extends View {
  render(cx) { return image("assets/brand.svg").size(28); }
}
"#;
    let view_type = runtime.load_source("brand-image.js", source).expect("load");
    let (object, mut context) = script_object(cx, &runtime, &view_type);
    let tree = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("render");

    assert!(tree.contains("image \"assets/brand.svg\""), "{tree}");
    let view = context.update(|_, cx| cx.new(|_| ScriptView::new(runtime, object)));
    draw_view(&mut context, &view);
}

fn rejected_tree(cx: &mut TestAppContext, body: &str, reason: &str) {
    let source = format!(
        r#"
import {{ div, View }} from "gpui-kit";
export default class extends View {{
  render() {{
    const a = div(), b = div(), c = div();
    {body}
  }}
}}
"#
    );
    let error = render_error(cx, "element.js", &source);
    assert!(error.contains(reason), "{body} — {error}");
}

#[gpui::test]
fn an_element_has_one_owner(cx: &mut TestAppContext) {
    rejected_tree(
        cx,
        "return a.child(b).child(b);",
        "already added to a parent",
    );
    rejected_tree(cx, "a.child(b); return b;", "already added to a parent");
    rejected_tree(cx, "a.content(b); return b;", "named slot");
}

#[gpui::test]
fn a_named_slot_cannot_complete_a_cycle(cx: &mut TestAppContext) {
    // Return an unrelated root so a broken implementation cannot recurse in the debug dump.
    for body in [
        "a.content(a); return div();",
        "a.content(b); b.child(a); return div();",
        "b.content(c); a.child(b); c.content(a); return div();",
    ] {
        rejected_tree(cx, body, "cannot be added to itself");
    }
}

#[gpui::test]
fn a_failing_element_id_getter_is_not_retried(cx: &mut TestAppContext) {
    rejected_tree(
        cx,
        r#"
        let reads = 0;
        return { get __id() { if (++reads === 1) throw Error("getter failure"); return a.__id; } };
    "#,
        "getter failure",
    );
}

#[gpui::test]
fn fractional_ids_cannot_target_another_element(cx: &mut TestAppContext) {
    for body in [
        "return b.content({ __id: 0.5 });",
        "return b.child({ __id: 0.5 });",
        "return { __id: 0.5 };",
    ] {
        rejected_tree(cx, body, "element");
    }
}

#[gpui::test]
fn a_view_renders_through_gpui(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);

    let view_type = runtime.load_source(ENTRY, COUNTER).expect("load");

    // The view is constructed inside the window builder, because `init` may
    // create retained state and that needs a live `Window`.
    let (_, mut context) = script_window(cx, &runtime, &view_type);

    // A real paint must not panic: it exercises materialize, not just the
    // description.
    context.draw(
        gpui::Point::default(),
        gpui::size(gpui::px(400.), gpui::px(300.)),
        |_, _| gpui::div(),
    );
    context.run_until_parked();
}
