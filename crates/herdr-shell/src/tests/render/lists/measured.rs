use crate::tests::render::lists::{
    assert_a_click_reports_the_row_key, assert_the_visible_window_follows_the_scroll,
    mount_list_source, redraw_and_read, reported_range, scroll_by,
};
use gpui::{Modifiers, TestAppContext, point, px};

// ---------------------------------------------------------------------------
// `list` and `uniform_list`: GPUI's own lazy lists, driven from script.

fn uniform_list_source() -> &'static str {
    r#"
import { div, View, uniform_list } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Rows extends View {
  init() {
    this.range = [0, 0];
    this.clicked = -1;
  }

  render(cx) {
    return v_flex()
      .w(300)
      .h(400)
      .child(
        v_flex()
          .h(200)
          .child(
            uniform_list("rows", 500, (index) => String(index), (range) => {
              this.range = [range.start, range.end];
              const items = [];
              for (let index = range.start; index < range.end; index++) {
                items.push(div().h(20).child(`row ${index}`));
              }
              return items;
            }).on_item_click((key, cx) => {
              this.clicked = key;
              cx.notify();
            }),
          ),
      )
      .child(`range ${this.range[0]}..${this.range[1]} clicked ${this.clicked}`);
  }
}
"#
}

/// Rows of two heights, so the list has to measure each one: a uniform guess
/// from the first row would place every later row wrong.
fn measured_list_source() -> &'static str {
    r#"
import { div, View, list } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Rows extends View {
  init() {
    this.lo = -1;
    this.hi = -1;
    this.shown = [-1, -1];
    this.clicked = -1;
  }

  render(cx) {
    // What the previous frame's layout asked for; the item renderer runs after
    // this render, from inside layout, so the report is always one frame old.
    this.shown = [this.lo, this.hi];
    this.lo = -1;
    this.hi = -1;
    return v_flex()
      .w(300)
      .h(400)
      .child(
        v_flex()
          .h(200)
          .child(
            list("rows", 500, (index) => String(index), (index) => {
              if (this.lo < 0 || index < this.lo) this.lo = index;
              if (index > this.hi) this.hi = index;
              return div().h(index % 2 === 0 ? 20 : 40).child(`row ${index}`);
            }).on_item_click((key, cx) => {
              this.clicked = key;
              cx.notify();
            }),
          ),
      )
      .child(`range ${this.shown[0]}..${this.shown[1] + 1} clicked ${this.clicked}`);
  }
}
"#
}

#[gpui::test]
fn a_uniform_list_describes_only_the_visible_window_and_follows_the_scroll(
    cx: &mut TestAppContext,
) {
    assert_the_visible_window_follows_the_scroll(cx, uniform_list_source());
}

#[gpui::test]
fn a_uniform_list_reports_which_row_was_clicked(cx: &mut TestAppContext) {
    assert_a_click_reports_the_row_key(cx, uniform_list_source(), 50.);
}

#[gpui::test]
fn a_list_measures_each_item_and_follows_the_scroll(cx: &mut TestAppContext) {
    let (_runtime, view, mut context) = mount_list_source(cx, measured_list_source());

    let (start, end) = reported_range(&redraw_and_read(&mut context, &view));
    assert_eq!(start, 0, "an unscrolled list starts at its first item");
    // 20 + 40 + 20 + 40 + 20 + 40 + 20 fills the 200px box with seven rows, and
    // the list draws a short band past the fold so it has measured ground to
    // scroll into. A list that placed every row by the first one's 20px would
    // put eighteen in the same space.
    assert!(
        (7..=13).contains(&end),
        "a 200px box of alternating 20px and 40px rows shows about seven plus the \
         overdraw band, not {end}"
    );

    scroll_by(&mut context, -200.);

    let (_, scrolled_end) = reported_range(&redraw_and_read(&mut context, &view));
    assert!(
        scrolled_end > end,
        "the window must have moved down the collection: ends at {scrolled_end}, was {end}"
    );
}

#[gpui::test]
fn measured_list_restores_a_reading_position_after_prepending_rows(cx: &mut TestAppContext) {
    let source = measured_list_source()
        .replace("{ v_flex }", "{ v_flex, ScrollHandle }")
        .replace("this.clicked = -1;", r#"
          this.clicked = -1;
          this.scroll = ScrollHandle.new();
          this.more = 0;
          if (this.scroll.list_position() !== null) throw new Error("before layout");
          this.scroll.scroll_to_item(50, 245.5);
        "#)
        .replace("500, (index) => String(index)", "500 + this.more, (index) => String(index - this.more)")
        .replace("if (this.lo < 0", "if (this.scroll.list_position() !== null) throw new Error('in layout'); if (this.lo < 0")
        .replace("index % 2 === 0 ? 20 : 40", "index - this.more === 50 ? 600 : 20")
        .replace("}).on_item_click", "}).track_scroll(this.scroll).on_item_click")
        .replace("this.clicked = key;", r#"
          const top = this.scroll.list_position();
          this.more = 40;
          this.scroll.scroll_to_item(top.index + this.more, top.offset);
        "#)
        .replace("clicked ${this.clicked}", "top ${Object.values(this.scroll.list_position() ?? {}).join()}");
    let (_runtime, view, mut context) = mount_list_source(cx, &source);
    let tree = redraw_and_read(&mut context, &view);
    assert!(tree.contains("50,245.5,600"), "{tree}");
    context.simulate_click(point(px(150.), px(100.)), Modifiers::default());
    context.update(|window, cx| window.draw(cx).clear(cx));
    let tree = redraw_and_read(&mut context, &view);
    assert!(tree.contains("90,245.5,600"), "{tree}");
    scroll_by(&mut context, -50.);
    let tree = redraw_and_read(&mut context, &view);
    assert!(
        !tree.contains("245.5"),
        "later wheel input must win: {tree}"
    );
}

#[gpui::test]
fn measured_list_revealing_an_already_visible_row_keeps_the_tall_row_above(
    cx: &mut TestAppContext,
) {
    let source = measured_list_source()
        .replace("{ v_flex }", "{ v_flex, ScrollHandle }")
        .replace(
            "this.clicked = -1;",
            "this.scroll = ScrollHandle.new(); this.scroll.scroll_to_item(0, 500);",
        )
        .replace("index % 2 === 0 ? 20 : 40", "index === 0 ? 600 : 20")
        .replace(
            "}).on_item_click",
            "}).track_scroll(this.scroll).on_item_click",
        )
        .replace("this.clicked = key;", "this.scroll.scroll_to_item(1);")
        .replace(
            "clicked ${this.clicked}",
            "visible ${this.scroll.list_position(1)?.offset}",
        );
    let (_runtime, view, mut context) = mount_list_source(cx, &source);
    let tree = redraw_and_read(&mut context, &view);
    assert!(tree.contains("visible -100"), "{tree}");
    context.simulate_click(point(px(150.), px(110.)), Modifiers::default());
    context.update(|window, cx| window.draw(cx).clear(cx));
    let tree = redraw_and_read(&mut context, &view);
    assert!(tree.contains("visible -100"), "{tree}");
}

#[gpui::test]
fn measured_list_preserves_a_visible_row_below_a_new_page(cx: &mut TestAppContext) {
    let source = measured_list_source()
        .replace("{ v_flex }", "{ v_flex, ScrollHandle }")
        .replace(
            "this.clicked = -1;",
            "this.scroll = ScrollHandle.new(); this.more = 0;",
        )
        .replace(
            "500, (index) => String(index)",
            "500 + this.more, (index) => String(index - this.more)",
        )
        .replace(
            "}).on_item_click",
            "}).track_scroll(this.scroll).on_item_click",
        )
        .replace(
            "this.clicked = key;",
            r#"
          const selected = this.scroll.list_position(5);
          this.more = 41;
          this.scroll.scroll_to_item(selected.index + this.more, selected.offset);
        "#,
        )
        .replace(
            "clicked ${this.clicked}",
            "visible ${Object.values(this.scroll.list_position(5 + this.more) ?? {}).join()}",
        );
    let (_runtime, view, mut context) = mount_list_source(cx, &source);
    let tree = redraw_and_read(&mut context, &view);
    assert!(tree.contains("visible 5,-140,40"), "{tree}");
    context.simulate_click(point(px(150.), px(150.)), Modifiers::default());
    context.update(|window, cx| window.draw(cx).clear(cx));
    let tree = redraw_and_read(&mut context, &view);
    assert!(tree.contains("visible 46,-140,20"), "{tree}");
}

#[gpui::test]
fn measured_list_reveals_across_unmeasured_rows_once_and_reports_its_viewport(
    cx: &mut TestAppContext,
) {
    let source = measured_list_source()
        .replace("{ v_flex }", "{ v_flex, ScrollHandle }")
        .replace(
            "this.clicked = -1;",
            "this.clicked = -1; this.scroll = ScrollHandle.new(); this.scroll.scroll_to_item(499);",
        )
        .replace(
            "}).on_item_click",
            "}).track_scroll(this.scroll).on_item_click",
        )
        .replace(
            "this.clicked = key;",
            "this.clicked = key; this.scroll.scroll_to_item(0);",
        )
        .replace(
            "if (this.lo < 0",
            "if (this.scroll.offset().y !== 0) throw new Error('in layout'); if (this.lo < 0",
        )
        .replace(
            "clicked ${this.clicked}",
            "clicked ${this.clicked} height ${this.scroll.viewport_size().height}",
        );
    let (_runtime, view, mut context) = mount_list_source(cx, &source);
    let tree = redraw_and_read(&mut context, &view);
    let (start, end) = reported_range(&tree);
    assert!(
        start > 470 && end == 500,
        "must jump directly to the last row: {tree}"
    );
    assert!(tree.contains("height 200"), "{tree}");

    scroll_by(&mut context, 600.);
    let (moved, _) = reported_range(&redraw_and_read(&mut context, &view));
    assert!(
        moved < start,
        "the reveal must not override later wheel input"
    );

    context.simulate_click(point(px(150.), px(100.)), Modifiers::default());
    context.update(|window, cx| window.draw(cx).clear(cx));
    let tree = redraw_and_read(&mut context, &view);
    assert_eq!(
        reported_range(&tree).0,
        0,
        "return to the first row: {tree}"
    );
}

#[gpui::test]
fn a_list_reports_which_item_was_clicked(cx: &mut TestAppContext) {
    // Alternating heights: row 0 covers 0..20, row 1 covers 20..60, row 2
    // covers 60..80.
    assert_a_click_reports_the_row_key(cx, measured_list_source(), 70.);
}
