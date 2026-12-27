use crate::ScriptView;
use crate::tests::render::RootedScriptView;
use crate::tests::window::{blank_window, isolated_runtime, snapshot_text};
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};
use std::ops::Deref;
use std::rc::Rc;

#[gpui::test]
fn flex_elements_record_pointer_handlers(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r##"
import { View, div } from "gpui-kit";

export default class PointerHandlers extends View {
  render(cx) {
    return div()
      .id("plot")
      .on_mouse_move((_event, _cx) => {})
      .on_hover((_hovered, _cx) => {})
      .child("Plot");
  }
}
"##;
    let view_type = runtime
        .load_source("pointer-handlers.js", source)
        .expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");
    let tree = context.update(|window, cx| {
        runtime
            .render_to_spec(&object, None, window, cx)
            .expect("render")
    });

    assert!(
        tree.contains(":on_mouse_move(fn)"),
        "missing move handler: {tree}"
    );
    assert!(
        tree.contains(":on_hover(fn)"),
        "missing hover handler: {tree}"
    );
}

#[gpui::test]
fn a_mouse_move_rebuild_keeps_later_callbacks_live(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { v_flex, Button } from "gpui-base";

export default class PointerRebuild extends View {
  init() {
    this.moves = 0;
    this.clicks = 0;
    this.hovered = false;
    this.hoverEvents = 0;
    this.moveFunction = null;
    this.clickFunction = null;
    this.buttonHovered = false;
    this.buttonHoverEvents = 0;
  }
  render(cx) {
    return v_flex()
      .w(300)
      .h(160)
      .child(
        div()
          .id("plot")
          .w(300)
          .h(80)
          .on_mouse_move((event, cx) => {
            this.moves += 1;
            this.moveFunction = event.modifiers.function;
            cx.notify();
          })
          .on_hover((hovered, cx) => {
            this.hoverEvents += 1;
            if (this.hovered === hovered) return;
            this.hovered = hovered;
            cx.notify();
          })
          .child(`Moves: ${this.moves}; Move function: ${this.moveFunction}; Hovered: ${this.hovered}; Hover events: ${this.hoverEvents}`),
      )
      .child(
        Button.new("after-hover")
          .w(300)
          .h(80)
          .on_hover((hovered, cx) => {
            this.buttonHoverEvents += 1;
            this.buttonHovered = hovered;
            cx.notify();
          })
          .on_click((event, cx) => {
            this.clicks += 1;
            this.clickFunction = event.modifiers.function;
            cx.notify();
          })
          .child(`Clicks: ${this.clicks}; Click function: ${this.clickFunction}; Button hovered: ${this.buttonHovered}; Button hover events: ${this.buttonHoverEvents}`),
      );
  }
}
"#;
    let view_type = runtime
        .load_source("pointer-rebuild.js", source)
        .expect("load");
    let runtime_for_view = Rc::clone(&runtime);
    let window = cx.add_window(move |window, cx| {
        let object = runtime_for_view
            .instantiate(&view_type, window, cx)
            .expect("instantiate");
        ScriptView::new(runtime_for_view, object)
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let tree = |context: &mut VisualTestContext| {
        let view = window.root(context).expect("view");
        snapshot_text(context, &view)
    };

    context.update(|window, cx| window.draw(cx).clear(cx));
    context.simulate_mouse_move(point(px(20.), px(20.)), None, Modifiers::default());
    context.run_until_parked();
    context.update(|window, cx| window.draw(cx).clear(cx));
    assert!(tree(&mut context).contains("Moves: 1"));
    assert!(tree(&mut context).contains("Move function: false"));
    assert!(tree(&mut context).contains("Hovered: true"));
    assert!(
        tree(&mut context).contains("Hover events: 1"),
        "replacing a snapshot under a stationary pointer must not dispatch a stale exit"
    );

    context.simulate_mouse_move(point(px(20.), px(120.)), None, Modifiers::default());
    context.run_until_parked();
    context.update(|window, cx| window.draw(cx).clear(cx));
    assert!(tree(&mut context).contains("Hovered: false"));
    assert!(tree(&mut context).contains("Button hovered: true"));
    assert!(tree(&mut context).contains("Button hover events: 1"));
    assert!(
        tree(&mut context).contains("Hover events: 2"),
        "leaving the element must still dispatch a real exit"
    );

    context.simulate_mouse_move(point(px(20.), px(200.)), None, Modifiers::default());
    context.run_until_parked();
    context.update(|window, cx| window.draw(cx).clear(cx));
    assert!(tree(&mut context).contains("Button hovered: false"));
    assert!(tree(&mut context).contains("Button hover events: 2"));

    context.simulate_click(point(px(20.), px(120.)), Modifiers::default());
    context.run_until_parked();
    assert!(tree(&mut context).contains("Clicks: 1"));
    assert!(tree(&mut context).contains("Click function: false"));
}

#[gpui::test]
fn flex_elements_dispatch_their_click_handlers(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { h_flex, v_flex } from "gpui-base";

export default class ClickableFlexes extends View {
  init(_props, cx) { this.clicks = [0, 0, 0]; }

  row(element, index, name) {
    return element
      .w_full()
      .h(40)
      .on_click((_event, cx) => {
        this.clicks[index] += 1;
        cx.notify();
      })
      .child(`${name}: ${this.clicks[index]}`);
  }

  render(cx) {
    return v_flex()
      .w(300)
      .h(120)
      .child(this.row(div(), 0, "div"))
      .child(this.row(h_flex(), 1, "h_flex"))
      .child(this.row(v_flex(), 2, "v_flex"));
  }
}
"#;
    let view_type = runtime
        .load_source("clickable-flexes.js", source)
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
    for y in [20., 60., 100.] {
        context.simulate_click(point(px(10.), px(y)), Modifiers::default());
    }
    context.update(|window, cx| window.draw(cx).clear(cx));

    let view = window.root(&mut context).expect("view");
    let tree = snapshot_text(&mut context, &view);
    for label in ["div: 1", "h_flex: 1", "v_flex: 1"] {
        assert!(tree.contains(&format!("text {label:?}")), "{tree}");
    }
}

/// A script hears a press, a release, and a press that landed somewhere else.
///
/// The three are asserted together because they are three different GPUI
/// dispatch paths — bubble on the hitbox, bubble on the hitbox, and capture
/// *off* it — and a mistake in the wiring shows up as one of them firing when
/// another should have. The right-button press is what proves the button
/// argument reaches GPUI rather than being recorded and ignored: a left press
/// on the same element must not trigger it.
#[gpui::test]
fn a_script_hears_presses_releases_and_presses_outside(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Surface extends View {
  init(_props, _cx) {
    this.log = [];
  }

  render(_cx) {
    return v_flex()
      .w(300)
      .h(200)
      .child(
        div()
          .id("target")
          .w(100)
          .h(50)
          .on_mouse_down("left", (event, cx) => {
            this.log.push(`down:${event.button}:${event.click_count}`);
            cx.notify();
          })
          .on_mouse_down("right", (event, cx) => {
            this.log.push(`context:${event.button}`);
            cx.notify();
          })
          .on_mouse_up("left", (event, cx) => {
            this.log.push(`up:${event.button}`);
            cx.notify();
          })
          .on_mouse_down_out((_event, cx) => {
            this.log.push("outside");
            cx.notify();
          }),
      )
      .child(div().child(`log=${this.log.join(" ")}`));
  }
}
"#;
    let view_type = runtime.load_source("mouse", source).expect("load");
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

    // Inside the 100x50 box, then well outside it.
    let inside = point(px(20.), px(20.));
    let outside = point(px(250.), px(160.));
    context.simulate_mouse_move(inside, gpui::MouseButton::Left, Modifiers::default());
    context.simulate_mouse_down(inside, gpui::MouseButton::Left, Modifiers::default());
    context.simulate_mouse_up(inside, gpui::MouseButton::Left, Modifiers::default());
    context.simulate_mouse_move(outside, gpui::MouseButton::Left, Modifiers::default());
    context.simulate_mouse_down(outside, gpui::MouseButton::Left, Modifiers::default());
    context.run_until_parked();
    context.update(|window, cx| window.draw(cx).clear(cx));

    let tree = snapshot_text(&mut context, &view);
    assert!(
        tree.contains("log=down:left:1 up:left outside"),
        "a press and release inside, then a press outside, and no right-button \
         handler firing for a left press: {tree}"
    );
}

// HERDR: the mouse's side buttons reach a script by name, each only its own handler.
#[gpui::test]
fn a_script_hears_the_back_and_forward_buttons(cx: &mut TestAppContext) {
    use gpui::{MouseButton, NavigationDirection};

    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Surface extends View {
  init(_props, _cx) {
    this.log = [];
  }

  render(_cx) {
    return v_flex()
      .w(300)
      .h(200)
      .child(
        div()
          .id("target")
          .w(100)
          .h(50)
          .on_mouse_down("back", (event, cx) => {
            this.log.push(`down:${event.button}`);
            cx.notify();
          })
          .on_mouse_down("forward", (event, cx) => {
            this.log.push(`down:${event.button}`);
            cx.notify();
          })
          .on_mouse_up("back", (event, cx) => {
            this.log.push(`up:${event.button}`);
            cx.notify();
          }),
      )
      .child(div().child(`log=${this.log.join(" ")}`));
  }
}
"#;
    let view_type = runtime.load_source("navigate", source).expect("load");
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

    let inside = point(px(20.), px(20.));
    let back = MouseButton::Navigate(NavigationDirection::Back);
    let forward = MouseButton::Navigate(NavigationDirection::Forward);
    context.simulate_mouse_move(inside, None, Modifiers::default());
    context.simulate_mouse_down(inside, MouseButton::Left, Modifiers::default());
    context.simulate_mouse_up(inside, MouseButton::Left, Modifiers::default());
    context.simulate_mouse_down(inside, back, Modifiers::default());
    context.simulate_mouse_up(inside, back, Modifiers::default());
    context.simulate_mouse_down(inside, forward, Modifiers::default());
    context.simulate_mouse_up(inside, forward, Modifiers::default());
    context.run_until_parked();
    context.update(|window, cx| window.draw(cx).clear(cx));

    let tree = snapshot_text(&mut context, &view);
    assert!(
        tree.contains("log=down:back up:back down:forward"),
        "back and forward each reach their own handlers, and a left press neither: {tree}"
    );
}
