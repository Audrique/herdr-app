use crate::ScriptView;
use crate::tests::render::RootedScriptView;
use crate::tests::window::{blank_window, draw_view, isolated_runtime, snapshot_text};
use gpui::{AppContext as _, Modifiers, TestAppContext, VisualTestContext, point, px};
use std::ops::Deref;
use std::rc::Rc;

/// A code of no cells accepts no keystroke and shows nothing, and a mistyped
/// length is a window laying out a hundred thousand boxes. Base refuses
/// neither, so the binding has to.
#[gpui::test]
fn an_otp_length_outside_the_usable_range_is_refused(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { OtpState } from "gpui-base";

export default class Code extends View {
  init() { this.code = OtpState.new(0); }
  render(cx) { return "unreachable"; }
}
"#;
    let view_type = runtime.load_source("code", source).expect("load");
    let mut context = blank_window(cx);

    let Err(error) = context.update(|window, cx| runtime.instantiate(&view_type, window, cx))
    else {
        panic!("a code with no cells is not a code");
    };
    assert!(
        error.to_string().contains("between 1 and 64"),
        "the error has to name the range: {error}"
    );
}

/// The one component whose contents the script does not describe.
///
/// The description carries the templates and no digits — that is the first
/// assertion — because a digit described here would be the digit the last
/// script render saw. The second is the consequence: the code changes, the
/// frame after it draws the new cells, and the VM is never entered.
#[gpui::test]
fn an_otp_input_is_styled_by_the_script_and_filled_by_the_shell(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { OtpState, OtpInput, v_flex } from "gpui-base";

export default class Code extends View {
  init(_props, cx) {
    this.code = OtpState.new(6);
    this.code.on("change", (event, cx) => { this.done = true; cx.notify(); });
  }
  render(cx) {
    return v_flex()
      .child(`${this.code.len()} digits`)
      .child(
        OtpInput.new(this.code)
          .flex()
          .gap(8)
          .cell_style((cell) => cell.size(40).border_1().rounded(6))
          .cell_active_style((cell) => cell.border_color(`#2563eb`))
          .caret_style((caret) => caret.w(2).h(18).bg(`#111111`)),
      );
  }
}
"#;
    let view_type = runtime.load_source("otp", source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");
    let tree = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("OtpInput must be a supported component");

    assert!(tree.contains("OtpInput #"), "missing OtpInput: {tree}");
    for template in [":cell_style(", ":cell_active_style(", ":caret_style("] {
        assert!(
            tree.contains(template),
            "the cells are declared as styles, not described as elements: \
             missing {template}: {tree}"
        );
    }
    // The length reached the script, which is what makes a label beside the
    // code possible at all.
    assert!(
        tree.contains("6 digits"),
        "the state must be readable: {tree}"
    );

    let view = context.update(|_, cx| cx.new(|_| ScriptView::new(runtime.clone(), object)));
    draw_view(&mut context, &view);
    let renders = runtime.metrics().read().script_renders();

    // The claim, end to end. `OtpState` emits `Change` only when the code is
    // complete, so a partial code reaching the screen is exactly the case a
    // script-described cell could not serve.
    let state = runtime
        .entities()
        .first_otp()
        .expect("the script's OTP state");
    context.update(|window, cx| {
        state.update(cx, |state, cx| state.set_value("12", window, cx));
    });
    draw_view(&mut context, &view);

    assert_eq!(
        runtime.metrics().read().script_renders(),
        renders,
        "a digit landing must repaint without re-entering the script"
    );
}

/// The same claim from the other end: a real keystroke.
///
/// Base owns the key handling and the shell owns the cells, so this is the one
/// test that exercises both halves at once — and it is the case the binding
/// exists for. `OtpState` emits `change` only when the code is complete, so a
/// script asked to describe the cells would have nothing to redraw the first
/// two digits from.
#[gpui::test]
fn typing_into_an_otp_input_reaches_the_state_without_the_script(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { OtpState, OtpInput } from "gpui-base";

export default class Code extends View {
  init() { this.code = OtpState.new(4); }
  render(cx) {
    return OtpInput.new(this.code)
      .flex()
      .gap(8)
      .cell_style((cell) => cell.size(40).border_1());
  }
}
"#;
    let view_type = runtime.load_source("otp-keys", source).expect("load");
    let runtime_for_view = Rc::clone(&runtime);
    let (_root, context) = cx.add_window_view(move |window, cx| {
        let object = runtime_for_view
            .instantiate(&view_type, window, cx)
            .expect("instantiate");
        let view = cx.new(|_| ScriptView::new(runtime_for_view, object));
        crate::view::root::ShellRoot::new(view.into(), window, cx)
    });
    context.update(|window, cx| window.draw(cx).clear(cx));

    let state = runtime
        .entities()
        .first_otp()
        .expect("the script's OTP state");
    context.update(|window, cx| {
        state.update(cx, |state, cx| state.focus(window, cx));
    });
    context.update(|window, cx| window.draw(cx).clear(cx));

    let renders = runtime.metrics().read().script_renders();
    context.simulate_keystrokes("1 2");
    context.update(|window, cx| window.draw(cx).clear(cx));

    assert_eq!(
        context.update(|_, cx| state.read(cx).value().to_string()),
        "12",
        "keys typed into the code have to reach the state base owns"
    );
    assert_eq!(
        runtime.metrics().read().script_renders(),
        renders,
        "and drawing them must not need the script"
    );
}

/// `change` reports every edit; `complete` reports the transition to a full
/// code. They are separate because validation and submit affordances need the
/// former while verification requests need the latter.
#[gpui::test]
fn otp_change_and_complete_are_distinct_events(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { OtpState, OtpInput, v_flex } from "gpui-base";

export default class Code extends View {
  init(_props, cx) {
    this.code = OtpState.new(2);
    this.changes = 0;
    this.completes = 0;
    this.code.on("change", (_event, cx) => { this.changes += 1; cx.notify(); });
    this.code.on("complete", (_event, cx) => { this.completes += 1; cx.notify(); });
  }
  render(cx) {
    return v_flex()
      .child(OtpInput.new(this.code).cell_style((cell) => cell.size(40)))
      .child(`changes ${this.changes} completes ${this.completes}`);
  }
}
"#;
    let view_type = runtime.load_source("otp-events.js", source).expect("load");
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
    let state = runtime.entities().first_otp().expect("OTP state");
    context.update(|window, cx| state.update(cx, |state, cx| state.focus(window, cx)));
    context.update(|window, cx| window.draw(cx).clear(cx));

    context.simulate_keystrokes("1");
    context.update(|window, cx| window.draw(cx).clear(cx));
    assert_eq!(
        context.update(|_, cx| state.read(cx).value().to_string()),
        "1",
        "the real key event must reach the focused OTP state"
    );
    let partial = snapshot_text(&mut context, &view);
    assert!(
        partial.contains("changes 1 completes 0"),
        "a partial edit is a change, not a completion: {partial}"
    );

    context.simulate_keystrokes("2");
    context.update(|window, cx| window.draw(cx).clear(cx));
    let complete = snapshot_text(&mut context, &view);
    assert!(
        complete.contains("changes 2 completes 1"),
        "the final edit reports both semantic events once: {complete}"
    );
}

/// Retained-state setters are controlled shell mutations: native cells repaint
/// and script-derived presentation is invalidated without an extra
/// `cx.notify()`. Registering the same event again replaces the old listener,
/// bounding subscription lifetime even when initialization code is retried.
#[gpui::test]
fn otp_setters_refresh_script_ui_and_same_event_subscription_is_replaced(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { Button, OtpState, OtpInput, v_flex } from "gpui-base";

export default class Code extends View {
  init(_props, cx) {
    this.code = OtpState.new(2);
    this.old_calls = 0;
    this.new_calls = 0;
    this.code.on("change", (_event, cx) => { this.old_calls += 1; cx.notify(); });
    this.code.on("change", (_event, cx) => { this.new_calls += 1; cx.notify(); });
  }
  render(cx) {
    return v_flex()
      .child(Button.new("set-code").w(100).h(40).on_click(() => {
        this.code.set_value("42");
        this.code.set_masked(true);
      }))
      .child(OtpInput.new(this.code).cell_style((cell) => cell.size(40)))
      .child(`value ${this.code.value()} masked ${this.code.is_masked()} old ${this.old_calls} new ${this.new_calls}`);
  }
}
"#;
    let view_type = runtime
        .load_source("otp-controlled.js", source)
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
    let view = window
        .root(&mut context)
        .expect("view")
        .read_with(&context, |root, _| root.0.clone());
    let state = runtime.entities().first_otp().expect("OTP state");
    context.update(|window, cx| state.update(cx, |state, cx| state.focus(window, cx)));
    context.update(|window, cx| window.draw(cx).clear(cx));

    context.simulate_keystrokes("1");
    context.update(|window, cx| window.draw(cx).clear(cx));
    assert_eq!(
        context.update(|_, cx| state.read(cx).value().to_string()),
        "1",
        "the real key event must reach the focused OTP state"
    );
    let after_change = snapshot_text(&mut context, &view);
    assert!(
        after_change.contains("value 1 masked false old 0 new 1"),
        "registering the same event replaces the old listener: {after_change}"
    );

    context.simulate_click(point(px(50.), px(20.)), Modifiers::default());
    context.update(|window, cx| window.draw(cx).clear(cx));
    let after_set = snapshot_text(&mut context, &view);
    assert!(
        after_set.contains("value 42 masked true old 0 new 1"),
        "rendered-event setters invalidate script-derived UI themselves: {after_set}"
    );
}
