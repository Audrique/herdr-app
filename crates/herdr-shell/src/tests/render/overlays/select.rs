use crate::ScriptView;
use crate::tests::render::render_error;
use crate::tests::window::{isolated_runtime, snapshot_text};
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};
use std::ops::Deref;
use std::rc::Rc;

/// The source the combobox tests render.
///
/// The layout is fixed so the click targets can be named rather than searched
/// for: a 60-pixel button that moves the focus onto the select, a 40-pixel
/// spacer under it, and then the select itself at y=100 with a 300×40 trigger.
/// The list is 200×160 anchored to the popup's top-left corner, so its overhang
/// — inside the list, below and beside the trigger — is the one place a click
/// can only mean "the list is on screen".
const SELECT: &str = r#"
import { View, div } from "gpui-kit";
import { v_flex, Select, Popup } from "gpui-base";

export default class Picker extends View {
  init(_props, cx) {
    this.trigger_focus = cx.focus_handle();
    this.list_focus = cx.focus_handle();
    this.open = false;
    this.chosen = "none";
    this.confirms = 0;
    this.dismisses = 0;
  }

  list() {
    return v_flex()
      .id("list")
      .w(200)
      .h(160)
      .track_focus(this.list_focus)
      .role("list_box")
      .child(
        div()
          .id("option-cn")
          .w(200)
          .h(120)
          .role("list_box_option")
          .aria_selected(this.chosen === "CN")
          .aria_active_descendant()
          .on_click((_event, cx) => { this.chosen = "CN"; cx.notify(); })
          .child("China"));
  }

  render(cx) {
    return v_flex()
      .w(400)
      .h(400)
      .child(
        div()
          .id("focus")
          .w(400)
          .h(60)
          .on_click((_event, cx) => { this.trigger_focus.focus(); cx.notify(); })
          .child("Focus"))
      .child(div().w(400).h(40))
      .child(
        Select.new("country")
          .accessibility_label("Country")
          .open(this.open)
          .track_focus(this.trigger_focus)
          .content_focus_handle(this.list_focus)
          .on_open_change((open, cx) => { this.open = open; cx.notify(); })
          .on_confirm((_event, cx) => { this.confirms += 1; cx.notify(); })
          .on_dismiss((_event, cx) => { this.dismisses += 1; cx.notify(); })
          .child(
            Popup.new(
              "country-popup",
              div()
                .id("trigger")
                .w(300)
                .h(40)
                .on_click((_event, cx) => { this.open = !this.open; cx.notify(); })
                .child("Choose"))
              .anchor("top_left")
              .when(this.open, (el) => el.content(this.list()))))
      .child(
        `open:${this.open} chosen:${this.chosen} confirm:${this.confirms} dismiss:${this.dismisses}`);
  }
}
"#;

/// Where the select's trigger sits.
fn on_the_select_trigger() -> gpui::Point<gpui::Pixels> {
    point(px(100.), px(120.))
}

/// Inside the list and outside the trigger, so a click here can only land when
/// the popup is showing.
fn inside_the_list() -> gpui::Point<gpui::Pixels> {
    point(px(100.), px(200.))
}

/// Opens a window on [`SELECT`] and hands back the pieces the tests drive.
fn select_harness(cx: &mut TestAppContext) -> (VisualTestContext, gpui::Entity<ScriptView>) {
    let runtime = isolated_runtime(cx);
    let view_type = runtime.load_source("picker.js", SELECT).expect("load");

    let runtime_for_view = Rc::clone(&runtime);
    let window = cx.add_window(move |window, cx| {
        let object = runtime_for_view
            .instantiate(&view_type, window, cx)
            .expect("instantiate");
        ScriptView::new(runtime_for_view, object)
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    // Twice: a popup measures itself while painting and only places the surface
    // on the frame after it knows where it is.
    context.update(|window, cx| window.draw(cx).clear(cx));
    context.update(|window, cx| window.draw(cx).clear(cx));
    let view = window.root(&mut context).expect("view");
    (context, view)
}

/// Two frames, because a popup that has just been given content places it on
/// the frame after the one that measured the trigger.
fn settle_popup(context: &mut VisualTestContext) {
    context.update(|window, cx| window.draw(cx).clear(cx));
    context.update(|window, cx| window.draw(cx).clear(cx));
}

/// The whole controlled loop, driven from the keyboard base actually binds.
///
/// ↓ opens: base reports the new state through `on_open_change`, the script
/// stores it, and the next render fills the popup's `content` slot. The proof
/// that the list is really on screen is that a click 60 pixels below the
/// trigger starts landing — and the proof that Escape closed it again is that
/// the same click stops landing. Escape also reports through `on_dismiss`
/// first, which is what lets a script commit a pending value on the way out.
#[gpui::test]
fn a_select_carries_its_open_state_both_ways_and_draws_its_list_in_a_popup(
    cx: &mut TestAppContext,
) {
    let (mut context, view) = select_harness(cx);

    let before = snapshot_text(&mut context, &view);
    assert!(
        before.contains("Select \"country\"") && before.contains("Popup \"country-popup\""),
        "both roots must reach the description: {before}"
    );
    assert!(
        before.contains("open:false"),
        "a select starts shut: {before}"
    );

    // The pointer path first: the trigger the script drew owns the press, and
    // the list it drew appears in the popup above the window.
    context.simulate_click(on_the_select_trigger(), Modifiers::default());
    settle_popup(&mut context);
    let opened = snapshot_text(&mut context, &view);
    assert!(
        opened.contains("open:true"),
        "pressing the trigger must open the select: {opened}"
    );
    assert!(
        opened.contains(":aria_active_descendant[]"),
        "the script marks its own highlighted option; the root cannot: {opened}"
    );

    context.simulate_click(inside_the_list(), Modifiers::default());
    settle_popup(&mut context);
    let chosen = snapshot_text(&mut context, &view);
    assert!(
        chosen.contains("chosen:CN"),
        "an open select must draw its list where a click reaches it: {chosen}"
    );

    // Escape needs the keyboard, and the root's actions are dispatched down the
    // focus path — a select nothing has focused hears no keys at all.
    context.simulate_click(point(px(10.), px(30.)), Modifiers::default());
    settle_popup(&mut context);
    context.simulate_keystrokes("escape");
    settle_popup(&mut context);
    let dismissed = snapshot_text(&mut context, &view);
    assert!(
        dismissed.contains("dismiss:1"),
        "Escape must report the dismissal: {dismissed}"
    );
    assert!(
        dismissed.contains("open:false"),
        "and then the close, so the script can stop drawing the list: {dismissed}"
    );

    context.simulate_click(inside_the_list(), Modifiers::default());
    settle_popup(&mut context);
    let after = snapshot_text(&mut context, &view);
    assert!(
        after.contains("open:false"),
        "a closed select draws no list, so the click in it opens nothing: {after}"
    );

    // And the keyboard opens it again, which is the other half of the loop: the
    // value goes out through `on_open_change` and comes back in through `open`.
    context.simulate_keystrokes("down");
    settle_popup(&mut context);
    let reopened = snapshot_text(&mut context, &view);
    assert!(
        reopened.contains("open:true"),
        "the down arrow must report the new open state back to the script: {reopened}"
    );
}

/// Enter on an open root confirms; Enter on a shut one opens it instead, which
/// is base's rule rather than ours.
#[gpui::test]
fn enter_confirms_an_open_select_and_opens_a_shut_one(cx: &mut TestAppContext) {
    let (mut context, view) = select_harness(cx);

    context.simulate_click(point(px(10.), px(30.)), Modifiers::default());
    settle_popup(&mut context);

    context.simulate_keystrokes("enter");
    settle_popup(&mut context);
    let opened = snapshot_text(&mut context, &view);
    assert!(
        opened.contains("open:true") && opened.contains("confirm:0"),
        "Enter on a shut select opens it and confirms nothing: {opened}"
    );

    context.simulate_keystrokes("enter");
    settle_popup(&mut context);
    let confirmed = snapshot_text(&mut context, &view);
    assert!(
        confirmed.contains("confirm:1"),
        "Enter on an open select confirms, with no payload to carry: {confirmed}"
    );
}

/// A `Popup` has no trigger to fall back on, so an omitted one is refused where
/// it was written rather than drawn as an empty box that anchors nothing.
#[gpui::test]
fn a_popup_without_a_trigger_is_refused_at_the_call_site(cx: &mut TestAppContext) {
    let message = render_error(
        cx,
        "popup-trigger",
        r#"
import { div, View } from "gpui-kit";
import { Popup } from "gpui-base";

export default class NoTrigger extends View {
  render(cx) { return Popup.new("menu"); }
}
"#,
    );
    assert!(
        message.contains("Popup.new(id, trigger)"),
        "the error must name the constructor: {message}"
    );
}

/// The anchor grammar is one table shared by every anchored surface, so a
/// corner spelled the JavaScript way fails on a `Popup` exactly as it does on a
/// `Popover`.
#[gpui::test]
fn a_popup_with_an_unknown_anchor_is_refused_at_the_call_site(cx: &mut TestAppContext) {
    let message = render_error(
        cx,
        "popup-anchor",
        r#"
import { View, div } from "gpui-kit";
import { Popup } from "gpui-base";

export default class BadAnchor extends View {
  render() { return Popup.new("menu", div()).anchor("bottomLeft"); }
}
"#,
    );
    for name in crate::materialize::ANCHOR_NAMES {
        assert!(
            message.contains(name),
            "the error must list every legal corner, and `{name}` is missing: {message}"
        );
    }
}
