use crate::ScriptView;
use crate::tests::window::{blank_window, draw_view, isolated_runtime};
use gpui::{AppContext as _, TestAppContext};

/// A grouping container carries the group semantics and nothing else: the state
/// stays on the children, and `axis` is announced rather than laid out.
#[gpui::test]
fn a_group_announces_its_axis_without_laying_its_children_out(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { RadioGroup, ToggleGroup, Checkbox, Button } from "gpui-base";

export default class Preferences extends View {
  init() { this.density = 0; this.bold = false; }
  render(cx) {
    const densities = ["Compact", "Comfortable"];
    return RadioGroup.new("density")
      .axis("vertical")
      .flex()
      .flex_col()
      .children(
        densities.map((name, index) =>
          Checkbox.new(`density-${index}`)
            .checked(index === this.density)
            .accessibility_label(name)
            .on_change((_checked, cx) => { this.density = index; cx.notify(); })
            .child(name)))
      .child(
        ToggleGroup.new("formatting")
          .axis("horizontal")
          .flex()
          .child(
            Button.new("bold")
              .selected(this.bold)
              .on_click((_event, cx) => { this.bold = !this.bold; cx.notify(); })
              .child("Bold")));
  }
}
"#;
    let view_type = runtime.load_source("groups", source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    let tree = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("RadioGroup and ToggleGroup must be supported components");

    assert!(
        tree.contains("RadioGroup \"density\""),
        "missing radio group: {tree}"
    );
    assert!(
        tree.contains("ToggleGroup \"formatting\""),
        "missing toggle group: {tree}"
    );
    assert!(
        tree.contains(":axis"),
        "the announced orientation must survive into the description: {tree}"
    );
    // The layout is the script's, not the axis's: a group that says
    // `axis("vertical")` still has to say `flex_col()` to stack.
    assert!(
        tree.contains(".flex_col"),
        "axis must not stand in for layout: {tree}"
    );

    let view = context.update(|_, cx| cx.new(|_| ScriptView::new(runtime, object)));
    draw_view(&mut context, &view);
}

/// The axis grammar mirrors `gpui::Axis`, so an unknown value is a script error
/// rather than a silent fallback to the container's default.
#[gpui::test]
fn an_unknown_axis_is_rejected_at_the_call_site(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { ToggleGroup } from "gpui-base";

export default class BadAxis extends View {
  render(cx) {
    return ToggleGroup.new("formatting").axis("inline");
  }
}
"#;
    let view_type = runtime.load_source("bad-axis", source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    let error = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect_err("an unknown axis must fail at the script call site");

    assert!(
        error.to_string().contains("horizontal or vertical"),
        "the error must name the legal axes: {error}"
    );
}

/// A role and a selected state reach the description, and a name that is not a
/// role fails where it was written rather than turning into silence.
#[gpui::test]
fn accessibility_semantics_reach_the_description(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Options extends View {
  init() { this.chosen = 1; }
  render(cx) {
    const names = ["Daily", "Weekly"];
    return v_flex()
      .role("list_box")
      .accessibility_label("Cadence")
      .children(
        names.map((name, index) =>
          div()
            .id(`cadence-${index}`)
            .role("list_box_option")
            .aria_selected(index === this.chosen)
            .when(index === this.chosen, (el) => el.aria_active_descendant())
            .child(name)));
  }
}
"#;
    let view_type = runtime.load_source("options", source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    let tree = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("render");

    assert!(
        tree.contains(":role[Str(\"list_box\")]"),
        "the container's role must survive into the description: {tree}"
    );
    assert!(
        tree.contains(":aria_selected[Bool(true)]") && tree.contains(":aria_selected[Bool(false)]"),
        "each option says whether it is the chosen one: {tree}"
    );
    assert_eq!(
        tree.matches(":aria_active_descendant").count(),
        1,
        "exactly one option is the active descendant: {tree}"
    );

    // And it materializes: `role` needs a stateful element, so a plain `div`
    // that never grew an identity would fail here rather than in a story.
    let view = context.update(|_, cx| cx.new(|_| ScriptView::new(runtime, object)));
    draw_view(&mut context, &view);
}

/// An unknown role is silence in the accessibility tree, which is exactly what
/// calling `role` was meant to prevent — so it fails at the call site.
#[gpui::test]
fn an_unknown_role_fails_where_it_was_written(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View, div } from "gpui-kit";

export default class Wrong extends View {
  render(cx) { return div().role("listbox"); }
}
"#;
    let view_type = runtime.load_source("wrong-role", source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    let error = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect_err("a name that is not a role must fail at the script call site");

    assert!(
        error.to_string().contains("unknown accessibility role"),
        "got: {error}"
    );
}
