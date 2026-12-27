use crate::ScriptView;
use crate::tests::render::RootedScriptView;
use crate::tests::window::{blank_window, isolated_runtime, snapshot_text};
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};
use std::ops::Deref;
use std::rc::Rc;

/// The source both slot tests render, with the open state substituted in.
///
/// The content is a click target rather than a piece of text because the gate
/// is a *render* decision: the description carries the content either way, so
/// only something that has to exist on screen to work can tell the two apart.
const COLLAPSIBLE: &str = r#"
import { View, div } from "gpui-kit";
import { v_flex, Collapsible } from "gpui-base";

export default class Section extends View {
  init() { this.open = OPEN; this.hits = 0; }

  render(cx) {
    return v_flex()
      .w(300)
      .h(200)
      .child(
        Collapsible.new()
          .flex_col()
          .w(300)
          .open(this.open)
          .child(div().w_full().h(40).child("Header"))
          .content(
            div()
              .id("body")
              .w_full()
              .h(40)
              .on_click((_event, cx) => { this.hits += 1; cx.notify(); })
              .child(`Body: ${this.hits}`),
          ),
      );
  }
}
"#;

/// Renders the collapsible source with the given open state, clicks where the
/// content sits when it is drawn, and returns the description that came out.
fn collapsible_tree(cx: &mut TestAppContext, open: bool) -> String {
    let runtime = isolated_runtime(cx);
    let source = COLLAPSIBLE.replace("OPEN", if open { "true" } else { "false" });
    let view_type = runtime.load_source("section.js", &source).expect("load");

    let runtime_for_view = Rc::clone(&runtime);
    let window = cx.add_window(move |window, cx| {
        let object = runtime_for_view
            .instantiate(&view_type, window, cx)
            .expect("instantiate");
        ScriptView::new(runtime_for_view, object)
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    context.update(|window, cx| window.draw(cx).clear(cx));
    // The header occupies the first 40 pixels, so this lands on the content
    // when there is one and on nothing at all when there is not.
    context.simulate_click(point(px(10.), px(60.)), Modifiers::default());
    context.update(|window, cx| window.draw(cx).clear(cx));

    let view = window.root(&mut context).expect("view");
    snapshot_text(&mut context, &view)
}

/// An open `Collapsible` draws the element in its `content` slot, and the slot
/// reaches the description as a slot rather than as a child.
#[gpui::test]
fn an_open_collapsible_renders_the_element_in_its_content_slot(cx: &mut TestAppContext) {
    let tree = collapsible_tree(cx, true);

    assert!(tree.contains("Collapsible"), "missing collapsible: {tree}");
    assert!(
        tree.contains(":open[Bool(true)]"),
        "the open state is controlled, so it must be described: {tree}"
    );
    // Filling a slot detaches the element from `children`, so a dump that
    // walked children alone would lose it — which is why the slot is printed
    // under the node that holds it.
    assert!(
        tree.contains("@content"),
        "the content must be described as a slot: {tree}"
    );
    assert!(
        tree.contains("text \"Body: 1\""),
        "an open collapsible must draw its content, so the click must land: {tree}"
    );
}

/// A closed one describes the same content and draws none of it.
#[gpui::test]
fn a_closed_collapsible_describes_its_content_without_drawing_it(cx: &mut TestAppContext) {
    let tree = collapsible_tree(cx, false);

    assert!(
        tree.contains(":open[Bool(false)]"),
        "the closed state must be described: {tree}"
    );
    // The description is open-agnostic: `open` gates what is rendered, not what
    // the script said. The header proves the collapsible itself is on screen.
    assert!(
        tree.contains("@content"),
        "a closed collapsible still describes its content: {tree}"
    );
    assert!(
        tree.contains("text \"Header\""),
        "ordinary children are drawn either way: {tree}"
    );
    assert!(
        !tree.contains("text \"Body: 1\""),
        "a closed collapsible draws no content, so there is nothing there to click: {tree}"
    );
}

/// Filling a slot consumes the element exactly as adding it to a parent does.
///
/// The error has to say so in words that fit a slot: the same check also guards
/// a state style's declarations, and a script that reused a collapsible's
/// content used to be told it was holding a state style.
#[gpui::test]
fn an_element_given_to_a_slot_cannot_also_be_a_child(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { v_flex, Collapsible } from "gpui-base";

export default class Reused extends View {
  render(cx) {
    const body = div().child("body");
    return v_flex().child(Collapsible.new().open(true).content(body)).child(body);
  }
}
"#;
    let view_type = runtime.load_source("reused-slot", source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    let error = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect_err("an element given to a slot must not also be a child");

    let message = error.to_string();
    assert!(
        message.contains("named slot such as content"),
        "the error must name the reason the element is gone: {message}"
    );
    assert!(
        !message.contains("this element holds the declarations of a state style"),
        "a slot is not a state style, and the error must not say it is: {message}"
    );
}

/// An accordion item passes its own `open` down to the trigger under it.
///
/// That pass-down is the whole of what base contributes here — none of the
/// five parts draws anything — and it is what stops a script from having to
/// set the state twice in agreement with itself. It is observable because
/// `AccordionTrigger` asks for the *opposite* of what it was told: pressing
/// the trigger of an open item reports `false`, and pressing a shut one
/// reports `true`. A trigger that never received the item's state would report
/// the same value for both.
#[gpui::test]
fn an_accordion_item_passes_its_open_state_down_to_its_trigger(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import {
  v_flex,
  Accordion,
  AccordionItem,
  AccordionHeader,
  AccordionPanel,
  AccordionTrigger,
} from "gpui-base";

export default class Faq extends View {
  init(_props, _cx) {
    this.open = "first";
    this.log = [];
  }

  item(key, title, body) {
    return AccordionItem.new()
      .open(this.open === key)
      .header(
        AccordionHeader.new(
          AccordionTrigger.new(`${key}-trigger`)
            .w(200)
            .h(40)
            .on_change((open, cx) => {
              this.log.push(`${key}:${open}`);
              cx.notify();
            })
            .child(title),
        ).aria_level(2),
      )
      .panel(AccordionPanel.new().keep_mounted(key === "second").child(body));
  }

  render(_cx) {
    return v_flex()
      .child(
        Accordion.new("faq")
          .child(this.item("first", "One", "answer-one"))
          .child(this.item("second", "Two", "answer-two")),
      )
      .child(div().child(`log=${this.log.join(" ")}`));
  }
}
"#;
    let view_type = runtime.load_source("accordion", source).expect("load");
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
        .expect("root view")
        .read_with(&context, |root, _| root.0.clone());

    let tree = snapshot_text(&mut context, &view);
    assert!(
        tree.contains("Accordion \"faq\"") && tree.contains("AccordionTrigger \"first-trigger\""),
        "the root and each trigger must keep the ids they were built with: {tree}"
    );
    assert!(
        tree.contains("@header") && tree.contains("@panel"),
        "the header and panel must be recorded as slots, not as ordinary children: {tree}"
    );
    assert!(
        tree.contains(":aria_level[Number(2.0)]") && tree.contains(":keep_mounted"),
        "the announced heading level and the mounting policy must reach their parts: {tree}"
    );

    // The first item is open and the second is shut. Both triggers are 40 tall,
    // and the open item's panel sits between them, so the second trigger is
    // found by walking down rather than by assuming a fixed offset.
    context.simulate_click(point(px(20.), px(20.)), Modifiers::default());
    context.run_until_parked();
    context.update(|window, cx| window.draw(cx).clear(cx));

    let tree = snapshot_text(&mut context, &view);
    assert!(
        tree.contains("log=first:false"),
        "pressing the trigger of an open item must ask for it to close, which it can only \
         know from the item's own state: {tree}"
    );
}
