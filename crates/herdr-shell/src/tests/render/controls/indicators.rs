use crate::ScriptView;
use crate::tests::window::{blank_window, draw_view, isolated_runtime, snapshot_text};
use gpui::{AppContext as _, TestAppContext};

/// A progress bar is three parts, and the script draws all of it: the root
/// announces the number and paints nothing, the track and the indicator are the
/// only things a user sees. So the description has to carry both the announced
/// value and the geometry the script computed from it.
#[gpui::test]
fn a_progress_bar_announces_a_value_the_script_draws_itself(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { Progress, ProgressTrack, ProgressIndicator } from "gpui-base";

export default class Download extends View {
  init() { this.percent = 40; }
  render(cx) {
    return Progress.new("download")
      .value(this.percent)
      .accessibility_label("Downloading")
      .child(
        ProgressTrack.new()
          .w(200)
          .h(6)
          .bg(`#e5e7eb`)
          .child(
            ProgressIndicator.new()
              .w(`${this.percent}%`)
              .h(6)
              .bg(`#2563eb`)));
  }
}

"#;
    let view_type = runtime.load_source("progress", source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    let tree = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("Progress and its two parts must be supported components");

    assert!(
        tree.contains("Progress \"download\""),
        "missing progress root: {tree}"
    );
    assert!(
        tree.contains(":value[Number(40.0)]"),
        "the announced percentage is controlled, so it must be described: {tree}"
    );
    assert!(
        tree.contains(":accessibility_label[Str(\"Downloading\")]"),
        "the progress name must survive into the description: {tree}"
    );
    assert!(
        tree.contains("ProgressTrack") && tree.contains("ProgressIndicator"),
        "the visible bar is built from the two parts: {tree}"
    );
    // The bar is drawn entirely by the script, so the width it computed is the
    // only thing that can be asserted about the picture.
    assert!(
        tree.contains(".w[Str(\"40%\")]"),
        "the indicator's own width has to survive into the description: {tree}"
    );

    // And the whole thing has to materialize: the two parts are not
    // interactive, so a `finish` that assumed otherwise would fail here rather
    // than in a story.
    let view = context.update(|_, cx| cx.new(|_| ScriptView::new(runtime, object)));
    draw_view(&mut context, &view);
}

#[gpui::test]
fn fps_monitor_is_available_as_a_native_overlay(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { fps_monitor } from "gpui-fps";

export default class Monitor extends View {
  render(cx) {
    return div().relative().size_full().child(
      fps_monitor()
        .anchor("bottom_left")
        .frame_budget(8.33)
    );
  }
}
"#;
    let view_type = runtime.load_source("fps-monitor.js", source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    let spec = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("render spec");
    assert!(
        spec.contains("FpsMonitor :anchor") && spec.contains(":frame_budget[Number(8.33)]"),
        "the snapshot must retain the native monitor and its performance options: {spec}"
    );

    let view = context.update(|_, cx| cx.new(|_| ScriptView::new(runtime, object)));
    draw_view(&mut context, &view);
}

/// `pagination_items` lays the page numbers out, gaps and all.
///
/// The layout is the only thing base contributes here — the root is a
/// navigation landmark and the buttons are the script's — so it is what the
/// test asserts, and it asserts a total large enough to need both gaps. An
/// ellipsis naming the pages it covers is the part a script could not work out
/// from the item list alone.
#[gpui::test]
fn pagination_items_lay_out_the_pages_and_their_gaps(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { v_flex, Pagination, pagination_items } from "gpui-base";

const describe = (items) =>
  items.map((item) => (item.ellipsis ? `[${item.ellipsis[0]}-${item.ellipsis[1]}]` : item.page)).join(" ");

export default class Pager extends View {
  render(_cx) {
    return v_flex()
      .child(
        Pagination.new("results")
          .accessibility_label("Results")
          .child(div().child(`middle=${describe(pagination_items(10, 20, 7))}`)),
      )
      .child(div().child(`short=${describe(pagination_items(2, 4, 7))}`))
      .child(div().child(`single=${describe(pagination_items(1, 1, 7))}`));
  }
}
"#;
    let view_type = runtime.load_source("pagination", source).expect("load");
    let mut context = blank_window(cx);
    let view = context
        .update(|window, cx| runtime.instantiate_view(&view_type, window, cx))
        .expect("instantiate");
    draw_view(&mut context, &view);

    let tree = snapshot_text(&mut context, &view);
    assert!(
        tree.contains("middle=1 [2-7] 8 9 10 11 12 [13-19] 20"),
        "a current page in the middle of twenty must keep both ends, hold a window of \
         five around it, and collapse each broken run into a gap naming the pages it \
         covers: {tree}"
    );
    assert!(
        tree.contains("short=1 2 3 4"),
        "a total that fits needs no gaps at all: {tree}"
    );
    assert!(
        tree.contains("single="),
        "one page is not a control, and lays out nothing: {tree}"
    );
    assert!(
        tree.contains("Pagination \"results\""),
        "the root must carry the id it was built with: {tree}"
    );
}

/// An `Avatar` renders its image slot, and falls back to the other when there
/// is none.
///
/// The choice is the only thing base's `Avatar` does — it draws no circle, no
/// size and no background — so it is the only thing worth asserting, and both
/// directions have to be, because a root that always rendered the fallback
/// would pass a test that only checked the second.
#[gpui::test]
fn an_avatar_renders_its_image_or_its_fallback(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View } from "gpui-kit";
import { v_flex, Avatar, AvatarImage, AvatarFallback } from "gpui-base";

export default class People extends View {
  render(_cx) {
    return v_flex()
      .child(
        Avatar.new()
          .w(40)
          .h(40)
          .rounded_full()
          .image(AvatarImage.new("avatars/ada.png").size_full())
          .fallback(AvatarFallback.new().child("AL")),
      )
      .child(
        Avatar.new()
          .w(40)
          .h(40)
          .child(AvatarFallback.new().child("GH")),
      )
      .child(Avatar.new().w(40).h(40).fallback(AvatarFallback.new().child("BB")));
  }
}
"#;
    let view_type = runtime.load_source("avatar", source).expect("load");
    let mut context = blank_window(cx);
    let view = context
        .update(|window, cx| runtime.instantiate_view(&view_type, window, cx))
        .expect("instantiate");
    draw_view(&mut context, &view);

    let tree = snapshot_text(&mut context, &view);
    assert!(
        tree.contains("AvatarImage") && tree.contains("avatars/ada.png"),
        "the image slot must carry the path it was built with: {tree}"
    );
    assert!(
        tree.contains("\"AL\"") && tree.contains("\"BB\""),
        "both fallbacks must be described, whichever one base ends up drawing: {tree}"
    );
    assert!(
        tree.contains("\"GH\""),
        "a fallback passed as an ordinary child is still described: {tree}"
    );
}
