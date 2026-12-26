use crate::ScriptView;
use crate::tests::render::render_error;
use crate::tests::window::{blank_window, isolated_runtime, snapshot_text};
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};
use std::ops::Deref;
use std::rc::Rc;

const RESIZABLE: &str = r#"
import { View, div } from "gpui-kit";
import { h_resizable, resizable_panel } from "gpui-base";

export default class Workspace extends View {
  init() { this.sizes = []; }
  render(cx) {
    return h_resizable("workspace")
      .w(400)
      .h(200)
      .on_resize((sizes, cx) => { this.sizes = sizes.map((size) => Math.round(size)); cx.notify(); })
      .child(
        resizable_panel()
          .size(220)
          .size_range(120, 320)
          .child(div().size_full().child("Sidebar")))
      .child(resizable_panel().visible(true).child(`Editor ${this.sizes.join("/")}`));
  }
}
"#;

/// A resizable group is the first component that reads its children as
/// descriptions rather than as elements: `size`, `size_range` and `visible`
/// belong to `ResizablePanel` and have no counterpart on an `AnyElement`, so a
/// panel built out of a finished element would have lost all three.
///
/// The drag is the other half. Nothing in the script holds the panel widths —
/// they live in the window under the group's id — so this asserts both that
/// dragging works with no state on the view and that the sizes reach the script
/// as ordinary numbers.
#[gpui::test]
fn a_resizable_group_sizes_its_panels_and_reports_a_drag(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let view_type = runtime
        .load_source("workspace.js", RESIZABLE)
        .expect("load");

    let runtime_for_view = Rc::clone(&runtime);
    let window = cx.add_window(move |window, cx| {
        let object = runtime_for_view
            .instantiate(&view_type, window, cx)
            .expect("instantiate");
        ScriptView::new(runtime_for_view, object)
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    context.update(|window, cx| window.draw(cx).clear(cx));
    context.update(|window, cx| window.draw(cx).clear(cx));

    let view = window.root(&mut context).expect("view");

    let described = snapshot_text(&mut context, &view);
    assert!(
        described.contains("h_resizable \"workspace\""),
        "the axis is the constructor, so the dump has to name which one: {described}"
    );
    assert!(
        described.contains("resizable_panel :panel_size[Number(220.0)]"),
        "a panel's initial size is the panel's, not a width and a height: {described}"
    );
    assert!(
        described.contains(":size_range[Number(120.0), Number(320.0)]"),
        "both ends of the range must survive into the description: {described}"
    );
    assert!(
        described.contains(":panel_visible[Bool(true)]"),
        "visibility is a panel builder, so it must be described: {described}"
    );

    // The boundary sits at 220; the handle straddles it, four pixels either
    // side. Each event is followed by a frame, because the group reads the
    // panel being dragged out of the state the previous frame left behind.
    context.simulate_mouse_down(
        point(px(218.), px(100.)),
        gpui::MouseButton::Left,
        Modifiers::default(),
    );
    context.update(|window, cx| window.draw(cx).clear(cx));
    context.simulate_mouse_move(
        point(px(240.), px(100.)),
        Some(gpui::MouseButton::Left),
        Modifiers::default(),
    );
    context.update(|window, cx| window.draw(cx).clear(cx));
    context.simulate_mouse_move(
        point(px(300.), px(100.)),
        Some(gpui::MouseButton::Left),
        Modifiers::default(),
    );
    context.update(|window, cx| window.draw(cx).clear(cx));
    context.simulate_mouse_up(
        point(px(300.), px(100.)),
        gpui::MouseButton::Left,
        Modifiers::default(),
    );
    context.update(|window, cx| window.draw(cx).clear(cx));

    let dragged = snapshot_text(&mut context, &view);
    assert!(
        dragged.contains("text \"Editor 300/100\""),
        "the drag must reach the script as a plain array of pixel sizes: {dragged}"
    );
}

/// A `resizable_panel()` renders only inside a group — base's panel reads its
/// size out of the group's state and panics without one — so putting it
/// anywhere else is refused where the script can be pointed at the line that
/// did it.
#[gpui::test]
fn a_resizable_panel_outside_a_group_is_refused_at_the_call_site(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { resizable_panel } from "gpui-base";

export default class Loose extends View {
  render(cx) {
    return div().child(resizable_panel().child("Nowhere"));
  }
}
"#;
    let view_type = runtime.load_source("loose.js", source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    let error = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect_err("a panel outside a group must fail at the script call site");

    assert!(
        error.to_string().contains("h_resizable"),
        "the error must name where a panel belongs: {error}"
    );
}

#[gpui::test]
fn a_resizable_panel_rejects_a_reversed_size_range(cx: &mut TestAppContext) {
    let message = render_error(
        cx,
        "reversed-panel-range.js",
        r#"
import { div, View } from "gpui-kit";
import { h_resizable, resizable_panel } from "gpui-base";

export default class Workspace extends View {
  render() {
    return h_resizable("workspace")
      .child(resizable_panel().size_range(300, 100))
      .child(resizable_panel());
  }
}
"#,
    );
    assert!(
        message.contains("maximum") && message.contains("minimum"),
        "the range must be refused before a drag reaches Rust clamp: {message}"
    );
}
