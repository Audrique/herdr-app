use crate::ScriptView;
use crate::tests::render::{render_spec, script_object};
use crate::tests::window::{draw_view, isolated_runtime};
use gpui::{AppContext as _, TestAppContext};

#[gpui::test]
fn invalid_style_values_fail_before_layout(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
export default class Invalid extends View {
  render() {
    const accepted = [];
    for (const [name, value] of [
      ["w", Infinity], ["h", 1e100], ["p", "NaNpx"], ["max_w", "1e100%"],
      ["border", "Infinityrem"], ["line_height", NaN], ["flex_grow", -Infinity]
    ]) {
      try { div()[name](value); accepted.push(name); }
      catch (error) {
        if (!(error instanceof TypeError) || !error.message.includes(name)) throw error;
      }
    }
    try { div().p(); accepted.push("missing padding"); }
    catch (error) {
      if (!(error instanceof TypeError) || !error.message.includes("p")) throw error;
    }
    return accepted.join(", ") || "rejected all";
  }
}
"#;
    let view_type = runtime.load_source("invalid-style.js", source).unwrap();
    let tree = render_spec(cx, &runtime, &view_type).unwrap();
    assert!(
        tree.contains("rejected all"),
        "accepted invalid styles: {tree}"
    );
}

#[gpui::test]
fn an_unknown_style_method_suggests_the_closest_name(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);

    let source = r#"
import { View, div } from "gpui-kit";

export default class Typo extends View {
  render() {
    return div().items_centre();
  }
}
"#;

    let view_type = runtime.load_source("typo", source).expect("load");

    let error = render_spec(cx, &runtime, &view_type).expect_err("a typo must fail");

    assert!(
        error.to_string().contains("items_center"),
        "expected a suggestion, got: {error}"
    );
}

#[gpui::test]
fn state_styles_reuse_the_ordinary_style_methods(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);

    let source = r#"
import { View, div } from "gpui-kit";
import { Button } from "gpui-base";

export default class Styled extends View {
  render(cx) {
    return div()
      .hover((el) => el.bg(`#eff6ff`))
      .child(
        Button.new("go")
          .bg(`#2563eb`)
          .hover((el) => el.opacity(0.9))
          .active((el) => el.opacity(0.8))
          .child("Go"),
      );
  }
}
"#;

    let view_type = runtime.load_source("styled", source).expect("load");

    let tree = render_spec(cx, &runtime, &view_type).expect("render");

    assert!(tree.contains(":hover(.bg"), "hover not recorded: {tree}");
    assert!(
        tree.contains(":active(.opacity"),
        "active not recorded: {tree}"
    );
}

#[gpui::test]
fn native_overflow_scroll_behaviors_survive_script_render_and_materialize(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class ScrollableQuotes extends View {
  render() {
    return v_flex()
      .child(v_flex().id("both").size(80).overflow_scroll().child("Both"))
      .child(v_flex().id("horizontal").size(80).overflow_x_scroll().child("Horizontal"))
      .child(v_flex().id("watchlist-quotes").h(120).overflow_y_scroll()
        .children(Array.from({ length: 30 }, (_, index) => `Quote ${index}`)))
      .child(v_flex().id("bar-both").size(80).overflow_scrollbar().child("Both bars"))
      .child(v_flex().id("bar-horizontal").size(80).overflow_x_scrollbar().child("Horizontal bar"))
      .child(v_flex().id("bar-vertical").h(120).overflow_y_scrollbar()
        .children(Array.from({ length: 30 }, (_, index) => `Bar quote ${index}`)));
  }
}
"#;

    let view_type = runtime.load_source("scroll-y", source).expect("load");
    let (object, mut context) = script_object(cx, &runtime, &view_type);

    let tree = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("native overflow scroll methods must be supported behaviors");
    for behavior in [
        "overflow_scroll",
        "overflow_x_scroll",
        "overflow_y_scroll",
        "overflow_scrollbar",
        "overflow_x_scrollbar",
        "overflow_y_scrollbar",
    ] {
        assert!(
            tree.contains(&format!(":{behavior}")),
            "missing {behavior}: {tree}"
        );
    }
    let view = context.update(|_, cx| cx.new(|_| ScriptView::new(runtime, object)));
    draw_view(&mut context, &view);
}

/// A `Scrollbar` is paired with its scroll area by name and by nothing else, so
/// what has to be tested is that the pair survives a real frame: the area has
/// to register a scroll position under its id, and the bar has to find it there
/// on the frame after.
#[gpui::test]
fn a_scrollbar_drives_the_scroll_area_that_shares_its_name(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { Scrollbar, v_flex } from "gpui-base";

export default class Watchlist extends View {
  render() {
    return v_flex()
      .relative()
      .h(120)
      .child(
        v_flex().id("watchlist").size_full().overflow_y_scroll()
          .children(Array.from({ length: 40 }, (_, index) => `Quote ${index}`)))
      .child(
        Scrollbar.vertical("watchlist")
          .mode("always")
          .viewport_from_layout()
          .absolute()
          .inset_0());
  }
}
"#;
    let view_type = runtime.load_source("scrollbar", source).expect("load");
    let (object, mut context) = script_object(cx, &runtime, &view_type);

    let tree = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("Scrollbar must be a supported component");

    assert!(
        tree.contains("Scrollbar \"watchlist\""),
        "missing scrollbar: {tree}"
    );
    assert!(
        tree.contains(":axis"),
        "`Scrollbar.vertical` narrows the axis, so the description must carry it: {tree}"
    );
    assert!(
        tree.contains(":mode") && tree.contains(":viewport_from_layout"),
        "the show mode and the layout viewport must survive into the description: {tree}"
    );

    // Two frames, because the pairing only exists once something has been laid
    // out: the first registers the scroll position under `watchlist`, and the
    // second is the one on which the bar would report an area it never found.
    let view = context.update(|_, cx| cx.new(|_| ScriptView::new(runtime, object)));
    draw_view(&mut context, &view);
    draw_view(&mut context, &view);
}
