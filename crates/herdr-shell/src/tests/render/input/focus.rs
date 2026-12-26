use crate::ScriptView;
use crate::tests::render::RootedScriptView;
use crate::tests::window::{blank_window, isolated_runtime, snapshot_text};
use gpui::{AppContext as _, Modifiers, TestAppContext, VisualTestContext, point, px};
use std::ops::Deref;
use std::rc::Rc;

/// A focus handle created during `render` would be a new one every frame, so
/// the focus a script thought it was tracking would be dropped by the next
/// repaint. That is the same failure `InputState.new(...)` is refused for, and
/// it is refused the same way.
#[gpui::test]
fn a_focus_handle_cannot_be_created_during_render(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";

export default class Late extends View {
  render(cx) {
    return div().track_focus(cx.focus_handle());
  }
}
"#;
    let view_type = runtime.load_source("late-focus", source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    let error = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect_err("a focus handle created in render must be refused");

    let message = error.to_string();
    assert!(
        message.contains("cannot run during render"),
        "the error must name the phase: {message}"
    );
    assert!(
        message.contains("init()"),
        "and where the handle belongs instead: {message}"
    );
}

#[gpui::test]
fn an_existing_focus_handle_cannot_focus_during_render(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";

export default class LateFocus extends View {
  init(_props, cx) { this.focus = cx.focus_handle(); }
  render(cx) {
    this.focus.focus();
    return div();
  }
}
"#;
    let view_type = runtime
        .load_source("late-focus-mutation", source)
        .expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    let error = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect_err("focus mutation during render must be refused");

    assert!(
        error
            .to_string()
            .contains("cannot run during render or layout"),
        "the error must explain the phase boundary: {error}"
    );
}

/// The keyboard actually reaches a script's controls.
///
/// Not "the description carries `tab_index`" — a real window, a real `ShellRoot`
/// with its Tab binding, a real Tab keystroke, and the assertion that the
/// window's focus is now the handle the script created and gave to the second
/// button. Anything less would pass while `tab_index` set a field nobody read.
#[gpui::test]
fn the_tab_key_walks_the_focus_order_a_script_declared(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { v_flex, Button, Checkbox, Toggle } from "gpui-base";

export default class Form extends View {
  init(_props, cx) {
    this.handles = [
      cx.focus_handle(),
      cx.focus_handle(),
      cx.focus_handle(),
      cx.focus_handle(),
    ];
  }

  render(cx) {
    return v_flex()
      .w(300)
      .h(200)
      .child(
        Button.new("save")
          .w(200).h(40)
          .tab_index(1)
          .track_focus(this.handles[0])
          .child("Save"))
      .child(
        Checkbox.new("remember")
          .w(200).h(40)
          .tab_index(2)
          .track_focus(this.handles[1])
          .child("Remember"))
      .child(
        Toggle.new("bold")
          .w(200).h(40)
          .tab_index(3)
          .track_focus(this.handles[2])
          .child("Bold"))
      .child(
        div()
          .id("custom")
          .w(200).h(40)
          .tab_index(4)
          .track_focus(this.handles[3])
          .child("Custom"));
  }
}
"#;
    let view_type = runtime.load_source("tab-order", source).expect("load");
    let runtime_for_view = Rc::clone(&runtime);
    let (_root, context) = cx.add_window_view(move |window, cx| {
        let object = runtime_for_view
            .instantiate(&view_type, window, cx)
            .expect("instantiate");
        let view = cx.new(|_| ScriptView::new(runtime_for_view, object));
        crate::view::root::ShellRoot::new(view.into(), window, cx)
    });
    context.update(|window, cx| window.draw(cx).clear(cx));

    let handles = runtime.entities().focus_handles();
    assert_eq!(handles.len(), 4, "the script created four focus handles");

    // Nothing is focused until something puts focus in the window, and while
    // nothing is, the root's Tab binding has no dispatch path to reach — a
    // ShellRoot limitation that predates focus reaching scripts at all. So the
    // first step is taken directly; every step after it is a real keystroke.
    assert_eq!(context.update(|window, cx| window.focused(cx)), None);
    context.update(|window, cx| window.focus_next(cx));

    // One keystroke per control, in the order the script numbered them: a
    // Button, a Checkbox and a Toggle through base's own focus builders, and a
    // plain element through GPUI's.
    for (step, expected) in handles.iter().enumerate() {
        context.simulate_keystrokes("tab");
        assert_eq!(
            context.update(|window, cx| window.focused(cx)).as_ref(),
            Some(expected),
            "Tab {} must land on the handle the script declared there",
            step + 1
        );
    }

    context.simulate_keystrokes("shift-tab");
    assert_eq!(
        context.update(|window, cx| window.focused(cx)),
        Some(handles[2].clone()),
        "Shift-Tab must walk the same order backwards"
    );
}

/// `is_focused()` answers about the element the handle was given to.
///
/// The round trip is the whole point of a script-owned handle: the script asks
/// for focus, GPUI moves it, and the next render reads it back. A handle that
/// only ever answered `false` would still make every other assertion here pass.
#[gpui::test]
fn a_tracked_handle_reports_the_focus_it_was_given(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { v_flex, Button } from "gpui-base";

export default class Panel extends View {
  init(_props, cx) { this.target = cx.focus_handle(); }

  render(cx) {
    return v_flex()
      .w(300)
      .h(120)
      .child(`focused: ${this.target.is_focused()}`)
      .child(
        div()
          .id("mover")
          .w(300).h(40)
          .on_click((_event, cx) => { this.target.focus(); cx.notify(); })
          .child("Move focus"))
      .child(
        Button.new("target")
          .w(200).h(40)
          .track_focus(this.target)
          .child("Target"));
  }
}
"#;
    let view_type = runtime.load_source("tracked-focus", source).expect("load");
    let runtime_for_view = Rc::clone(&runtime);
    let window = cx.add_window(move |window, cx| {
        let object = runtime_for_view
            .instantiate(&view_type, window, cx)
            .expect("instantiate");
        ScriptView::new(runtime_for_view, object)
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    context.update(|window, cx| window.draw(cx).clear(cx));

    let view = window.root(&mut context).expect("view");
    assert!(
        snapshot_text(&mut context, &view).contains("text \"focused: false\""),
        "nothing has focus before the script asks for it"
    );

    // The click lands on the plain element above the button, which is not
    // itself focusable — so the focus that arrives is the one the script moved,
    // not one GPUI handed out on a press.
    context.simulate_click(point(px(10.), px(30.)), Modifiers::default());
    context.update(|window, cx| window.draw(cx).clear(cx));

    let handles = runtime.entities().focus_handles();
    assert_eq!(handles.len(), 1);
    assert_eq!(
        context.update(|window, cx| window.focused(cx)),
        Some(handles[0].clone()),
        "focus() must move the window's focus to the script's handle"
    );
    assert!(
        snapshot_text(&mut context, &view).contains("text \"focused: true\""),
        "and the next render must read it back: {}",
        snapshot_text(&mut context, &view)
    );
}

/// `blur()` takes the keyboard off a text state without freeing it, and only
/// when the field has the keyboard.
///
/// Each of the three text states is focused and then blurred by a click, so
/// the calls run in a live host call as a mod's handler would. After a blur
/// nothing in the window holds focus, the state's own `blur` event has fired
/// once, and the state still renders. A blur on a field that does not have
/// focus must leave another element's focus alone.
#[gpui::test]
fn a_text_state_blurs_without_being_released(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { v_flex, Input, InputState, Textarea, TextareaState, Editor, EditorState } from "gpui-base";

export default class Fields extends View {
  init(_props, cx) {
    this.blurs = { input: 0, textarea: 0, editor: 0 };
    this.states = {
      input: InputState.new({ value: "kept input" }),
      textarea: TextareaState.new({ value: "kept textarea", rows: 2 }),
      editor: EditorState.new({ value: "kept editor" }),
    };
    for (const [name, state] of Object.entries(this.states)) {
      state.on("blur", (_event, cx) => { this.blurs[name] += 1; cx.notify(); });
    }
    this.other = cx.focus_handle();
  }

  render(cx) {
    const row = (id, act) =>
      div().id(id).w(300).h(20).on_click((_event, cx) => { act(); cx.notify(); }).child(id);
    const { input, textarea, editor } = this.states;
    return v_flex()
      .w(300)
      .child(row("focus-input", () => input.focus()))
      .child(row("blur-input", () => input.blur()))
      .child(row("focus-textarea", () => textarea.focus()))
      .child(row("blur-textarea", () => textarea.blur()))
      .child(row("focus-editor", () => editor.focus()))
      .child(row("blur-editor", () => editor.blur()))
      .child(row("focus-other", () => this.other.focus()))
      .child(div().id("other").w(300).h(20).track_focus(this.other).child("other"))
      .child(Input.new(input).w(300).h(20))
      .child(Textarea.new(textarea).w(300).h(40))
      .child(Editor.new(editor).w(300).h(40))
      .child(`blurs=${this.blurs.input},${this.blurs.textarea},${this.blurs.editor}`)
      .child(`${input.value()}|${textarea.value()}|${editor.value()}`);
  }
}
"#;
    let view_type = runtime.load_source("blur-fields", source).expect("load");
    let runtime_for_view = Rc::clone(&runtime);
    // Instantiated as a view, so the handlers subscribed in `init` know the
    // view their `cx.notify()` wakes.
    let window = cx.add_window(move |window, cx| {
        let view = runtime_for_view
            .instantiate_view(&view_type, window, cx)
            .expect("instantiate");
        RootedScriptView(view)
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let view = window
        .root(&mut context)
        .expect("view")
        .read_with(&context, |root, _| root.0.clone());
    // GPUI reports focus and blur only in an active window.
    context.update(|window, _| window.activate_window());
    context.run_until_parked();
    // One frame delivers the focus change and its events; the next draws what
    // the handlers counted.
    let settle = |context: &mut VisualTestContext| {
        context.update(|window, cx| window.draw(cx).clear(cx));
        context.update(|window, cx| window.draw(cx).clear(cx));
    };
    let click = |context: &mut VisualTestContext, row: f32| {
        context.simulate_click(point(px(10.), px(row * 20. + 10.)), Modifiers::default());
        settle(context);
    };
    let focused = |context: &mut VisualTestContext| context.update(|window, cx| window.focused(cx));
    settle(&mut context);

    for (index, (name, expected)) in [
        ("input", "blurs=1,0,0"),
        ("textarea", "blurs=1,1,0"),
        ("editor", "blurs=1,1,1"),
    ]
    .into_iter()
    .enumerate()
    {
        let focus_row = (index * 2) as f32;
        click(&mut context, focus_row);
        assert!(
            focused(&mut context).is_some(),
            "focus() must give the {name} the keyboard first"
        );

        click(&mut context, focus_row + 1.);
        assert_eq!(
            focused(&mut context),
            None,
            "blur() must leave nothing in the window focused ({name})"
        );
        let tree = snapshot_text(&mut context, &view);
        assert!(
            tree.contains(&format!("text \"{expected}\"")),
            "the {name}'s blur event must fire once: {tree}"
        );
        assert!(
            tree.contains("text \"kept input|kept textarea|kept editor\""),
            "a blurred state must still be usable: {tree}"
        );
    }

    // A blur on a field without the keyboard leaves another element's focus.
    click(&mut context, 6.);
    let other = focused(&mut context).expect("the script's own handle takes focus");
    click(&mut context, 1.);
    assert_eq!(
        focused(&mut context),
        Some(other),
        "blur() on an unfocused input must not take focus from another element"
    );
    let tree = snapshot_text(&mut context, &view);
    assert!(
        tree.contains("text \"blurs=1,1,1\""),
        "and must fire no blur event: {tree}"
    );
}
