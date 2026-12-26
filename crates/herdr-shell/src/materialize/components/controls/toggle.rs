//! The native button announces pressed state. The script draws it.

use crate::materialize::MaterializeParts;
use std::rc::Rc;

use gpui::{AnyElement, SharedString};
use gpui_base::Toggle;

use crate::{
    materialize::{
        dispatch_change, finish, tracked_focus, warn_ignored_key, warn_unhonoured_a11y,
        with_active_and_focus, with_hover, with_input_handlers,
    },
    quickjs::ShellRuntime,
};

/// One toggle button. Controlled: `pressed(...)` in, `on_change(...)` out.
pub(in crate::materialize) fn toggle(
    runtime: &Rc<ShellRuntime>,
    id: String,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    let MaterializeParts {
        refinement,
        behavior,
        states,
        children,
        ..
    } = *parts;
    warn_ignored_key(&behavior, "Toggle");
    // `Toggle::render` announces `Role::Button` itself; the pressed state
    // reaches a screen reader through `pressed`, not through `aria_selected`.
    warn_unhonoured_a11y(
        &behavior,
        "Toggle",
        &["track_focus", "tab_index", "tab_stop"],
    );
    let mut toggle = Toggle::new(SharedString::from(id))
        .pressed(behavior.pressed)
        .disabled(behavior.disabled);

    if let Some(focus) = tracked_focus(runtime, &behavior, "Toggle") {
        toggle = toggle.track_focus(&focus);
    }
    if let Some(index) = behavior.tab_index {
        toggle = toggle.tab_index(index);
    }
    if let Some(stop) = behavior.tab_stop {
        toggle = toggle.tab_stop(stop);
    }

    if let Some(label) = behavior.accessibility_label.clone() {
        toggle = toggle.accessibility_label(label);
    }

    if let Some(callback) = behavior.on_change {
        let runtime = Rc::downgrade(runtime);
        toggle = toggle.on_change(move |pressed, _, window, cx| {
            dispatch_change(&runtime, callback, pressed, window, cx);
        });
    }

    let toggle = with_hover(toggle, &states);
    let toggle = with_active_and_focus(toggle, &states);
    let toggle = with_input_handlers(toggle, &behavior, runtime);
    finish(toggle, refinement, children)
}
