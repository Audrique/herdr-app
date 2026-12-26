use crate::ShellRuntime;
use crate::tests::render::RootedScriptView;
use crate::tests::window::{blank_window, isolated_runtime, snapshot_text};
use gpui::{TestAppContext, VisualTestContext};
use std::ops::Deref;
use std::rc::Rc;

/// A script hears the keys typed at an element it holds the focus of.
///
/// The whole point is the round trip through the focus path: a handler is
/// installed, the window's focus is moved onto the element tracking the
/// handle, real keystrokes are simulated, and what the script recorded is read
/// back out of the next frame. A test that only asserted the description
/// carried `on_key_down` would pass with nothing wired to GPUI at all.
///
/// The chord is asserted rather than the bare key, because that is the form a
/// script compares against and the form that would silently disagree if the
/// modifiers were dropped on the way across.
#[gpui::test]
fn a_script_hears_the_keys_typed_at_a_focused_element(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Keys extends View {
  init(_props, cx) {
    this.handle = cx.focus_handle();
    this.pressed = [];
    this.released = [];
  }

  render(_cx) {
    return v_flex()
      .w(200)
      .h(100)
      .child(
        div()
          .id("surface")
          .w(200)
          .h(60)
          .tab_index(1)
          .track_focus(this.handle)
          .on_key_down((event, cx) => {
            this.pressed.push(`${event.keystroke}/${event.key}/${event.is_held}`);
            cx.notify();
          })
          .on_key_up((event, cx) => {
            this.released.push(event.keystroke);
            cx.notify();
          }),
      )
      .child(div().child(`down=${this.pressed.join(" ")} up=${this.released.join(" ")}`));
  }
}
"#;
    let view_type = runtime.load_source("keys", source).expect("load");
    let runtime_for_view = Rc::clone(&runtime);
    // A real window root rather than a detached draw: a key event is routed
    // down the window's focus path, so an element painted outside one is never
    // on it and would hear nothing however well it was wired.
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

    let handles = runtime.entities().focus_handles();
    assert_eq!(handles.len(), 1, "the script created one focus handle");
    context.update(|window, cx| handles[0].focus(window, cx));
    context.update(|window, cx| window.draw(cx).clear(cx));

    context.simulate_keystrokes("cmd-s escape");
    // `simulate_keystrokes` sends only the press half — GPUI's
    // `Window::dispatch_keystroke` dispatches a `KeyDownEvent` and stops — so
    // the release is posted directly. Without it `on_key_up` would be asserted
    // by a test that never delivered one.
    context.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("escape").expect("keystroke"),
    });
    context.run_until_parked();
    context.update(|window, cx| window.draw(cx).clear(cx));

    let tree = snapshot_text(&mut context, &view);
    assert!(
        tree.contains("down=cmd-s/s/false escape/escape/false"),
        "each press must arrive as the whole chord, the bare key and the held flag: {tree}"
    );
    assert!(
        tree.contains("up=escape"),
        "a release must arrive on the same focus path as a press: {tree}"
    );
}

/// A script receives modifier-only transitions on the focused element.
#[gpui::test]
fn a_script_hears_modifier_changes_at_a_focused_element(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Modifiers extends View {
  init(_props, cx) {
    this.handle = cx.focus_handle();
    this.changes = [];
  }

  render(_cx) {
    return v_flex()
      .w(200)
      .h(100)
      .child(
        div()
          .id("surface")
          .w(200)
          .h(60)
          .tab_index(1)
          .track_focus(this.handle)
          .on_modifiers_changed((event, cx) => {
            this.changes.push([
              event.modifiers.shift,
              event.modifiers.control,
              event.modifiers.alt,
              event.modifiers.platform,
              event.modifiers.function,
              event.capslock.on,
            ].join("/"));
            cx.notify();
          }),
      )
      .child(div().child(this.changes.join(" ")));
  }
}
"#;
    let view_type = runtime.load_source("modifiers", source).expect("load");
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

    let handles = runtime.entities().focus_handles();
    assert_eq!(handles.len(), 1, "the script created one focus handle");
    context.update(|window, cx| handles[0].focus(window, cx));
    context.update(|window, cx| window.draw(cx).clear(cx));

    context.simulate_event(gpui::ModifiersChangedEvent {
        modifiers: gpui::Modifiers {
            control: true,
            function: true,
            ..Default::default()
        },
        capslock: gpui::Capslock { on: true },
    });
    context.simulate_event(gpui::ModifiersChangedEvent::default());
    context.run_until_parked();
    context.update(|window, cx| window.draw(cx).clear(cx));

    let tree = snapshot_text(&mut context, &view);
    assert!(
        tree.contains("false/true/false/false/true/true false/false/false/false/false/false"),
        "modifier press and release must preserve GPUI's complete event payload: {tree}"
    );
}

/// A script binds a chord to an action, and the action reaches its handler.
///
/// This is the whole loop, and every step of it is the real one: the script
/// installs a binding through GPUI's keymap, names a key context on an
/// element, registers a handler for an action id, and a simulated chord walks
/// the focus path to it. Nothing here is a shell shortcut — the only thing the
/// shell contributes is that every script action is one `ShellAction` type
/// with the id inside.
///
/// The unbound chord is asserted alongside, because a handler that fired for
/// every keystroke would pass the first assertion on its own.
#[gpui::test]
fn a_script_binds_a_chord_and_the_action_reaches_its_handler(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Pane extends View {
  init(_props, cx) {
    this.handle = cx.focus_handle();
    this.log = [];
    cx.bind_keys([
      { keystroke: "cmd-s", action: "save", context: "Pane" },
      { keystroke: "ctrl-shift-k", action: "close", context: "Pane" },
    ]);
  }

  render(_cx) {
    return v_flex()
      .w(200)
      .h(100)
      .child(
        div()
          .id("pane")
          .w(200)
          .h(60)
          .key_context("Pane")
          .tab_index(1)
          .track_focus(this.handle)
          .on_action("save", (event, cx) => {
            this.log.push(event.action);
            cx.notify();
          })
          .on_action("close", (event, cx) => {
            this.log.push(event.action);
            cx.notify();
          }),
      )
      .child(div().child(`log=${this.log.join(" ")}`));
  }
}
"#;
    let view_type = runtime.load_source("actions", source).expect("load");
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

    let handles = runtime.entities().focus_handles();
    context.update(|window, cx| handles[0].focus(window, cx));
    context.update(|window, cx| window.draw(cx).clear(cx));

    // `cmd-q` is bound to nothing, and must reach neither handler.
    // `cmd-q` is bound to nothing, and must reach neither handler.
    context.simulate_keystrokes("cmd-s cmd-q ctrl-shift-k");
    context.run_until_parked();
    context.update(|window, cx| window.draw(cx).clear(cx));

    let tree = snapshot_text(&mut context, &view);
    assert!(
        tree.contains("log=save close"),
        "each bound chord must reach the handler registered for its action, \
         and an unbound one must reach none: {tree}"
    );
}

/// Mod `cx.bind_keys` loads with `DummyKeyboardMapper` so Windows platform key
/// remapping cannot rewrite shifted punctuation bindings.
#[gpui::test]
fn mod_bind_keys_uses_dummy_mapper_even_when_platform_mapper_rewrites_shifted_keys(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| {
        crate::init(cx);
        cx.set_key_equivalent_mapper(|mut keystroke, _use_key_equivalents| {
            if keystroke.modifiers.shift && keystroke.key == "/" {
                keystroke.modifiers.shift = false;
                keystroke.key = "?".into();
            }
            gpui::KeybindingKeystroke::from_keystroke(keystroke)
        });
        // Sanity check: KeyBinding::load WOULD rewrite ctrl-shift-/ under this mapper.
        let mapped = gpui::KeyBinding::load(
            "ctrl-shift-/",
            Box::new(gpui::NoAction),
            None,
            false,
            None,
            cx,
        )
        .unwrap();
        assert_eq!(mapped.keystrokes()[0].inner().key, "?");
        assert!(!mapped.keystrokes()[0].inner().modifiers.shift);
    });

    let runtime = ShellRuntime::new_isolated().expect("runtime");
    cx.update(|cx| runtime.set_global(cx));
    let source = r#"
import { View } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Keys extends View {
  init(_props, cx) {
    cx.bind_keys([{ keystroke: "ctrl-shift-/", action: "r4_dummy_mapper_guard" }]);
  }
  render(_cx) {
    return v_flex();
  }
}
"#;
    let view_type = runtime
        .load_source("dummy-mapper-keys", source)
        .expect("load");
    let mut context = blank_window(cx);
    let _view = context
        .update(|window, cx| runtime.instantiate_view(&view_type, window, cx))
        .expect("instantiate");

    let bindings = context.update(|_, cx| {
        cx.key_bindings()
            .borrow()
            .bindings_for_action(&crate::view::action::ShellAction::new(
                "r4_dummy_mapper_guard",
            ))
            .cloned()
            .collect::<Vec<_>>()
    });
    assert_eq!(bindings.len(), 1);
    let stroke = bindings[0].keystrokes()[0].inner();
    assert_eq!(stroke.key, "/");
    assert!(stroke.modifiers.control);
    assert!(stroke.modifiers.shift);
}

/// An action nobody claimed carries on to an element further out.
///
/// This is the half of the routing GPUI would have given for free if every
/// script action were its own Rust type. They share one, so one listener per
/// element does the matching, and an action that listener does not handle has
/// to re-open propagation explicitly. Without that, an inner element handling
/// any action at all would silently swallow every other one on its way out.
#[gpui::test]
fn an_unclaimed_action_carries_on_to_an_outer_element(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Nested extends View {
  init(_props, cx) {
    this.handle = cx.focus_handle();
    this.log = [];
    cx.bind_keys([
      { keystroke: "ctrl-shift-i", action: "inner" },
      { keystroke: "ctrl-shift-o", action: "outer" },
    ]);
  }

  render(_cx) {
    return v_flex()
      .w(200)
      .h(120)
      .child(
        div()
          .id("outer")
          .w(200)
          .h(80)
          .on_action("outer", (event, cx) => {
            this.log.push(`outer:${event.action}`);
            cx.notify();
          })
          .child(
            div()
              .id("inner")
              .w(200)
              .h(40)
              .tab_index(1)
              .track_focus(this.handle)
              .on_action("inner", (event, cx) => {
                this.log.push(`inner:${event.action}`);
                cx.notify();
              }),
          ),
      )
      .child(div().child(`log=${this.log.join(" ")}`));
  }
}
"#;
    let view_type = runtime.load_source("action-bubble", source).expect("load");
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

    let handles = runtime.entities().focus_handles();
    context.update(|window, cx| handles[0].focus(window, cx));
    context.update(|window, cx| window.draw(cx).clear(cx));

    // The keyboard is on the inner element for both. The first is its own; the
    // second is not, and has to reach past it.
    context.simulate_keystrokes("ctrl-shift-i ctrl-shift-o");
    context.run_until_parked();
    context.update(|window, cx| window.draw(cx).clear(cx));

    let tree = snapshot_text(&mut context, &view);
    assert!(
        tree.contains("log=inner:inner outer:outer"),
        "an action the inner element does not handle must reach the outer one: {tree}"
    );
}
