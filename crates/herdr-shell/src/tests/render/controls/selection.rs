use crate::ScriptView;
use crate::tests::window::{blank_window, draw_view, isolated_runtime};
use gpui::{AppContext as _, TestAppContext};
use std::rc::Rc;

/// A tab list holds no selection: each tab is told whether it is selected and
/// reports activation back, so the description has to carry both directions.
#[gpui::test]
fn a_tab_list_carries_selection_in_and_activation_out(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { Tabs, Tab } from "gpui-base";

export default class Settings extends View {
  init() { this.tab = 0; }
  render(cx) {
    const names = ["Account", "Network"];
    return Tabs.new("settings").children(
      names.map((name, index) =>
        Tab.new(`settings-${index}`)
          .selected(index === this.tab)
          .disabled(index === 1)
          .accessibility_label(name)
          .set_position(index + 1, names.length)
          .on_click((_event, cx) => { this.tab = index; cx.notify(); })
          .child(name)));
  }
}
"#;
    let view_type = runtime.load_source("tabs", source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    let tree = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("Tabs and Tab must be supported components");

    assert!(
        tree.contains("Tabs \"settings\""),
        "missing tab list: {tree}"
    );
    assert!(
        tree.contains("Tab \"settings-0\""),
        "missing first tab: {tree}"
    );
    assert!(
        tree.contains(":set_position"),
        "the announced position must survive into the description: {tree}"
    );
    assert!(
        tree.contains(":selected"),
        "selection is controlled, so it must be described: {tree}"
    );
    assert!(
        tree.contains(":on_click"),
        "activation is reported back, so the handler must be described: {tree}"
    );

    // And the whole thing has to materialize: `Tab` is a `Stateful<Div>` under
    // the hood, so a state style that has nowhere to land would fail here
    // rather than in a story.
    let view = context.update(|_, cx| cx.new(|_| ScriptView::new(runtime, object)));
    draw_view(&mut context, &view);
}

/// `Radio` and `Toggle` are controlled in the same one-directional way, and
/// asymmetrically: the radio reports only *becoming* chosen, while the toggle
/// reports the value the script would otherwise flip itself. Both directions
/// have to survive into the description.
#[gpui::test]
fn a_radio_group_and_a_toggle_carry_their_controlled_state_both_ways(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { Radio, Toggle, v_flex } from "gpui-base";

export default class Preferences extends View {
  init() { this.appearance = 0; this.bold = false; }
  render(cx) {
    const names = ["Light", "Dark"];
    return v_flex()
      .children(names.map((name, index) =>
        Radio.new(`appearance-${index}`)
          .checked(index === this.appearance)
          .disabled(index === 1)
          .accessibility_label(name)
          .set_position(index + 1, names.length)
          .on_change((_checked, cx) => { this.appearance = index; cx.notify(); })
          .child(name)))
      .child(
        Toggle.new("bold")
          .pressed(this.bold)
          .accessibility_label("Bold")
          .on_change((pressed, cx) => { this.bold = pressed; cx.notify(); })
          .child("B"));
  }
}
"#;
    let view_type = runtime.load_source("radio_toggle", source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    let tree = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("Radio and Toggle must be supported components");

    assert!(
        tree.contains("Radio \"appearance-0\""),
        "missing first radio: {tree}"
    );
    assert!(tree.contains("Toggle \"bold\""), "missing toggle: {tree}");
    assert!(
        tree.contains(":checked") && tree.contains(":pressed"),
        "both controlled states must be described: {tree}"
    );
    assert!(
        tree.contains(":set_position"),
        "the announced position must survive into the description: {tree}"
    );
    assert!(
        tree.contains(":on_change"),
        "the reported change must be described: {tree}"
    );

    // And the whole thing has to materialize: both are `Stateful<Div>` under
    // the hood, so a state style with nowhere to land would fail here rather
    // than in a story.
    let view = context.update(|_, cx| cx.new(|_| ScriptView::new(runtime, object)));
    draw_view(&mut context, &view);
}

/// A mod Tab list built by herdr-shell does not insert a Tab key focus stop.
#[gpui::test]
fn a_mod_tab_list_is_not_a_tab_stop(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { View } from "gpui-kit";
import { v_flex, Button, Tabs, Tab } from "gpui-base";

export default class FormWithTabs extends View {
  init(_props, cx) {
    this.handles = [cx.focus_handle(), cx.focus_handle()];
  }
  render(_cx) {
    return v_flex()
      .w(300)
      .h(200)
      .child(Button.new("before").w(120).h(32).track_focus(this.handles[0]).child("Before"))
      .child(
        Tabs.new("mod-tabs")
          .child(Tab.new("tab-a").selected(true).child("A"))
          .child(Tab.new("tab-b").child("B"))
      )
      .child(Button.new("after").w(120).h(32).track_focus(this.handles[1]).child("After"));
  }
}
"#;
    let view_type = runtime
        .load_source("tabs-not-tab-stop", source)
        .expect("load");
    let runtime_for_view = Rc::clone(&runtime);
    let (root, context) = cx.add_window_view(move |window, cx| {
        let object = runtime_for_view
            .instantiate(&view_type, window, cx)
            .expect("instantiate");
        let view = cx.new(|_| ScriptView::new(runtime_for_view, object));
        crate::view::root::ShellRoot::new(view.into(), window, cx)
    });
    // Draw twice so any sync_tab_stops refresh would take effect if the opt-out regressed.
    context.update(|window, cx| window.draw(cx).clear(cx));
    context.run_until_parked();
    context.update(|window, cx| window.draw(cx).clear(cx));

    let handles = runtime.entities().focus_handles();
    assert_eq!(handles.len(), 2);
    // ShellRoot mounts one internal focus stop (toast_focus_handle); the full
    // window Tab cycle must contain ONLY before, after, and that root stop — never Tabs.
    context.update(|window, cx| window.focus(&handles[0], cx));

    context.simulate_keystrokes("tab");
    assert_eq!(
        context.update(|window, cx| window.focused(cx)).as_ref(),
        Some(&handles[1]),
        "Tab must skip herdr-shell Tabs and land directly on after"
    );
    context.simulate_keystrokes("tab");
    let root_stop = context
        .update(|window, cx| window.focused(cx))
        .expect("ShellRoot stop on wrap");
    assert_ne!(root_stop, handles[0]);
    assert_ne!(root_stop, handles[1]);
    context.simulate_keystrokes("tab");
    assert_eq!(
        context.update(|window, cx| window.focused(cx)).as_ref(),
        Some(&handles[0]),
        "wrapped Tab must return to before without landing on Tabs"
    );

    context.simulate_keystrokes("shift-tab");
    assert_eq!(
        context.update(|window, cx| window.focused(cx)).as_ref(),
        Some(&root_stop),
        "Shift-Tab from before wraps to ShellRoot stop"
    );
    context.simulate_keystrokes("shift-tab");
    assert_eq!(
        context.update(|window, cx| window.focused(cx)).as_ref(),
        Some(&handles[1]),
        "Shift-Tab from ShellRoot stop lands on after without landing on Tabs"
    );
    context.simulate_keystrokes("shift-tab");
    assert_eq!(
        context.update(|window, cx| window.focused(cx)).as_ref(),
        Some(&handles[0]),
        "Shift-Tab from after must skip herdr-shell Tabs directly back to before"
    );
    let _ = root;
}
