use crate::ScriptView;
use crate::tests::window::{blank_window, isolated_runtime, snapshot_text};
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};
use std::ops::Deref;
use std::rc::Rc;

/// The source the popover tests render, with the open state substituted in.
///
/// The trigger sits 100 pixels down so the surface, anchored to its top-left
/// corner, extends past the bottom of the trigger. The click target is in that
/// overhang: it is inside the content and outside the trigger, so a click there
/// can only be reporting that the content is on screen.
const POPOVER: &str = r#"
import { View, div } from "gpui-kit";
import { v_flex, Popover } from "gpui-base";

export default class Menu extends View {
  init() { this.open = OPEN; this.hits = 0; }

  render(cx) {
    return v_flex()
      .w(400)
      .h(400)
      .child(div().w(400).h(100))
      .child(
        Popover.new("menu")
          .anchor("top_left")
          .open(this.open)
          .on_open_change((open, cx) => { this.open = open; cx.notify(); })
          .trigger(div().w(300).h(40).child("Open"))
          .content(
            div()
              .id("body")
              .w(200)
              .h(160)
              .on_click((_event, cx) => { this.hits += 1; cx.notify(); })
              .child(`Body: ${this.hits}`),
          ),
      );
  }
}
"#;

/// Where the content lands: below the trigger, inside the surface.
fn inside_the_surface() -> gpui::Point<gpui::Pixels> {
    point(px(100.), px(200.))
}

/// Where the trigger is.
fn on_the_trigger() -> gpui::Point<gpui::Pixels> {
    point(px(100.), px(120.))
}

/// Renders the popover source with the given open state, clicks where the
/// content sits when it is drawn, and returns the description that came out.
fn popover_tree(cx: &mut TestAppContext, open: bool) -> String {
    let runtime = isolated_runtime(cx);
    let source = POPOVER.replace("OPEN", if open { "true" } else { "false" });
    let view_type = runtime.load_source("menu.js", &source).expect("load");

    let runtime_for_view = Rc::clone(&runtime);
    let window = cx.add_window(move |window, cx| {
        let object = runtime_for_view
            .instantiate(&view_type, window, cx)
            .expect("instantiate");
        ScriptView::new(runtime_for_view, object)
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    // Twice: a popup measures its trigger while painting and only places the
    // surface on the frame after it knows where the trigger is.
    context.update(|window, cx| window.draw(cx).clear(cx));
    context.update(|window, cx| window.draw(cx).clear(cx));
    context.simulate_click(inside_the_surface(), Modifiers::default());
    context.update(|window, cx| window.draw(cx).clear(cx));

    let view = window.root(&mut context).expect("view");
    snapshot_text(&mut context, &view)
}

/// An open `Popover` draws the element in its `content` slot where a click can
/// reach it, and both slots reach the description as slots rather than as
/// children.
#[gpui::test]
fn an_open_popover_draws_its_content_where_it_can_be_clicked(cx: &mut TestAppContext) {
    let tree = popover_tree(cx, true);

    assert!(tree.contains("Popover \"menu\""), "missing popover: {tree}");
    assert!(
        tree.contains("@trigger") && tree.contains("@content"),
        "both slots must be described as slots: {tree}"
    );
    assert!(
        tree.contains("text \"Body: 1\""),
        "an open popover must draw its content, so the click must land: {tree}"
    );
}

/// A closed one describes the same content and draws none of it.
#[gpui::test]
fn a_closed_popover_describes_its_content_without_drawing_it(cx: &mut TestAppContext) {
    let tree = popover_tree(cx, false);

    assert!(
        tree.contains(":open[Bool(false)]"),
        "the closed state must be described: {tree}"
    );
    // The description is open-agnostic: `open` gates what is rendered, not what
    // the script said. The trigger proves the popover itself is on screen.
    assert!(
        tree.contains("@content"),
        "a closed popover still describes its content: {tree}"
    );
    assert!(
        tree.contains("text \"Open\""),
        "the trigger is drawn either way: {tree}"
    );
    assert!(
        !tree.contains("text \"Body: 1\""),
        "a closed popover draws no content, so there is nothing there to click: {tree}"
    );
}

/// The open state goes out through `on_open_change` and comes back in through
/// `open`, which is the whole of what "controlled" means here.
///
/// Nothing else can tell the story: the description carries the content whether
/// or not it is showing, so the proof that the pointer opened the surface is
/// that a click 60 pixels below the trigger started landing, and the proof that
/// pressing outside closed it again is that the same click stopped landing.
#[gpui::test]
fn a_popover_reports_the_open_state_the_pointer_changed(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = POPOVER.replace("OPEN", "false");
    let view_type = runtime.load_source("menu.js", &source).expect("load");

    let runtime_for_view = Rc::clone(&runtime);
    let window = cx.add_window(move |window, cx| {
        let object = runtime_for_view
            .instantiate(&view_type, window, cx)
            .expect("instantiate");
        ScriptView::new(runtime_for_view, object)
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    context.update(|window, cx| window.draw(cx).clear(cx));

    let tree = |context: &mut VisualTestContext| {
        let view = window.root(context).expect("view");
        snapshot_text(context, &view)
    };

    context.simulate_click(on_the_trigger(), Modifiers::default());
    context.update(|window, cx| window.draw(cx).clear(cx));
    let opened = tree(&mut context);
    assert!(
        opened.contains(":open[Bool(true)]"),
        "pressing the trigger must report the new open state to the script: {opened}"
    );

    context.simulate_click(inside_the_surface(), Modifiers::default());
    context.update(|window, cx| window.draw(cx).clear(cx));
    let clicked = tree(&mut context);
    assert!(
        clicked.contains("text \"Body: 1\""),
        "the content the script re-rendered must be on screen and clickable: {clicked}"
    );

    // Below the surface as well as beside it, so this is outside and nothing
    // else.
    context.simulate_click(point(px(300.), px(380.)), Modifiers::default());
    context.update(|window, cx| window.draw(cx).clear(cx));
    let dismissed = tree(&mut context);
    assert!(
        dismissed.contains(":open[Bool(false)]"),
        "pressing outside must report the surface closed: {dismissed}"
    );

    context.simulate_click(inside_the_surface(), Modifiers::default());
    context.update(|window, cx| window.draw(cx).clear(cx));
    let after = tree(&mut context);
    assert!(
        after.contains("text \"Body: 1\""),
        "a dismissed popover draws nothing, so the second click must not land: {after}"
    );
}

/// The anchor grammar mirrors `gpui::Anchor`, so an unknown corner is a script
/// error rather than a surface that quietly opens in the default one.
#[gpui::test]
fn an_unknown_anchor_is_rejected_at_the_call_site(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { Popover } from "gpui-base";

export default class BadAnchor extends View {
  render(cx) { return Popover.new("menu").anchor("topLeft"); }
}
"#;
    let view_type = runtime.load_source("bad-anchor", source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    let error = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect_err("an unknown anchor must fail at the script call site");

    let message = error.to_string();
    for name in crate::materialize::ANCHOR_NAMES {
        assert!(
            message.contains(name),
            "the error must list every legal corner, and `{name}` is missing: {message}"
        );
    }
}

/// A `HoverCard` opens after the pointer rests on its trigger and closes after
/// it leaves, and the script's content is what is on screen in between.
#[gpui::test]
fn a_hover_card_opens_after_its_delay_and_closes_once_the_pointer_leaves(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { v_flex, HoverCard } from "gpui-base";

export default class Card extends View {
  init() { this.hits = 0; }

  render(cx) {
    return v_flex()
      .w(400)
      .h(400)
      .child(div().w(400).h(100))
      .child(
        HoverCard.new("card")
          .anchor("top_left")
          .open_delay(50)
          .close_delay(50)
          .trigger(div().w(300).h(40).child("Hover"))
          .content(
            div()
              .id("body")
              .w(200)
              .h(160)
              .on_click((_event, cx) => { this.hits += 1; cx.notify(); })
              .child(`Body: ${this.hits}`),
          ),
      );
  }
}
"#;
    let view_type = runtime.load_source("card.js", source).expect("load");

    let runtime_for_view = Rc::clone(&runtime);
    let window = cx.add_window(move |window, cx| {
        let object = runtime_for_view
            .instantiate(&view_type, window, cx)
            .expect("instantiate");
        ScriptView::new(runtime_for_view, object)
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    context.update(|window, cx| window.draw(cx).clear(cx));

    let tree = |context: &mut VisualTestContext| {
        let view = window.root(context).expect("view");
        snapshot_text(context, &view)
    };
    let settle = |context: &mut VisualTestContext| {
        context
            .executor()
            .advance_clock(std::time::Duration::from_millis(60));
        context.run_until_parked();
        context.update(|window, cx| window.draw(cx).clear(cx));
        context.update(|window, cx| window.draw(cx).clear(cx));
    };

    context.simulate_mouse_move(on_the_trigger(), None, Modifiers::default());
    settle(&mut context);

    context.simulate_click(inside_the_surface(), Modifiers::default());
    context.update(|window, cx| window.draw(cx).clear(cx));
    let opened = tree(&mut context);
    assert!(
        opened.contains("HoverCard \"card\""),
        "missing hover card: {opened}"
    );
    assert!(
        opened.contains("text \"Body: 1\""),
        "resting on the trigger must put the content on screen, where a click reaches it: \
         {opened}"
    );

    context.simulate_mouse_move(point(px(350.), px(380.)), None, Modifiers::default());
    settle(&mut context);

    context.simulate_click(inside_the_surface(), Modifiers::default());
    context.update(|window, cx| window.draw(cx).clear(cx));
    let closed = tree(&mut context);
    assert!(
        closed.contains("text \"Body: 1\""),
        "the card closes once the pointer leaves, so the second click must not land: {closed}"
    );
}
