use crate::tests::render::lists::{
    assert_a_click_reports_the_row_key, assert_the_visible_window_follows_the_scroll,
    mount_list_source, redraw_and_read, scroll_by,
};
use crate::tests::render::{RootedScriptView, render_error};
use crate::tests::window::{blank_window, isolated_runtime, snapshot_text};
use crate::{ScriptView, ShellRuntime};
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};
use std::ops::Deref;
use std::rc::Rc;

/// The script every virtual list test below renders, parameterized by what the
/// item renderer does beyond describing a row.
///
/// The list is nested in a box of a known height so the visible range is a
/// number the test can predict, and the range the last prepaint asked for is
/// written back onto the view — which is how a pass that happens inside GPUI's
/// layout is observable from outside it at all.
fn virtual_list_source(extra: &str) -> String {
    format!(
        r#"
import {{ div, View }} from "gpui-kit";
import {{ v_flex, v_virtual_list }} from "gpui-base";

export default class Rows extends View {{
  init() {{
    this.range = [0, 0];
    this.clicked = -1;
    this.refused = "";
  }}

  render(cx) {{
    return v_flex()
      .w(300)
      .h(400)
      .child(
        v_flex()
          .h(200)
          .child(
            v_virtual_list("rows", 500, 20, (index) => String(index), (range) => {{
              this.range = [range.start, range.end];
              const items = [];
              for (let index = range.start; index < range.end; index++) {{
                const row = div().h(20).child(`row ${{index}}`);
                {extra}
                items.push(row);
              }}
              return items;
            }}).on_item_click((key, cx) => {{
              this.clicked = key;
              cx.notify();
            }}),
          ),
      )
      .child(`range ${{this.range[0]}}..${{this.range[1]}} clicked ${{this.clicked}} refused ${{this.refused}}`);
  }}
}}
"#
    )
}

#[gpui::test]
fn a_secondary_press_on_a_row_reports_its_key_and_the_press(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { v_flex, v_virtual_list } from "gpui-base";

export default class Rows extends View {
  init() {
    this.items = ["alpha", "beta", "gamma"];
    this.pressed = "none";
    this.clicked = "none";
  }
  render(cx) {
    return v_flex()
      .w(300)
      .h(200)
      .child(
        v_virtual_list(
          "rows",
          this.items.length,
          40,
          (index) => this.items[index],
          (range) => {
            const rows = [];
            for (let index = range.start; index < range.end; index++) {
              rows.push(div().h(40).child(this.items[index]));
            }
            return rows;
          },
        )
          .on_item_click((key, cx) => {
            this.clicked = key;
            cx.notify();
          })
          .on_item_secondary_click((key, event, cx) => {
            this.pressed = `${key} ${event.button} at ${Math.round(event.local_position.y)} of ${Math.round(event.bounds.height)}`;
            cx.notify();
          }),
      )
      .child(`pressed ${this.pressed} clicked ${this.clicked}`);
  }
}
"#;
    let view_type = runtime
        .load_source("pressed-list.js", source)
        .expect("load");
    let runtime_for_view = Rc::clone(&runtime);
    let window = cx.add_window(move |window, cx| {
        let view = runtime_for_view
            .instantiate_view(&view_type, window, cx)
            .expect("instantiate");
        RootedScriptView(view)
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    context.update(|window, cx| window.draw(cx).clear(cx));
    context.update(|window, cx| window.draw(cx).clear(cx));
    let view = window
        .root(&mut context)
        .expect("view")
        .read_with(&context, |root, _| root.0.clone());

    // The second row spans 40..80; press ten pixels into it.
    context.simulate_mouse_move(
        point(px(150.), px(50.)),
        gpui::MouseButton::Right,
        Modifiers::default(),
    );
    context.simulate_mouse_down(
        point(px(150.), px(50.)),
        gpui::MouseButton::Right,
        Modifiers::default(),
    );
    context.run_until_parked();
    context.update(|window, cx| window.draw(cx).clear(cx));

    let tree = snapshot_text(&mut context, &view);
    // The key names the row, the press is measured from that row's own box,
    // and a right press is not a click.
    assert!(
        tree.contains("pressed beta right at 10 of 40 clicked none"),
        "a right press must reach the list's secondary handler with the row it landed on:\n{tree}"
    );
}

fn mount_virtual_list(
    cx: &mut TestAppContext,
    extra: &str,
) -> (
    Rc<ShellRuntime>,
    gpui::WindowHandle<RootedScriptView>,
    gpui::Entity<ScriptView>,
    VisualTestContext,
) {
    mount_list_source(cx, &virtual_list_source(extra))
}

#[gpui::test]
fn a_virtual_list_describes_only_the_visible_window_and_follows_the_scroll(
    cx: &mut TestAppContext,
) {
    assert_the_visible_window_follows_the_scroll(cx, &virtual_list_source(""));
}

#[gpui::test]
fn a_virtual_lists_handlers_do_not_accumulate_while_it_is_scrolled(cx: &mut TestAppContext) {
    let (runtime, _window, view, mut context) = mount_virtual_list(cx, "");

    let settled = runtime.live_callbacks();
    assert!(
        settled > 0,
        "the list registers its renderer, key resolver and click handler"
    );

    // Forty passes over the item renderer — two per frame, one to measure and
    // one to place. Each describes twenty rows. If a row could register a
    // handler, or if a batch's descriptions outlived the frame that drew them,
    // this is where it would show.
    for step in 0..20 {
        scroll_by(&mut context, if step % 2 == 0 { -60. } else { 40. });
    }

    assert_eq!(
        runtime.live_callbacks(),
        settled,
        "scrolling must not register a single handler; rows are rebuilt every frame, so \
         anything registered from one would never be released"
    );

    // And a real script render does not accumulate either. The count settles at
    // two generations rather than one because the view deliberately keeps the
    // previous snapshot alive — a build that throws still has an interface to
    // show — and that is a fixed two however many renders follow.
    for _ in 0..5 {
        redraw_and_read(&mut context, &view);
    }
    assert_eq!(
        runtime.live_callbacks(),
        settled * 2,
        "a rendered generation and the one it replaced, and nothing older"
    );
}

#[gpui::test]
fn a_row_cannot_register_a_handler_of_its_own(cx: &mut TestAppContext) {
    let (_runtime, _window, view, mut context) = mount_virtual_list(
        cx,
        "try { row.on_click(() => {}); } catch (error) { this.refused = String(error.message); }",
    );

    let tree = redraw_and_read(&mut context, &view);
    assert!(
        tree.contains("refused"),
        "the view reports what the row was told: {tree}"
    );
    let refused = tree
        .split("refused ")
        .nth(1)
        .unwrap_or_else(|| panic!("no refusal in: {tree}"));
    assert!(
        refused.contains("on_item_click"),
        "the refusal must name what to use instead: {refused}"
    );
}

/// The row helpers an application already has all take the `cx` of the render
/// they were written in — `label(text, cx)`, `surface(cx)`, and so on. The item
/// renderer is a closure inside that same `render()`, so that `cx` is what it
/// has in hand, even though GPUI calls it from a layout pass of its own.
#[gpui::test]
fn an_item_renderer_may_use_the_cx_of_the_render_that_registered_it(cx: &mut TestAppContext) {
    let (_runtime, _window, view, mut context) = mount_virtual_list(
        cx,
        "try { row.text_color(cx.theme().colors.foreground); this.refused = \"none\"; } \
         catch (error) { this.refused = String(error.message); }",
    );

    let tree = redraw_and_read(&mut context, &view);
    assert!(
        tree.contains("refused none"),
        "the enclosing render's cx must still speak for a live call here: {tree}"
    );
}

/// And no further than that. Adopting one generation is what keeps the rule
/// checkable: a `cx` from a render that has already been replaced is as dead
/// inside a list as it is anywhere else.
#[gpui::test]
fn an_item_renderer_still_refuses_a_cx_from_an_earlier_render(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { v_flex, v_virtual_list } from "gpui-base";

export default class Rows extends View {
  init() {
    this.result = "not reached";
  }

  render(cx) {
    const previous = this.saved;
    this.saved = cx;
    return v_flex()
      .w(300)
      .h(400)
      .child(
        v_flex()
          .h(200)
          .child(
            v_virtual_list("rows", 500, 20, (index) => String(index), (range) => {
              const items = [];
              for (let index = range.start; index < range.end; index++) {
                items.push(div().h(20).child(`row ${index}`));
              }
              if (previous) {
                try {
                  previous.theme();
                  this.result = "accepted";
                } catch (error) {
                  this.result = "refused";
                }
              }
              return items;
            }),
          ),
      )
      .child(`result ${this.result}`);
  }
}
"#;
    let view_type = runtime.load_source("stale-rows.js", source).expect("load");
    let runtime_for_view = Rc::clone(&runtime);
    let window = cx.add_window(move |window, cx| {
        let view = runtime_for_view
            .instantiate_view(&view_type, window, cx)
            .expect("instantiate");
        RootedScriptView(view)
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    context.update(|window, cx| window.draw(cx).clear(cx));
    let view = window
        .root(&mut context)
        .expect("view")
        .read_with(&context, |root, _| root.0.clone());

    // The first pass has no earlier render to reach for; the second does, and
    // the third is what shows what the second decided.
    redraw_and_read(&mut context, &view);
    let tree = redraw_and_read(&mut context, &view);
    assert!(
        tree.contains("result refused"),
        "only the render that registered the renderer is adopted: {tree}"
    );
}

#[gpui::test]
fn a_virtual_list_reports_which_row_was_clicked(cx: &mut TestAppContext) {
    assert_a_click_reports_the_row_key(cx, &virtual_list_source(""), 50.);
}

/// The hit box belongs to the item it was painted for, not to the position the
/// item happened to occupy. A queued event from the previous snapshot
/// deliberately arrives after the first handler has reordered the collection.
#[gpui::test]
fn a_virtual_list_click_keeps_the_stable_item_key_across_reordering(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { v_flex, v_virtual_list } from "gpui-base";

export default class Rows extends View {
  init() {
    this.items = [{ key: "alpha" }, { key: "beta" }];
    this.clicked = [];
  }
  render(cx) {
    return v_flex()
      .w(300)
      .h(100)
      .child(
        v_virtual_list(
          "rows",
          this.items.length,
          40,
          (index) => this.items[index].key,
          (range) => {
            const rows = [];
            for (let index = range.start; index < range.end; index++) {
              rows.push(div().h(40).child(this.items[index].key));
            }
            return rows;
          },
        ).on_item_click((key, cx) => {
          this.clicked.push(key);
          this.items.reverse();
          cx.notify();
        }),
      )
      .child(`clicked ${this.clicked.join(",")}`);
  }
}
"#;
    let view_type = runtime.load_source("stable-list.js", source).expect("load");
    let runtime_for_view = Rc::clone(&runtime);
    let window = cx.add_window(move |window, cx| {
        let object = runtime_for_view
            .instantiate(&view_type, window, cx)
            .expect("instantiate");
        ScriptView::new(runtime_for_view, object)
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    context.update(|window, cx| window.draw(cx).clear(cx));
    let view = window.root(&mut context).expect("view");

    let old_callback = context.update(|_, cx| {
        let snapshot = view.read(cx).snapshot().expect("initial snapshot");
        snapshot
            .arena()
            .node(snapshot.root())
            .expect("root")
            .children()
            .iter()
            .find_map(|child| {
                snapshot
                    .arena()
                    .node(*child)?
                    .ops()
                    .iter()
                    .find_map(|op| match op {
                        crate::view::spec::SpecOp::Callback("on_item_click", callback) => {
                            Some(*callback)
                        }
                        _ => None,
                    })
            })
            .expect("item click callback")
    });

    context.simulate_click(point(px(150.), px(20.)), Modifiers::default());
    context.update(|window, cx| window.draw(cx).clear(cx));
    // Emulate a queued event from the hit box painted by the previous
    // snapshot. Its payload is the key captured before the reorder.
    context.update(|window, cx| runtime.dispatch_item_key(old_callback, "alpha", window, cx));
    context.update(|window, cx| window.draw(cx).clear(cx));

    let tree = snapshot_text(&mut context, &view);
    assert!(
        tree.contains("clicked alpha,alpha"),
        "an old event must keep addressing the item that owned its hit box: {tree}"
    );
}

#[gpui::test]
fn item_sizes_are_taken_as_one_extent_or_one_per_item(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { v_flex, v_virtual_list, h_virtual_list } from "gpui-base";

export default class Both extends View {
  render(cx) {
    return v_flex()
      .child(v_virtual_list("uniform", 3, 20, (index) => String(index), () => []))
      .child(h_virtual_list("explicit", 3, [10, 20, 30], (index) => String(index), () => []));
  }
}
"#;
    let view_type = runtime.load_source("both.js", source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");
    let tree = context.update(|window, cx| {
        runtime
            .render_to_spec(&object, None, window, cx)
            .expect("render")
    });

    // One number and three numbers describe the same three items: the count is
    // the list's own argument either way, which is what keeps a hundred
    // thousand uniform rows from crossing the boundary a hundred thousand
    // times.
    assert!(
        tree.contains("v_virtual_list \"uniform\" \u{d7}3"),
        "a uniform extent must still size every item: {tree}"
    );
    assert!(
        tree.contains("h_virtual_list \"explicit\" \u{d7}3"),
        "an explicit list of extents must survive: {tree}"
    );
}

#[gpui::test]
fn item_sizes_that_disagree_with_the_item_count_are_refused(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { v_virtual_list } from "gpui-base";

export default class Mismatched extends View {
  render() {
    return v_virtual_list("rows", 3, [10, 20], (index) => String(index), () => []);
  }
}
"#;
    let view_type = runtime.load_source("mismatched.js", source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    let error = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect_err("two extents for three items must fail where it was written");
    assert!(
        error.to_string().contains("item sizes"),
        "the error must say which argument disagrees: {error}"
    );
}

#[gpui::test]
fn virtual_lists_share_one_bounded_host_allocation_budget_per_render(cx: &mut TestAppContext) {
    let message = render_error(
        cx,
        "oversized-lists.js",
        r#"
import { div, View } from "gpui-kit";
import { v_flex, v_virtual_list } from "gpui-base";

export default class LargeLists extends View {
  render() {
    return v_flex()
      .child(v_virtual_list("first", 600000, 20, (index) => String(index), () => []))
      .child(v_virtual_list("second", 600000, 20, (index) => String(index), () => []));
  }
}
"#,
    );
    assert!(
        // "lists", not "virtual lists": one budget covers every lazy list in a
        // render, `list` and `uniform_list` included.
        message.contains("lists in one render"),
        "the error must identify the aggregate host allocation boundary: {message}"
    );
}

#[gpui::test]
fn a_virtual_list_rejects_a_sparse_item_size_array_without_allocating_it(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { v_virtual_list } from "gpui-base";

export default class SparseSizes extends View {
  render() {
    return v_virtual_list("rows", 2147483647, new Array(2147483647), (index) => String(index), () => []);
  }
}
"#;
    let view_type = runtime
        .load_source("sparse-sizes.js", source)
        .expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        context.update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
    }));
    let result = result.expect("a sparse array must not panic or abort the host");
    let error = result.expect_err("the sparse size array must be rejected");
    assert!(
        error.to_string().contains("item_sizes"),
        "the error must identify the oversized argument: {error}"
    );
}
