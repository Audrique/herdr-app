use crate::ScriptView;
use crate::tests::window::{blank_window, draw_view, isolated_runtime};
use gpui::{AppContext as _, Modifiers, TestAppContext, VisualTestContext, point, px};

/// Multi-line state is a different Rust type from single-line state, so the
/// seams that could confuse the two — the store, the element, the subscription
/// — have to be exercised in the same view as an ordinary input. The row count
/// is part of that: the layout default is one row even for a textarea, so a
/// binding that dropped `rows` would produce something shaped like an input.
#[gpui::test]
fn a_textarea_holds_multi_line_state_beside_an_input(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { Input, InputState, Textarea, TextareaState } from "gpui-base";

export default class Note extends View {
  init() {
    this.title = InputState.new({ value: "Shopping" });
    this.body = TextareaState.new({ placeholder: "Notes", value: "milk", rows: 6 });
    this.body.on("change", () => {});
    this.body.set_soft_wrap(true);
    this.body.set_auto_grow(3, 12);
  }
  render(cx) {
    return div()
      .child(Input.new(this.title))
      .child(Textarea.new(this.body).h(160))
      .child(this.body.value());
  }
}
"#;
    let view_type = runtime.load_source("note", source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    let tree = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("Textarea must be a supported component");

    assert!(tree.contains("Textarea #"), "missing the textarea: {tree}");
    assert!(
        tree.contains("Input #"),
        "the single-line input must still be its own component: {tree}"
    );
    assert!(
        tree.contains("\"milk\""),
        "the retained text must be readable from the script: {tree}"
    );

    // And both have to materialize. A textarea handle that resolved as an input
    // — or the other way round — would fail here rather than in a story.
    let view = context.update(|_, cx| cx.new(|_| ScriptView::new(runtime, object)));
    draw_view(&mut context, &view);
}

// HERDR: exercise editor exports, retained value/events, and materialization beside an input.
#[gpui::test]
fn an_editor_holds_highlighted_code_beside_an_input(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r##"
import { View, div } from "gpui-kit";
import { Input, InputState, Editor, EditorState } from "gpui-base";
export default class Code extends View {
  init() {
    this.title = InputState.new({ value: "Code" });
    this.code = EditorState.new({
      language: "rust", value: "fn main() {\\n    println!(\"hello\");\\n}",
      line_numbers: true, folding: true, soft_wrap: false,
      font_family: "DejaVu Sans Mono", font_size: 15,
      syntax: { keyword: "#c678dd", "string.escape": "#ff0000" },
    });
    this.changes = 0;
    this.code.on("change", () => { this.changes += 1; });
    this.code.set_value("fn main() {\\n    let answer = 42;\\n}");
  }
  render(cx) {
    return div().child(Input.new(this.title))
      .child(Editor.new(this.code).h(240)).child(this.code.value()).child("changes=" + this.changes);
  }
}
"##;
    let view_type = runtime.load_source("code", source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");
    let tree = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("editor render");
    assert!(tree.contains("Editor #"), "{tree}");
    assert!(tree.contains("Input #"), "{tree}");
    assert!(tree.contains("answer = 42"), "{tree}");
    let editor = runtime.entities().first_editor().expect("editor");
    context.update(|_, cx| {
        assert_eq!(editor.read(cx).language_name().as_ref(), "rust");
        assert!(editor.read(cx).is_editable());
    });
    let view = context.update(|_, cx| cx.new(|_| ScriptView::new(runtime.clone(), object.clone())));
    draw_view(&mut context, &view);
    context.update(|window, cx| {
        editor.update(cx, |state, cx| {
            state.insert("// changed\\n", window, cx);
        })
    });
    draw_view(&mut context, &view);
    let tree = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("editor change event");
    assert!(tree.contains("changes=1"), "{tree}");
}

// HERDR: an editor reads and replaces its selection like a textarea, so a script can format it.
#[gpui::test]
fn a_script_editor_reads_and_replaces_its_selection(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { Editor, EditorState } from "gpui-base";
export default class Notes extends View {
  init() {
    this.code = EditorState.new({ language: "markdown", value: "héllo world" });
    this.code.set_selected_range({ start: 6, end: 11 });
    const picked = this.code.selected_range();
    this.code.replace("**world**");
    const after = this.code.selected_range();
    this.report = `picked=${picked.start}-${picked.end} after=${after.start}-${after.end}`;
  }
  render(cx) {
    return div().child(Editor.new(this.code).h(120)).child(this.code.value()).child(this.report);
  }
}
"#;
    let view_type = runtime.load_source("selection", source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");
    let tree = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("editor render");
    assert!(tree.contains("héllo **world**"), "{tree}");
    assert!(tree.contains("picked=6-11 after=15-15"), "{tree}");
}

// HERDR: a live editor switches wrapping both ways and keeps its text and selection.
#[gpui::test]
fn a_script_editor_toggles_soft_wrap_in_place(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View } from "gpui-kit";
import { v_flex, Button, Editor, EditorState } from "gpui-base";
export default class Code extends View {
  init() {
    this.wrap = false;
    this.code = EditorState.new({ language: "rust", value: "word ".repeat(200), readonly: true });
    this.code.set_selected_range({ start: 5, end: 9 });
  }
  render(cx) {
    return v_flex().w(300).h(240)
      .child(Button.new("wrap").h(40).on_click((_event, cx) => {
        this.wrap = !this.wrap;
        this.code.set_soft_wrap(this.wrap);
        cx.notify();
      }))
      .child(Editor.new(this.code).h(200));
  }
}
"#;
    let view_type = runtime.load_source("wrap-code", source).expect("load");
    let runtime_for_view = runtime.clone();
    let (_root, context) = cx.add_window_view(move |window, cx| {
        let object = runtime_for_view
            .instantiate(&view_type, window, cx)
            .expect("instantiate");
        let view = cx.new(|_| ScriptView::new(runtime_for_view, object));
        crate::view::root::ShellRoot::new(view.into(), window, cx)
    });
    context.update(|window, cx| window.draw(cx).clear(cx));
    let editor = runtime.entities().first_editor().expect("editor");
    let text = editor.read_with(context, |state, _| state.value());
    // Whether the one line wrapped: its end sits on a lower row than its start.
    let rows_below = |context: &mut VisualTestContext| {
        editor.read_with(context, |state, _| {
            assert_eq!(state.value(), text);
            assert_eq!(state.selected_range(), 5..9);
            let top = |offset: usize| state.range_to_bounds(&(offset..offset)).map(|b| b.top());
            top(text.len() - 1)
                .zip(top(0))
                .is_some_and(|(end, start)| end > start)
        })
    };
    assert!(!rows_below(context), "starts on one row");
    for wrapped in [true, false, true] {
        context.simulate_click(point(px(20.), px(20.)), Modifiers::default());
        context.run_until_parked();
        context.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(rows_below(context), wrapped, "wrapped = {wrapped}");
    }
}

// HERDR: readonly rejects keyboard edits without disabling selection or programmatic refresh.
#[gpui::test]
fn a_readonly_script_editor_remains_selectable(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View } from "gpui-kit";
import { Editor, EditorState } from "gpui-base";
export default class Code extends View {
  init() {
    this.code = EditorState.new({language: "rust", value: "original", readonly: true});
    this.code.set_value("fn main() {}");
  }
  render(cx) { return Editor.new(this.code).h(240); }
}
"#;
    let view_type = runtime.load_source("readonly-code", source).expect("load");
    let runtime_for_view = runtime.clone();
    let (_root, context) = cx.add_window_view(move |window, cx| {
        let object = runtime_for_view
            .instantiate(&view_type, window, cx)
            .expect("instantiate");
        let view = cx.new(|_| ScriptView::new(runtime_for_view, object));
        crate::view::root::ShellRoot::new(view.into(), window, cx)
    });
    context.update(|window, cx| window.draw(cx).clear(cx));
    let editor = runtime.entities().first_editor().expect("editor");
    context.update(|window, cx| {
        editor.update(cx, |state, cx| {
            assert!(!state.is_editable());
            state.focus(window, cx);
            state.set_selected_range(0..2, cx);
            assert_eq!(state.selected_value().as_ref(), "fn");
        })
    });
    context.update(|window, cx| window.draw(cx).clear(cx));
    context.simulate_keystrokes("ctrl-c");
    context.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some("fn")
        );
    });
    context.simulate_keystrokes("a backspace enter");
    context.update(|_, cx| {
        assert_eq!(editor.read(cx).value().as_ref(), "fn main() {}");
        assert_eq!(editor.read(cx).selected_value().as_ref(), "fn");
    });
}

// HERDR: what Tab inserts in a script editor made from `init`, which may set
// the indent with `EditorState.new` options or `set_tab_size`.
fn editor_tab_inserts(cx: &mut TestAppContext, init: &str) -> String {
    let runtime = isolated_runtime(cx);
    let source = format!(
        r#"
import {{ View }} from "gpui-kit";
import {{ Editor, EditorState }} from "gpui-base";
export default class Code extends View {{
  init() {{ {init} }}
  render(cx) {{ return Editor.new(this.code).h(240); }}
}}
"#
    );
    let view_type = runtime.load_source("tab-code", &source).expect("load");
    let runtime_for_view = runtime.clone();
    let (_root, context) = cx.add_window_view(move |window, cx| {
        let object = runtime_for_view
            .instantiate(&view_type, window, cx)
            .expect("instantiate");
        let view = cx.new(|_| ScriptView::new(runtime_for_view, object));
        crate::view::root::ShellRoot::new(view.into(), window, cx)
    });
    context.update(|window, cx| window.draw(cx).clear(cx));
    let editor = runtime.entities().first_editor().expect("editor");
    context.update(|window, cx| {
        editor.update(cx, |state, cx| {
            state.focus(window, cx);
            state.set_selected_range(0..0, cx);
        })
    });
    context.update(|window, cx| window.draw(cx).clear(cx));
    context.simulate_keystrokes("tab");
    context.update(|_, cx| editor.read(cx).value().to_string())
}

// HERDR: `tab_size` and `hard_tabs` decide what Tab inserts; omitted, it stays 2 spaces.
#[gpui::test]
fn a_script_editor_indents_by_its_tab_size(cx: &mut TestAppContext) {
    let new = |options: &str| {
        format!("this.code = EditorState.new({{ language: \"python\", value: \"x\", {options} }});")
    };
    assert_eq!(editor_tab_inserts(cx, &new("")), "  x");
    assert_eq!(editor_tab_inserts(cx, &new("tab_size: 4")), "    x");
    assert_eq!(editor_tab_inserts(cx, &new("hard_tabs: true")), "\tx");
    assert_eq!(
        editor_tab_inserts(
            cx,
            &format!("{} this.code.set_tab_size(3);", new("hard_tabs: true"))
        ),
        "   x"
    );
    assert_eq!(
        editor_tab_inserts(cx, &format!("{} this.code.set_tab_size(8, true);", new(""))),
        "\tx"
    );
}

// HERDR: a tab size that is not a whole number of columns from 1 to 16 is refused.
#[gpui::test]
fn a_script_editor_refuses_a_bad_tab_size(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let mut context = blank_window(cx);
    for (name, init) in [
        ("zero", "EditorState.new({ tab_size: 0 })"),
        ("huge", "EditorState.new({ tab_size: 17 })"),
        ("fraction", "EditorState.new({ tab_size: 2.5 })"),
        ("setter", "EditorState.new({}).set_tab_size(0)"),
    ] {
        let source = format!(
            r#"
import {{ View, div }} from "gpui-kit";
import {{ EditorState }} from "gpui-base";
export default class Bad extends View {{
  init() {{ this.code = {init}; }}
  render(cx) {{ return div(); }}
}}
"#
        );
        let view_type = runtime.load_source(name, &source).expect("load");
        let error = context
            .update(|window, cx| runtime.instantiate(&view_type, window, cx))
            .expect_err(name);
        assert!(
            error.to_string().contains("a whole number from 1 to 16"),
            "{name}: {error}"
        );
    }
}

#[gpui::test]
fn an_unknown_input_event_names_the_valid_ones(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);

    let source = r#"
import { View, div } from "gpui-kit";
import { InputState } from "gpui-base";

export default class Bad extends View {
  init() {
    this.field = InputState.new({});
    this.field.on("entered", () => {});
  }
  render(cx) {
    return div();
  }
}
"#;

    let view_type = runtime.load_source("bad", source).expect("load");

    let mut context = blank_window(cx);

    let error = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect_err("an unknown event name must fail");

    assert!(
        error.to_string().contains("submit"),
        "the error should list the valid events, got: {error}"
    );
}
