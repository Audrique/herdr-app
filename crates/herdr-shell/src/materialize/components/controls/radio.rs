//! A radio reports selection. Clearing the other options belongs to the group.

use crate::materialize::MaterializeParts;
use std::rc::Rc;

use gpui::{AnyElement, SharedString};
use gpui_base::Radio;

use crate::{
    materialize::{
        dispatch_change, finish, tracked_focus, warn_ignored_key, warn_unhonoured_a11y,
        with_active_and_focus, with_hover, with_input_handlers,
    },
    quickjs::ShellRuntime,
};

/// One radio. Controlled: `checked(...)` in, `on_change(...)` out.
pub(in crate::materialize) fn radio(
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
    warn_ignored_key(&behavior, "Radio");
    // `Radio::render` announces `Role::RadioButton` and mirrors `checked` into
    // `aria_selected`, so those two would be overwritten rather than honoured.
    warn_unhonoured_a11y(
        &behavior,
        "Radio",
        &["track_focus", "tab_index", "tab_stop"],
    );
    let mut radio = Radio::new(SharedString::from(id))
        .checked(behavior.checked)
        .disabled(behavior.disabled);

    if let Some(focus) = tracked_focus(runtime, &behavior, "Radio") {
        radio = radio.track_focus(&focus);
    }
    if let Some(index) = behavior.tab_index {
        radio = radio.tab_index(index);
    }
    if let Some(stop) = behavior.tab_stop {
        radio = radio.tab_stop(stop);
    }

    if let Some(label) = behavior.accessibility_label.clone() {
        radio = radio.accessibility_label(label);
    }

    if let Some((position, size)) = behavior.position_in_set {
        radio = radio.set_position(position, size);
    }

    if let Some(callback) = behavior.on_change {
        let runtime = Rc::downgrade(runtime);
        radio = radio.on_change(move |checked, _, window, cx| {
            dispatch_change(&runtime, callback, checked, window, cx);
        });
    }

    let radio = with_hover(radio, &states);
    let radio = with_active_and_focus(radio, &states);
    let radio = with_input_handlers(radio, &behavior, runtime);
    finish(radio, refinement, children)
}
