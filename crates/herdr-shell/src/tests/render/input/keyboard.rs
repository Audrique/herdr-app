use crate::tests::render::child_window;
use crate::tests::window::{blank_window, isolated_runtime, snapshot_text};
use crate::{ScriptView, ShellRuntime};
use gpui::{Entity, TestAppContext, VisualTestContext};

fn focused(
    cx: &mut TestAppContext,
    name: &str,
    source: &str,
) -> (Entity<ScriptView>, VisualTestContext) {
    let runtime = isolated_runtime(cx);
    let view_type = runtime.load_source(name, source).expect("load");
    let (view, mut context) = child_window(cx, &runtime, &view_type);
    context.update(|window, cx| window.draw(cx).clear(cx));
    let handles = runtime.entities().focus_handles();
    assert_eq!(handles.len(), 1);
    context.update(|window, cx| handles[0].focus(window, cx));
    context.update(|window, cx| window.draw(cx).clear(cx));
    (view, context)
}

#[gpui::test]
fn a_focused_element_receives_chords_releases_and_modifier_changes(cx: &mut TestAppContext) {
    let source = r#"
import { View, div } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Keys extends View {
  init(_props, cx) {
    this.handle = cx.focus_handle();
    this.changes = [];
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
          })
          .on_key_down((event, cx) => {
            this.pressed.push(`${event.keystroke}/${event.key}/${event.is_held}`);
            cx.notify();
          })
          .on_key_up((event, cx) => {
            this.released.push(event.keystroke);
            cx.notify();
          }),
      )
      .child(div().child(this.changes.join(" ")))
      .child(div().child(`down=${this.pressed.join(" ")} up=${this.released.join(" ")}`));
  }
}
"#;
    let (view, mut context) = focused(cx, "keys", source);
    context.simulate_keystrokes("cmd-s escape");
    // Simulated keystrokes only dispatch KeyDown.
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

#[gpui::test]
fn a_script_binds_a_chord_and_the_action_reaches_its_handler(cx: &mut TestAppContext) {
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
    let (view, mut context) = focused(cx, "actions", source);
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
        // Verify that the platform would rewrite the chord.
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

    let runtime = ShellRuntime::new().expect("runtime");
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

// Script actions share one GPUI type. An unclaimed ID must resume propagation.
#[gpui::test]
fn an_unclaimed_action_carries_on_to_an_outer_element(cx: &mut TestAppContext) {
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
    let (view, mut context) = focused(cx, "action-bubble", source);
    context.simulate_keystrokes("ctrl-shift-i ctrl-shift-o");
    context.run_until_parked();
    context.update(|window, cx| window.draw(cx).clear(cx));

    let tree = snapshot_text(&mut context, &view);
    assert!(
        tree.contains("log=inner:inner outer:outer"),
        "an action the inner element does not handle must reach the outer one: {tree}"
    );
}
