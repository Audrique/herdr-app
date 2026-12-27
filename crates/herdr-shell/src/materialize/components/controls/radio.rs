//! A radio reports selection. Clearing the other options belongs to the group.

use crate::{
    materialize::{MaterializeParts, dispatch_change, tracked_focus},
    quickjs::ShellRuntime,
};
use gpui::{AnyElement, SharedString};
use gpui_base::Radio;
use std::rc::Rc;

pub(in crate::materialize) fn radio(
    runtime: &Rc<ShellRuntime>,
    id: String,
    parts: Box<MaterializeParts>,
) -> AnyElement {
    let behavior = parts.keyed("Radio", &["track_focus", "tab_index", "tab_stop"]);
    let mut radio = Radio::new(SharedString::from(id))
        .checked(behavior.checked)
        .disabled(behavior.disabled);

    if let Some(focus) = tracked_focus(runtime, behavior, "Radio") {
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

    let radio = parts.stateful(radio);
    parts.control(runtime, radio)
}
